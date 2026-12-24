import { ChevronRight, ClipboardList, Ellipsis, Type } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Menu } from "../../components/ui/Menu";
import type { Header } from "../../store/types";
import { copy, CopyButton } from "./CopyActions";

export function Fields({ rows, separator }: { rows: Header[]; separator: string }) {
  return (
    <dl className="divide-y divide-line/70 p-1 font-mono text-[length:var(--mono-size,12px)]">
      {rows.map(({ name, value }, i) => (
        <div
          key={i}
          className="group grid grid-cols-[minmax(0,1fr)_minmax(0,1.8fr)_auto] items-start gap-2 rounded py-1 pl-2 hover:bg-surface-2"
        >
          <dt className="select-text whitespace-pre-wrap py-1 text-muted [overflow-wrap:anywhere]">{name || '""'}</dt>
          <dd className="select-text whitespace-pre-wrap py-1 text-txt [overflow-wrap:anywhere]">{value || '""'}</dd>
          <dd className="flex items-center text-muted opacity-60 group-hover:opacity-100 focus-within:opacity-100">
            <CopyButton text={value} label={`Copy value of ${name}`} />
            <Menu
              items={[
                { key: "name", label: "Copy name", icon: Type, onSelect: () => void copy(name) },
                { key: "pair", label: `Copy name${separator}value`, icon: ClipboardList, onSelect: () => void copy(name + separator + value) },
              ]}
              onClose={() => {}}
              trigger={(t) => (
                <Button
                  ref={t.ref}
                  size="icon"
                  title="Copy options"
                  aria-label={`Copy options for ${name}`}
                  onClick={t.onClick}
                  aria-haspopup={t["aria-haspopup"]}
                  aria-expanded={t["aria-expanded"]}
                >
                  <Ellipsis size={14} />
                </Button>
              )}
            />
          </dd>
        </div>
      ))}
    </dl>
  );
}

export function FieldSection({ title, rows, separator = ": " }: { title: string; rows: Header[]; separator?: string }) {
  return (
    <details open className="group/section">
      <summary className="focus-ring flex cursor-pointer list-none items-center gap-1.5 rounded-md py-1.5 text-[12px] font-semibold text-txt hover:bg-surface-2 [&::-webkit-details-marker]:hidden">
        <ChevronRight size={12} className="text-muted group-open/section:rotate-90" />
        {title}
        <span className="rounded-md bg-surface-2 px-1.5 py-0.5 font-mono text-[10px] font-normal text-muted">{rows.length}</span>
      </summary>
      <div className="rounded-[10px] bg-surface-2/60">
        {rows.length ? <Fields rows={rows} separator={separator} /> : <p className="p-3 text-[12px] text-muted">None</p>}
      </div>
    </details>
  );
}
