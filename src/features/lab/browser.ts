import type { Lab, LabColumn, LabEnvironment, LabPlan, LabProfile, LabQueue, LabRow, LabRun, LabRunning, LabStep, LabTest } from "./types";

export const LAB_DEMO_COMMANDS = ["lab_run_columns", "lab_save_file", "lab_delete_file", "lab_create_environment", "lab_save_environment", "lab_delete_environment", "lab_artifact"];

const TEST_MS = 9000;
const qa = "environments/shop-qa-mx.toml";
const files = {
  profiles: [
    { file: "profiles/manager-mx.toml", role: "Manager", avd: "Pixel_9_QA", vars: { country: "Mexico" } },
    { file: "profiles/preseller-mx.toml", role: "Preseller", avd: "Beholder_Dev", vars: { country: "Mexico" } },
  ] as LabProfile[],
  plans: [
    { file: "plans/before-a-release.toml", tests: ["suites/checkout.toml", "suites/smoke.toml"], environments: [qa], profiles: ["profiles/preseller-mx.toml", "profiles/manager-mx.toml"] },
  ] as LabPlan[],
};
let environments: LabEnvironment[] | null = null;
let queue: (LabQueue & { scenarios: string[] }) | null = null;

const SCREENS: Record<string, { title: string; rows: string[]; button?: string; note?: string }> = {
  cart: { title: "Your cart", rows: ["Coffee x2", "Tea x1"], button: "Checkout" },
  checkout: { title: "Checkout", rows: ["Send to home", "Total $ 420"], button: "Pay" },
  failed: { title: "Checkout", rows: ["Total $ 420"], button: "Pay", note: "Payment failed" },
  placed: { title: "Order placed", rows: ["Order 1038"] },
};

