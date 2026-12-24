type Verdict = "pass" | "fail" | "inconclusive";
type Evaluate = (document: string) => Promise<{ verdict: Verdict }>;

interface Submission {
  atMs: number;
  orderId?: string;
  method: string;
  receipt?: { id: string; orderId: string; accepted: boolean; atMs: number };
}

interface Trial {
  ack: string;
  observations: { atMs: number }[];
  effects?: {
    complete: boolean;
    before: { rows: number };
    after: { rows: number; orderId: string };
    requests: Submission[];
  } | null;
}

interface Mutation {
  name: string;
  expected: Verdict;
  change: (trial: Trial) => void;
}

export interface Fault {
  input: number;
  name: string;
  expected: Verdict;
  actual: Verdict;
}

function mutations(trial: Trial): Mutation[] {
  const cases: Mutation[] = [
    { name: "Input rejected", expected: "fail", change: (a) => { a.ack = "rejected"; } },
    { name: "Input unconfirmed", expected: "inconclusive", change: (a) => { a.ack = "unknown"; } },
    { name: "No observation", expected: "inconclusive", change: (a) => { a.observations = []; } },
  ];
  const effects = trial.effects;
  if (!effects) return cases;
  const index = effects.requests.findIndex((r) => r.method === "POST" && r.orderId === effects.after.orderId && r.receipt?.accepted);
  if (index < 0) throw new Error("The order has no accepted POST to explore.");
  cases.push(
    { name: "Duplicate row", expected: "fail", change: (a) => { a.effects!.after.rows = 2; } },
    { name: "Missing row", expected: "fail", change: (a) => { a.effects!.after.rows = 0; } },
    { name: "Partial capture", expected: "inconclusive", change: (a) => { a.effects!.complete = false; } },
    { name: "Existing order", expected: "fail", change: (a) => { a.effects!.before.rows = 1; } },
    { name: "Rejected receipt", expected: "fail", change: (a) => { a.effects!.requests[index].receipt!.accepted = false; } },
    { name: "Late receipt", expected: "inconclusive", change: (a) => {
      a.effects!.requests[index].receipt!.atMs = a.observations[a.observations.length - 1].atMs + 1;
    } },
    { name: "Second accepted receipt", expected: "fail", change: (a) => {
      const requests = a.effects!.requests;
      const second = structuredClone(requests[index]);
      second.receipt!.id += "-duplicate";
      requests.push(second);
    } },
    { name: "Missing receipt", expected: "inconclusive", change: (a) => { delete a.effects!.requests[index].receipt; } },
    { name: "Receipt on a different order", expected: "inconclusive", change: (a) => {
      const requests = a.effects!.requests;
      requests.push({ ...requests[index], orderId: effects.after.orderId + "-other" });
    } },
    { name: "POST after step", expected: "inconclusive", change: (a) => {
      const requests = a.effects!.requests;
      requests.push({ ...requests[index], atMs: a.observations[a.observations.length - 1].atMs + 1 });
    } },
  );
  return cases;
}

export async function explore(document: string, seed: number, evaluate: Evaluate, offset = 0) {
  if (!Number.isInteger(seed) || seed < 0 || seed > 0xffffffff) throw new Error("Use a 32-bit unsigned seed.");
  if (new TextEncoder().encode(document).length > 4 * 1024 * 1024) throw new Error("Trace exceeds 4 MiB.");
  if ((await evaluate(document)).verdict !== "pass") throw new Error("Explore a passing trace first.");
  const trace = JSON.parse(document, (_, value) => {
    if (typeof value === "number" && !Number.isSafeInteger(value)) throw new Error("Cannot safely edit this number.");
    return value;
  }) as { attempts: Trial[] };
  if (!trace.attempts.length) throw new Error("Record at least one confirmed input.");
  const variants = trace.attempts.flatMap((attempt, index) => mutations(attempt).map((mutation) => ({ index, mutation })));
  let state = seed;
  const cases: Fault[] = [];
  if (!Number.isSafeInteger(offset) || offset < 0 || offset >= variants.length) throw new Error("Invalid exploration offset.");
  const limit = Math.min(offset + 24, variants.length);
  for (let n = 0; n < limit; n++) {
    state = (Math.imul(1664525, state) + 1013904223) >>> 0;
    const [{ index, mutation }] = variants.splice(state % variants.length, 1);
    if (n < offset) continue;
    const changed = structuredClone(trace);
    mutation.change(changed.attempts[index]);
    const actual = (await evaluate(JSON.stringify(changed))).verdict;
    cases.push({ input: index + 1, name: mutation.name, expected: mutation.expected, actual });
  }
  return { seed, remaining: variants.length, cases };
}
