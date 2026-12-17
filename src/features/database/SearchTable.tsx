import { useState } from "react";
import { Search, X } from "lucide-react";
import { Button } from "../../components/ui/Button";

export function SearchTable({ search, disabled, onApply }: { search: string; disabled: boolean; onApply: (value: string) => void }) {
  const [draft, setDraft] = useState(search);
  function clear() {
    setDraft("");
    onApply("");
  }
  return (
    <form className="flex min-w-0 flex-1 items-center gap-2" onSubmit={(e) => {
      e.preventDefault();
      if (!disabled) onApply(draft.trim());
    }}>
      <label className="flex h-7 min-w-0 flex-1 items-center gap-2 rounded-md bg-surface-2 px-2 text-muted ring-1 ring-line focus-within:ring-accent">
        <Search size={14} className="shrink-0" />
        <input
          aria-label="Search all rows"
          readOnly={disabled}
          placeholder="Search all rows"
          className="min-w-0 flex-1 bg-transparent text-[12px] text-txt outline-none placeholder:text-muted"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Escape" && !disabled) clear(); }}
        />
        {(draft || search) && <button type="button" aria-label="Clear search" disabled={disabled} onClick={clear} className="focus-ring hover:text-txt"><X size={13} /></button>}
      </label>
      <Button type="submit" size="sm" variant="subtle" disabled={disabled || draft.trim() === search}>Search</Button>
    </form>
  );
}
