import { ChevronRight } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { environmentTitle, PERMISSIONS } from "./environment";
import { useLabSession } from "./setupStore";
import { testName } from "./summary";
import type { LabEnvironment } from "./types";

export function permissionLabel(id: string): string {
  return (PERMISSIONS.find((p) => p.id === id)?.label ?? id.split(".").pop()?.toLowerCase().replace(/_/g, " ") ?? id).toLowerCase();
}

export function prepSteps(env: LabEnvironment): string[] {
  const grants = (env.grant ?? []).map(permissionLabel);
  return [
    env.apk && `Install ${env.apk.split("/").pop()}`,
    env.clear_data && "Clear app data",
    grants.length > 0 && `Grant ${grants.join(", ")}`,
    env.wait_updates && "Wait for the app update",
    env.sign_in && `Sign in (${testName(env.sign_in)})`,
  ].filter((x): x is string => Boolean(x));
}

export function RunInPicker({ environments, value }: { environments: LabEnvironment[]; value?: LabEnvironment }) {
  const setEnvironment = useLabSession((s) => s.setEnvironment);
  return (
    <label className="flex shrink-0 items-center gap-1.5 whitespace-nowrap text-[12px] text-muted">
      Run in
      <select
        aria-label="Run in"
        value={value?.file ?? ""}
        onChange={(e) => setEnvironment(e.target.value)}
        className="focus-ring h-7 rounded-[7px] bg-surface-2 px-2 text-[12px] text-txt ring-1 ring-line"
      >
        {environments.map((e) => (
          <option key={e.file} value={e.file}>
            {environmentTitle(e.file)}
          </option>
        ))}
        <option value="">Without environment</option>
      </select>
    </label>
  );
}

export function BeforeEachTest({ env, onEdit, last = "This test" }: { env?: LabEnvironment; onEdit: () => void; last?: string }) {
  const steps = env ? prepSteps(env) : [];
  return (
    <section className="mb-4 rounded-[10px] bg-surface ring-1 ring-line">
      <header className="flex items-baseline gap-2 border-b border-line px-3.5 py-2.5">
        <h2 className="text-[13px] font-semibold">Before each test</h2>
        <span className="min-w-0 flex-1 truncate text-[12px] text-muted">{env ? `set by ${environmentTitle(env.file)}` : "no environment"}</span>
        {env && (
          <Button size="sm" onClick={onEdit}>
            Edit environment
          </Button>
        )}
      </header>
      {env ? (
        <ol className="flex flex-wrap items-center gap-1.5 px-3.5 py-3 text-[12px]">
          {steps.length === 0 && <li className="text-muted">Nothing; the app is used as it is.</li>}
          {steps.map((text) => (
            <li key={text} className="flex items-center gap-1.5">
              <span className="rounded-[6px] bg-surface-2 px-2 py-1 ring-1 ring-line">{text}</span>
              <ChevronRight size={12} className="text-muted" aria-hidden="true" />
            </li>
          ))}
          <li className="rounded-[6px] bg-accent/[0.12] px-2 py-1 font-semibold text-accent ring-1 ring-accent/40">{last}</li>
        </ol>
      ) : (
        <p className="px-3.5 py-3 text-[12px] text-muted">Nothing is installed, cleared or signed in first; tests use the app as it is. Pick an environment in Run in to prepare it.</p>
      )}
    </section>
  );
}
