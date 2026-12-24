import type { Screen, ScreenMap, ScreenMapStatus } from "./types";

export interface Checkpoint {
  visible: string;
  tap: string | { text: string } | null;
  equals: string;
}

export type MapTestStep = Omit<Checkpoint, "equals"> & { equals: string | null };

export interface Stop {
  screen: Screen;
  recordedTap: string | null;
  check: Checkpoint;
  requiresText?: boolean;
}

export interface Draft {
  map: ScreenMap;
  path: Stop[];
}

export interface NextScreen {
  screen: Screen;
  tap: string | null;
}

export function testIds(screen: Screen) {
  return screen.elements.filter((e) => e.kind === "testId" && validLiteral(e.id)).sort((a, b) => b.taps - a.taps || a.id.localeCompare(b.id));
}

function recordedId(screen: Screen, tap: string | null) {
  return tap == null ? null : (testIds(screen).find((e) => e.id === tap && e.taps > 0)?.id ?? "");
}

function sharedIds(map: ScreenMap) {
  const seen = new Set<string>();
  const shared = new Set<string>();
  for (const screen of map.screens) {
    for (const id of [...testIds(screen).map((e) => e.id), ...(screen.readOnlyIds ?? [])]) {
      if (seen.has(id)) shared.add(id);
      seen.add(id);
    }
  }
  return shared;
}

function suggestStop(shared: Set<string>, screen: Screen, recordedTap: string | null): Stop {
  const tap = recordedId(screen, recordedTap);
  const unique = testIds(screen).filter((e) => !shared.has(e.id));
  const visible = (unique.find((e) => e.id === tap) ?? unique[0])?.id
    ?? screen.readOnlyIds?.find((id) => validLiteral(id) && !shared.has(id)) ?? "";
  return { screen, recordedTap, check: { visible, tap, equals: "" } };
}

export function nextScreens(map: ScreenMap, from: string): NextScreen[] {
  const next: NextScreen[] = [];
  for (const edge of map.transitions) {
    if (edge.from !== from || !edge.count) continue;
    const screen = map.screens.find((s) => s.name === edge.to && s.visits > 0);
    if (!screen) continue;
    if (!edge.via.length) next.push({ screen, tap: null });
    for (const via of edge.via) {
      if (via.count > 0) next.push({ screen, tap: via.element });
    }
  }
  return next;
}

export function extendPath(map: ScreenMap, path: Stop[], next: NextScreen) {
  const previous = path[path.length - 1];
  const tap = recordedId(previous.screen, next.tap);
  return [
    ...path.slice(0, -1),
    { ...previous, recordedTap: next.tap, check: { ...previous.check, tap } },
    suggestStop(sharedIds(map), next.screen, null),
  ];
}

export function addCheck(path: Stop[], action: "tap" | "check" | "recheck"): Stop[] {
  const last = path[path.length - 1];
  const recheck = action === "recheck" && !last.screen.readOnlyIds?.includes(last.check.visible);
  const visible = recheck ? last.check.visible : "";
  return [
    ...path.slice(0, -1),
    { ...last, check: { ...last.check, tap: action === "check" ? null : visible } },
    { screen: last.screen, recordedTap: null, check: { visible, tap: null, equals: "" }, requiresText: recheck },
  ];
}

export function trimPath(path: Stop[]) {
  if (path.length <= 1) return path;
  const end = path[path.length - 2];
  return [...path.slice(0, -2), { ...end, recordedTap: null, check: { ...end.check, tap: null } }];
}

export function pathNames({ steps, arrivals }: ScreenMapStatus, target: string): string[] {
  if (!Array.isArray(steps[target])) return [];
  const path = [target];
  for (let arrival = arrivals[target]; arrival; arrival = arrivals[arrival.from]) {
    if (path.length >= steps[target].length) return [];
    path.push(arrival.from);
  }
  return path.length === steps[target].length ? path.reverse() : [];
}

export function testPath(status: ScreenMapStatus, target: string): Stop[] {
  const names = pathNames(status, target);
  const screens = new Map(status.map.screens.map((screen) => [screen.name, screen]));
  const shared = sharedIds(status.map);
  const path: Stop[] = [];
  for (const [i, name] of names.entries()) {
    const screen = screens.get(name);
    if (!screen?.visits) return [];
    const tap = i + 1 < names.length ? status.arrivals[names[i + 1]].tap : null;
    path.push(suggestStop(shared, screen, tap));
  }
  return path;
}

export function suggestedName(target: string, taken: string[]) {
  const slug =
    target
      .replace(/([a-z])([A-Z])/g, "$1-$2")
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-|-$/g, "") || "screen";
  const base = `check-${slug}`;
  let name = base;
  for (let n = 2; taken.includes(name); n++) name = `${base}-${n}`;
  return name;
}

function validLiteral(value: string) {
  return value.trim().length > 0 && !value.includes("{{") && !/[\p{Cc}\u2028\u2029]/u.test(value);
}

export function checkError(check: Checkpoint, requiresText = false, screen?: Screen) {
  if (!validLiteral(check.visible)) return "Choose a visible testID.";
  if (typeof check.tap === "string" && screen?.readOnlyIds?.includes(check.tap)) return "Choose a tappable testID. This ID is read-only.";
  if (typeof check.tap === "string" && !validLiteral(check.tap)) return "Enter the testID to tap.";
  if (check.tap && typeof check.tap === "object" && !validLiteral(check.tap.text)) return "Enter fixed text to tap.";
  if (requiresText && !check.equals.trim()) return "Enter the expected text after the tap.";
  if (check.equals && !validLiteral(check.equals)) return "Enter fixed text without template expressions.";
  return null;
}

export function testError(name: string, app: string, taken: string[]) {
  if (!/^[A-Za-z]\w*(?:\.[A-Za-z]\w*)+$/.test(app)) return "Enter the Android package, like com.example.shop.";
  if (
    !name.split("/").every((part) => /^[\w.-]+$/.test(part) && part !== "." && !part.includes("..")) ||
    name.endsWith(".yaml") ||
    name.split("/").pop() === "suite.config"
  ) {
    return "Use letters, numbers, dots, dashes or underscores. Omit the .yaml extension.";
  }
  if (taken.includes(name)) return "This test already exists. Choose a different name.";
  return null;
}

export function matchesSearch(screen: Screen, query: string) {
  const term = query.trim().toLowerCase();
  return !term || [screen.name, screen.navigator, ...screen.elements.map((e) => e.id), ...(screen.readOnlyIds ?? [])]
    .some((s) => s?.toLowerCase().includes(term));
}
