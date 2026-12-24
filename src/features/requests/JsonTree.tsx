import { useState } from "react";
import clsx from "clsx";
import { ChevronDown, ChevronRight } from "lucide-react";
import { CopyButton } from "./CopyActions";

function childPath(path: string, name: string, array: boolean) {
  if (array) return `${path}[${name}]`;
  if (!/^[A-Za-z_$][\w$]*$/.test(name)) return `${path}[${JSON.stringify(name)}]`;
  return path ? `${path}.${name}` : name;
}

function Node({ name, value, path, depth }: {
  name: string;
  value: unknown;
  path: string;
  depth: number;
}) {
  const array = Array.isArray(value);
  const children = value !== null && typeof value === "object" ? Object.entries(value) : [];
  const [open, setOpen] = useState(depth < 2 && children.length <= 200);
  const color = typeof value === "string" ? "text-ok" : typeof value === "number" ? "text-accent" : "text-warn";

  return (
    <div>
      <div className="group flex items-start gap-1 leading-6">
        {children.length > 0 && (
          <button
            type="button"
            aria-expanded={open}
            aria-label={`${open ? "Collapse" : "Expand"} ${name}`}
            className="focus-ring flex h-6 shrink-0 items-center text-muted hover:text-txt"
            onClick={() => setOpen(!open)}
          >
            {open ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
          </button>
        )}
        <span className="min-w-0">
          <span className="select-text whitespace-pre-wrap text-accent">{name || '""'}</span>
          {children.length > 0 ? (
            <span className="ml-2 text-[11px] text-muted">{array ? `[${children.length}]` : `{${children.length}}`}</span>
          ) : (
            <>
              <span className="text-muted">: </span>
              <span className={clsx("select-text whitespace-pre-wrap", color)}>{JSON.stringify(value)}</span>
            </>
          )}
        </span>
        {path && (
          <span className="-my-0.5 ml-auto opacity-0 group-hover:opacity-100 focus-within:opacity-100">
            <CopyButton text={path} label={`Copy JSON path ${path}`} />
          </span>
        )}
      </div>
      {open && children.length > 0 && (
        <div className="ml-1.5 border-l border-line pl-3">
          {children.map(([key, child]) => (
            <Node key={key} name={key} value={child} path={childPath(path, key, array)} depth={depth + 1} />
          ))}
        </div>
      )}
    </div>
  );
}

export function JsonTree({ data }: { data: unknown }) {
  return (
    <div className="p-2 font-mono text-[length:var(--mono-size,12px)]">
      <Node name="body" value={data} path="" depth={0} />
    </div>
  );
}
