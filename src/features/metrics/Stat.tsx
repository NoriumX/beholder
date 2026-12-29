import clsx from "clsx";

export type StatTone = "muted" | "ok" | "warn";

const SUB_TONE: Record<StatTone, string> = { muted: "text-muted", ok: "text-ok", warn: "text-warn" };

export function Stat({ label, value, sub, subTone = "muted", danger }: {
  label: string;
  value: string;
  sub?: string;
  subTone?: StatTone;
  danger?: boolean;
}) {
  return (
    <div className="min-w-0 px-4 py-3">
      <span className="block truncate text-[11px] text-muted">{label}</span>
      <span
        className={clsx(
          "block truncate font-mono text-[20px] font-semibold leading-7 tabular-nums",
          danger ? "text-danger" : "text-txt",
        )}
      >
        {value}
      </span>
      {sub != null && <span className={clsx("block truncate text-[11px]", SUB_TONE[subTone])} title={sub}>{sub}</span>}
    </div>
  );
}

export const STATS = "grid shrink-0 grid-cols-5 divide-x divide-line overflow-hidden rounded-[var(--radius-md)] bg-surface-2";

export const ROW =
  "h-8 transition-colors [transition-duration:var(--dur-fast)] hover:bg-surface-2 [&>td:first-child]:rounded-l-[var(--radius-md)] [&>td:last-child]:rounded-r-[var(--radius-md)]";
