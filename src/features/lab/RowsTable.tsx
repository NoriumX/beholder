import clsx from "clsx";
import { Check, CopyPlus, Play, Plus, Radio, RotateCcw, Trash2, Variable } from "lucide-react";
import { useState } from "react";
import { Button } from "../../components/ui/Button";
import { toast } from "../../components/ui/toast";
import { nextRowName, resultText, usedValues, valueGroups, valueName, variantChanges, variantValues, type RowState } from "./summary";
import type { LabRow, LabRunning, LabTest, LabTestValue, LiveValue } from "./types";

const NAME = /^[A-Za-z0-9._-]+$/;

const DOT: Record<RowState, string> = {
  pass: "bg-ok",
  fail: "bg-danger",
  running: "bg-accent live-pulse",
  queued: "bg-muted",
  never: "bg-line",
};

const STATE_TEXT: Record<RowState, string> = {
  pass: "Passed",
  fail: "Failed",
  running: "Running",
  queued: "Queued",
  never: "Not run",
};

function Field({
  value,
  placeholder,
  list,
  id,
  label,
  bare = false,
  onCommit,
}: {
  value: string;
  placeholder?: string;
  list?: string;
  id?: string;
  label?: string;
  bare?: boolean;
  onCommit: (next: string) => void;
}) {
  return (
    <input
      key={value}
      id={id}
      defaultValue={value}
      placeholder={placeholder}
      list={list}
      aria-label={label}
      autoComplete="off"
      spellCheck={false}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
        if (e.key === "Escape") {
          e.currentTarget.value = value;
          e.currentTarget.blur();
        }
      }}
      onBlur={(e) => {
        const next = e.target.value.trim();
        if (next !== value) onCommit(next);
      }}
      className={clsx(
        "w-full min-w-0 font-mono text-[12px] text-txt",
        bare ? "h-full bg-transparent font-semibold outline-none placeholder:font-sans placeholder:font-normal placeholder:text-muted" : "focus-ring h-7 rounded-[6px] bg-surface-2 px-2 ring-1 ring-line",
      )}
    />
  );
}

export function NameForm({ literal, taken, onMake }: { literal: string; taken: string[]; onMake: (literal: string, name: string) => void }) {
  const [name, setName] = useState(() => valueName(literal, taken));
  const clash = taken.includes(name);
  const valid = /^[A-Za-z0-9_]+$/.test(name) && !clash;
  return (
    <form
      className="flex items-center gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        if (valid) onMake(literal, name);
      }}
    >
      <span className="text-[12px] text-muted">Call it</span>
      <input
        autoFocus
        value={name}
        aria-label="Value name"
        spellCheck={false}
        onChange={(e) => setName(e.target.value)}
        className="focus-ring h-7 w-44 rounded-[6px] bg-surface-2 px-2 font-mono text-[12px] text-txt ring-1 ring-line"
      />
      <Button size="sm" variant="primary" icon={Variable} type="submit" disabled={!valid}>
        Add to variants
      </Button>
      {clash && <span className="text-[11px] text-danger">Already used</span>}
    </form>
  );
}

const ACTIVE = "bg-accent/[0.14] text-txt ring-1 ring-accent";
const IDLE = "bg-surface-2/50 text-muted ring-1 ring-line hover:ring-muted";

function Mark({ on }: { on: boolean }) {
  return (
    <span className={clsx("flex h-4 w-4 shrink-0 items-center justify-center rounded-full", on ? "bg-accent text-accent-fg" : "ring-1 ring-line")} aria-hidden="true">
      {on && <Check size={11} strokeWidth={3} />}
    </span>
  );
}

function LiveRule({ rule, resolved }: { rule: LiveValue; resolved?: string }) {
  const source = rule.db ? `${rule.db}: ${rule.sql ?? ""}` : `${rule.request ?? ""} -> ${rule.pick ?? ""}`;
  return (
    <span className="flex min-w-0 flex-1 items-center gap-2" title={`Looked up before each run from ${source}. Written by you or your agent in the variants file.`}>
      <span className="flex min-w-0 items-center gap-1 text-[12px] text-accent">
        <Radio size={11} className="shrink-0" />
        <span className="truncate">live: {rule.live ?? (rule.db ? "from the app database" : "from a response")}</span>
      </span>
      {resolved && <span className="truncate font-mono text-[11px] text-muted">last: {resolved}</span>}
    </span>
  );
}

