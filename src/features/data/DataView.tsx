import { useState } from "react";
import clsx from "clsx";
import { CircleStop, FlaskConical, Plus, Smartphone, Trash2 } from "lucide-react";
import { qError } from "../../lib/query";
import { useTraffic } from "../../store/traffic";
import { useDataAction, useDataFolder, useDataInUse } from "../../queries/data";
import { useRouteFiles } from "../../queries/routes";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Input } from "../../components/ui/Input";
import { Modal } from "../../components/ui/Modal";
import { Badge } from "../../components/ui/primitives";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { ConfirmDialog } from "../lab/LabDialogs";
import { useRoutes } from "../routes/store";
import { AnswerPanel } from "./AnswerPanel";
import { BASE, groupStates, joinPath, rowsOf, summaryOf, type Row } from "./answers";
import { HostsForm, NewAnswerDialog, NewStateDialog } from "./DataDialogs";
import { draftKey, useDataView } from "./store";
import type { DataFolder, DataInUse, UnknownRequest } from "./types";

function plural(count: number, word: string): string {
  return `${count} ${word}${count === 1 ? "" : "s"}`;
}

function Start({ children, title, text }: { children: React.ReactNode; title: string; text: string }) {
  return (
    <section aria-label="Data" className="panel h-full overflow-y-auto">
      <div className="mx-auto flex max-w-[520px] flex-col gap-4 px-6 py-16">
        <div>
          <h2 className="text-[15px] font-semibold text-txt">{title}</h2>
          <p className="mt-1.5 text-[13px] leading-relaxed text-muted">{text}</p>
        </div>
        {children}
      </div>
    </section>
  );
}

function StateButton({ title, meta, active, inUse, onClick }: { title: string; meta: string; active: boolean; inUse: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-current={active ? "true" : undefined}
      onClick={onClick}
      className={clsx(
        "focus-ring flex min-h-8 w-full items-center gap-2 rounded-[8px] px-2 py-1.5 text-left text-[12px]",
        active ? "bg-accent/16 text-txt" : "text-txt hover:bg-surface-2",
      )}
    >
      <span className="min-w-0 flex-1 break-words">{title}</span>
      {inUse ? <Badge tone="accent">In use</Badge> : <span className="shrink-0 text-[11px] text-muted">{meta}</span>}
    </button>
  );
}

function StateList({ folder, inUse, onNew }: { folder: DataFolder; inUse: DataInUse | null; onNew: () => void }) {
  const [search, setSearch] = useState("");
  const selected = useDataView((s) => s.state);
  const openState = useDataView((s) => s.openState);
  const groups = groupStates(folder.states, folder.base, search);
  return (
    <nav aria-label="States" className="panel flex w-[212px] shrink-0 flex-col xl:w-[256px]">
      <div className="flex shrink-0 flex-col gap-2 p-3">
        <div className="flex items-center justify-between">
          <h2 className="text-[13px] font-semibold text-txt">Data</h2>
          <Button icon={Plus} onClick={onNew}>New state</Button>
        </div>
        <Input type="search" aria-label="Search states and paths" placeholder="Search states and paths" value={search} onChange={(e) => setSearch(e.target.value)} />
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-2 pb-3">
        <StateButton title="Base" meta={plural(folder.base.length, "answer")} active={selected === null} inUse={inUse?.name === BASE} onClick={() => openState(null)} />
        {groups.map(({ group, states }) => (
          <section key={group} aria-label={group} className="flex flex-col gap-0.5">
            <h3 className="px-2 py-1 text-[11px] font-medium text-muted">{group}</h3>
            {states.map((s) => (
              <StateButton key={s.name} title={s.title} meta={plural(s.changes.length, "change")} active={selected === s.name} inUse={inUse?.name === s.name} onClick={() => openState(s.name)} />
            ))}
          </section>
        ))}
        {folder.states.length === 0 && <p className="px-2 text-[12px] text-muted">No states yet. Create one to see your app with no orders, with an error or without connection.</p>}
        {folder.states.length > 0 && groups.length === 0 && <p className="px-2 text-[12px] text-muted">No state matches your search.</p>}
      </div>
    </nav>
  );
}

function AnswerRow({ row, state, active, unused, onClick }: { row: Row; state: string | null; active: boolean; unused: boolean; onClick: () => void }) {
  const draft = useDataView((s) => s.drafts[draftKey(state, row.answer.id)]);
  const answer = draft ?? row.answer;
  return (
    <li>
      <button
        type="button"
        aria-pressed={active}
        onClick={onClick}
        className={clsx("focus-ring grid w-full grid-cols-[48px_minmax(0,1fr)_auto] items-center gap-3 rounded-[8px] px-3 py-2 text-left text-[12px]", active ? "bg-surface-2" : "hover:bg-surface-2/60")}
      >
        <span className="font-mono text-[11px] font-semibold text-muted">{answer.method}</span>
        <span className="min-w-0">
          <span className="block break-words font-mono text-txt">{joinPath(answer)}</span>
          <span className={clsx("mt-0.5 block break-words", row.changed ? "text-txt" : "text-muted")}>{summaryOf(answer, state === null ? null : row.base)}</span>
        </span>
        <span className="flex flex-col items-end gap-1">
          {draft ? <Badge tone="warn">Not saved</Badge> : state !== null && <Badge tone={row.changed ? "accent" : "muted"}>{row.changed ? "Changed" : "From base"}</Badge>}
          {unused && <span className="text-[11px] text-muted">Not requested yet</span>}
        </span>
      </button>
    </li>
  );
}

