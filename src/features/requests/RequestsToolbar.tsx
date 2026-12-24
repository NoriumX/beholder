import { useEffect, useMemo, useState } from "react";
import type { ReactNode } from "react";
import { Pin, PinOff, SlidersHorizontal, Trash2, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Chip } from "../../components/ui/Chip";
import { Input } from "../../components/ui/Input";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { Tooltip } from "../../components/ui/Tooltip";
import { useDropdownPosition } from "../../components/ui/popover";
import { IconButton } from "../../components/ui/primitives";
import { useTraffic } from "../../store/traffic";
import {
  activeTokens,
  clearFilters,
  quickModeOf,
  withQuickMode,
  type Filters,
  type QuickMode,
} from "./filters";
import { FilterPanel } from "./FilterPanel";

export function RequestsToolbar({
  filters,
  onChange,
  follow,
  onFollowChange,
  searchRef,
  counts,
  actions,
}: {
  filters: Filters;
  onChange: (f: Filters) => void;
  follow: boolean;
  onFollowChange: (v: boolean) => void;
  searchRef: React.RefObject<HTMLInputElement | null>;
  counts?: Record<QuickMode, number>;
  actions?: ReactNode;
}) {
  const order = useTraffic((s) => s.order);
  const exchanges = useTraffic((s) => s.exchanges);
  const clear = useTraffic((s) => s.clear);
  const [open, setOpen] = useState(false);
  const { anchorRef, menuRef, style } = useDropdownPosition(open, { width: 340, estHeight: 480 });

  const traffic = useMemo(
    () => order.map((id) => exchanges.get(id)).filter((ex): ex is NonNullable<typeof ex> => Boolean(ex)),
    [order, exchanges],
  );

  useEffect(() => {
    if (!open) return;
    function onDown(e: MouseEvent) {
      const t = e.target as Node;
      if (menuRef.current?.contains(t)) return;
      if (anchorRef.current?.contains(t)) return;
      setOpen(false);
    }
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") setOpen(false);
    }
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [open, menuRef, anchorRef]);

  const tokens = activeTokens(filters);
  const quickOptions: { value: QuickMode | "custom"; label: string }[] = counts
    ? [
        { value: "all", label: `All ${counts.all}` },
        { value: "errors", label: `Errors ${counts.errors}` },
        { value: "slow", label: `Slow ${counts.slow}` },
      ]
    : [];

  return (
    <div className="flex w-full min-w-0 flex-wrap items-center gap-2">
      <div className="min-w-28 max-w-[340px] flex-1 basis-40">
        <Input
          ref={searchRef}
          mono
          value={filters.text}
          onChange={(e) => onChange({ ...filters, text: e.target.value })}
          placeholder="Filter by host, path or content"
          aria-label="Search requests"
        />
      </div>
      {counts && (
        <SegmentedControl
          options={quickOptions}
          value={quickModeOf(filters)}
          onChange={(mode) => {
            if (mode !== "custom") onChange(withQuickMode(filters, mode));
          }}
          ariaLabel="Quick filter"
          className="shrink-0"
        />
      )}
      <Tooltip label="Filters">
        <Button
          ref={anchorRef}
          variant="ghost"
          className="shrink-0 whitespace-nowrap"
          onClick={() => setOpen((o) => !o)}
          aria-haspopup="dialog"
          aria-expanded={open}
          aria-label="Filters"
        >
          <SlidersHorizontal size={14} className="shrink-0" />
          <span className="hidden md:inline">Filters</span>
        </Button>
      </Tooltip>
      <span className="hidden shrink-0 md:inline-flex">
        <Chip
          selected={follow}
          onClick={() => onFollowChange(!follow)}
          title="Follow newest requests (pauses when you scroll up)"
        >
          {follow ? <Pin size={12} /> : <PinOff size={12} />} follow
        </Chip>
      </span>
      <IconButton title="Clear all captured traffic" onClick={clear} className="shrink-0">
        <Trash2 size={14} />
      </IconButton>
      {actions && <div className="flex shrink-0 items-center gap-2">{actions}</div>}
      {tokens.length > 0 && (
        <div className="flex min-w-0 basis-full flex-wrap items-center gap-1.5">
          {tokens.map((token) => (
            <Chip
              key={token.key}
              selected
              onClick={() => onChange(token.without)}
              aria-label={`Remove filter ${token.label}`}
              title="Remove filter"
            >
              {token.label}
              <X size={11} />
            </Chip>
          ))}
          <button
            type="button"
            onClick={() => onChange(clearFilters())}
            className="focus-ring rounded-[6px] px-1.5 text-[11px] text-muted hover:text-txt"
          >
            Clear all
          </button>
        </div>
      )}
      {open && (
        <FilterPanel ref={menuRef} style={style} filters={filters} traffic={traffic} onChange={onChange} />
      )}
    </div>
  );
}
