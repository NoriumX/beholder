import { useMemo, useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { Badge } from "../../components/ui/primitives";
import { formatBytes } from "../../lib/format";
import type { BodyCapture } from "../../store/types";
import { CopyButton } from "./CopyActions";
import { Fields } from "./Fields";
import { JsonTree } from "./JsonTree";
import { fieldsFromParams } from "./params";

function preview(body: BodyCapture) {
  const mime = body.mime?.split(";")[0].trim().toLowerCase() ?? "";
  if (body.is_binary && body.data_b64 && mime.startsWith("image/")) {
    return { label: "Preview", content: <img src={`data:${mime};base64,${body.data_b64}`} alt="Body preview" /> };
  }
  if (body.is_binary || body.truncated) return null;
  if (mime.includes("svg")) {
    return { label: "Preview", content: <img src={`data:image/svg+xml;utf8,${encodeURIComponent(body.text)}`} alt="Body preview" /> };
  }
  if (mime === "application/x-www-form-urlencoded") {
    const rows = fieldsFromParams(body.text);
    return rows.length ? { label: "Form", content: <Fields rows={rows} separator="=" /> } : null;
  }
  if (mime.includes("json") || /^\s*[[{]/.test(body.text)) {
    try {
      return { label: "Tree", content: <JsonTree data={JSON.parse(body.text)} /> };
    } catch {
      return null;
    }
  }
  return null;
}

export function BodyView({ label, body }: {
  label: "Request body" | "Response body";
  body?: BodyCapture | null;
}) {
  const [mode, setMode] = useState<"preview" | "raw">("preview");
  const [open, setOpen] = useState(true);
  const view = useMemo(() => body && preview(body), [body]);
  if (!body || body.size === 0) {
    return <p className="px-1 py-2 text-[12px] text-muted">No body</p>;
  }
  return (
    <section>
      <div className="mb-1 flex flex-wrap items-center gap-1.5">
        <h3 className="text-[12px] font-semibold text-txt">
          <button
            type="button"
            className="focus-ring flex items-center gap-1.5 rounded-md py-1.5 hover:bg-surface-2"
            aria-expanded={open}
            onClick={() => setOpen(!open)}
          >
            {open ? <ChevronDown size={12} className="text-muted" /> : <ChevronRight size={12} className="text-muted" />}
            {label}
          </button>
        </h3>
        <span className="mr-auto font-mono text-[11px] text-muted">{formatBytes(body.size)}</span>
        {open && view && !body.is_binary && (
          <SegmentedControl
            options={[{ value: "preview", label: view.label }, { value: "raw", label: "Raw" }]}
            ariaLabel={`${label} view`}
            className="[&>button]:px-1.5"
            value={mode}
            onChange={setMode}
          />
        )}
        {!body.is_binary && <CopyButton label={`Copy ${label.toLowerCase()}`} text={body.text} />}
      </div>
      <div hidden={!open} className="select-text rounded-[10px] bg-surface-2/60 [overflow-wrap:anywhere] [&_img]:max-h-72 [&_img]:p-2">
        {body.truncated && (
          <div className="px-3 pt-2">
            <Badge tone="warn">Truncated at capture limit</Badge>
          </div>
        )}
        {view && mode === "preview" ? view.content : body.is_binary ? (
          <p className="p-3 text-[12px] text-muted">Binary body</p>
        ) : (
          <pre className="whitespace-pre-wrap p-3 font-mono text-[length:var(--mono-size,12px)] leading-relaxed text-txt">
            {body.text}
          </pre>
        )}
      </div>
    </section>
  );
}
