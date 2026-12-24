export type HostRuleAction = "skip" | "block";

export type HostRule = { host: string; action: HostRuleAction; enabled: boolean };

export type HostRuleStatus = HostRule & { hits: number };

export type HostRulesState = { rules: HostRule[]; always: string[] };

export type HostRow = HostRuleStatus & { builtin: boolean };

export type HostRulesSnapshot = { rules: HostRuleStatus[]; failing: string[]; always: string[] };

export const INVALID_HOST = "Enter a host like api.example.com or *.example.com";
export const DUPLICATE_HOST = "That host already has a rule";

const LABEL = /^[a-z0-9_]([a-z0-9_-]*[a-z0-9_])?$/;

export function validateHost(input: string): { ok: true; host: string } | { ok: false; error: string } {
  const host = input.trim().toLowerCase();
  const body = host.startsWith("*.") ? host.slice(2) : host;
  const valid = body.length > 0 && body.split(".").every((label) => LABEL.test(label));
  return valid ? { ok: true, host } : { ok: false, error: INVALID_HOST };
}

type Change = { ok: true; state: HostRulesState } | { ok: false; error: string };

function taken(state: HostRulesState, host: string): boolean {
  return state.rules.some((r) => r.host.toLowerCase() === host) || state.always.some((h) => h.toLowerCase() === host);
}

export function rowsOf(snapshot: { rules: HostRuleStatus[]; always: string[] }): HostRow[] {
  const ruled = new Set(snapshot.rules.map((r) => r.host));
  return [
    ...snapshot.rules.map((r) => ({ ...r, builtin: false })),
    ...snapshot.always
      .filter((host) => !ruled.has(host))
      .map((host) => ({ host, action: "skip" as const, enabled: true, hits: 0, builtin: true })),
  ];
}

export function addRule(state: HostRulesState, input: string): Change {
  const checked = validateHost(input);
  if (!checked.ok) return checked;
  if (taken(state, checked.host)) return { ok: false, error: DUPLICATE_HOST };
  return {
    ok: true,
    state: { ...state, rules: [...state.rules, { host: checked.host, action: "skip", enabled: true }] },
  };
}

function update(state: HostRulesState, host: string, change: (r: HostRule) => HostRule): HostRulesState {
  if (state.always.includes(host)) {
    return {
      rules: [...state.rules, change({ host, action: "skip", enabled: true })],
      always: state.always.filter((h) => h !== host),
    };
  }
  return { ...state, rules: state.rules.map((r) => (r.host === host ? change(r) : r)) };
}

export function toggleRule(state: HostRulesState, host: string): HostRulesState {
  return update(state, host, (r) => ({ ...r, enabled: !r.enabled }));
}

export function switchAction(state: HostRulesState, host: string): HostRulesState {
  return update(state, host, (r) => ({ ...r, action: r.action === "skip" ? "block" : "skip" }));
}

export function removeRule(state: HostRulesState, host: string): HostRulesState {
  return { rules: state.rules.filter((r) => r.host !== host), always: state.always.filter((h) => h !== host) };
}

export function renameRule(state: HostRulesState, host: string, input: string): Change {
  const checked = validateHost(input);
  if (!checked.ok) return checked;
  if (checked.host === host.toLowerCase()) return { ok: true, state };
  if (taken(state, checked.host)) return { ok: false, error: DUPLICATE_HOST };
  return { ok: true, state: update(state, host, (r) => ({ ...r, host: checked.host })) };
}

export function counterLabel(row: HostRow): string {
  if (!row.enabled) return "Captured";
  if (row.builtin) return "Skipped";
  if (row.hits === 0) return "Waiting";
  return `${row.hits} ${row.action === "skip" ? "skipped" : "blocked"}`;
}

export function summaryLabel(rules: HostRule[]): string {
  const on = rules.filter((r) => r.enabled).length;
  return `${on} of ${rules.length} on. Everything else is captured`;
}

export function toPayload(state: HostRulesState): HostRulesState {
  return {
    rules: state.rules.map(({ host, action, enabled }) => ({ host, action, enabled })),
    always: state.always,
  };
}

export function optimisticSnapshot(prev: HostRulesSnapshot, state: HostRulesState): HostRulesSnapshot {
  const hits = new Map(prev.rules.map((r) => [r.host, r.hits]));
  const active = new Set([...state.rules.filter((r) => r.enabled).map((r) => r.host), ...state.always]);
  return {
    rules: state.rules.map((r) => ({ host: r.host, action: r.action, enabled: r.enabled, hits: hits.get(r.host) ?? 0 })),
    failing: prev.failing.filter((host) => !active.has(host)),
    always: state.always,
  };
}