function Unknown({ requests, onAdd }: { requests: UnknownRequest[]; onAdd: (request: UnknownRequest) => void }) {
  return (
    <section aria-label="Requests without an answer" className="mx-4 mb-3 rounded-[10px] bg-warn/10 p-3 text-[12px]">
      <h3 className="font-semibold text-txt">{plural(requests.length, "request")} without an answer</h3>
      <p className="mt-0.5 text-muted">The app got an error for these. Nothing was sent to the real server.</p>
      <ul className="mt-2 flex max-h-44 flex-col gap-1 overflow-y-auto">
        {requests.map((r) => (
          <li key={`${r.method} ${r.host} ${r.path}`} className="flex items-center gap-2">
            <span className="min-w-0 flex-1">
              <span className="block break-words font-mono text-txt">{r.method === "CONNECT" ? r.host : `${r.method} ${r.path}`}</span>
              {r.method === "CONNECT" && <span className="block text-muted">Beholder cannot read this server. Check it in Hosts.</span>}
            </span>
            {r.method !== "CONNECT" && <Button icon={Plus} onClick={() => onAdd(r)}>Add answer</Button>}
          </li>
        ))}
      </ul>
    </section>
  );
}

function LocalServices() {
  const files = useRouteFiles().data ?? [];
  const enabled = useRoutes((s) => s.enabled);
  const routes = files.flatMap((f) => f.routes).filter((r) => enabled.includes(r.key));
  return (
    <div className="px-4 pb-4 text-[12px]">
      <h3 className="font-semibold text-txt">Local services</h3>
      <p className="mt-0.5 text-muted">A request with no answer here goes to your local service when its route is on.</p>
      <ul className="mt-2 flex flex-col">
        {routes.map((r) => (
          <li key={r.key} className="flex items-baseline gap-3 py-1.5">
            <span className="min-w-0 flex-1 break-words font-mono text-txt">{r.path_prefix}</span>
            <span className="min-w-0 break-words font-mono text-muted">{r.target}</span>
          </li>
        ))}
      </ul>
      {routes.length === 0 && <p className="mt-2 text-txt">No route is on.</p>}
      <Button className="mt-3" onClick={() => useTraffic.getState().setActiveView("routes")}>Open Routes</Button>
    </div>
  );
}

type Tab = "all" | "changed" | "local";
type Dialog = { kind: "state" } | { kind: "answer"; from: UnknownRequest | null } | { kind: "hosts" } | { kind: "delete" };

