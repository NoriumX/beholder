import { useEffect, useState } from "react";
import clsx from "clsx";
import { ChevronDown, Pencil, Plus } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Checkbox } from "../../components/ui/Checkbox";
import { Input } from "../../components/ui/Input";
import { useDropdownPosition } from "../../components/ui/popover";

export interface Choice {
  id: string;
  title: string;
  hint: string;
}

export function LabPicker({ label, empty, summary, choices, picked, disabled, newLabel, onChange, onEdit, onNew }: {
  label: string;
  empty: string;
  summary: string;
  choices: Choice[];
  picked: string[];
  disabled?: boolean;
  newLabel: string;
  onChange: (picked: string[]) => void;
  onEdit?: (id: string) => void;
  onNew: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const { anchorRef, menuRef, style } = useDropdownPosition(open, { width: 340, estHeight: Math.min(choices.length, 9) * 48 + 96 });
  useEffect(() => {
    if (!open) return;
    menuRef.current?.querySelector("input")?.focus();
    function down(e: MouseEvent) {
      const target = e.target as Node;
      if (!menuRef.current?.contains(target) && !anchorRef.current?.contains(target)) setOpen(false);
    }
    function key(e: KeyboardEvent) {
      if (e.key !== "Escape") return;
      setOpen(false);
      anchorRef.current?.focus();
    }
    window.addEventListener("mousedown", down);
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("mousedown", down);
      window.removeEventListener("keydown", key);
    };
  }, [open, menuRef, anchorRef]);
  const leave = (action: () => void) => {
    setOpen(false);
    action();
  };
  const term = search.trim().toLowerCase();
  const visible = choices.filter((c) => `${c.title} ${c.hint}`.toLowerCase().includes(term));
  return (
    <>
      <button ref={anchorRef} type="button" disabled={disabled} aria-haspopup="dialog" aria-expanded={open} aria-label={`${label} ${summary || empty}`}
        onClick={() => { setSearch(""); setOpen(!open); }}
        className={clsx("press focus-ring flex h-[30px] min-w-0 max-w-[280px] items-center gap-2 rounded-[8px] bg-surface-2 pl-3 pr-2 text-[13px] font-medium hover:brightness-110 disabled:opacity-60",
          open && "shadow-[inset_0_0_0_1px_color-mix(in_srgb,var(--accent)_45%,transparent)]", summary ? "text-txt" : "text-accent")}>
        <span className="truncate">{summary || empty}</span>
        <ChevronDown size={14} className="shrink-0 text-muted" />
      </button>
      {open && (
        <div ref={menuRef} style={style} role="dialog" aria-label={label} className="anim-pop-in fixed z-50 flex flex-col rounded-[12px] popover p-1.5 text-[12px] outline-none">
          <p className="px-2.5 pb-1.5 pt-2 font-medium text-txt">{label}</p>
          {choices.length > 8 && (
            <div className="px-1 pb-1.5">
              <Input type="search" aria-label="Search" placeholder="Search" value={search} onChange={(e) => setSearch(e.target.value)} />
            </div>
          )}
          <div className="min-h-0 flex-1 overflow-y-auto">
            {visible.map(({ id, title, hint }) => (
              <div key={id} className="flex items-center gap-1 rounded-[8px] pr-1 hover:bg-txt/[0.07]">
                <label className="flex min-w-0 flex-1 cursor-default items-center gap-2.5 px-2.5 py-2">
                  <Checkbox checked={picked.includes(id)} onChange={() => onChange(picked.includes(id) ? picked.filter((x) => x !== id) : [...picked, id])} />
                  <span className="min-w-0">
                    <span className="block break-words text-[13px] font-medium text-txt">{title}</span>
                    <span className="block break-words text-muted">{hint}</span>
                  </span>
                </label>
                {onEdit && <Button size="icon" icon={Pencil} aria-label={`Edit ${title}`} title="Edit" onClick={() => leave(() => onEdit(id))} />}
              </div>
            ))}
            {!visible.length && choices.length > 0 && <p role="status" className="px-2.5 py-2 text-muted">No matches</p>}
          </div>
          <div className="mt-1.5 border-t border-line pt-1.5">
            <button type="button" onClick={() => leave(onNew)} className="focus-ring flex h-8 w-full items-center gap-2.5 rounded-[8px] px-2.5 text-left text-txt hover:bg-txt/[0.07]">
              <Plus size={14} className="text-muted" />
              {newLabel}
            </button>
          </div>
        </div>
      )}
    </>
  );
}
