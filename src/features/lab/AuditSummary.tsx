import { useState } from "react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { Select } from "../../components/ui/Select";
import type { CatalogModule } from "./catalog";
import type { Inventory, Requirement, matrix } from "./androidPlan";
import { defects, formFields, variants, type Audit } from "./assurance";
import { ExceptionBadge } from "./LabPieces";
import { counted } from "./summary";
import { releaseChecks } from "./ReleaseReport";
import type { Sample } from "./coverage";

export function AuditSummary({ graph }: { graph: Audit }) {
  const { visual, endurance } = graph;
  return (
    <div aria-live="polite" className="space-y-1">
      <p>
        API {graph.api} · {graph.width} × {graph.height} · Visual comparison · {visual.state}
        {visual.compared != null && " · " + visual.changed + "/" + visual.compared + " changed · peak " + visual.worst + "%"}
      </p>
      {endurance && (
        <p className={endurance.suspected ? "text-warn" : "text-muted"}>
          {endurance.seconds} s · {endurance.cycles} cycles · RSS {endurance.growth}% ·{" "}
          {endurance.suspected ? "Potential memory growth" : "No sustained growth detected"}
        </p>
      )}
      <p className="text-muted">Accessibility signals by screen · review contrast and focus on-device</p>
      {graph.screens.map((s, i) => (
        <p key={i}>
          {s.screen} · Touch targets below 48 dp {s.small} · Unnamed {s.unnamed} · Focus unavailable {s.unfocusable} · Contrast warnings{" "}
          {s.lowContrast}
        </p>
      ))}
    </div>
  );
}

export function Rules({
  module,
  id,
  spec,
  review,
  disabled,
}: {
  module: CatalogModule;
  id: string;
  spec: Inventory;
  review: (r: Requirement[]) => void;
  disabled: boolean;
}) {
  const { inputs, outputs } = formFields(module, id);
  const [output, setOutput] = useState(outputs[0]);
  const [text, setText] = useState("");
  const [yes, setYes] = useState("");
  const [no, setNo] = useState("");
  const [error, setError] = useState("");
  if (!inputs.length || !outputs.length) return null;
  return (
    <div className="space-y-2 border-t border-line pt-2">
      <h4 className="font-semibold">Boundary cases</h4>
      <p className="text-muted">Inputs · {inputs.join(", ")}</p>
      <Input
        aria-label="Numeric requirement"
        value={text}
        placeholder={inputs
          .slice(0, 2)
          .map((key, i) => key + " between 1 and " + (3 - i))
          .join(" and ")}
        onChange={(e) => setText(e.target.value)}
      />
      <div className="grid grid-cols-3 items-center gap-2">
        <Select aria-label="Expected output" value={output} onChange={(e) => setOutput(e.target.value)}>
          {outputs.map((key) => (
            <option key={key}>{key}</option>
          ))}
        </Select>
        <Input aria-label="Inside limits" placeholder="Expected if valid" value={yes} onChange={(e) => setYes(e.target.value)} />
        <Input aria-label="Outside limits" placeholder="Expected if invalid" value={no} onChange={(e) => setNo(e.target.value)} />
        <Button
          className="col-span-3 justify-self-start"
          disabled={disabled}
          onClick={() => {
            try {
              const additions = variants(module, id, text, output, yes, no, spec.requirements);
              if (!additions.length) throw new Error("All combinations are already covered.");
              if (additions.length + spec.requirements.length > 200) throw new Error("Reduce the combinations to fit 200 requirements.");
              setError("");
              review(additions);
            } catch (e) {
              setError(String(e));
            }
          }}
        >
          Review combinations
        </Button>
      </div>
      {error && (
        <p role="alert" className="text-danger">
          {error}
        </p>
      )}
    </div>
  );
}

export function DefectRegister({
  history,
  rows,
  expanded,
  onReview,
}: {
  history: Sample[];
  rows: ReturnType<typeof matrix>;
  expanded?: boolean;
  onReview?: (file: string, id: string) => void;
}) {
  const records = defects(history);
  const verdicts = releaseChecks(rows);
  const [filter, setFilter] = useState("all");
  const unresolved = records.filter((d) => d.state !== "fixed").length;
  const intermittent = records.filter((d) => d.unstable).length;
  return (
    <details open={expanded} className="border-b border-line pb-3">
      <summary className="focus-ring cursor-pointer space-x-2">
        <span className="font-medium">Defect register</span>
        {unresolved > 0 && <ExceptionBadge danger>{unresolved} unresolved</ExceptionBadge>}
        {intermittent > 0 && <ExceptionBadge>{intermittent} intermittent</ExceptionBadge>}
        {verdicts.missed > 0 && <ExceptionBadge danger>{verdicts.missed} missed</ExceptionBadge>}
        {verdicts.wrongLayer > 0 && <ExceptionBadge danger>{verdicts.wrongLayer} wrong layer</ExceptionBadge>}
        {verdicts.falseAlarms > 0 && <ExceptionBadge danger>{counted(verdicts.falseAlarms, "unexpected failure")}</ExceptionBadge>}
        {verdicts.inconclusive > 0 && <ExceptionBadge>{verdicts.inconclusive} inconclusive</ExceptionBadge>}
      </summary>
      {records.length === 0 ? (
        <p className="mt-2 text-muted">No confirmed defects in comparable runs.</p>
      ) : (
        <div className="mt-3 max-w-56">
          <Select aria-label="Defect state" value={filter} onChange={(e) => setFilter(e.target.value)}>
            {["all", "open", "recurring", "reopened", "review", "fixed", "intermittent"].map((s) => (
              <option key={s} value={s}>
                {s === "all" ? "All defects" : s}
              </option>
            ))}
          </Select>
        </div>
      )}
      {records
        .filter((d) => filter === "all" || filter === d.state || (filter === "intermittent" && d.unstable))
        .map((d, i) => (
          <div className="mt-2 rounded-md bg-surface-2 p-2" key={i}>
            <strong>{rows.find((r) => r.linked.some((l) => l.draft.file === d.file && l.draft.scenario === d.row))?.title ?? d.row}</strong>
            {onReview && rows.some((r) => r.linked.some((l) => l.draft.file === d.file && l.draft.scenario === d.row)) && (
              <Button className="ml-2" onClick={() => onReview(d.file, d.row)}>
                Review case
              </Button>
            )}
            <p>
              {d.layer} · {d.state} · {counted(d.failures, "failure")}
              {d.unstable && " · Intermittent"} · {new Date(d.at).toLocaleString()}
            </p>
          </div>
        ))}
    </details>
  );
}
