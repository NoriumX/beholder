import type { HttpExchange } from "../../store/types";
import type { Mock, MockEntry, Reply } from "./types";

export type Kind = "own" | "empty" | "error" | "offline";

export interface Form {
  kind: Kind;
  method: string;
  path: string;
  host: string;
  contains: string;
  status: string;
  json: string;
  errorStatus: string;
  once: boolean;
}

const TOKENS = /"(?:[^"\\]|\\.)*"|[{}[\],:]|[^\s{}[\],:"]+/g;

export function jsonError(text: string): string | null {
  try {
    JSON.parse(text);
    return null;
  } catch (e) {
    return e instanceof Error ? e.message : String(e);
  }
}

export function prettyJson(text: string): string {
  const tokens = text.match(TOKENS) ?? [];
  let out = "";
  let depth = 0;
  const line = () => `\n${"  ".repeat(depth)}`;
  tokens.forEach((token, i) => {
    const before = tokens[i - 1];
    if (token === "{" || token === "[") {
      depth += 1;
      out += token;
      const next = tokens[i + 1];
      if (next !== "}" && next !== "]") out += line();
    } else if (token === "}" || token === "]") {
      depth -= 1;
      out += before === "{" || before === "[" ? token : line() + token;
    } else if (token === ",") out += token + line();
    else if (token === ":") out += ": ";
    else out += token;
  });
  return out;
}

export function emptyJson(text: string): string {
  if (jsonError(text)) return "{}";
  let inside = 0;
  let lists = 0;
  const kept: string[] = [];
  for (const token of text.match(TOKENS) ?? []) {
    if (token === "]") inside -= 1;
    if (inside === 0) kept.push(token);
    if (token === "[") {
      inside += 1;
      lists += 1;
    }
  }
  return lists === 0 ? "{}" : prettyJson(kept.join(""));
}

function isEmpty(json: string): boolean {
  return !jsonError(json) && prettyJson(json) === emptyJson(json);
}

export function splitPath(text: string): { path: string; query: Record<string, string> } {
  const at = text.trim().indexOf("?");
  if (at < 0) return { path: text.trim(), query: {} };
  return { path: text.trim().slice(0, at), query: Object.fromEntries(new URLSearchParams(text.trim().slice(at + 1))) };
}

export function pasted(text: string): Pick<Form, "path"> & Partial<Pick<Form, "host">> {
  if (!/^https?:\/\/./i.test(text.trim()) || !URL.canParse(text.trim())) return { path: text };
  const url = new URL(text.trim());
  return { path: url.pathname + url.search, host: url.hostname };
}

