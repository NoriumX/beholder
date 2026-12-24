import { useState } from "react";
import clsx from "clsx";
import { Braces, FileCode2, Plus, Trash2 } from "lucide-react";
import { invoke } from "../../lib/tauri";
import { useDataAction } from "../../queries/data";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { Toggle } from "../../components/ui/Toggle";
import { toast } from "../../components/ui/toast";
import { ConfirmDialog } from "../lab/LabDialogs";
import {
  KINDS, asKind, isClean, joinPath, kindOf, parseJson, problemOf, repliesOf, splitPath, stepsOf, withReplies, type Row,
} from "./answers";
import { draftKey, useDataView } from "./store";
import type { Answer, Reply } from "./types";

type ReplyKind = "answer" | "lost" | "base";

function replyKind(reply: Reply): ReplyKind {
  if (reply.base) return "base";
  return reply.lost ? "lost" : "answer";
}

function explain(state: string | null, row: Row, normal: boolean): string {
  if (state === null) return "Every state starts from this answer.";
  if (!row.base) return "Only this state has this answer.";
  return normal ? "Comes from the base. Choose something else to change it only here." : "Changed only in this state.";
}

export function AnswerPanel({ row, state }: { row: Row; state: string | null }) {
  const key = draftKey(state, row.answer.id);
  const draft = useDataView((s) => s.drafts[key]);
  const setDraft = useDataView((s) => s.setDraft);
  const [step, setStep] = useState(0);
  const [removing, setRemoving] = useState(false);
  const [typedPath, setTypedPath] = useState<string | null>(null);
  const save = useDataAction("data_save_answer");
  const remove = useDataAction("data_remove_answer");

  const answer = draft ?? row.answer;
  const base = state === null ? null : row.base;
  const kind = kindOf({ answer, base, changed: draft && base ? !isClean(draft, { answer: base, base: null, changed: false }) : row.changed });
  const normal = kind === "normal";
  const replies = repliesOf(answer);
  const at = Math.min(step, replies.length - 1);
  const reply = replies[at];
  const steps = stepsOf(answer, base);
  const problem = problemOf(answer);
  const busy = save.isPending || remove.isPending;
  const file = state === null ? "data/base.toml" : `data/states/${state}.toml`;

  function change(next: Answer) {
    setDraft(key, isClean(next, row) ? null : next);
  }

  function changeReply(patch: Partial<Reply>) {
    change(withReplies(answer, replies.map((r, i) => (i === at ? { ...r, ...patch } : r)), base));
  }

  function changeReplyKind(next: ReplyKind) {
    changeReply({ base: next === "base", lost: next === "lost", json: next === "answer" && reply.json === "" ? (base?.json ?? "{}") : reply.json });
  }

  function addStep() {
    change(withReplies(answer, [...replies, { status: 200, json: base ? "" : answer.json, lost: false, base: base !== null }], base));
    setStep(replies.length);
  }

  function dropStep() {
    change(withReplies(answer, replies.filter((_, i) => i !== at), base));
    setStep(Math.max(0, at - 1));
  }

  function store() {
    const done = base && normal ? remove.mutateAsync({ state, id: answer.id }) : save.mutateAsync({ state, answer });
    done.then(() => setDraft(key, null), () => {});
  }

  function drop() {
    setRemoving(false);
    remove.mutateAsync({ state, id: answer.id }).then(() => setDraft(key, null), () => {});
  }

  return (
    <form
      aria-label="Answer"
      className="panel flex w-[340px] shrink-0 flex-col xl:w-[420px]"
      onSubmit={(e) => {
        e.preventDefault();
        if (draft && !problem && !busy) store();
      }}
    >
      <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-4 text-[12px]">
        <header>
          <h2 className="select-text break-words font-mono text-[13px] font-semibold text-txt">
            {answer.method} {joinPath(answer)}
          </h2>
          <p className="mt-1 text-muted">{explain(state, row, normal)}</p>
          {answer.host && <p className="mt-1 text-muted">Only for {answer.host}</p>}
        </header>

        {base && (
          <section aria-labelledby="data-kind" className="flex flex-col gap-2">
            <h3 id="data-kind" className="font-medium text-muted">What should happen?</h3>
            <div className="grid grid-cols-2 gap-1.5">
              {KINDS.map((option) => (
                <button
                  key={option.kind}
                  type="button"
                  aria-pressed={kind === option.kind}
                  onClick={() => {
                    if (kind === option.kind) return;
                    setStep(0);
                    change(option.kind === "custom" && normal ? { ...asKind("custom", answer, base), status: 400, json: "{}" } : asKind(option.kind, answer, base));
                  }}
                  className={clsx(
                    "press focus-ring min-h-10 rounded-[8px] px-3 py-1.5 text-left font-medium",
                    kind === option.kind
                      ? "bg-accent/16 text-txt shadow-[inset_0_0_0_1px_var(--accent)]"
                      : "bg-surface-2 text-txt hover:brightness-110",
                  )}
                >
                  {option.label}
                </button>
              ))}
            </div>
          </section>
        )}

        {!base && (
          <>
            <Input
              label="Path, with the query it must have"
              mono
              value={typedPath ?? joinPath(answer)}
              onBlur={() => setTypedPath(null)}
              onChange={(e) => {
                setTypedPath(e.target.value);
                change({ ...answer, ...splitPath(e.target.value) });
              }}
            />
            <Input
              label="Only when the request contains (optional)"
              mono
              value={answer.body_contains ?? ""}
              onChange={(e) => change({ ...answer, body_contains: e.target.value || null })}
            />
          </>
        )}

        <section aria-labelledby="data-steps" className="flex flex-col gap-2">
          <h3 id="data-steps" className="font-medium text-muted">What the app receives</h3>
          <ol className="flex flex-col gap-1">
            {steps.map((s, i) => (
              <li key={s.when}>
                <button
                  type="button"
                  aria-pressed={i === at}
                  onClick={() => setStep(i)}
                  className={clsx(
                    "focus-ring flex w-full items-baseline gap-3 rounded-[8px] px-3 py-2 text-left",
                    i === at ? "bg-surface-2 text-txt" : "text-muted hover:bg-surface-2/60 hover:text-txt",
                  )}
                >
                  <span className="w-[104px] shrink-0">{s.when}</span>
                  <span className={clsx("w-8 shrink-0 font-mono font-semibold", s.status !== null && s.status < 400 ? "text-ok" : "text-danger")}>
                    {s.status || "none"}
                  </span>
                  <span className="min-w-0 flex-1 break-words">{s.text}</span>
                </button>
              </li>
            ))}
          </ol>
          {state !== null && (
            <div className="flex gap-1.5">
              <Button icon={Plus} onClick={addStep} disabled={replies.length > 20}>Add next answer</Button>
              {replies.length > 1 && <Button icon={Trash2} onClick={dropStep}>Remove request {at + 1}</Button>}
            </div>
          )}
        </section>

        <section aria-label={`Answer to request ${at + 1}`} className="flex flex-col gap-2">
          <SegmentedControl<ReplyKind>
            ariaLabel="Type of answer"
            className="self-start"
            value={replyKind(reply)}
            onChange={changeReplyKind}
            options={[
              { value: "answer", label: "Answer" },
              { value: "lost", label: "No reply" },
              ...(base && at > 0 ? [{ value: "base" as const, label: "Same as base" }] : []),
            ]}
          />
          {reply.lost && <p className="text-muted">Beholder closes the connection, as if the phone lost the network.</p>}
          {!reply.lost && !reply.base && (
            <>
              <div className="flex items-end gap-2">
                <div className="w-24">
                  <Input
                    label="Status"
                    mono
                    inputMode="numeric"
                    value={Number.isNaN(reply.status) ? "" : reply.status}
                    onChange={(e) => changeReply({ status: Number.parseInt(e.target.value, 10) })}
                  />
                </div>
                <Button
                  icon={Braces}
                  className="ml-auto"
                  disabled={reply.json.trim() === "" || parseJson(reply.json).error !== null}
                  onClick={() => changeReply({ json: JSON.stringify(parseJson(reply.json).value, null, 2) })}
                >
                  Tidy JSON
                </Button>
              </div>
              <textarea
                aria-label="JSON body"
                rows={12}
                spellCheck={false}
                aria-invalid={parseJson(reply.json).error !== null}
                className="focus-ring min-h-28 w-full resize-y rounded-[8px] border border-line bg-bg p-3 font-mono leading-relaxed text-txt"
                value={reply.json}
                onChange={(e) => changeReply({ json: e.target.value })}
              />
              <p className="text-muted">Write <code className="font-mono">{"{{today+1}}"}</code> for a date that moves with the calendar.</p>
            </>
          )}
        </section>

        <label className="flex items-center justify-between gap-3">
          <span>
            <span className="block text-txt">Use this answer</span>
            <span className="block text-muted">When off, the request counts as one without an answer.</span>
          </span>
          <Toggle checked={answer.enabled} onChange={(enabled) => change({ ...answer, enabled })} label="Use this answer" />
        </label>
      </div>

      <footer className="flex shrink-0 flex-col gap-2 border-t border-line px-4 py-3 text-[12px]">
        {draft && problem && <p role="alert" className="break-words text-danger">{problem}</p>}
        <div className="flex items-center gap-2">
          <button
            type="button"
            title="Open this file"
            onClick={() => void invoke("lab_open", { path: file }).catch((e) => toast(String(e), "danger"))}
            className="focus-ring flex min-w-0 flex-1 items-center gap-1.5 rounded-[6px] text-left font-mono text-[11px] text-muted hover:text-txt"
          >
            <FileCode2 size={13} className="shrink-0" aria-hidden="true" />
            <span className="truncate">{file}</span>
          </button>
          {draft ? (
            <>
              <Button disabled={busy} onClick={() => setDraft(key, null)}>Discard</Button>
              <Button type="submit" variant="primary" disabled={busy || problem !== null}>{busy ? "Saving…" : "Save"}</Button>
            </>
          ) : (
            !base && <Button variant="danger" icon={Trash2} disabled={busy} onClick={() => setRemoving(true)}>Remove</Button>
          )}
        </div>
      </footer>
      {removing && (
        <ConfirmDialog
          title="Remove this answer?"
          message={`${answer.method} ${joinPath(answer)} will have no answer${state === null ? " in any state" : " in this state"}. This removes it from ${file}.`}
          confirmLabel="Remove"
          onClose={() => setRemoving(false)}
          onConfirm={drop}
        />
      )}
    </form>
  );
}
