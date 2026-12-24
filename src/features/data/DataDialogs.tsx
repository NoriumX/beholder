import { useState } from "react";
import { useDataAction } from "../../queries/data";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { Select } from "../../components/ui/Select";
import { useTraffic } from "../../store/traffic";
import { DialogShell } from "../lab/LabDialogs";
import { answerId, splitPath } from "./answers";
import { useDataView } from "./store";
import type { Answer, DataFolder, DataState, UnknownRequest } from "./types";

const METHODS = ["GET", "POST", "PUT", "PATCH", "DELETE"];

export function NewStateDialog({ groups, onClose }: { groups: string[]; onClose: () => void }) {
  const [title, setTitle] = useState("");
  const [group, setGroup] = useState("");
  const [about, setAbout] = useState("");
  const create = useDataAction<string>("data_create_state");
  const openState = useDataView((s) => s.openState);
  return (
    <DialogShell
      title="New state"
      submitLabel="Create"
      disabled={title.trim() === "" || create.isPending}
      onClose={onClose}
      onSubmit={() => create.mutateAsync({ title, group, about }).then((name) => { openState(name); onClose(); }, () => {})}
    >
      <p className="text-[12px] text-muted">A state starts equal to the base. Then you change only what is different.</p>
      <Input label="Name" autoFocus data-autofocus value={title} onChange={(e) => setTitle(e.target.value)} placeholder="Client with no orders" />
      <Input label="Group (optional)" list="data-groups" value={group} onChange={(e) => setGroup(e.target.value)} placeholder="Orders" />
      <datalist id="data-groups">{groups.map((name) => <option key={name} value={name} />)}</datalist>
      <Input label="What is it for? (optional)" value={about} onChange={(e) => setAbout(e.target.value)} placeholder="The client has never ordered." />
    </DialogShell>
  );
}

export function NewAnswerDialog({
  folder,
  state,
  from,
  onClose,
}: {
  folder: DataFolder;
  state: DataState | null;
  from: UnknownRequest | null;
  onClose: () => void;
}) {
  const [method, setMethod] = useState(from?.method ?? "GET");
  const [path, setPath] = useState(from?.path ?? "");
  const [place, setPlace] = useState<"base" | "state">("base");
  const save = useDataAction("data_save_answer");
  const openState = useDataView((s) => s.openState);
  const target = place === "state" && state ? state.name : null;

  function create() {
    const taken = [...folder.base, ...folder.states.flatMap((s) => s.changes)].map((a) => a.id);
    const parts = splitPath(path);
    const answer: Answer = {
      id: answerId(method, parts.path, taken), method, ...parts,
      host: from && folder.hosts.length > 1 ? from.host : null,
      body_contains: null, status: 200, json: "{}", lost: false, then: [], enabled: true,
    };
    save.mutateAsync({ state: target, answer }).then(() => { openState(target, answer.id); onClose(); }, () => {});
  }

  return (
    <DialogShell title="Add an answer" submitLabel="Add" disabled={!path.startsWith("/") || save.isPending} onClose={onClose} onSubmit={create}>
      <div className="flex gap-2">
        <div className="w-28 shrink-0">
          <Select label="Method" value={method} onChange={(e) => setMethod(e.target.value)}>
            {[...new Set([...METHODS, method])].map((name) => <option key={name}>{name}</option>)}
          </Select>
        </div>
        <Input label="Path" mono data-autofocus value={path} onChange={(e) => setPath(e.target.value)} placeholder="/v1/orders" />
      </div>
      <p className="text-[11px] text-muted">Use * for a part that changes, such as /v1/clients/*. Add ?name=value to answer only that query.</p>
      {state && (
        <SegmentedControl
          ariaLabel="Where to add it"
          className="self-start"
          value={place}
          onChange={setPlace}
          options={[{ value: "base", label: "In every state" }, { value: "state", label: `Only in ${state.title}` }]}
        />
      )}
    </DialogShell>
  );
}

export function HostsForm({ hosts, submitLabel, onDone, onCancel }: { hosts: string[]; submitLabel: string; onDone?: () => void; onCancel?: () => void }) {
  const [text, setText] = useState(hosts.join(", "));
  const save = useDataAction("data_save_hosts");
  const exchanges = useTraffic((s) => s.exchanges);
  const named = text.split(/[\s,]+/).filter(Boolean);
  const seen = [...new Set([...exchanges.values()].map((e) => e.request.host))].filter((host) => !named.includes(host)).slice(0, 6);
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        if (named.length > 0) save.mutateAsync({ hosts: named }).then(() => onDone?.(), () => {});
      }}
    >
      <Input label="Servers your app calls, separated by commas" mono data-autofocus value={text} onChange={(e) => setText(e.target.value)} placeholder="api.example.com" />
      {seen.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5 text-[12px] text-muted">
          Seen in this capture:
          {seen.map((host) => (
            <Button key={host} variant="subtle" className="font-mono" onClick={() => setText([...named, host].join(", "))}>{host}</Button>
          ))}
        </div>
      )}
      <div className="flex justify-end gap-2">
        {onCancel && <Button onClick={onCancel}>Cancel</Button>}
        <Button type="submit" variant="primary" disabled={named.length === 0 || save.isPending}>{submitLabel}</Button>
      </div>
    </form>
  );
}
