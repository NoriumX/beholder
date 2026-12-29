import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it, vi } from "vitest";
import { AndroidPlan, RunReport } from "./AndroidPlanPanel";
import { matrix, type Inventory, type Requirement } from "./androidPlan";
import { coverage, type Sample } from "./coverage";
import { RequirementEditor, changedRequirements } from "./RequirementEditor";
import { campaignCsv, progressLabel, releaseChecks, ReportPanel } from "./ReleaseReport";
import type { Lab } from "./types";

vi.mock("../../lib/tauri", () => ({ invoke: vi.fn(), isTauri: false }));
const ref = "catalog/core.toml#first";
const original: Requirement = { id: "a", title: "Empty draft", priority: "high", cases: [ref] };
const probe: Requirement = {
  id: "b",
  title: "Write twice",
  priority: "normal",
  cases: [],
  probe: true,
  expected: "Queue",
  generate: { from: ref, fixture: "duplicate" },
};
const inventory: Inventory = {
  revision: "one",
  requirements: [original, probe],
  proposals: { b: { file: "catalog/probe.toml", scenario: "first", revision: "test" } },
};
const lab: Lab = {
  dir: "local",
  tests: [],
  matrices: [],
  problems: [],
  running: null,
  catalog: [
    {
      file: "catalog/core.toml",
      name: "Checkout",
      revision: "case",
      regressions: ["first"],
      fresh_install: { avd: "One" },
      scenarios: [{ id: "first", name: "Review", actions: [] }],
    },
    {
      file: "catalog/probe.toml",
      name: "Injected",
      revision: "test",
      regressions: ["first"],
      fresh_install: { avd: "One" },
      scenarios: [{ id: "first", name: "Injected", actions: [] }],
    },
  ] as unknown as Lab["catalog"],
};
const sample: Sample = {
  scenario: "catalog/core.toml",
  row: "first",
  revision: "secret",
  scope: "secret",
  profile: "private",
  conditions: "pin",
  build: "internal",
  partial: false,
  verified: true,
  at: 10,
  ms: 100,
  ok: true,
  campaign: { id: "run", mode: "all", total: 1, slot: 1, round: 1 },
};
function page(section: "overview" | "runs" | "reports" | "defects" | "scenarios" | "generate" | "requirements", data = lab) {
  const client = new QueryClient();
  client.setQueryData(["lab", "requirements", data.dir], inventory);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <AndroidPlan lab={data} page={section} history={[sample]} cases={coverage(data, [])} affected={new Map()} onOpen={vi.fn()} />
    </QueryClientProvider>,
  );
}
it("edits and links requirements by name while retaining recipe and probe metadata", () => {
  const html = renderToStaticMarkup(
    <RequirementEditor lab={lab} inventory={inventory} initial={[original]} onSave={vi.fn()} onClose={vi.fn()} busy={false} />,
  );
  for (const label of ["Requirement title", "Priority", "Checkout", "Review", "Save requirements"]) expect(html).toContain(label);
  expect(html).not.toMatch(/Injected|<textarea/);
  const draft = { ...original, title: "Updated", cases: [] };
  expect(changedRequirements(inventory, [draft])).toEqual([draft, probe]);
  expect(changedRequirements(inventory, [{ ...probe, title: "Twice" }])[1]).toEqual({ ...probe, title: "Twice" });
  expect(() => changedRequirements(inventory, [{ ...draft, id: "A" }])).toThrow(/unique/i);
  expect(() => changedRequirements(inventory, [{ ...draft, title: "  " }])).toThrow(/title/i);
  expect(() => changedRequirements(inventory, [{ ...draft, cases: ["catalog/probe.toml#first"] }])).toThrow(/fault/i);
  expect(() => changedRequirements(inventory, [{ ...probe, probe: false }])).toThrow();
});
it("separates release readiness, test runs, diagnostics and reports", () => {
  expect(page("overview")).toContain("Quality overview");
  expect(page("overview")).toContain("Review first");
  expect(page("requirements")).toContain("Add requirement");
  expect(page("scenarios")).toContain("Explore APK");
  expect(page("runs")).toContain("Regression scope");
  expect(page("defects")).toContain("Defect register");
  expect(page("reports")).toContain("Export CSV");
  expect(page("reports")).not.toContain("Run 1 clean install");
  const active = page("runs", {
    ...lab,
    runs: [
      {
        runId: 2,
        serial: "synthetic",
        profile: "One",
        phase: "Installing",
        startedAt: 42,
        step: 1,
        catalog: "catalog/core.toml",
        row: "first",
        matrix: null,
        queue: [],
      },
    ],
  });
  expect(active).toContain("Installing");
  expect(active).not.toMatch(/Waiting for this run to finish|Step 2/);
});
it("counts shared cases once and never marks a wrong layer or a missing observation detected", () => {
  const link = { item: { id: "shared", last: null }, status: "passed" };
  const row = { linked: [link] };
  const injected = {
    ...row,
    probe: true,
    expected: "Queue",
    linked: [
      {
        item: { id: "other", last: { ok: false, businessChecks: [{ layer: "HTTP", label: "JSON", status: "failed" }] } },
        status: "failed",
      },
    ],
  };
  const gap = { probe: true, linked: [] };
  const score = releaseChecks([row, row, injected, gap] as unknown as Parameters<typeof releaseChecks>[0]);
  expect(score).toMatchObject({ clean: 1, wrongLayer: 1, inconclusive: 1, detected: 0 });
});
it("exports only anonymous measurements, counts retries separately and labels the campaign scope", () => {
  const csv = campaignCsv([
    sample,
    { ...sample, ok: false, at: 12, failureLayer: "Queue", campaign: { ...sample.campaign!, mode: "probes", id: "other" } },
  ]);
  expect(csv).toMatch(/Queue/);
  expect(csv).not.toMatch(/secret|internal|private|core.toml|first/);
  expect(csv.trim().split("\n")).toHaveLength(3);
  expect(progressLabel(1, 1, 2)).toContain("1 retry");
  expect(progressLabel(2, 2, 4)).not.toContain("4/2");
  const html = renderToStaticMarkup(
    <ReportPanel history={[sample, { ...sample, at: 20, ms: 150, campaign: { ...sample.campaign!, id: "new" } }]} />,
  );
  expect(html).toContain("Compare campaigns");
  expect(html).toContain("Export CSV");
  expect(html).not.toContain("catalog/core.toml");
});
it("separates expected failures, wrong diagnoses and interrupted probes in the results", async () => {
  const { probeVerdict } = await import("./ReleaseReport");
  const evidence = { ok: false, businessChecks: [{ layer: "Queue", status: "failed", label: "Enqueued", observed: "1", expected: "0" }] };
  const link = { status: "failed", item: { last: evidence } } as unknown as Parameters<typeof probeVerdict>[0];
  expect(probeVerdict(link, "Queue")).toBe("Fault detected");
  expect(probeVerdict(link, "UI")).toBe("Wrong layer");
  expect(probeVerdict({ ...link, status: "blocked" }, "Queue")).toBe("Inconclusive");
  expect(probeVerdict({ ...link, status: "passed" }, "Queue")).toBe("Fault missed");
});
it("does not present a missing history or a missed probe as release verification", async () => {
  const { QualitySummary } = await import("./QualitySummary");
  const verified = { ...original, linked: [{ item: { id: "first" }, status: "passed" }], status: "passed" };
  const missed = { ...probe, linked: [{ item: { id: "second" }, status: "passed" }], status: "passed" };
  const summary = (data: unknown, unavailable = false) =>
    renderToStaticMarkup(
      <QualitySummary
        catalog={[]}
        inventory={inventory}
        history={[]}
        rows={data as Parameters<typeof QualitySummary>[0]["rows"]}
        historyUnavailable={unavailable}
      />,
    );
  expect(summary([verified, missed])).toContain("At risk");
  expect(summary([verified], true)).toContain("Incomplete");
});
it("prevents anonymous exports from echoing unrecognized history fields", () => {
  const csv = campaignCsv([{ ...sample, campaign: { ...sample.campaign!, mode: "=private" }, failureLayer: "=private" }]);
  expect(csv).not.toContain("=private");
});
it("labels affected cases and excludes missing evidence from comparisons", () => {
  const html = renderToStaticMarkup(
    <ReportPanel history={[sample, { ...sample, at: 30, blocked: true, campaign: { ...sample.campaign!, id: "new" } }]} />,
  );
  expect(html).toContain("No comparable cases");
});
it("labels one profile and distinguishes unmapped requirements from unlinked cases", async () => {
  expect(page("runs")).toContain("1 selected · 1 profile<");
  const { QualitySummary } = await import("./QualitySummary");
  const html = renderToStaticMarkup(
    <QualitySummary
      catalog={[]}
      inventory={inventory}
      history={[]}
      rows={matrix(lab, [], { ...inventory, requirements: [{ ...original, cases: [] }] }, new Map())}
    />,
  );
  expect(html).toContain("1 requirement without cases");
  expect(html).not.toContain("0 unlinked cases");
  const unlinked = renderToStaticMarkup(
    <QualitySummary catalog={lab.catalog!} inventory={{ ...inventory, requirements: [probe] }} history={[]} rows={[]} />,
  );
  expect(unlinked).toContain("1 unlinked case");
});
it("keeps a setup error separate from an observed business fault in anonymous reports", () => {
  const csv = campaignCsv([
    { ...sample, ok: false, blocked: true, failureLayer: "Setup", campaign: { ...sample.campaign!, mode: "probes" } },
  ]);
  expect(csv).toContain(",probes,blocked,");
  expect(csv).not.toContain("triggered");
});
it("excludes ambiguous matches if history repeats a case within one round", () => {
  const retry = { ...sample, at: 12, ok: false, campaign: { ...sample.campaign!, total: 2 } };
  const pass = { ...sample, at: 13, campaign: { ...sample.campaign!, slot: 2, total: 2 } };
  const later = { ...sample, at: 22, campaign: { ...sample.campaign!, id: "next" } };
  const html = renderToStaticMarkup(<ReportPanel history={[retry, pass, later]} />);
  expect(html).toContain("No comparable cases");
});
it("keeps campaign reports separate from the result of the last probe", async () => {
  const { observedProbe } = await import("./ReleaseReport");
  const attempt = { file: "catalog/fault.toml", scenario: "preview", ms: 10, state: "failed" as const, layers: ["Queue"] };
  const item = { last: { ok: false, businessChecks: [{ layer: "Queue", label: "Enqueued", status: "failed" }] } };
  const rows = [{ probe: true, expected: "Queue", linked: [{ item, draft: attempt, status: "failed" }] }] as unknown as ReturnType<
    typeof matrix
  >;
  expect(observedProbe(rows, [attempt], 1)).toBe(true);
  expect(observedProbe(rows, [{ ...attempt, id: "another" }], 1)).toBe(false);
  expect(observedProbe(rows, [attempt], 2)).toBe(false);
  expect(observedProbe(rows, [{ ...attempt, state: "passed" }, attempt], 2)).toBe(false);
  expect(observedProbe(rows, [{ ...attempt, layers: ["HTTP"] }], 1)).toBe(false);
});

