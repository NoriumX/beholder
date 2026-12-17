import { useState } from "react";
import { Button } from "../../components/ui/Button";
import { Modal } from "../../components/ui/Modal";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { fieldDraft, type FieldType } from "./writes";

export function EditField({ column, value, rowid, onClose, commit }: {
  column: string;
  value: unknown;
  rowid: number;
  onClose: () => void;
  commit: (column: string, value: number | string | null, rowid: number) => Promise<boolean>;
}) {
  const [kind, setKind] = useState<FieldType>(value == null ? "null" : typeof value === "number" ? "number" : "text");
  const [text, setText] = useState(String(value ?? ""));
  const [saving, setSaving] = useState(false);
  const next = fieldDraft(kind, text);
  async function save() {
    if (next === undefined || next === value || saving) return;
    setSaving(true);
    try {
      if (await commit(column, next, rowid)) onClose();
    } finally {
      setSaving(false);
    }
  }
  return (
    <Modal open ariaLabel="Edit field" onClose={() => { if (!saving) onClose(); }}>
      <div className="flex min-h-0 flex-col gap-3 p-5 text-[12px]">
        <header>
          <p className="text-muted">Edit field · rowid {rowid}</p>
          <h2 className="mt-1 break-all font-mono text-sm font-semibold">{column}</h2>
        </header>
        <div className="rounded-lg bg-surface-2 px-3 py-2">
          <span className="text-[11px] text-muted">Current value</span>
          <pre className="max-h-24 select-text overflow-auto whitespace-pre-wrap [overflow-wrap:anywhere]">{value == null ? "NULL" : value === "" ? '""' : String(value)}</pre>
        </div>
        <SegmentedControl ariaLabel="Value type" className="self-start" value={kind} onChange={setKind}
          options={[{ value: "text", label: "Text" }, { value: "number", label: "Number" }, { value: "null", label: "NULL" }]} />
        {kind === "null" ? <p className="text-warn">This will set the field to SQL NULL.</p> : (
          <textarea data-autofocus aria-label="New value" rows={kind === "number" ? 1 : 5} spellCheck={false}
            className="focus-ring max-h-60 min-h-10 w-full resize-y rounded-lg border border-line bg-bg p-2.5 font-mono"
            value={text} onChange={(e) => setText(e.target.value)} />
        )}
        {next === undefined && <p role="alert" className="text-danger">{kind === "number" ? "Enter a valid number within the supported range." : "Remove the zero byte before saving."}</p>}
        {next === "" && <p className="text-muted">This will save an empty string.</p>}
        <p className="text-muted">Save locally first. Use Apply changes to update the device while the app stays open.</p>
        <footer className="flex justify-end gap-2">
          <Button disabled={saving} onClick={onClose}>Cancel</Button>
          <Button disabled={saving || next === undefined || next === value} variant="primary" onClick={() => void save()}>Save to snapshot</Button>
        </footer>
      </div>
    </Modal>
  );
}
