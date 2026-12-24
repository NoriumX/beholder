import { startupBundle } from "./summary";
import type { LabRun, RunContext } from "./types";

const signals = {
  setup: "Setup failed",
  driver: "Driver issue",
  product: "Possible product mismatch",
  unknown: "Cause needs review",
};

function fields(context?: RunContext | null) {
  const { layout, driver } = context ?? {};
  return [
    ["Entry YAML", context?.testRevision],
    ["Base APK", context?.apk],
    context?.appStart === "cold" ? ["Startup JS bundle", startupBundle(context)] : ["Active JS bundle", context?.activeBundle],
    ["Fixture", context?.fixture],
    ["Display", layout && `${layout.width} × ${layout.height} · ${layout.densityDpi} dpi`],
    ["Driver", driver?.version && `${driver.name} ${driver.version}`],
  ] as const;
}

function rows(count: number | "missing" | null) {
  if (count === "missing") return "No database";
  if (count == null) return "Unknown";
  return `${count} ${count === 1 ? "row" : "rows"}`;
}

export function RunAudit({ run }: { run: LabRun }) {
  const screens = run.steps?.flatMap((step) => step.screens ?? []) ?? [];
  const requests = run.steps?.reduce((n, step) => n + (step.requests?.length ?? 0), 0) ?? 0;
  const entries = run.runContexts?.length ? run.runContexts : [{ test: "", runContext: run.runContext }];
  if (!screens.length && !entries.some(({ runContext }) => runContext?.sqlite)) return null;
  return (
    <div className="space-y-1 border-b border-line px-3.5 py-2 text-[12px]">
      {screens.length > 0 && (
        <div className="break-words">
          <span className="mr-2 text-muted">Screen signals</span>
          {screens.join(" → ")}
        </div>
      )}
      {requests > 0 && <div className="text-muted">{requests} captured {requests === 1 ? "request" : "requests"}</div>}
      {entries.map(({ test, runContext }, i) => {
        const db = runContext?.sqlite;
        return db && (
          <div key={i} className="break-all">
            <span className="mr-2 text-muted">SQLite{test && ` · ${test}`} · {db.database} / {db.table}</span>
            <span className="font-mono text-[11px]">{rows(db.before)} → {rows(db.after)}</span>
          </div>
        );
      })}
    </div>
  );
}

export function RunBaseline({ run }: { run: LabRun }) {
  const entries = run.runContexts?.length ? run.runContexts : [{ test: "", runContext: run.runContext }];
  const incomplete = entries.some(({ runContext }) => fields(runContext).some(([, value]) => !value));
  const stale = run.revisionMatches === false;
  const signal = !run.ok && run.failureClass && signals[run.failureClass];
  return (
    <details className="border-b border-line px-3.5 py-2 text-[12px]">
      <summary className="focus-ring cursor-pointer text-muted">
        <span className="font-medium text-txt">Run context</span>
        {signal && <span className="ml-2 text-warn">{signal}</span>}
        {stale && <span className="ml-2 text-warn">Test changed · rerun</span>}
        {incomplete && <span className="ml-2">Incomplete</span>}
      </summary>
      {entries.map(({ test, runContext }, i) => (
        <div key={i} className="mt-2">
          {test && <div className="mb-1 break-all font-medium">{test}</div>}
          <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1">
            {runContext?.bundleAfterLaunch && !startupBundle(runContext) && (
              <>
                <dt className="text-muted">JS bundle from first screen</dt>
                <dd className="break-all font-mono text-[11px]">{runContext.bundleAfterLaunch}</dd>
              </>
            )}
            {fields(runContext).map(([label, value]) => (
              <div key={label} className="contents">
                <dt className="text-muted">{label}</dt>
                <dd className="break-all font-mono text-[11px]">{value || "Unknown"}</dd>
              </div>
            ))}
          </dl>
        </div>
      ))}
      <p className="mt-2 leading-relaxed text-muted">
        {stale ? "This result belongs to an earlier test revision." : run.revisionMatches ? "Entry YAML matches this revision." : "Entry YAML comparison unavailable."}
        {" "}Check nested flows separately. The running app must report its bundle at both boundaries.
        {entries.some(({ runContext }) => runContext?.bundleAfterLaunch && !startupBundle(runContext)) && " The first screen check excludes startup."}
      </p>
    </details>
  );
}
