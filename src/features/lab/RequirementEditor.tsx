import { useState } from "react";
import { Check, X } from "lucide-react";
import { Checkbox } from "../../components/ui/Checkbox";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { Modal } from "../../components/ui/Modal";
import { Select } from "../../components/ui/Select";
import { approvedVariants, probeCases, type Inventory, type Requirement } from "./androidPlan";
import type { Lab } from "./types";

export function changedRequirements(spec: Inventory, drafts: Requirement[]) {
  const changes = new Map(drafts.map((r) => [r.id, r]));
  const originals = new Map(spec.requirements.map((r) => [r.id, r]));
  const result = [...spec.requirements.map((r) => changes.get(r.id) ?? r), ...drafts.filter((r) => !originals.has(r.id))];
  if (!drafts.length || result.length > 200) throw new Error("Choose at least one entry and keep the plan within 200 requirements.");
  if (changes.size !== drafts.length || new Set(result.map((r) => r.id.toLowerCase())).size !== result.length)
    throw new Error("Use a unique requirement ID.");
  const faults = probeCases(spec);
  for (const item of drafts) {
    if (!/^[a-zA-Z0-9_-]{1,100}$/.test(item.id)) throw new Error("Use letters, digits, hyphens or underscores in the ID.");
    if (!item.title.trim() || new TextEncoder().encode(item.title).length > 240) throw new Error("Enter a title of up to 240 bytes.");
    if (item.cases.length > 100) throw new Error("Choose at most 100 cases per requirement.");
    const before = originals.get(item.id);
    if (
      before &&
      (before.probe !== item.probe ||
        before.expected !== item.expected ||
        JSON.stringify(before.generate) !== JSON.stringify(item.generate))
    )
      throw new Error("Keep the original scenario and expected outcome.");
    if (!item.probe && item.cases.some((c) => faults.has(c))) throw new Error("Link only clean cases. Fault probes run separately.");
  }
  return result;
}

