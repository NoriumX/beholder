import { useMemo, useRef, useState } from "react";
import { Download, FileUp } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Checkbox } from "../../components/ui/Checkbox";
import { Select } from "../../components/ui/Select";
import { invoke } from "../../lib/tauri";
import { qError } from "../../lib/query";
import { compareRuns, maxReviewBytes, renderReview, visualVerdict } from "./runComparison";
import type { Decision } from "./ReplayTrace";

export function CompareRuns() {
  const [files, setFiles] = useState<(File | null)[]>([null, null]);
  const [report, setReport] = useState<Awaited<ReturnType<typeof compareRuns>>>();
  const [threshold, setThreshold] = useState(0);
  const page = useMemo(() => report ? renderReview(report, threshold) : "", [report, threshold]);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [reviewed, setReviewed] = useState(false);
  const [saved, setSaved] = useState(false);
  const inputs = useRef<(HTMLInputElement | null)[]>([]);

  async function select(index: number, file: File) {
    setError("");
    setReport(undefined);
    setReviewed(false);
    setSaved(false);
    const pair = [...files];
    pair[index] = file.size <= maxReviewBytes ? file : null;
    setFiles(pair);
    if (!pair[index]) return setError("Each review must be at most 12 MiB.");
    const [base, next] = pair;
    if (!base || !next) return;
    setBusy(true);
    try {
      const report = await compareRuns(await base.text(), await next.text(), (document) =>
        invoke<Decision>("lab_replay_trace", { document, catalog: null }));
      if (new TextEncoder().encode(renderReview(report, threshold)).length > 24 * 1024 * 1024) throw new Error("Review exceeds 24 MiB after masking.");
      setReport(report);
    } catch (e) {
      setError(qError(e) ?? "Could not compare these runs.");
    } finally {
      setBusy(false);
    }
  }

  async function save() {
    setBusy(true);
    setError("");
    try {
      setSaved(await invoke<boolean>("lab_review_export", { document: page }));
    } catch (e) {
      setError(qError(e) ?? "Could not save the comparison.");
    } finally {
      setBusy(false);
    }
  }

  return <section className="space-y-3">
    <div className="grid grid-cols-2 gap-3">
      {["Reference", "Candidate"].map((side, i) => <div className="flex min-w-0 items-center gap-2" key={side}>
        <input type="file" hidden accept=".json" ref={(node) => { inputs.current[i] = node; }}
          aria-label={side + " review file"} disabled={busy} onChange={({ currentTarget }) => {
            const file = currentTarget.files?.[0];
            if (file) void select(i, file);
            currentTarget.value = "";
          }} />
        <Button size="sm" icon={FileUp} disabled={busy} onClick={() => inputs.current[i]?.click()}>{side}</Button>
        <span className="truncate text-xs text-muted" title={files[i]?.name}>{files[i]?.name ?? "Choose a review file"}</span>
      </div>)}
    </div>
    {!page && <p className="text-muted">{busy ? "Checking both runs…" :
      "Select two local v1 review files with the same plan, fixture, layout and locale. The reference must pass replay. No device is needed."}</p>}
    {page && <>
      <Select label="Flag changed pixels above" value={threshold} disabled={busy} onChange={(e) => {
        setThreshold(Number(e.target.value));
        setReviewed(false);
        setSaved(false);
      }}>
        {[0, 0.1, 1, 5].map((value) => <option key={value} value={value}>{value}% of the frame</option>)}
      </Select>
      {report && <p role="status">Visual verdict · {visualVerdict(report, threshold)} · Pixel tolerance never overrides expected fields or replay failures.</p>}
      <iframe title="Offline run comparison" sandbox="" className="h-[52vh] w-full rounded-lg border border-line" srcDoc={page} />
      <div className="flex items-center justify-between gap-3">
        <Checkbox label="I reviewed all steps, images and field values for local export." checked={reviewed}
          disabled={busy} onChange={(e) => setReviewed(e.target.checked)} />
        <Button icon={Download} disabled={busy || !reviewed} onClick={() => void save()}>{saved ? "Saved" : "Save HTML"}</Button>
      </div>
    </>}
    {error && <p role="alert" className="break-words text-danger">{error}</p>}
  </section>;
}
