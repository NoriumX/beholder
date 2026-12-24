import { useEffect, useRef, useState } from "react";
import clsx from "clsx";
import { ArrowLeftRight, ChevronDown, ChevronRight, Copy, FolderInput, Pencil, Plus, PowerOff, Replace, RotateCcw, Trash2, X } from "lucide-react";
import { qError } from "../../lib/query";
import { useTraffic } from "../../store/traffic";
import { useCapturing } from "../../queries/deviceSessions";
import { useMockAction, useMockDevices, useMocks } from "../../queries/mocks";
import { Button } from "../../components/ui/Button";
import { Checkbox } from "../../components/ui/Checkbox";
import { Chip } from "../../components/ui/Chip";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Input } from "../../components/ui/Input";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { Toggle } from "../../components/ui/Toggle";
import { canRepeat, describeMock, filtersFor, joinPath, sectionsOf, type GroupBy } from "./mocks";
import { useMockEditor } from "./store";
import type { MockEntry } from "./types";

const VIEWS: { value: GroupBy; label: string }[] = [
  { value: "service", label: "By service" },
  { value: "group", label: "By group" },
  { value: "device", label: "By device" },
  { value: "none", label: "All" },
];

const BY_KEY = "beholder.mocksBy";
const WIDE = "@max-[980px]/mocks:hidden";
const MEDIUM = "@max-[760px]/mocks:hidden";

function savedView(): GroupBy {
  const saved = localStorage.getItem(BY_KEY);
  return VIEWS.find((v) => v.value === saved)?.value ?? "service";
}

function PickAll({ label, ids, picked, onPick }: { label: string; ids: string[]; picked: Set<string>; onPick: (ids: string[], on: boolean) => void }) {
  const ref = useRef<HTMLInputElement>(null);
  const count = ids.filter((id) => picked.has(id)).length;
  const all = ids.length > 0 && count === ids.length;
  useEffect(() => {
    if (ref.current) ref.current.indeterminate = count > 0 && !all;
  }, [count, all]);
  return <input ref={ref} type="checkbox" aria-label={label} checked={all} onChange={() => onPick(ids, !all)} className="focus-ring h-3.5 w-3.5 accent-[var(--accent)]" />;
}