it("names campaign scopes consistently and makes the review action specific to its module", () => {
  const html = page("reports");
  expect(html).toContain("Regression");
  expect(html).not.toContain("Full regression");
  expect(html).not.toMatch(/>all<| · all · /);
  const scenarios = page("scenarios");
  expect(scenarios).toContain('aria-label="New scenario in Checkout"');
  expect(scenarios).toContain("Review");
  expect(page("generate")).toContain('aria-label="Suggested scenarios"');
  expect(scenarios.replace(/<[^>]*>/g, "")).not.toContain("1 scenario");
});

it("preserves each generated title but shows the shared source only once per review", () => {
  const drafts = [probe, { ...probe, id: "c", title: "Check one write" }];
  const html = renderToStaticMarkup(
    <RequirementEditor lab={lab} inventory={inventory} initial={drafts} onSave={vi.fn()} onClose={vi.fn()} busy={false} />,
  );
  expect(html).toContain('aria-label="Include Write twice"');
  expect(html).toContain('value="Write twice"');
  expect(html.replace(/<[^>]+>/g, "").match(/Checkout · Review/g)).toHaveLength(1);
});

it("uses singular catalog counts and removes repeated setup instructions", () => {
  const html = page("scenarios", {
    ...lab,
    catalog: [{ ...lab.catalog![0], actions: [{ id: "a" }] } as NonNullable<Lab["catalog"]>[number]],
  });
  expect(html).toContain("1 action");
  expect(html).toContain("1 scenario");
  expect(html).not.toMatch(/1 scenarios|1 actions|Build scenarios from|Uses the original actions/);
});
it("shows only actionable exceptions in an otherwise verified overview", async () => {
  const { QualitySummary } = await import("./QualitySummary");
  const verified = { ...original, linked: [{ item: { id: "first" }, status: "passed" }], status: "passed" };
  const view = (status: string) =>
    renderToStaticMarkup(
      <QualitySummary
        inventory={inventory}
        catalog={[]}
        rows={[{ ...verified, status }] as unknown as ReturnType<typeof matrix>}
        history={[sample]}
      />,
    );
  const ok = view("passed");
  expect(ok).toContain("Verified");
  expect(ok).toContain("1/1");
  expect(ok).not.toMatch(/<mark|0 missed|0 blocked|0 regressions|0 high risk|Coverage gaps|Requirements by risk|Latest evidence/);
  const problem = view("failed");
  expect(problem).toContain("At risk");
  expect(problem).toMatch(/<mark[^>]*>Failed<\/mark>/);
  expect(problem).toContain("Empty draft");
});
it("keeps normal cases quiet and exposes the real failed assertion only once", () => {
  const source = structuredClone(lab);
  const scenario = source.catalog![0].scenarios[0];
  scenario.last = {
    ok: false,
    startedAt: 1,
    failed: 1,
    durationMs: 100,
    passed: 0,
    skipped: 0,
    errored: 0,
    businessChecks: [{ layer: "Queue", status: "failed", label: "Enqueued", expected: "0", observed: "1" }],
  };
  const html = page("requirements", source);
  expect(html).toMatch(/<mark[^>]*>Failed<\/mark>/);
  expect(html.match(/expected 0/g)).toHaveLength(1);
  expect(html).toContain("observed 1");
  expect(html).toContain("Business checks");
  expect(html).not.toMatch(/Android requirements|All required checks passed|Review · failed/);
  expect(page("defects")).not.toMatch(/0 unresolved|0 intermittent|Clean cases are expected|0 missed/);
});
it("reports a detected probe without a failed campaign or a zero-pass summary", () => {
  const attempt = { file: "a", scenario: "b", state: "failed" as const, ms: 42, layers: ["Queue"] };
  const props = { attempts: [attempt], title: "Fault probes", names: new Map([["a#b", "Write twice"]]), total: 1 };
  const result = renderToStaticMarkup(<RunReport {...props} probe detected />);
  expect(result).toContain("Expected fault detected");
  expect(result).not.toMatch(/0 passed|1 failed|P50|P95|<mark/);
  const pending = renderToStaticMarkup(<RunReport {...props} probe total={2} />);
  expect(pending).toContain("1/2 attempted");
  expect(pending).not.toMatch(/Expected fault detected|0 passed/);
  const clean = renderToStaticMarkup(<RunReport {...props} title="Full regression" />);
  expect(clean).toMatch(/<mark[^>]*>1 failed<\/mark>/);
  expect(clean).not.toContain("detected");
});
it("uses probe outcomes in the campaign strip and keeps normal failures visible", () => {
  const probe = { ...sample, ok: false, failureLayer: "Queue", campaign: { ...sample.campaign!, mode: "probes" } };
  const html = renderToStaticMarkup(<ReportPanel history={[probe]} />);
  expect(html).toContain("1 detected");
  expect(html).not.toMatch(/0 passed|1 failed|Each segment represents|Anonymous measurements/);
  expect(renderToStaticMarkup(<ReportPanel history={[{ ...sample, ok: false }]} />)).toContain("1 failed");
});

it("keeps the scenario generator on its own page and offers a quarantine action only with a selection", () => {
  expect(page("scenarios")).not.toMatch(/Generate variations|Source case|Review [0-9]+ suggestions/);
  expect(page("generate")).toContain("Source case");
  expect(page("generate")).not.toMatch(/Action catalog|Explore APK/);
  expect(page("defects")).not.toContain("Choose All requirements");
});