export function DataView() {
  const query = useDataFolder();
  const live = useDataInUse(true);
  const captureOn = useTraffic((s) => s.captureOn);
  const { state: selected, answer: picked, openState, openAnswer } = useDataView();
  const [tab, setTab] = useState<Tab>("all");
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const use = useDataAction("data_use");
  const stop = useDataAction("data_stop");
  const deleteState = useDataAction("data_delete_state");

  const folder = query.data;
  if (!folder) {
    if (!query.isError) return <div role="status" className="p-5 text-[12px] text-muted">Loading…</div>;
    return <div className="p-4"><ErrorBox message={qError(query.error) ?? "Could not read the data."} /></div>;
  }
  if (folder.dir === null) {
    return (
      <Start title="Choose a Lab folder" text="The data your app receives lives in files next to your tests, so it changes together with them.">
        <Button variant="primary" icon={FlaskConical} className="self-start" onClick={() => useTraffic.getState().setActiveView("lab")}>Open Lab</Button>
      </Start>
    );
  }
  if (!folder.exists) {
    return (
      <Start title="Decide what your app receives" text="Beholder answers in place of your servers, so a test always finds the same clients, orders and prices. Name the servers to answer for. Everything else keeps working as before.">
        <HostsForm hosts={[]} submitLabel="Create the base" />
      </Start>
    );
  }

  const inUse = captureOn ? (live.data ?? null) : null;
  const state = folder.states.find((s) => s.name === selected) ?? null;
  const name = state?.name ?? null;
  const here = inUse?.name === (name ?? BASE);
  const rows = rowsOf(folder, state);
  const shown = tab === "changed" && state ? rows.filter((r) => r.changed) : rows;
  const row = rows.find((r) => r.answer.id === picked) ?? rows.find((r) => r.changed) ?? shown[0] ?? null;
  const baseBroken = folder.problems.some((p) => p.file === "data/base.toml");
  const close = () => setDialog(null);

  return (
    <div className="flex h-full min-h-0 gap-2">
      <StateList folder={folder} inUse={inUse} onNew={() => setDialog({ kind: "state" })} />
      <section aria-label={state?.title ?? "Base"} className="panel flex min-w-0 flex-1 flex-col overflow-y-auto">
        <header className="flex flex-wrap items-start gap-3 px-4 pb-3 pt-4">
          <div className="min-w-[180px] flex-1">
            <h2 className="break-words text-[17px] font-semibold leading-snug text-txt">{state?.title ?? "Base"}</h2>
            <p className="mt-1 text-[12px] text-muted">
              {state ? state.about || "Everything not changed here comes from the base." : "Your app when everything works. Every state starts from here."}
            </p>
          </div>
          <div className="flex flex-col items-end gap-1">
            {here ? (
              <Button key="stop" icon={CircleStop} disabled={stop.isPending} onClick={() => stop.mutate({})}>Stop using it</Button>
            ) : (
              <Button key="use" variant="primary" icon={Smartphone} disabled={!captureOn || use.isPending || baseBroken} onClick={() => use.mutate({ state: name })}>Use on this phone</Button>
            )}
            <span className="text-[11px] text-muted">
              {!captureOn ? "Start a capture to use it" : here ? `In use on ${inUse?.serial}` : inUse ? "Another state is in use" : "The app uses its real servers"}
            </span>
          </div>
        </header>

        {folder.problems.length > 0 && (
          <div role="alert" className="mx-4 mb-3 flex flex-col gap-2">
            {folder.problems.map((p) => <ErrorBox key={p.file} message={`${p.file}: ${p.error}`} />)}
          </div>
        )}
        {here && inUse?.stale && (
          <div role="status" className="mx-4 mb-3 flex items-center gap-3 rounded-[10px] bg-warn/10 p-3 text-[12px] text-txt">
            <span className="flex-1">The files changed after this phone started using them.</span>
            <Button disabled={use.isPending || baseBroken} onClick={() => use.mutate({ state: name })}>Load again</Button>
          </div>
        )}
        {here && inUse && inUse.unknown.length > 0 && <Unknown requests={inUse.unknown} onAdd={(from) => setDialog({ kind: "answer", from })} />}

        <div className="flex flex-wrap items-center gap-2 border-t border-line px-4 py-2">
          <SegmentedControl<Tab>
            ariaLabel="Answers to show"
            value={tab === "changed" && !state ? "all" : tab}
            onChange={setTab}
            options={[
              { value: "all", label: `All ${rows.length}` },
              ...(state ? [{ value: "changed" as const, label: `Changed ${state.changes.length}` }] : []),
              { value: "local", label: "Local" },
            ]}
          />
          <Button icon={Plus} className="ml-auto" disabled={baseBroken} onClick={() => setDialog({ kind: "answer", from: null })}>Add answer</Button>
        </div>

        {tab === "local" ? (
          <LocalServices />
        ) : (
          <>
            <ul className="flex flex-col px-1 pb-2">
              {shown.map((r) => (
                <AnswerRow
                  key={r.answer.id}
                  row={r}
                  state={name}
                  active={r === row}
                  unused={here && (inUse?.unused.includes(r.answer.id) ?? false)}
                  onClick={() => openAnswer(r.answer.id)}
                />
              ))}
            </ul>
            {shown.length === 0 && !baseBroken && (
              <p className="px-4 pb-4 text-[12px] text-muted">
                {state ? "This state is still equal to the base. Open All and choose the answer you want to change." : "No answers yet. Add one, or use the base on a phone and Beholder lists what your app asks for."}
              </p>
            )}
          </>
        )}
        <footer className="mt-auto flex flex-wrap items-center gap-2 px-4 py-3 text-[12px] text-muted">
          <span className="min-w-0 break-words">Answers for <span className="font-mono text-txt">{folder.hosts.join(", ") || "no server"}</span></span>
          <Button disabled={baseBroken} onClick={() => setDialog({ kind: "hosts" })}>Change</Button>
          {state && (
            <Button variant="danger" icon={Trash2} className="ml-auto" disabled={here} title={here ? "Stop using it first" : undefined} onClick={() => setDialog({ kind: "delete" })}>
              Delete state
            </Button>
          )}
        </footer>
      </section>
      {row && tab !== "local" && <AnswerPanel key={draftKey(name, row.answer.id)} row={row} state={name} />}

      {dialog?.kind === "state" && <NewStateDialog groups={[...new Set(folder.states.map((s) => s.group).filter(Boolean))]} onClose={close} />}
      {dialog?.kind === "answer" && <NewAnswerDialog folder={folder} state={state} from={dialog.from} onClose={close} />}
      {dialog?.kind === "hosts" && (
        <Modal open onClose={close} ariaLabel="Servers to answer for" width={440}>
          <div className="p-4"><HostsForm hosts={folder.hosts} submitLabel="Save" onDone={close} onCancel={close} /></div>
        </Modal>
      )}
      {dialog?.kind === "delete" && state && (
        <ConfirmDialog
          title={`Delete ${state.title}?`}
          message={`This deletes data/states/${state.name}.toml from your Lab folder. Tests that use this state will stop working.`}
          confirmLabel="Delete"
          onClose={close}
          onConfirm={() => deleteState.mutateAsync({ name: state.name }).then(() => { openState(null); close(); }, close)}
        />
      )}
    </div>
  );
}