export function MocksView() {
  const targetAvd = useTraffic((s) => s.targetAvd);
  const targetSerial = useTraffic((s) => s.targetSerial);
  const query = useMocks(useCapturing());
  const devices = useMockDevices();
  const save = useMockAction("mocks_save");
  const enable = useMockAction("mocks_enable");
  const remove = useMockAction("mocks_remove");
  const open = useMockEditor((s) => s.open);
  const [by, setBy] = useState<GroupBy>(savedView);
  const [search, setSearch] = useState("");
  const [filterId, setFilterId] = useState<string | null>(null);
  const [closed, setClosed] = useState<Set<string>>(new Set());
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [removing, setRemoving] = useState<string[] | null>(null);
  const [moving, setMoving] = useState<string | null>(null);

  const mocks = query.data ?? [];
  const nameOf = (id: string) => devices.find((d) => d.id === id)?.label ?? id;
  const devicesOf = (mock: MockEntry) => (mock.devices.length === 0 ? "All" : mock.devices.map(nameOf).join(", "));
  const target = [targetAvd, targetSerial].filter((id) => id !== null);
  const filters = filtersFor(mocks, target.length > 0 ? { ids: target, label: nameOf(target[0]) } : null);
  const filter = filters.find((f) => f.id === filterId);
  const text = search.trim().toLowerCase();
  const shown = mocks.filter(
    (m) => (!filter || filter.test(m)) && [m.method, m.host, joinPath(m), m.group, m.body_contains, describeMock(m), devicesOf(m)].join(" ").toLowerCase().includes(text),
  );
  const sections = sectionsOf(shown, by, nameOf);
  const picked = new Set(shown.filter((m) => chosen.has(m.id)).map((m) => m.id));
  const on = mocks.filter((m) => m.enabled);
  const busy = save.isPending || enable.isPending || remove.isPending;
  const groups = [...new Set(mocks.flatMap((m) => m.group ?? []))];

  function pick(ids: string[], value: boolean) {
    const next = new Set(picked);
    ids.forEach((id) => (value ? next.add(id) : next.delete(id)));
    setChosen(next);
  }

  function clear() {
    setChosen(new Set());
    setMoving(null);
  }

  function move() {
    const group = moving?.trim() || null;
    save.mutateAsync({ mocks: mocks.filter((m) => picked.has(m.id)).map((m) => ({ ...m, group })) }).then(clear, () => {});
  }

  function toggleSection(key: string) {
    const next = new Set(closed);
    if (!next.delete(key)) next.add(key);
    setClosed(next);
  }

  function row(mock: MockEntry) {
    const name = `${mock.method} ${joinPath(mock)}`;
    const dim = !mock.enabled && "text-muted";
    const second = by === "service" ? mock.group : (mock.host ?? "Any server");
    return (
      <tr
        key={mock.id}
        onClick={(e) => { if (!(e.target as HTMLElement).closest("button, input, label")) open({ mock }); }}
        className={clsx("group h-10 cursor-default border-b border-line", picked.has(mock.id) ? "bg-accent/10" : "hover:bg-surface-2/50")}
      >
        <td className="pl-4"><Checkbox aria-label={`Select ${name}`} checked={picked.has(mock.id)} onChange={(e) => pick([mock.id], e.target.checked)} /></td>
        <td className="pr-3">
          <button type="button" onClick={() => open({ mock })} title={name} className={clsx("focus-ring block w-full truncate rounded-[6px] text-left font-mono", dim || "text-txt")}>
            <span className="inline-block w-14 text-muted">{mock.method}</span>{joinPath(mock)}
            {mock.body_contains && <span className="ml-2 text-muted">{mock.body_contains}</span>}
          </button>
        </td>
        <td className={clsx("truncate pr-3", dim)}>{describeMock(mock)}</td>
        <td className={clsx("truncate pr-3 text-muted", MEDIUM)} title={devicesOf(mock)}>{mock.devices.length > 1 ? `${mock.devices.length} devices` : devicesOf(mock)}</td>
        <td className={clsx("truncate pr-3 text-muted", WIDE)} title={second ?? undefined}>{second ?? "–"}</td>
        <td className={clsx("pr-3 text-right tabular-nums text-muted", WIDE)}>
          <span className="inline-flex items-center justify-end gap-1">
            {canRepeat(mock) && (
              <Button size="icon" variant="ghost" aria-label={`Start ${name} again`} title="Start again. The next request gets the first answer" disabled={busy} onClick={() => enable.mutate({ ids: [mock.id], enabled: true })}>
                <RotateCcw size={13} />
              </Button>
            )}
            {mock.hits > 0 ? mock.hits : "–"}
          </span>
        </td>
        <td><Toggle checked={mock.enabled} disabled={busy} label={`Mock ${name}`} onChange={(enabled) => enable.mutate({ ids: [mock.id], enabled })} /></td>
        <td className="pr-3">
          <span className="flex justify-end">
            <Button size="icon" aria-label={`Edit ${name}`} title="Edit" onClick={() => open({ mock })}><Pencil size={14} /></Button>
            <Button size="icon" aria-label={`Duplicate ${name}`} title="Duplicate" onClick={() => open({ mock, copy: true })}><Copy size={14} /></Button>
            <Button size="icon" aria-label={`Delete ${name}`} title="Delete" className="hover:text-danger!" onClick={() => setRemoving([mock.id])}><Trash2 size={14} /></Button>
          </span>
        </td>
      </tr>
    );
  }

  if (query.isPending) return <div role="status" className="p-5 text-[12px] text-muted">Loading…</div>;
  if (query.isError) return <div className="p-5"><ErrorBox message={qError(query.error) ?? "Could not read the mocks."} /></div>;
  if (mocks.length === 0) {
    return (
      <section aria-label="Mocks" className="panel flex h-full text-[12px]">
        <div className="m-auto flex max-w-[400px] flex-col items-center gap-4 px-6 pb-16 text-center">
          <span className="grid h-12 w-12 place-items-center rounded-full bg-surface-2 text-accent"><Replace size={22} aria-hidden="true" /></span>
          <div>
            <h2 className="text-[15px] font-semibold text-txt">Change what your app gets</h2>
            <p className="mt-1.5 text-[13px] leading-relaxed text-muted">Open any request your app made and press Mock. Beholder answers that one, and everything else keeps using the real server.</p>
          </div>
          <div className="flex gap-2">
            <Button variant="primary" icon={ArrowLeftRight} onClick={() => useTraffic.getState().setActiveView("requests")}>Choose a request</Button>
            <Button icon={Plus} onClick={() => open({})}>Write one by hand</Button>
          </div>
        </div>
      </section>
    );
  }

  const doomed = mocks.filter((m) => removing?.includes(m.id));
  return (
    <section aria-label="Mocks" className="panel @container/mocks flex h-full flex-col text-[12px]">
      <header className="flex shrink-0 items-center gap-2 border-b border-line px-4 py-2.5">
        <h2 className="text-[13px] font-semibold text-txt">Mocks</h2>
        <p className="min-w-0 flex-1 truncate text-muted">{on.length === 0 ? "All off. Your app uses the real server." : `${on.length} of ${mocks.length} on. Everything else uses the real server.`}</p>
        <div className="w-48 shrink"><Input type="search" aria-label="Search mocks" placeholder="Search" value={search} onChange={(e) => setSearch(e.target.value)} /></div>
        {on.length > 0 && <Button icon={PowerOff} className="shrink-0 whitespace-nowrap" disabled={busy} onClick={() => enable.mutate({ ids: on.map((m) => m.id), enabled: false })}>Turn all off</Button>}
        <Button variant="primary" icon={Plus} className="shrink-0 whitespace-nowrap" onClick={() => open({})}>New mock</Button>
      </header>

      <div className="flex shrink-0 flex-wrap items-center gap-x-4 gap-y-2 border-b border-line px-4 py-2">
        <SegmentedControl ariaLabel="Arrange mocks" options={VIEWS} value={by} onChange={(value) => { setBy(value); localStorage.setItem(BY_KEY, value); }} />
        <div className="flex flex-wrap gap-1.5">
          {filters.map((f) => <Chip key={f.id} count={f.count} selected={f.id === filter?.id} onClick={() => setFilterId(f.id === filter?.id ? null : f.id)}>{f.label}</Chip>)}
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-auto">
        <table className="w-full table-fixed border-collapse [&_:is(td,th)>*]:align-middle">
          <thead className="sticky top-0 z-10 bg-surface text-left text-[11px] text-muted shadow-[inset_0_-1px_0_var(--line)]">
            <tr className="h-9 *:font-normal">
              <th className="w-11 pl-4"><PickAll label="Select all" ids={shown.map((m) => m.id)} picked={picked} onPick={pick} /></th>
              <th>Request</th>
              <th className="w-[190px]">Your app gets</th>
              <th className={clsx("w-[150px]", MEDIUM)}>Devices</th>
              <th className={clsx("w-[170px]", WIDE)}>{by === "service" ? "Group" : "Service"}</th>
              <th className={clsx("w-[84px] pr-3 text-right", WIDE)}>Used</th>
              <th className="w-[52px]">On</th>
              <th className="w-[100px]"><span className="sr-only">Actions</span></th>
            </tr>
          </thead>
          {sections.map(({ key, label, mocks: list }) => {
            const id = `${by}:${key}`;
            const isOpen = by === "none" || !closed.has(id);
            const active = list.filter((m) => m.enabled).length;
            const ids = list.map((m) => m.id);
            return (
              <tbody key={id}>
                {by !== "none" && (
                  <tr className="h-9 border-b border-line bg-surface-2/60">
                    <td className="pl-4"><PickAll label={`Select ${label}`} ids={ids} picked={picked} onPick={pick} /></td>
                    <td colSpan={2}>
                      <button type="button" aria-expanded={isOpen} onClick={() => toggleSection(id)} className="focus-ring flex max-w-full items-center gap-2 rounded-[6px] text-left">
                        {isOpen ? <ChevronDown size={14} className="shrink-0 text-muted" /> : <ChevronRight size={14} className="shrink-0 text-muted" />}
                        <span className="truncate font-medium text-txt">{label}</span>
                        <span className="shrink-0 tabular-nums text-muted">{active === 0 ? `${list.length}, all off` : `${active} of ${list.length} on`}</span>
                      </button>
                    </td>
                    <td className={MEDIUM} />
                    <td className={WIDE} />
                    <td className={WIDE} />
                    <td>
                      {by === "group" && key !== "" && (
                        <Toggle checked={active === list.length} disabled={busy} label={`Group ${label}`} onChange={(enabled) => enable.mutate({ ids, enabled })} />
                      )}
                    </td>
                    <td />
                  </tr>
                )}
                {isOpen && list.map(row)}
              </tbody>
            );
          })}
        </table>
        {shown.length === 0 && <p className="p-5 text-muted">No mock matches.</p>}
      </div>

      {(removing || picked.size > 0) && (
        <footer className="flex min-h-12 shrink-0 flex-wrap items-center gap-2 border-t border-line px-4 py-2">
          {removing ? (
            <div role="alertdialog" aria-label="Delete mocks" className="flex w-full min-w-0 items-center gap-2">
              <span className="min-w-0 flex-1 truncate text-txt">
                {doomed.length === 1 ? <>Delete this mock? <span className="ml-2 font-mono">{doomed[0].method} {joinPath(doomed[0])}</span> <span className="ml-2 text-muted">{describeMock(doomed[0])}</span></> : `Delete ${doomed.length} mocks?`}
              </span>
              <Button autoFocus onClick={() => setRemoving(null)}>Keep</Button>
              <Button variant="danger" icon={Trash2} disabled={busy} onClick={() => remove.mutate({ ids: removing }, { onSettled: () => setRemoving(null) })}>Delete</Button>
            </div>
          ) : moving !== null ? (
            <form className="flex w-full items-center gap-2" onSubmit={(e) => { e.preventDefault(); move(); }}>
              <div className="w-64"><Input autoFocus aria-label="Group name" list="mock-group-names" maxLength={60} placeholder="Group name. Empty for none" value={moving} onChange={(e) => setMoving(e.target.value)} /></div>
              <datalist id="mock-group-names">{groups.map((name) => <option key={name} value={name} />)}</datalist>
              <Button type="submit" variant="primary" disabled={busy}>Move {picked.size}</Button>
              <Button onClick={() => setMoving(null)}>Cancel</Button>
            </form>
          ) : (
            <>
              <span className="mr-2 tabular-nums text-txt">{picked.size} selected</span>
              <Button disabled={busy} onClick={() => enable.mutate({ ids: [...picked], enabled: true })}>Turn on</Button>
              <Button disabled={busy} onClick={() => enable.mutate({ ids: [...picked], enabled: false })}>Turn off</Button>
              <Button icon={FolderInput} onClick={() => setMoving("")}>Move to group</Button>
              <Button variant="danger" icon={Trash2} onClick={() => setRemoving([...picked])}>Delete</Button>
              <span className="flex-1" />
              <Button size="icon" aria-label="Clear selection" title="Clear selection" onClick={clear}><X size={14} /></Button>
            </>
          )}
        </footer>
      )}
    </section>
  );
}
