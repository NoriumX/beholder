import type { Answer, DataFolder, DataState, Reply } from "./types";

export const BASE = "base";

export type Kind = "normal" | "empty" | "recover" | "offline" | "custom";

export const KINDS: { kind: Kind; label: string }[] = [
  { kind: "normal", label: "Answers normally" },
  { kind: "empty", label: "Comes back empty" },
  { kind: "recover", label: "Fails, then recovers" },
  { kind: "offline", label: "Loses the connection" },
  { kind: "custom", label: "Something else" },
];

const AS_BASE: Reply = { status: 200, json: "", lost: false, base: true };

export interface Row {
  answer: Answer;
  base: Answer | null;
  changed: boolean;
}

export function parseJson(json: string): { value: unknown; error: string | null } {
  if (json.trim() === "") return { value: null, error: null };
  try {
    return { value: JSON.parse(json), error: null };
  } catch (e) {
    return { value: null, error: e instanceof Error ? e.message : String(e) };
  }
}

function hasList(value: unknown): boolean {
  if (Array.isArray(value)) return true;
  return typeof value === "object" && value !== null && Object.values(value).some(hasList);
}

function withoutItems(value: unknown): unknown {
  if (Array.isArray(value)) return [];
  if (typeof value !== "object" || value === null) return value;
  return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, withoutItems(inner)]));
}

export function emptied(value: unknown): unknown {
  if (hasList(value)) return withoutItems(value);
  return typeof value === "object" && value !== null ? {} : null;
}

