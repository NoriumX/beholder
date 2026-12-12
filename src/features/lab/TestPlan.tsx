import { CircleCheck, Eye, MousePointerClick, Rocket, SquareChevronRight } from "lucide-react";
import type { LabTest } from "./types";

const ACTIONS = {
  launch: { icon: Rocket, title: "Launch app" },
  tap: { icon: MousePointerClick, title: "Tap" },
  visible: { icon: Eye, title: "Wait until visible" },
  text: { icon: CircleCheck, title: "Check text" },
};

export function StartingState({ test, variant, clearData }: { test: LabTest; variant?: string; clearData?: boolean }) {
  const notes = [...new Set([test.prerequisite, variant].filter(Boolean))];
  if (!notes.length) return null;
  return (
    <section className="mb-4 rounded-[8px] bg-surface-2 px-3.5 py-2.5 text-[12px] text-txt/90">
      <h3 className="mb-1 font-semibold">Required starting state</h3>
      {notes.map((note) => <p key={note}>{note}</p>)}
      {clearData && (
        <p className="mt-2 text-warn" role="alert">
          This environment clears app data. To keep the current screen, choose Without environment in Run in.
        </p>
      )}
    </section>
  );
}

export function TestPlan({ test }: { test: LabTest }) {
  const plan = test.plan ?? [];
  return (
    <ol className="max-h-[320px] overflow-auto px-4 py-2" aria-label="Planned steps">
      {plan.map(({ kind, id }, index) => {
        if (kind === "idle" && plan[index - 1]?.kind === "visible") return null;
        const { icon: Icon, title } = ACTIONS[kind as keyof typeof ACTIONS] ?? { icon: SquareChevronRight, title: kind };
        const literal = test.values?.find((v) => v.kind === "text" && v.uses.some((u) => u.step === index));
        const expected = kind === "text" && literal;
        const target = kind === "launch" ? test.app : id ?? (kind === "tap" ? literal?.name : null);
        return (
          <li key={index} className="relative flex min-h-9 items-center gap-3 py-1.5 text-[12px]">
            <span className="grid size-6 shrink-0 place-items-center rounded-lg bg-accent/10 text-accent">
              <Icon size={14} />
            </span>
            <span className="w-28 shrink-0 font-medium">{title}</span>
            <span className="min-w-0 flex-1 truncate font-mono text-muted" title={target ?? undefined}>
              {target}
            </span>
            {expected && (
              <span className="max-w-[30%] truncate font-mono" title={expected.name}>
                {expected.name}
              </span>
            )}
            {kind === "visible" && plan[index + 1]?.kind === "idle" && <span className="text-[11px] text-muted">Then wait for idle</span>}
          </li>
        );
      })}
    </ol>
  );
}