export function joinPath({ path, query }: Pick<Mock, "path" | "query">): string {
  const names = Object.entries(query);
  const safe = (text: string) => text.replace(/[%&+=#]/g, encodeURIComponent);
  return names.length === 0 ? path : `${path}?${names.map(([name, value]) => `${safe(name)}=${safe(value)}`).join("&")}`;
}

const ID = /^\d+$|\d{4,}|^[0-9a-f]{8}-[0-9a-f-]{27}$|^[0-9a-f]{16,}$/i;

export function pathChoices(path: string): { label: string; path: string }[] {
  const plain = path.split("?")[0];
  const anyId = plain.split("/").map((part) => (ID.test(part) ? "*" : part)).join("/");
  const choices = [{ label: anyId === plain ? "Always" : "Only this one", path: plain }];
  if (anyId !== plain) choices.push({ label: "Any id", path: anyId });
  if (path !== plain) choices.push({ label: "Only with these parameters", path });
  return choices.length > 1 ? choices : [];
}

export function isMocked(exchange: HttpExchange): boolean {
  return exchange.request.routed?.route_id.startsWith("mock:") ?? false;
}

export function addressOf({ host, path, url }: HttpExchange["request"]): { host: string; path: string } {
  const query = path.includes("?") || !url.includes("?") ? "" : url.slice(url.indexOf("?"));
  return { host: host.replace(/:\d+$/, ""), path: path + query };
}

function covers(mock: Mock, request: HttpExchange["request"]): boolean {
  const { host, path } = addressOf(request);
  if (mock.method !== request.method.toUpperCase()) return false;
  if (mock.host && mock.host !== host && !(mock.host.startsWith("*.") && host.endsWith(mock.host.slice(1)))) return false;
  const pattern = mock.path.split("*").map((part) => part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join(".*");
  if (!new RegExp(`^${pattern}$`, "i").test(path.split("?")[0])) return false;
  const query = new URLSearchParams(path.split("?")[1] ?? "");
  return Object.entries(mock.query).every(([name, value]) => query.get(name) === value);
}

export function mockFor<T extends Mock>(mocks: T[], { request }: HttpExchange): T | null {
  const answered = request.routed?.route_id.replace(/^mock:/, "");
  return (
    mocks.find((m) => m.id === answered) ??
    mocks.find((m) => covers(m, request) && (!m.body_contains || (request.body?.text.includes(m.body_contains) ?? false))) ??
    null
  );
}

export function realAnswer(exchanges: Iterable<HttpExchange>, mock: Mock): string | null {
  let found: string | null = null;
  for (const ex of exchanges) {
    if (isMocked(ex) || !covers(mock, ex.request)) continue;
    const { json } = answerOf(ex);
    if (json !== null && ex.response && ex.response.status < 400) found = json;
  }
  return found;
}

export function answerOf({ response }: HttpExchange): { json: string | null; note: string | null } {
  const body = response?.body;
  if (!response) return { json: null, note: "This request got no answer, so the JSON starts empty." };
  if (!body || body.text.trim() === "") return { json: null, note: "The real answer has no content, so the JSON starts empty." };
  if (body.truncated) return { json: null, note: "The real answer is too long to copy whole, so the JSON starts empty." };
  if (body.is_binary || jsonError(body.text)) return { json: null, note: "The real answer is not JSON, so the JSON starts empty." };
  return { json: prettyJson(body.text), note: null };
}

function operation(text: string | undefined): string {
  if (!text) return "";
  try {
    const name = (JSON.parse(text) as { operationName?: unknown } | null)?.operationName;
    return typeof name === "string" && name !== "" ? JSON.stringify(name) : "";
  } catch {
    return "";
  }
}

export function formFrom(exchange: HttpExchange | null): Form {
  const real = exchange ? answerOf(exchange).json : null;
  const address = exchange && addressOf(exchange.request);
  const status = exchange?.response?.status ?? 200;
  return {
    kind: "own",
    method: exchange?.request.method.toUpperCase() ?? "GET",
    path: address?.path.split("?")[0] ?? "",
    host: address?.host ?? "",
    contains: operation(exchange?.request.body?.text),
    status: String(status >= 200 && status <= 599 && status !== 204 && status !== 304 ? status : 200),
    json: real ?? "{}",
    errorStatus: "500",
    once: true,
  };
}

export function kindOf(mock: Mock): Kind {
  const [next, ...more] = mock.then;
  if (mock.lost && !next) return "offline";
  if (mock.lost || more.length > 0) return "own";
  if (mock.status >= 400 && prettyJson(mock.json) === "{}" && (!next || (!next.lost && next.status < 400))) return "error";
  return !next && mock.status === 200 && isEmpty(mock.json) ? "empty" : "own";
}

export function formOf(mock: Mock, real: string | null): Form {
  const kind = kindOf(mock);
  const once = mock.then.length > 0;
  return {
    ...formFrom(null),
    kind,
    method: mock.method,
    path: joinPath(mock),
    host: mock.host ?? "",
    contains: mock.body_contains ?? "",
    status: kind === "own" ? String(mock.status) : kind === "error" && once ? String(mock.then[0].status) : "200",
    json: kind === "own" ? mock.json : kind === "error" && once ? mock.then[0].json : (real ?? (kind === "empty" ? mock.json : "{}")),
    errorStatus: kind === "error" ? String(mock.status) : "500",
    once: kind !== "error" || once,
  };
}

export function extraAnswers(form: Form, before: Mock | null): Reply[] {
  return form.kind === "own" && before && kindOf(before) === "own" ? before.then : [];
}

export function mockId(method: string, path: string, taken: Iterable<string>): string {
  const used = new Set(taken);
  const words = path.toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);
  const name = [...(method === "GET" ? [] : [method.toLowerCase()]), ...words].join("-").slice(-56).replace(/^-+/, "") || "root";
  if (!used.has(name)) return name;
  for (let n = 2; ; n++) if (!used.has(`${name}-${n}`)) return `${name}-${n}`;
}

export function twin(form: Form, mocks: Mock[], before: Mock | null): Mock | null {
  const wanted = JSON.stringify([form.method, joinPath(splitPath(form.path)), form.host.trim(), form.contains.trim()]);
  return mocks.find((m) => m.id !== before?.id && JSON.stringify([m.method, joinPath(m), m.host ?? "", m.body_contains ?? ""]) === wanted) ?? null;
}

export function mockFrom(form: Form, before: Mock | null, taken: Iterable<string>): Mock {
  const { path, query } = splitPath(form.path);
  const mock: Mock = {
    id: before?.id ?? mockId(form.method, path, taken),
    method: form.method,
    path,
    query,
    host: form.host.trim() || null,
    body_contains: form.contains.trim() || null,
    status: 200,
    json: "{}",
    lost: false,
    then: extraAnswers(form, before),
    enabled: true,
  };
  const good = { status: Number(form.status), json: form.json };
  if (form.kind === "offline") return { ...mock, json: "", lost: true };
  if (form.kind === "empty") return { ...mock, json: emptyJson(form.json) };
  if (form.kind === "own") return { ...mock, ...good };
  return { ...mock, status: Number(form.errorStatus), then: form.once ? [{ ...good, lost: false, base: false }] : [] };
}

const isStatus = (text: string) => /^[2-5]\d\d$/.test(text.trim());

export function problemOf(form: Form): { field: "path" | "status" | "errorStatus" | "json"; text: string } | null {
  if (!form.path.trim().startsWith("/")) return { field: "path", text: "Start the path with /, such as /v1/orders." };
  const shown = form.kind === "own" || (form.kind === "error" && form.once);
  if (form.kind === "error" && !/^[45]\d\d$/.test(form.errorStatus.trim())) return { field: "errorStatus", text: "Use an error from 400 to 599." };
  if (shown && !isStatus(form.status)) return { field: "status", text: "Use a status from 200 to 599." };
  const error = shown ? jsonError(form.json) : null;
  return error ? { field: "json", text: `This is not valid JSON. ${error}` } : null;
}

export function describeMock(mock: Mock): string {
  const kind = kindOf(mock);
  if (kind === "offline") return "No connection";
  if (kind === "empty") return "Empty";
  if (kind === "error") return mock.then.length > 0 ? `Error ${mock.status}, then works` : `Error ${mock.status}`;
  const extra = mock.then.length === 0 ? "" : `, ${mock.then.length + 1} answers in order`;
  return mock.status === 200 ? `Your answer${extra}` : `Your answer, ${mock.status}${extra}`;
}

export function canRepeat(mock: MockEntry): boolean {
  return mock.enabled && mock.then.length > 0 && mock.hits > 0;
}