export function RequirementEditor({
  lab,
  inventory,
  initial,
  onSave,
  onClose,
  busy,
}: {
  lab: Lab;
  inventory: Inventory;
  initial: Requirement[];
  onSave: (items: Requirement[]) => Promise<void> | void;
  onClose: () => void;
  busy: boolean;
}) {
  const [items, setItems] = useState(initial);
  const [skip, setSkip] = useState<string[]>([]);
  const [error, setError] = useState("");
  const [filter, setFilter] = useState("");
  const probes = probeCases(inventory);
  const variants = approvedVariants(lab.catalog ?? [], inventory);
  const refs = new Map(
    lab.catalog?.flatMap((m) =>
      m.scenarios.flatMap((s) => {
        const ref = m.file + "#" + s.id;
        if (probes.has(ref) || s.draft_only) return [];
        const variant = variants.get(m.file);
        const name = variant?.scenario === s.id ? variant.title : m.name + " · " + s.name;
        return [[ref, name + (m.fresh_install?.avd ? " · " + m.fresh_install.avd : "")] as const];
      }),
    ),
  );
  const edit = (i: number, patch: Partial<Requirement>) => setItems(items.map((r, n) => (n === i ? { ...r, ...patch } : r)));
  const chosen = items.filter((r) => !skip.includes(r.id));
  const toggle = (list: string[], key: string) => (list.includes(key) ? list.filter((s) => s !== key) : [...list, key]);
  const from = items[0]?.generate?.from;
  const sharedSource = items.length > 1 && from && items.every((item) => item.generate?.from === from) ? from : undefined;
  const creating = !initial[0]?.id;
  const title = creating ? "Add requirement" : items.length > 1 ? "Review scenarios" : "Edit requirement";
  return (
    <Modal
      open
      onClose={() => {
        if (!busy) onClose();
      }}
      width={700}
      ariaLabel={title}
      className="!max-w-[calc(100vw-3rem)] text-[13px]"
    >
      <header className="flex items-center justify-between border-b border-line px-5 py-3">
        <h2 className="text-base font-semibold">{title}</h2>
        <Button size="icon" icon={X} aria-label="Close editor" disabled={busy} onClick={onClose} />
      </header>
      <div className="min-h-0 space-y-3 overflow-y-auto p-5">
        {items.some((r) => r.generate) && <p className="text-muted">Generated scenarios require approval before execution.</p>}
        {sharedSource && <p className="break-words font-medium">{refs.get(sharedSource) ?? "Source unavailable"}</p>}
        {items.map((r, i) => (
          <fieldset key={i} disabled={busy} className="flex min-w-0 items-start gap-3 border-b border-line pb-4 last:border-0 last:pb-0">
            {items.length > 1 && (
              <Checkbox
                aria-label={"Include " + r.title}
                className={skip.includes(r.id) ? "mt-1" : "mt-6"}
                checked={!skip.includes(r.id)}
                onChange={() => setSkip(toggle(skip, r.id))}
              />
            )}
            {skip.includes(r.id) ? (
              <span className="min-w-0 break-words text-muted">{r.title}</span>
            ) : (
              <div className="min-w-0 flex-1 space-y-2">
                <div className="grid grid-cols-[minmax(0,1fr)_125px] gap-2">
                  <Input
                    label="Requirement title"
                    autoFocus={i === 0}
                    value={r.title}
                    maxLength={240}
                    onChange={(e) => edit(i, { title: e.target.value })}
                  />
                  <Select
                    label="Priority"
                    value={r.priority}
                    onChange={(e) => edit(i, { priority: e.target.value as Requirement["priority"] })}
                  >
                    <option value="high">High</option>
                    <option value="normal">Normal</option>
                    <option value="low">Low</option>
                  </Select>
                </div>
                {creating && (
                  <Input
                    label="Requirement ID"
                    placeholder="preview-queue"
                    value={r.id}
                    maxLength={100}
                    onChange={(e) => edit(i, { id: e.target.value })}
                  />
                )}
                {r.generate && (
                  <p className="break-words text-muted">
                    {r.probe ? "Fault probe" : "Generated case"} ·{" "}
                    {!sharedSource && (refs.get(r.generate.from) ?? "Source unavailable") + " · "}
                    {r.expected ?? r.generate.exercise ?? r.generate.fixture ?? "Check values"}
                    {Object.entries(r.generate.values ?? {}).map(([k, v]) => (
                      <span key={k} className="ml-2">
                        {k} = {v}
                      </span>
                    ))}
                  </p>
                )}
                {!r.probe && (
                  <details open={items.length === 1 && !r.generate}>
                    <summary className="focus-ring cursor-pointer">
                      {r.cases.length ? "Linked cases (" + r.cases.length + ")" : "Link cases"}
                    </summary>
                    <div className="mt-2 space-y-1">
                      <Input
                        aria-label="Find cases"
                        placeholder="Search scenarios or profiles"
                        value={filter}
                        onChange={(e) => setFilter(e.target.value)}
                      />
                      <div className="max-h-48 overflow-y-auto">
                        {[...new Set([...r.cases, ...refs.keys()])]
                          .filter((key) => (refs.get(key) ?? key).toLowerCase().includes(filter.trim().toLowerCase()))
                          .map((key) => (
                            <label key={key} className="flex cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 hover:bg-surface-2">
                              <Checkbox checked={r.cases.includes(key)} onChange={() => edit(i, { cases: toggle(r.cases, key) })} />
                              <span className="min-w-0 break-words">{refs.get(key) ?? "Unavailable · " + key}</span>
                            </label>
                          ))}
                        {!refs.size && <p className="py-2 text-muted">Create a catalog scenario to link it here.</p>}
                      </div>
                    </div>
                  </details>
                )}
              </div>
            )}
          </fieldset>
        ))}
      </div>
      {error && (
        <p role="alert" className="px-5 pb-2 text-danger">
          {error}
        </p>
      )}
      <footer className="flex flex-wrap items-center justify-end gap-2 border-t border-line p-4">
        {items.length > 1 && (
          <span className="mr-auto">
            {chosen.length} of {items.length} selected
          </span>
        )}
        <Button disabled={busy} onClick={onClose}>
          Cancel
        </Button>
        <Button
          icon={Check}
          variant="primary"
          disabled={busy || !chosen.length}
          onClick={async () => {
            try {
              if (creating && inventory.requirements.some((r) => r.id === chosen[0].id)) throw new Error("Use a unique requirement ID.");
              await onSave(changedRequirements(inventory, chosen));
            } catch (e) {
              setError(e instanceof Error ? e.message : String(e));
            }
          }}
        >
          Save requirements
        </Button>
      </footer>
    </Modal>
  );
}
