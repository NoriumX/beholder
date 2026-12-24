import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, Check, ChevronDown, CircleStop, Ellipsis, FlaskConical, FolderOpen, Layers, Play, Save, Trash2, Wand2, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { Menu } from "../../components/ui/Menu";
import { EmptyState } from "../../components/ui/primitives";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { toast } from "../../components/ui/toast";
import { qError } from "../../lib/query";
import { invoke, isTauri } from "../../lib/tauri";
import { labBusy, labQueryKey, useLab, useLabCommand, useRunColumns, useStopLab } from "../../queries/lab";
import { useTraffic } from "../../store/traffic";
import {
  columnsOf, columnTitle, environmentHint, fileName, isProblem, joined, mainCell, profileHint, planTitle, progress, rowsOf, runTests, samePick, savedPick, suiteChoices, suiteItems, suiteTitle,
  validPick, withTests, type Picked, type Row,
} from "./combos";
import { environmentTitle, titleOf } from "./environment";
import { LabDetail } from "./LabDetail";
import { LabCanvas, LabLive } from "./LabDevices";
import { EnvironmentEditor, ProfileEditor } from "./LabEditor";
import { LabList } from "./LabList";
import { LabPicker } from "./LabPicker";
import { LabSetup } from "./LabSetup";
import { LabView } from "./LabView";
import { PreviewCanvas } from "./PreviewCanvas";
import type { Proposal } from "./proposals";
import { useLabCanvas } from "./restoreState";
import { RestoreCanvas } from "./RestoreCanvas";
import { resolveApk, useRemoteBuilds } from "./RunSettings";
import { useLabSession, useLabSetup } from "./setupStore";
import { when } from "./summary";
import type { Lab, LabColumn } from "./types";

const PICK_KEY = "beholder.lab.pick";

function remembered(dir: string): Picked | null {
  try {
    const saved = JSON.parse(localStorage.getItem(PICK_KEY) ?? "null");
    return saved?.dir === dir && [saved.tests, saved.environments, saved.profiles].every(Array.isArray) ? saved : null;
  } catch {
    return null;
  }
}

function firstPick(lab: Lab): Picked {
  const saved = remembered(lab.dir);
  if (saved) return saved;
  const chosen = useLabSession.getState().environment;
  const environment = lab.environments?.find((e) => e.file === chosen) ?? lab.environments?.[0];
  const pick = withTests(lab, { tests: [], environments: [], profiles: [] }, suiteChoices(lab).slice(0, 1));
  return pick.environments.length ? pick : { ...pick, environments: environment ? [environment.file] : [] };
}

const fail = (fallback: string) => (e: unknown) => toast(qError(e) ?? fallback, "danger");
const few = (titles: string[], noun: string) => (titles.length > 2 ? `${titles.length} ${noun}` : joined(titles));

export function LabHome() {
  const lab = useLab(true);
  const library = useLabSession((s) => s.library);
  const showLibrary = useLabSession((s) => s.showLibrary);
  const { open, tool } = useLabCanvas();
  if (open) return tool === "preview" ? <PreviewCanvas /> : <RestoreCanvas />;
  if (!lab.data) return <LabView />;
  if (!library) return <LabScreen key={lab.data.dir} lab={lab.data} />;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex shrink-0 items-center justify-between gap-2 pb-2">
        <Button icon={ArrowLeft} onClick={() => showLibrary(false)}>Back to Lab</Button>
        {lab.data.queue && !lab.data.queue.done && <StopButton lab={lab.data} label="Stop all" />}
      </div>
      <div className="min-h-0 flex-1"><LabView /></div>
    </div>
  );
}

function StopButton({ lab, label = "Stop" }: { lab: Lab; label?: string }) {
  const stop = useStopLab();
  const stopping = Boolean(lab.queue?.stopped && !lab.queue.done);
  return (
    <Button icon={CircleStop} disabled={stop.isPending || stopping} onClick={() => stop.mutate({}, { onError: fail("Could not stop the tests") })}>
      {stopping ? "Stopping" : label}
    </Button>
  );
}