export function rowsOf(folder: DataFolder, state: DataState | null): Row[] {
  const changes = new Map(state?.changes.map((c) => [c.id, c]));
  const known = new Set(folder.base.map((b) => b.id));
  return [
    ...folder.base.map((base) => ({ answer: changes.get(base.id) ?? base, base, changed: changes.has(base.id) })),
    ...(state?.changes ?? []).filter((c) => !known.has(c.id)).map((answer) => ({ answer, base: null, changed: true })),
  ];
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

export function kindOf({ answer, base, changed }: Row): Kind {
  if (!changed) return "normal";
  if (!answer.enabled) return "custom";
  if (answer.lost && answer.then.length === 0) return "offline";
  if (!base) return "custom";
  if (answer.status >= 500 && answer.then.length === 1 && answer.then[0].base) return "recover";
  const empty = emptied(parseJson(base.json).value);
  if (answer.status === 200 && !answer.lost && answer.then.length === 0 && same(parseJson(answer.json).value, empty)) return "empty";
  return "custom";
}

export function asKind(kind: Kind, answer: Answer, base: Answer | null): Answer {
  const plain = { ...answer, status: 200, lost: false, then: [], enabled: true };
  if (kind === "offline") return { ...plain, json: "", lost: true };
  if (!base || kind === "custom") return answer.lost ? { ...plain, json: base?.json ?? "{}" } : answer;
  if (kind === "empty") return { ...plain, json: JSON.stringify(emptied(parseJson(base.json).value), null, 2) };
  if (kind === "recover") return { ...plain, status: 500, json: "{}", then: [AS_BASE] };
  return base;
}

export function repliesOf(answer: Answer): Reply[] {
  return [{ status: answer.status, json: answer.json, lost: answer.lost, base: false }, ...answer.then];
}

export function withReplies(answer: Answer, [first, ...then]: Reply[], base: Answer | null): Answer {
  const head = first.base && base ? base : first;
  return { ...answer, status: head.status, json: head.json, lost: head.lost, then: head === base ? [...base.then, ...then] : then };
}

export function problemOf(answer: Answer): string | null {
  if (!answer.path.startsWith("/")) return "The path must start with /.";
  const replies = repliesOf(answer);
  for (const [i, reply] of replies.entries()) {
    if (reply.base || reply.lost) continue;
    const where = replies.length === 1 ? "" : ` in request ${i + 1}`;
    if (!Number.isInteger(reply.status) || reply.status < 200 || reply.status > 599) return `Use a status from 200 to 599${where}.`;
    const { error } = parseJson(reply.json);
    if (error) return `The JSON is not valid${where}. ${error}`;
  }
  return null;
}

export function isClean(next: Answer, { answer, base, changed }: Row): boolean {
  return same(next, answer) && !(changed && base !== null && same(next, base));
}

function bodyOf(json: string): string {
  const { value } = parseJson(json);
  if (Array.isArray(value)) return value.length === 0 ? "empty list" : `${value.length} ${value.length === 1 ? "item" : "items"}`;
  if (typeof value === "object" && value !== null) {
    const fields = Object.keys(value).length;
    if (fields === 0) return "empty object";
    const lists = Object.values(value).filter(Array.isArray);
    if (lists.length === 1) return bodyOf(JSON.stringify(lists[0]));
    return `${fields} ${fields === 1 ? "field" : "fields"}`;
  }
  return value === null ? "no content" : JSON.stringify(value).slice(0, 40);
}

export interface Step {
  when: string;
  status: number | null;
  text: string;
}

export function stepsOf(answer: Answer, base: Answer | null): Step[] {
  const replies = [answer, ...answer.then].map((reply) => ("base" in reply && reply.base && base ? base : reply));
  return replies.map((reply, i) => {
    const last = i === replies.length - 1;
    const when = replies.length === 1 ? "Every request" : last ? `From request ${i + 1}` : `Request ${i + 1}`;
    return { when, status: reply.lost ? null : reply.status, text: reply.lost ? "Connection closed" : bodyOf(reply.json) };
  });
}

export function summaryOf(answer: Answer, base: Answer | null): string {
  if (!answer.enabled) return "Turned off";
  const [first, ...rest] = stepsOf(answer, base);
  const say = (step: Step) => (step.status === null ? "no reply" : step.status === 200 ? step.text : `${step.status}`);
  const text = rest.length === 0 ? (first.status === null || first.status === 200 ? say(first) : `${first.status}, ${first.text}`) : [first, rest[rest.length - 1]].map(say).join(", then ");
  return text.charAt(0).toUpperCase() + text.slice(1);
}

export function splitPath(text: string): { path: string; query: Record<string, string> } {
  const at = text.trim().indexOf("?");
  if (at < 0) return { path: text.trim(), query: {} };
  return { path: text.trim().slice(0, at), query: Object.fromEntries(new URLSearchParams(text.trim().slice(at + 1))) };
}

export function joinPath({ path, query }: Pick<Answer, "path" | "query">): string {
  const names = Object.entries(query);
  const safe = (text: string) => text.replace(/[%&+=#]/g, encodeURIComponent);
  return names.length === 0 ? path : `${path}?${names.map(([name, value]) => `${safe(name)}=${safe(value)}`).join("&")}`;
}

export function answerId(method: string, path: string, taken: Iterable<string>): string {
  const used = new Set(taken);
  const words = path.toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);
  const name = [...(method === "GET" ? [] : [method.toLowerCase()]), ...words].join("-").slice(-56).replace(/^-+/, "") || "root";
  if (!used.has(name)) return name;
  for (let n = 2; ; n++) if (!used.has(`${name}-${n}`)) return `${name}-${n}`;
}

export function groupStates(states: DataState[], base: Answer[], search: string): { group: string; states: DataState[] }[] {
  const text = search.trim().toLowerCase();
  const paths = new Map(base.map((b) => [b.id, b.path]));
  const hit = (state: DataState) =>
    text === "" ||
    [state.title, state.group, ...state.changes.map((c) => paths.get(c.id) ?? c.path)].some((value) => value.toLowerCase().includes(text));
  const groups = new Map<string, DataState[]>();
  for (const state of states.filter(hit)) {
    const group = state.group || "Other";
    groups.set(group, [...(groups.get(group) ?? []), state]);
  }
  return [...groups]
    .sort(([a], [b]) => Number(a === "Other") - Number(b === "Other") || a.localeCompare(b))
    .map(([group, list]) => ({ group, states: list.sort((a, b) => a.title.localeCompare(b.title)) }));
}