function VariantForm({
  row,
  rows,
  values,
  busy,
  onChange,
  onRename,
  onDuplicate,
  onDelete,
}: {
  row: LabRow;
  rows: LabRow[];
  values: LabTestValue[];
  busy: boolean;
  onChange: (name: string, value: string) => void;
  onRename: (name: string) => void;
  onDuplicate: () => void;
  onDelete: () => void;
}) {
  return (
    <div role="group" aria-label={`Variant ${row.name}`} className="flex flex-col gap-3 border-t border-line px-3.5 py-3">
      <div className="flex items-center gap-3">
        <label htmlFor="variant-name" className="w-36 shrink-0 text-[12px] text-muted">
          Variant name
        </label>
        <span className="w-64">
          <Field id="variant-name" value={row.name} onCommit={onRename} />
        </span>
        <span className="ml-auto flex gap-1">
          <Button size="sm" icon={CopyPlus} onClick={onDuplicate}>
            Duplicate
          </Button>
          <Button size="sm" icon={Trash2} disabled={busy || rows.length === 1} title={rows.length === 1 ? "Keep at least one variant" : undefined} onClick={onDelete}>
            Delete
          </Button>
        </span>
      </div>
      <div className="-mb-1 flex items-center gap-3 border-t border-line pt-3 text-[11px] font-medium text-muted" aria-hidden="true">
        <span className="w-36 shrink-0">Value</span>
        <span className="min-w-0 flex-1">Default, from the test</span>
        <span className="min-w-0 flex-1">Only in this variant</span>
      </div>
      {valueGroups(values, row).map((group) => (
        <div key={group.title} role="group" aria-label={group.title} className="flex flex-col gap-1.5">
          <h3 className="text-[11px] text-muted">{group.title}</h3>
          {group.values.map((v) => {
            const own = row.vars?.[v.name];
            const id = `variant-value-${v.name}`;
            const resolved = row.last?.vars?.[v.name];
            if (own && typeof own === "object") {
              return (
                <div key={v.name} className="flex min-h-7 items-center gap-3">
                  <span className="w-36 shrink-0 truncate font-mono text-[12px] font-semibold">{v.name}</span>
                  <LiveRule rule={own} resolved={typeof resolved === "string" ? resolved : undefined} />
                </div>
              );
            }
            const changed = Boolean(own) && own !== v.default;
            return (
              <div key={v.name} className="flex items-center gap-3">
                <label htmlFor={id} title={v.name} className="w-36 shrink-0 truncate font-mono text-[12px] font-semibold">
                  {v.name}
                </label>
                <button
                  type="button"
                  aria-pressed={!changed}
                  aria-label={`Use the default for ${v.name}: ${v.default || "empty"}`}
                  title={changed ? `Go back to ${v.default || "empty"}, the value in the test` : `${v.default || "empty"}, the value in the test`}
                  onClick={() => changed && onChange(v.name, "")}
                  className={clsx("focus-ring group flex h-9 min-w-0 flex-1 items-center gap-2 rounded-[8px] px-2.5 text-left text-[12px]", changed ? IDLE : ACTIVE)}
                >
                  <Mark on={!changed} />
                  <span className={clsx("min-w-0 truncate", v.default ? "font-mono" : "italic", !changed && "font-semibold")}>{v.default || "empty"}</span>
                  {changed && <span className="ml-auto shrink-0 text-[11px] opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100">Use this</span>}
                </button>
                <span className={clsx("flex h-9 min-w-0 flex-1 items-center gap-2 rounded-[8px] px-2.5 focus-within:ring-accent", changed ? ACTIVE : IDLE)}>
                  <Mark on={changed} />
                  <Field id={id} bare value={changed ? (own ?? "") : ""} placeholder="Type another value" list={`${id}-used`} onCommit={(next) => onChange(v.name, next === v.default ? "" : next)} />
                </span>
                <datalist id={`${id}-used`}>
                  {usedValues(rows, v.name).map((used) => (
                    <option key={used} value={used} />
                  ))}
                </datalist>
              </div>
            );
          })}
        </div>
      ))}
    </div>
  );
}