function useStart(lab: Lab, columns: LabColumn[]) {
  const run = useRunColumns();
  const builds = useRemoteBuilds();
  const [downloading, setDownloading] = useState(false);
  async function start(tests: string[]) {
    try {
      const apks = new Map<string, string>();
      for (const file of new Set(columns.map((c) => c.environment))) {
        const apk = lab.environments?.find((e) => e.file === file)?.apk;
        if (!apk || !/^https?:\/\//.test(apk)) continue;
        setDownloading(true);
        const local = await resolveApk(apk, builds);
        if (local) apks.set(file, local);
      }
      await run.mutateAsync({ tests, columns: columns.map((c) => ({ ...c, apk: apks.get(c.environment) })) });
      return true;
    } catch (e) {
      fail("Could not start the tests")(e);
      return false;
    } finally {
      setDownloading(false);
    }
  }
  return { start, downloading, pending: run.isPending || downloading };
}

function QueueProblems({ lab }: { lab: Lab }) {
  const [hidden, setHidden] = useState(0);
  const { queue } = lab;
  if (!queue || hidden === queue.startedAt) return null;
  const errors = [...(queue.error ? [queue.error] : []), ...queue.columns.flatMap((c) => (c.error ? [`${columnTitle(lab, c)}: ${c.error}`] : []))];
  if (!errors.length) return null;
  return (
    <div role="alert" className="flex shrink-0 items-start gap-2 border-b border-line bg-danger/10 py-2 pl-4 pr-2 text-danger">
      <div className="min-w-0 flex-1 select-text whitespace-pre-wrap break-words py-1">{errors.map((error) => <p key={error}>{error}</p>)}</div>
      <Button size="icon" icon={X} aria-label="Dismiss" title="Dismiss" onClick={() => setHidden(queue.startedAt)} />
    </div>
  );
}

function SavedMenu({ lab, pick, onPick, onSave }: { lab: Lab; pick: Picked; onPick: (pick: Picked) => void; onSave: () => void }) {
  const remove = useLabCommand<{ kind: string; file: string }>("lab_delete_file");
  const [chosen, setChosen] = useState("");
  const plans = (lab.plans ?? []).map((p) => ({ file: p.file, ...savedPick(lab, p) }));
  const same = plans.filter((p) => samePick(p.pick, pick));
  const saved = same.find((p) => p.file === chosen) ?? same.find((p) => !p.gone.length);
  const name = saved && planTitle(saved.file);
  return (
    <Menu width={230} onClose={() => {}}
      items={[
        ...plans.map((p) => ({
          key: p.file, label: p.gone.length ? `${planTitle(p.file)}, incomplete` : planTitle(p.file), icon: p === saved ? Check : FlaskConical,
          onSelect: () => {
            setChosen(p.file);
            onPick(p.pick);
            if (p.gone.length) toast(`${joined(p.gone)} no longer exists. Check the line before you run it.`, "danger");
          },
        })),
        saved
          ? { key: "delete", label: `Delete ${name}`, icon: Trash2, danger: true, onSelect: () => remove.mutate({ kind: "plans", file: saved.file }, { onSuccess: () => toast(`${name} deleted`), onError: fail("Could not delete it") }) }
          : { key: "save", label: "Save this one", icon: Save, disabled: !pick.tests.length || !pick.environments.length, onSelect: onSave },
      ]}
      trigger={(t) => <Button {...t} className="max-w-[180px] whitespace-nowrap"><span className="truncate">{name ?? "Saved"}</span><ChevronDown size={12} className="shrink-0" /></Button>} />
  );
}

function SaveForm({ pick, onClose }: { pick: Picked; onClose: () => void }) {
  const [name, setName] = useState("");
  const save = useLabCommand<{ kind: string; file: string; value: Picked; create: boolean }, string>("lab_save_file");
  const file = fileName(name);
  return (
    <form className="flex min-h-12 shrink-0 items-center gap-2 border-t border-line px-4 py-2" onSubmit={(e) => {
      e.preventDefault();
      if (file) save.mutate({ kind: "plans", file, value: pick, create: true }, { onSuccess: onClose, onError: fail("Could not save it") });
    }}>
      <div className="w-64"><Input autoFocus aria-label="Name" maxLength={60} placeholder="Name, like Before a release" value={name} onChange={(e) => setName(e.target.value)} /></div>
      <Button type="submit" variant="primary" disabled={!file || save.isPending}>Save</Button>
      <Button onClick={onClose}>Cancel</Button>
    </form>
  );
}

function MoreMenu({ lab }: { lab: Lab }) {
  const showLibrary = useLabSession((s) => s.showLibrary);
  const showSetup = useLabSetup((s) => s.show);
  const open = useLabCommand<{ path: string }>("lab_open");
  const proposals = useQuery({
    queryKey: [...labQueryKey, "proposals", lab.dir],
    queryFn: () => invoke<Proposal[]>("lab_proposals", { dir: lab.dir }),
    enabled: isTauri,
    retry: false,
  }).data?.length;
  return (
    <>
      {proposals ? <Button onClick={() => showLibrary(true)}>{proposals} to review</Button> : null}
      <Menu width={220} onClose={() => {}}
        items={[
          { key: "library", label: "Library", icon: Layers, onSelect: () => showLibrary(true) },
          { key: "folder", label: "Show the Lab folder", icon: FolderOpen, onSelect: () => open.mutate({ path: "" }, { onError: fail("Could not open the folder") }) },
          { key: "setup", label: "Set up Lab", icon: Wand2, onSelect: showSetup },
        ]}
        trigger={(t) => <Button {...t} size="icon" icon={Ellipsis} aria-label="More" title="More" />} />
    </>
  );
}

function lastRun(rows: Row[]): string {
  const runs = rows.flatMap((r) => r.cells.flatMap((c) => (c.run ? [c.run.startedAt] : [])));
  return runs.length ? `Last run ${when(Math.max(...runs))}` : "Not run yet";
}

type Show = "all" | "failed" | "passed";
const modes = [{ value: "list", label: "List" }, { value: "canvas", label: "Canvas" }] as const;

function LabScreen({ lab }: { lab: Lab }) {
  const [stored, setStored] = useState<Picked>(() => firstPick(lab));
  const [open, setOpen] = useState<{ id: string; column?: LabColumn } | null>(null);
  const [show, setShow] = useState<Show>("all");
  const [search, setSearch] = useState("");
  const [naming, setNaming] = useState(false);
  const [editing, setEditing] = useState<{ kind: "environment" | "profile"; file?: string } | null>(null);
  const { mode, show: changeMode } = useLabSession();
  const pick = useMemo(() => validPick(lab, stored), [lab, stored]);
  const columns = useMemo(() => columnsOf(pick), [pick]);
  const groups = useMemo(() => pick.tests.map((file) => ({ file, title: suiteTitle(file), rows: rowsOf(lab, suiteItems(lab, file), columns) })), [lab, pick, columns]);
  const rows = useMemo(() => [...new Map(groups.flatMap((g) => g.rows).map((r) => [r.id, r])).values()], [groups]);
  const { start, downloading, pending } = useStart(lab, columns);
  const busy = labBusy(lab);
  const live = progress(lab);
  const wasBusy = useRef(busy);

  useEffect(() => {
    try {
      localStorage.setItem(PICK_KEY, JSON.stringify({ dir: lab.dir, ...stored }));
    } catch {
      return;
    }
  }, [lab.dir, stored]);
  useEffect(() => {
    if (wasBusy.current && !busy && mode === "list") setOpen((current) => current ?? (rows.filter((r) => isProblem(r.state)).map((r) => ({ id: r.id }))[0] ?? null));
    wasBusy.current = busy;
  }, [busy, rows, mode]);

  const count = (test: (row: Row) => boolean) => rows.filter(test).length;
  const term = search.trim().toLowerCase();
  const visible = (row: Row) => (show === "all" || (show === "failed" ? isProblem(row.state) : row.state === "passed")) && `${row.title} ${row.id}`.toLowerCase().includes(term);
  const detail = open && rows.find((r) => r.id === open.id);
  const run = async (tests: string[]) => {
    if (!(await start(tests))) return;
    setOpen(null);
    setShow("all");
  };
  const saved = (kind: "environments" | "profiles", file: string) => {
    setStored((current) => (editing?.file ? current : { ...current, [kind]: [...current[kind], file] }));
    setEditing(null);
  };
  const bar = (text: string, controls: ReactNode, filters?: ReactNode) => (
    <div className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 border-b border-line px-4 py-2">
      {live ? (
        <span role="progressbar" aria-label="Tests done" aria-valuemin={0} aria-valuemax={live.total} aria-valuenow={live.done} className="h-1.5 w-56 overflow-hidden rounded-full bg-surface-2">
          <span className="block h-full rounded-full bg-accent transition-[width] duration-500" style={{ width: `${Math.max(3, (live.done / Math.max(1, live.total)) * 100)}%` }} />
        </span>
      ) : filters}
      <p aria-live="polite" className="min-w-0 flex-1 truncate tabular-nums text-muted">{live ? `${live.done} of ${live.total} done` : text}</p>
      {controls}
      <SegmentedControl ariaLabel="View" options={modes} value={mode} onChange={changeMode} />
    </div>
  );
  const word = (text: string) => <span className="shrink-0 text-[13px] text-muted">{text}</span>;
  const empty = !pick.tests.length ? "Choose what to test" : !pick.environments.length ? "Choose an environment" : !rows.length ? "These tests are empty" : null;

  return (
    <div className="flex h-full min-h-0 gap-2">
      <section aria-label="Lab" className="panel @container/lab flex min-w-0 flex-1 flex-col text-[12px]">
        <header className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-4 py-2.5">
          <h2 className="sr-only">Lab</h2>
          {word("Test")}
          <LabPicker label="What do you want to test?" empty="Choose tests" summary={few(pick.tests.map(suiteTitle), "suites")} disabled={busy} picked={pick.tests}
            choices={suiteChoices(lab).map((file) => {
              const made = lab.suites?.find((s) => s.file === file)?.environment;
              const total = suiteItems(lab, file).length;
              return { id: file, title: suiteTitle(file), hint: `${total} ${total === 1 ? "test" : "tests"}${made ? `, made for ${titleOf(lab, made)}` : ""}` };
            })}
            onChange={(tests) => setStored(withTests(lab, pick, tests))}
            newLabel="New test from the screen map" onNew={() => useTraffic.getState().setActiveView("screenmap")} />
          {word("on")}
          <LabPicker label="Which app and server?" empty="Choose an environment" summary={few(pick.environments.map((file) => titleOf(lab, file)), "environments")} disabled={busy} picked={pick.environments}
            choices={(lab.environments ?? []).map((e) => ({ id: e.file, title: environmentTitle(e), hint: environmentHint(e) }))}
            onChange={(environments) => setStored({ ...pick, environments })}
            onEdit={(file) => setEditing({ kind: "environment", file })} newLabel="New environment" onNew={() => setEditing({ kind: "environment" })} />
          {word("as")}
          <LabPicker label="Who is using the app?" empty="Default profile" summary={few(pick.profiles.map((file) => titleOf(lab, file)), "profiles") || "Default profile"} disabled={busy} picked={pick.profiles}
            choices={(lab.profiles ?? []).map((p) => ({ id: p.file, title: environmentTitle(p), hint: profileHint(p) }))}
            onChange={(profiles) => setStored({ ...pick, profiles })}
            onEdit={(file) => setEditing({ kind: "profile", file })} newLabel="New profile" onNew={() => setEditing({ kind: "profile" })} />
          <div className="ml-auto flex shrink-0 items-center gap-2">
            <MoreMenu lab={lab} />
            {!busy && <SavedMenu lab={lab} pick={pick} onPick={setStored} onSave={() => setNaming(true)} />}
            {busy ? (
              <StopButton lab={lab} />
            ) : (
              <Button variant="primary" icon={Play} className="whitespace-nowrap" disabled={Boolean(empty) || pending} title={columns.length > 1 ? "Each test runs once in every column" : undefined}
                onClick={() => run(runTests(lab, pick.tests))}>
                {downloading ? "Downloading the app" : `Run ${rows.length} ${rows.length === 1 ? "test" : "tests"}`}
              </Button>
            )}
          </div>
        </header>
        <QueueProblems lab={lab} />
        {empty && mode === "list" ? (
          <EmptyState icon={<FlaskConical size={18} />} title={empty} hint="Complete the line above, then press Run" />
        ) : mode === "canvas" ? (
          <LabCanvas lab={lab} rows={rows} columns={columns} open={open} bar={bar} onOpen={(id, column) => setOpen(id ? { id, column } : null)} />
        ) : (
          <>
            {bar(
              lastRun(rows),
              <div className="w-40 shrink"><Input type="search" aria-label="Search tests" placeholder="Search" value={search} onChange={(e) => setSearch(e.target.value)} /></div>,
              <SegmentedControl ariaLabel="Show" value={show} onChange={setShow} options={[
                { value: "all", label: `All ${rows.length}` }, { value: "failed", label: `Failed ${count((r) => isProblem(r.state))}` }, { value: "passed", label: `Passed ${count((r) => r.state === "passed")}` },
              ]} />,
            )}
            <LabList lab={lab} groups={groups.map((g) => ({ ...g, shown: g.rows.filter(visible) }))} columns={columns} open={detail ? detail.id : null} onOpen={(id, column) => setOpen({ id, column })} />
          </>
        )}
        {naming && <SaveForm pick={pick} onClose={() => setNaming(false)} />}
      </section>
      {detail && <LabDetail key={`${detail.id}|${open?.column ? columnTitle(lab, open.column) : ""}|${mainCell(detail)?.run?.startedAt}`} lab={lab} row={detail} column={open?.column} busy={busy || pending} onClose={() => setOpen(null)} onRun={() => run([detail.id])} />}
      {!detail && busy && mode === "list" && <LabLive lab={lab} rows={rows} columns={columns} />}
      {editing?.kind === "environment" && (
        <EnvironmentEditor lab={lab} before={lab.environments?.find((e) => e.file === editing.file)} base={lab.environments?.find((e) => e.file === pick.environments[0]) ?? lab.environments?.[0]}
          onClose={() => setEditing(null)} onSaved={(file) => saved("environments", file)} />
      )}
      {editing?.kind === "profile" && (
        <ProfileEditor lab={lab} before={lab.profiles?.find((p) => p.file === editing.file)} onClose={() => setEditing(null)} onSaved={(file) => saved("profiles", file)} />
      )}
      <LabSetup />
    </div>
  );
}
