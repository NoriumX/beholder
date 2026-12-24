import { useState } from "react";
import { CircleDot, Square } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { Select } from "../../components/ui/Select";
import { invoke, isTauri } from "../../lib/tauri";
import { qError } from "../../lib/query";
import type { CatalogAction, CatalogModule } from "./catalog";
import type { Recording } from "./caseDraft";
import { recordedAction, tapOptions } from "./scenarioDraft";

export function RecordedAction({ module, serial, from, save }: {
  module: CatalogModule; serial: string | null; from?: string; save: (action: CatalogAction) => void;
}) {
  const [cursor, setCursor] = useState<Recording>();
  const [result, setResult] = useState<Recording>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [name, setName] = useState("");
  const [start, setStart] = useState(from ?? "");
  const [end, setEnd] = useState("");
  const [check, setCheck] = useState("");
  const [choices, setChoices] = useState<Record<number, string>>({});

  async function capture() {
    setBusy(true);
    setError("");
    setResult(undefined);
    setCheck("");
    setChoices({});
    try {
      const read = await invoke<Recording>("lab_case_recording", { epoch: cursor?.epoch ?? null, since: cursor?.since ?? null });
      if (read.app !== module.app || (serial && read.serial !== serial) || (cursor && read.serial !== cursor.serial)) {
        throw new Error("Choose the matching app and device in Screen map.");
      }
      if (!cursor) setCursor(read);
      else {
        if (!read.taps.length || !read.finalCandidates?.length) {
          setError("Record a tap, wait for a screen with visible IDs and finish again.");
          return;
        }
        setResult(read);
        setCursor(undefined);
      }
    } catch (e) {
      setError(qError(e) ?? "Could not read the live recording.");
      setCursor(undefined);
    } finally {
      setBusy(false);
    }
  }

  return <div className="space-y-3">
    <p className="text-muted">Start Screen map with tap capture for this app. Record the missing interaction and wait for the resulting screen.</p>
    <Button disabled={!isTauri || busy} icon={cursor ? Square : CircleDot} onClick={() => void capture()}>
      {cursor ? "Finish recording" : "Record interaction"}
    </Button>
    {result && <>
      <p className="break-words">Taps · {result.taps.map((id, i) => id ?? choices[i] ?? "Unidentified").join(" → ")}</p>
      {result.taps.map((id, i) => {
        if (id && !module.inspect_only.includes(id)) return null;
        const options = tapOptions(module, result, i);
        if (!options.length) return <p key={i} className="text-warn">Tap {i + 1} has no eligible target. Record again.</p>;
        return <Select key={i} label={`Tap ${i + 1} · Confirm the control from the preceding screen`} value={choices[i] ?? ""}
          onChange={(e) => setChoices({ ...choices, [i]: e.target.value })}>
          <option value="">Select the control you tapped</option>
          {options.map((option) => <option key={option}>{option}</option>)}
        </Select>;
      })}
      <Input label="New action name" value={name} onChange={(e) => setName(e.target.value)} />
      <Input label="From screen" disabled={!!from} value={start} onChange={(e) => setStart(e.target.value)} />
      <Input label="To screen" value={end} onChange={(e) => setEnd(e.target.value)} />
      <Select label="Expected visible ID" value={check} onChange={(e) => setCheck(e.target.value)}>
        <option value="">Select an observed ID</option>
        {result.finalCandidates?.map((id) => <option key={id}>{id}</option>)}
      </Select>
      <Button variant="subtle" disabled={!check || !name.trim() || !start.trim() || !end.trim() ||
        result.taps.some((id, i) => id ? module.inspect_only.includes(id) : !choices[i])} onClick={() => {
        try { save(recordedAction(module, result, name, start, end, check, choices)); }
        catch (e) { setError(qError(e) ?? "Check this recording."); }
      }}>Save reusable action</Button>
    </>}
    {error && <p className="text-danger" role="alert">{error}</p>}
  </div>;
}
