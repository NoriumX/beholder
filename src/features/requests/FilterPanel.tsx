import { useMemo } from "react";
import type { CSSProperties, ReactNode, Ref } from "react";
import clsx from "clsx";
import { Button } from "../../components/ui/Button";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { Toggle } from "../../components/ui/Toggle";
import type { HttpExchange } from "../../store/types";
import { activeTokens, clearFilters, cycleDomain, domainOptions, type Filters } from "./filters";

const STATUS_OPTIONS: { value: Filters["status"]; label: string }[] = [
  { value: "all", label: "Any" },
  { value: "2xx", label: "2xx" },
  { value: "3xx", label: "3xx" },
  { value: "4xx", label: "4xx" },
  { value: "5xx", label: "5xx" },
];

const METHODS = ["GET", "POST", "PUT", "PATCH", "DELETE"];

const FULL_WIDTH = "w-full [&>button]:flex-1 [&>button]:px-1";

function Section({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-baseline justify-between">
        <p className="text-[10px] font-semibold uppercase tracking-wider text-muted">{title}</p>
        {hint && <p className="text-[10px] text-muted">{hint}</p>}
      </div>
      {children}
    </div>
  );
}

export function FilterPanel({
  ref,
  style,
  filters,
  traffic,
  onChange,
}: {
  ref: Ref<HTMLDivElement>;
  style: CSSProperties;
  filters: Filters;
  traffic: HttpExchange[];
  onChange: (f: Filters) => void;
}) {
  const domains = useMemo(() => domainOptions(traffic, filters), [traffic, filters]);
  const method = filters.method.toUpperCase();
  const methods = [
    { value: "", label: "Any" },
    ...(method && !METHODS.includes(method) ? [...METHODS, method] : METHODS).map((m) => ({ value: m, label: m })),
  ];

  return (
    <div
      ref={ref}
      style={style}
      role="group"
      aria-label="Request filters"
      className="anim-pop-in fixed z-50 flex flex-col gap-3.5 overflow-y-auto rounded-[12px] popover p-3 text-left outline-none"
    >
      <Section title="Status">
        <SegmentedControl
          options={STATUS_OPTIONS}
          value={filters.status}
          onChange={(status) => onChange({ ...filters, status })}
          ariaLabel="Status filter"
          className={FULL_WIDTH}
        />
      </Section>
      <Section title="Method">
        <SegmentedControl
          options={methods}
          value={method}
          onChange={(next) => onChange({ ...filters, method: next })}
          ariaLabel="HTTP method filter"
          className={FULL_WIDTH}
        />
      </Section>
      {domains.length > 0 && (
        <Section title="Domains" hint="click: only, hide, off">
          <div className="flex flex-col">
            {domains.map((d) => (
              <button
                key={d.host}
                type="button"
                onClick={() => onChange(cycleDomain(filters, d.host))}
                className={clsx(
                  "focus-ring flex h-7 shrink-0 items-center gap-2 rounded-[7px] px-2 text-[12px] transition-colors",
                  d.state === "only" && "bg-accent/15 text-accent",
                  d.state === "hidden" && "bg-danger/10 text-danger",
                  d.state === "off" && "text-txt hover:bg-surface-2",
                )}
              >
                <span className={clsx("min-w-0 flex-1 truncate text-left font-mono", d.state === "hidden" && "line-through")}>
                  {d.host}
                </span>
                {d.state !== "off" && <span className="text-[10px] font-semibold uppercase">{d.state}</span>}
                <span className="w-8 text-right text-[11px] tabular-nums text-muted">{d.count}</span>
              </button>
            ))}
          </div>
        </Section>
      )}
      <div className="flex flex-col gap-2 border-t border-line pt-3">
        {(
          [
            ["inBodies", "Search in bodies"],
            ["localOnly", "Local routes only"],
          ] as const
        ).map(([key, label]) => (
          <div key={key} className="flex items-center justify-between px-0.5 text-[12px] text-txt">
            <span>{label}</span>
            <Toggle label={label} checked={filters[key]} onChange={(on) => onChange({ ...filters, [key]: on })} />
          </div>
        ))}
      </div>
      <Button
        variant="subtle"
        className="shrink-0"
        disabled={activeTokens(filters).length === 0 && !filters.text}
        onClick={() => onChange(clearFilters())}
      >
        Clear all filters
      </Button>
    </div>
  );
}
