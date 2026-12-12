import clsx from "clsx";
import { useState } from "react";
import { Button } from "../../components/ui/Button";
import { NameForm } from "./RowsTable";
import { stepNumber, valueGroups, valueSteps } from "./summary";
import type { LabRow, LabRun, LabTest, LabTestValue } from "./types";

function usage(value: LabTestValue, last: LabRun | null): string {
  if (!value.uses.length) return "not used by any step";
  const steps = valueSteps(value, last);
  if (!steps.length) return `${value.uses.length} ${value.uses.length === 1 ? "step" : "steps"}`;
  const numbers = steps.map((index) => stepNumber(last?.steps, index));
  return `${numbers.length === 1 ? "step" : "steps"} ${numbers.join(", ")}`;
}

function shown(value: LabTestValue, row?: LabRow): { text: string; note?: string } {
  if (value.kind === "secret") return { text: "hidden", note: "from your secrets" };
  if (value.kind === "output") return { text: "filled in by a script during the run" };
  if (value.kind === "text") return { text: value.name, note: value.moving ? "may change between runs, so this check can fail on its own" : undefined };
  const own = row?.vars?.[value.name];
  if (own && typeof own === "object") {
    const found = row?.last?.vars?.[value.name];
    return { text: typeof found === "string" ? found : "looked up before the run", note: `live: ${own.live ?? "from the app"}` };
  }
  if (own && own !== value.default) return { text: own, note: value.default ? `default ${value.default}` : undefined };
  return { text: value.default || "empty" };
}

export function ValuesPanel({
  test,
  row,
  last,
  selected,
  onSelect,
  onMakeValue,
}: {
  test: LabTest;
  row?: LabRow;
  last: LabRun | null;
  selected: string | null;
  onSelect: (key: string | null) => void;
  onMakeValue: (literal: string, name: string) => void;
}) {
  const [naming, setNaming] = useState<string | null>(null);
  const groups = valueGroups(test.values ?? [], row);
  if (!groups.length) return <p className="px-3.5 py-3 text-[12px] text-muted">This test types, picks and checks no text, so it has no values to change.</p>;
  return (
    <div className="flex flex-col gap-2.5 px-2 py-2.5">
      {groups.map((group) => (
        <div key={group.title} role="group" aria-label={group.title}>
          <h3 className="px-1.5 pb-0.5 text-[11px] text-muted">{group.title}</h3>
          {group.values.map((value) => {
            const key = `${value.kind}:${value.name}`;
            const { text, note } = shown(value, row);
            return (
              <div key={key}>
                <div className={clsx("flex items-center gap-2 rounded-[6px] pr-1.5", selected === key ? "bg-accent/[0.12]" : "hover:bg-surface-2")}>
                  <button
                    type="button"
                    aria-pressed={selected === key}
                    onClick={() => onSelect(selected === key ? null : key)}
                    className="focus-ring flex min-h-8 min-w-0 flex-1 items-center gap-3 rounded-[6px] px-1.5 text-left text-[12px]"
                  >
                    {value.kind !== "text" && <span className="w-36 shrink-0 truncate font-mono font-semibold" title={value.name}>{value.name}</span>}
                    <span className="min-w-0 truncate font-mono text-txt/90" title={text}>{text}</span>
                    {note && <span className={clsx("min-w-0 truncate text-[11px]", value.moving ? "text-warn" : "text-muted")} title={note}>{note}</span>}
                    <span className="ml-auto shrink-0 text-[11px] text-muted">{usage(value, last)}</span>
                  </button>
                  {value.kind === "text" && (
                    <Button size="sm" aria-expanded={naming === value.name} aria-label={`Vary ${value.name}`} title="Give it a name so each variant can use its own" onClick={() => setNaming(naming === value.name ? null : value.name)}>
                      Vary
                    </Button>
                  )}
                </div>
                {naming === value.name && value.kind === "text" && (
                  <div className="px-1.5 py-2">
                    <NameForm
                      literal={value.name}
                      taken={(test.vars ?? []).map((v) => v.name)}
                      onMake={(literal, name) => {
                        setNaming(null);
                        onMakeValue(literal, name);
                      }}
                    />
                  </div>
                )}
              </div>
            );
          })}
        </div>
      ))}
    </div>
  );
}
