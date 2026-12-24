interface Site {
  file: string;
  revision: string;
  changed: boolean;
  lines: number[];
  status: "review" | "syntax-error" | "unsupported" | "limit";
}

export interface Scope {
  version: 1;
  parser: string;
  client: Site;
  service: Site;
}

export function readScope(text: string): Scope {
  const scope = JSON.parse(text) as Scope;
  if (scope?.version !== 1 || typeof scope.parser !== "string" || !/^\d+\.\d+\.\d+$/.test(scope.parser)) {
    throw new Error("Expected a version 1 source review.");
  }
  for (const site of [scope.client, scope.service]) {
    if (typeof site?.file !== "string" || site.file.length > 256 || /[\\:\p{Cc}\p{Cf}]/u.test(site.file)
        || site.file.split("/").some((part) => !part || part.startsWith("."))
        || typeof site.revision !== "string" || !/^(?:[a-f0-9]{40}|[a-f0-9]{64})$/.test(site.revision)
        || typeof site.changed !== "boolean" || !["review", "syntax-error", "unsupported", "limit"].includes(site.status)
        || !Array.isArray(site.lines) || site.lines.length > 50 || new Set(site.lines).size !== site.lines.length
        || site.lines.some((line) => !Number.isSafeInteger(line) || line <= 0 || line > 262144)
        || (site.status === "review") !== (site.lines.length > 0)) {
      throw new Error("Invalid file or source location.");
    }
  }
  return scope;
}

export type Strategy = "per-request" | "per-id";

export function retryCase(document: string): number | null {
  const value = JSON.parse(document);
  if (value?.kind !== "retry-fixture") return null;
  if (value.version !== 1 || value.expectedRows !== 1 || !Number.isInteger(value.lost) ||
    value.lost < 1 || value.lost > 3 || Object.keys(value).length !== 4) {
    throw new Error("Invalid retry case.");
  }
  return value.lost;
}

interface Trial {
  rows: number[];
  requests: number;
  interruptions: number;
  receiptMatched: boolean;
}

export interface RetryEvidence {
  version: 1;
  control: Trial;
  perRequest: Trial;
  perId: Trial;
}

export function compareRetries(lost: number, evidence: RetryEvidence) {
  if (evidence?.version !== 1) throw new Error("Missing fixture evidence.");
  const paths = retryModel("per-request", lost);
  const comparisons = [
    { label: "Control", trial: evidence.control, path: paths[0] },
    { label: "Per request", trial: evidence.perRequest, path: paths[lost] },
    { label: "Per ID", trial: evidence.perId, path: retryModel("per-id", lost)[lost] },
  ];
  return comparisons.map(({ label, trial, path }) => {
    const expected = path.events.filter((e) => e.role === "service").map((e) => e.rows);
    if (trial?.receiptMatched !== true || trial.interruptions !== path.lost || trial.requests !== expected.length ||
      !Array.isArray(trial.rows) || trial.rows.length !== expected.length ||
      trial.rows.some((r) => !Number.isSafeInteger(r) || r < 0)) throw new Error("Incomplete HTTP or SQLite evidence.");
    const matches = expected.every((rows, i) => trial.rows[i] === rows);
    return { label, ...trial, expected, matches };
  });
}

export function retryModel(strategy: Strategy, retryLimit: number) {
  if (!Number.isInteger(retryLimit) || retryLimit < 1 || retryLimit > 3) throw new Error("Use one to three retries.");
  const paths = [];
  for (let lost = 0; lost <= retryLimit; lost++) {
    const events = [];
    let rows = 0;
    for (let attempt = 0; attempt <= lost; attempt++) {
      events.push({ label: attempt ? "Retry same ID" : "Send order", rows, role: "client" as const });
      const write = strategy === "per-request" || rows === 0;
      if (write) rows++;
      events.push({ label: write ? "Commit row" : "Reuse result", rows, role: "service" as const });
      events.push({ label: attempt === lost ? "Receive result" : "Lose response", rows, role: "client" as const });
    }
    paths.push({ lost, events, violated: rows > 1 });
  }
  return paths;
}