function draw(name: string): string {
  const { title, rows, button, note } = SCREENS[name] ?? SCREENS.cart;
  const lines = rows.map((row, i) => `<text x="24" y="${190 + i * 48}" font-size="20">${row}</text><path d="M24 ${206 + i * 48}H336" stroke="#e4e4e7"/>`).join("");
  return "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="360" height="780" viewBox="0 0 360 780"><rect width="360" height="780" fill="#fafafa"/>
<g font-family="system-ui,sans-serif" fill="#27272a"><text x="24" y="92" font-size="32" font-weight="600">${title}</text>
${note ? `<rect x="24" y="112" width="312" height="44" rx="8" fill="#fee2e2"/><text x="40" y="140" font-size="18" fill="#b91c1c">${note}</text>` : ""}${lines}
${button ? `<rect x="24" y="690" width="312" height="54" rx="10" fill="#27272a"/><text x="180" y="724" font-size="19" fill="#fff" text-anchor="middle">${button}</text>` : ""}</g></svg>`);
}

const breaks = (test: string, profile: string) => test.includes("apply-discount") && !profile.includes("preseller");

function demoRun(test: string, { profile }: LabColumn, startedAt: number, device: string): LabRun {
  const bad = breaks(test, profile);
  const step = (index: number, kind: string, target: string, durationMs: number, more: Partial<LabStep> = {}): LabStep => ({ index, kind, target, durationMs, status: "pass", ...more });
  const steps = [
    step(0, "launch", "", 1900),
    step(1, "await", "visible id=cart_title", 900, { shot: "demo:cart" }),
    step(2, "tap", "id=btn_checkout", 400, { requests: ["GET /v1/addresses 200"] }),
    step(3, "await", "visible id=checkout_total", 700, { shot: "demo:checkout" }),
    step(4, "tap", "id=btn_pay", 500, { requests: [`POST /v1/payments ${bad ? 500 : 200}`] }),
    bad ? step(5, "await", "visible id=order_placed", 5000, { status: "fail", reason: 'no element matched selector id="order_placed"', artifacts: { screen: "demo:failed" } })
      : step(5, "await", "visible id=order_placed", 800, { shot: "demo:placed" }),
  ];
  return { ok: !bad, passed: bad ? 5 : 6, failed: bad ? 1 : 0, errored: 0, skipped: 0, startedAt, durationMs: bad ? 9400 : 5200, device, steps };
}

function expand(lab: Lab, tests: string[]): string[] {
  return [...new Set(tests.flatMap((t) => lab.suites?.find((s) => s.file === t)?.scenarios ?? [t]))];
}

function inQa<T extends LabRow | LabTest>(item: T): T {
  return item.last ? { ...item, results: [{ environment: qa, profile: "", last: item.last }] } : item;
}

function serialOf({ profile }: LabColumn): string {
  return profile === files.profiles[0]?.file ? "emulator-5556" : "emulator-5554";
}

export function demoQueue(now = Date.now()): Pick<Lab, "queue"> & { runs: LabRunning[] } {
  if (!queue) return { queue: null, runs: [] };
  const { scenarios, ...shown } = queue;
  const at = Math.min(scenarios.length, Math.floor((now - queue.startedAt) / TEST_MS));
  const done = at >= scenarios.length;
  const columns = queue.columns.map((c) => ({ ...c, serial: serialOf(c), total: scenarios.length, state: done ? ("done" as const) : ("running" as const) }));
  const runs = queue.columns.map((c, i) => {
    const row = scenarios[Math.min(at, scenarios.length - 1)];
    const matrix = row.startsWith("matrices/") ? row : null;
    const step = Math.min(6, 1 + Math.floor(((now - queue!.startedAt) % TEST_MS) / 1400));
    return {
      runId: i + 1, column: { environment: c.environment, profile: c.profile }, serial: serialOf(c), device: serialOf(c), matrix, test: matrix ? null : row, row,
      queue: scenarios.slice(at + 1), total: scenarios.length, startedAt: queue!.startedAt, done, step, target: `id=${step < 4 ? "btn_checkout" : "btn_pay"}`,
      trail: ["demo:cart", "demo:checkout"].slice(0, Math.floor(step / 2)),
      results: scenarios.slice(0, at).map((scenario) => ({ scenario, row: scenario, ok: !breaks(scenario, c.profile), error: null })),
    };
  });
  return { queue: { ...shown, columns, done }, runs };
}

export function demoLab(base: Lab, now = Date.now()): Lab {
  environments ??= [...(base.environments ?? []), { ...base.environments![0], file: "environments/shop-mocks.toml", mocks: "Errors", routes: undefined, clear_data: false }];
  const past = ["", ...files.profiles.map((p) => p.file)].map((profile) => ({ environment: qa, profile }));
  const results = (test: string) => {
    const place = queue?.scenarios.indexOf(test) ?? -1;
    const fresh = place >= 0 && queue!.startedAt + (place + 1) * TEST_MS <= now ? queue!.columns : [];
    const old = past.filter((p) => !fresh.some((c) => c.environment === p.environment && c.profile === p.profile));
    return [
      ...old.map((column) => ({ ...column, last: demoRun(test, column, now - 3_600_000, serialOf(column)) })),
      ...fresh.map((c) => ({ environment: c.environment, profile: c.profile, last: demoRun(test, c, queue!.startedAt + place * TEST_MS, serialOf(c)) })),
    ];
  };
  const { queue: shown, runs } = demoQueue(now);
  return {
    ...base, ...files, environments, queue: shown, runs: [...(base.runs ?? []), ...runs], running: base.running ?? runs[0] ?? null,
    tests: base.tests.map((t) => (t.path.includes("/checkout/") && t.last ? { ...t, results: results(t.path) } : inQa(t))),
    matrices: base.matrices.map((m) => ({ ...m, rows: m.rows?.map(inQa) })),
  };
}

function put<T extends { file: string }>(list: T[], item: T): T[] {
  return [...list.filter((x) => x.file !== item.file), item].sort((a, b) => a.file.localeCompare(b.file));
}

export function browserLab(command: string, args: Record<string, unknown>, lab: Lab): unknown {
  const kind = args.kind as "profiles" | "plans";
  if (command === "lab_artifact") return draw(String(args.path).replace("demo:", ""));
  if (command === "lab_run_columns") {
    const tests = args.tests as string[];
    queue = { startedAt: Date.now(), tests, scenarios: expand(lab, tests), columns: (args.columns as LabColumn[]).map((c) => ({ ...c, state: "running", total: 0 })) };
    return undefined;
  }
  if (command === "lab_save_file") {
    const file = `${kind}/${String(args.file).replace(/^.*\/|\.toml$/g, "")}.toml`;
    if (args.create && files[kind].some((x) => x.file === file)) throw new Error(`${file} already exists`);
    files[kind] = put(files[kind] as { file: string }[], { ...(args.value as object), file }) as never;
    return file;
  }
  if (command === "lab_delete_file") files[kind] = (files[kind] as { file: string }[]).filter((x) => x.file !== args.file) as never;
  const file = args.name ? `environments/${args.name}.toml` : String(args.file);
  if (command === "lab_create_environment" && environments?.some((e) => e.file === file)) throw new Error(`${file} already exists`);
  if (command === "lab_create_environment" || command === "lab_save_environment") {
    environments = put(environments ?? [], { app: String(args.app), ...(args.environment as LabEnvironment | undefined), file });
    return file;
  }
  if (command === "lab_delete_environment") environments = (environments ?? []).filter((e) => e.file !== file);
  return undefined;
}

export function stopDemo() {
  queue = null;
}
