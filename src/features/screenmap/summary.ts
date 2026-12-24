import type { AppSummary, MapFilter, Screen, ScreenMap } from "./types";

export const UNNAMED_APP = "Unnamed app";

export function plural(count: number, word: string): string {
  return `${count} ${word}${count === 1 ? "" : "s"}`;
}

export function appLabel(app: string): string {
  return app === "" ? UNNAMED_APP : app;
}

export function tappedElements(screen: Screen): number {
  return screen.elements.filter((e) => e.taps > 0).length;
}

export interface MapCounts {
  screens: number;
  transitions: number;
  elements: number;
}

export function mapCounts(map: ScreenMap): MapCounts {
  return {
    screens: map.screens.filter((s) => s.visits > 0).length,
    transitions: map.transitions.filter((t) => t.count > 0).length,
    elements: map.screens.reduce((sum, s) => sum + tappedElements(s), 0),
  };
}

export function countsLabel({ screens, transitions, elements }: MapCounts): string {
  return [
    plural(screens, "screen"),
    plural(transitions, "transition"),
    `${plural(elements, "element")} tapped`,
  ].join(" · ");
}

export function appsLabel(apps: AppSummary[]): string {
  const screens = apps.reduce((sum, a) => sum + a.screens, 0);
  const sessions = apps.reduce((sum, a) => sum + a.sessions, 0);
  return [`${plural(apps.length, "app")} mapped`, plural(screens, "screen"), plural(sessions, "session")].join(
    " · ",
  );
}

export function isNewThisSession(screen: Screen, sessionStartedAt: number | null): boolean {
  return sessionStartedAt != null && screen.firstSeen > 0 && screen.firstSeen >= sessionStartedAt;
}

export function matchesFilter(screen: Screen, filter: MapFilter, sessionStartedAt: number | null): boolean {
  if (filter === "unvisited") return screen.visits === 0;
  if (filter === "new") return isNewThisSession(screen, sessionStartedAt);
  return true;
}

export function leadsTo(map: ScreenMap, screen: string, element: string): string | null {
  let best: { to: string; count: number } | null = null;
  for (const t of map.transitions) {
    if (t.from !== screen) continue;
    const via = t.via.find((v) => v.element === element);
    if (via && (best === null || via.count > best.count)) best = { to: t.to, count: via.count };
  }
  return best?.to ?? null;
}

export function relativeTime(at: number, now: number): string {
  if (at <= 0) return "never";
  const seconds = Math.max(0, Math.floor((now - at) / 1000));
  if (seconds < 45) return "just now";
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `${hours} h ago`;
  return `${Math.round(hours / 24)} d ago`;
}

export function formatSpan(ms: number): string {
  const seconds = Math.max(0, Math.round(ms / 1000));
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  const rest = minutes % 60;
  return `${Math.floor(minutes / 60)} h ${String(rest).padStart(2, "0")} min`;
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

export function formatWhen(at: number, now: number): string {
  const date = new Date(at);
  const today = new Date(now);
  const clock = `${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`;
  const day = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const diff = Math.round((day(today) - day(date)) / 86_400_000);
  if (diff === 0) return `Today ${clock}`;
  if (diff === 1) return `Yesterday ${clock}`;
  return `${MONTHS[date.getMonth()]} ${date.getDate()} ${clock}`;
}

export function stepsText(steps: string[]): string {
  return steps.join("\n");
}