export function RowsTable({
  rows,
  test,
  states,
  running,
  selected,
  busy,
  onSelect,
  onRun,
  onSave,
}: {
  rows: LabRow[];
  test: LabTest;
  states: RowState[];
  running: LabRunning | null;
  selected?: string;
  busy: boolean;
  onSelect: (name: string) => void;
  onRun: (name: string) => void;
  onSave: (rows: LabRow[]) => void;
}) {
  const values = variantValues(test, rows);
  const current = rows.find((r) => r.name === selected) ?? rows[0];

  if (!values.length) return <p className="px-3.5 py-3 text-[12px] text-muted">Nothing changes between runs yet. Choose Vary next to a fixed text in Values, and each variant can use its own.</p>;

  const update = (next: LabRow) => onSave(rows.map((row) => (row === current ? next : row)));

  function rename(name: string) {
    if (!NAME.test(name)) return toast("Variant names use letters, numbers, dots, dashes and underscores", "danger");
    if (rows.some((r) => r !== current && r.name === name)) return toast(`Another variant is already called ${name}`, "danger");
    update({ ...current, name });
    onSelect(name);
  }

  function setValue(name: string, value: string) {
    const vars = { ...current.vars };
    if (value) vars[name] = value;
    else delete vars[name];
    update({ ...current, vars });
  }

  function add(vars: LabRow["vars"]) {
    const name = nextRowName(rows);
    onSave([...rows, { name, vars: { ...vars }, last: null }]);
    onSelect(name);
  }

  return (
    <div>
      <table className="w-full table-fixed border-collapse text-[12px]">
        <thead>
          <tr className="text-left text-[11px] text-muted">
            <th className="w-8" />
            <th className="w-44 px-2 py-2 font-medium">Variant</th>
            <th className="px-2 py-2 font-medium">What changes</th>
            <th className="w-56 px-2 py-2 font-medium">Last result</th>
            <th className="w-12" />
          </tr>
        </thead>
        <tbody>
          {rows.map((row, i) => {
            const state = states[i];
            const changes = variantChanges(row, values);
            const summary = changes.map((c) => `${c.name} ${c.text}`).join(", ");
            return (
              <tr
                key={row.name}
                onClick={() => onSelect(row.name)}
                className={clsx("border-t border-line", row === current ? "bg-accent/[0.06] shadow-[inset_2px_0_0_var(--accent)]" : "hover:bg-surface-2/50")}
              >
                <td className="pl-3.5">
                  <span className={clsx("block h-2 w-2 rounded-full", DOT[state])} aria-label={STATE_TEXT[state]} />
                </td>
                <td className="px-1 py-1.5">
                  <button type="button" aria-pressed={row === current} title={row.name} className="focus-ring h-7 w-full truncate rounded-[6px] px-1 text-left text-[13px] font-semibold">
                    {row.name}
                  </button>
                </td>
                <td className="truncate px-2 py-1.5" title={summary}>
                  {changes.length ? (
                    changes.map((c, n) => (
                      <span key={c.name}>
                        {n > 0 && <span className="text-muted">, </span>}
                        <span className="text-muted">{c.name}</span> <span className={clsx("font-mono", c.live && "text-accent")}>{c.text}</span>
                      </span>
                    ))
                  ) : (
                    <span className="text-muted">uses the defaults</span>
                  )}
                </td>
                <td className="truncate px-2 py-1.5">
                  {state === "running" && running ? (
                    <span className="font-semibold text-accent">
                      {running.phase ?? "Running"}, step {running.step}
                    </span>
                  ) : row.last ? (
                    <span className={clsx("font-semibold", row.last.ok ? "text-ok" : "text-danger")}>{resultText(row.last)}</span>
                  ) : (
                    <span className="text-muted">{STATE_TEXT[state]}</span>
                  )}
                </td>
                <td className="px-2 py-1.5" onClick={(e) => e.stopPropagation()}>
                  <Button size="icon" icon={row.last ? RotateCcw : Play} aria-label={`Run ${row.name}`} title={row.last ? "Run again" : "Run"} disabled={busy} onClick={() => onRun(row.name)} />
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <div className="border-t border-line px-2 py-1.5">
        <Button size="sm" icon={Plus} onClick={() => add({})}>
          Add variant
        </Button>
      </div>
      {current && (
        <VariantForm
          key={current.name}
          row={current}
          rows={rows}
          values={values}
          busy={busy}
          onChange={setValue}
          onRename={rename}
          onDuplicate={() => add(current.vars)}
          onDelete={() => onSave(rows.filter((r) => r !== current))}
        />
      )}
    </div>
  );
}
