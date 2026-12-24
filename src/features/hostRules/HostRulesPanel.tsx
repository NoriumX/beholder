import { useRef, useState } from "react";
import type { KeyboardEvent } from "react";
import clsx from "clsx";
import { Trash2 } from "lucide-react";
import { qError } from "../../lib/query";
import { useHostRules, useSetHostRules } from "../../queries/hostRules";
import { Input } from "../../components/ui/Input";
import { Toggle } from "../../components/ui/Toggle";
import { ErrorBox } from "../../components/ui/ErrorBox";
import {
  addRule,
  counterLabel,
  removeRule,
  renameRule,
  rowsOf,
  summaryLabel,
  switchAction,
  toggleRule,
  type HostRow,
  type HostRule,
  type HostRuleStatus,
  type HostRulesState,
} from "./rules";

function RouteGlyph({ action, enabled }: { action: HostRule["action"]; enabled: boolean }) {
  const tone = !enabled ? "text-accent" : action === "skip" ? "text-ok" : "text-danger";
  const block = enabled && action === "block";
  return (
    <svg width="52" height="26" viewBox="0 0 52 26" fill="none" aria-hidden="true" className="shrink-0">
      <circle cx="5" cy="13" r="3" fill="currentColor" className="text-muted" />
      <circle
        cx="47"
        cy="13"
        r="3"
        fill={block ? "none" : "currentColor"}
        stroke="currentColor"
        strokeWidth="1.5"
        className="text-muted"
      />
      <ellipse cx="26" cy="13" rx="7" ry="4" stroke="currentColor" strokeWidth="1.5" className="text-muted" />
      <g stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" className={tone}>
        {!enabled && <path d="M8 13 Q26 5 44 13" />}
        {enabled && !block && <path d="M8 13 L14 21 L38 21 L44 13" />}
        {block && (
          <>
            <path d="M8 13 H18" />
            <path d="M20 7 V19" />
          </>
        )}
      </g>
    </svg>
  );
}

function HostName({ host, onRename }: { host: string; onRename: (input: string) => string | null }) {
  const [draft, setDraft] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  if (draft === null) {
    return (
      <button
        type="button"
        aria-label={`Rename ${host}`}
        title="Click to rename"
        onClick={() => setDraft(host)}
        className="focus-ring min-w-0 cursor-text truncate rounded-[6px] px-1.5 py-1 text-left font-mono text-txt transition-colors hover:bg-surface-2 motion-reduce:transition-none"
      >
        {host}
      </button>
    );
  }

  function onKey(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === "Escape") {
      setDraft(null);
      setError(null);
      return;
    }
    if (event.key !== "Enter" || draft === null) return;
    event.preventDefault();
    const failed = onRename(draft);
    setError(failed);
    if (failed === null) setDraft(null);
  }

  return (
    <div className="min-w-0">
      <Input
        mono
        autoFocus
        aria-label={`New name for ${host}`}
        aria-invalid={error !== null}
        value={draft}
        onChange={(e) => {
          setDraft(e.target.value);
          setError(null);
        }}
        onKeyDown={onKey}
        onBlur={() => {
          setDraft(null);
          setError(null);
        }}
        autoComplete="off"
        spellCheck={false}
      />
      {error && (
        <p role="alert" className="mt-1 text-[11px] text-danger">
          {error}
        </p>
      )}
    </div>
  );
}

function RuleRow({
  rule,
  onToggle,
  onSwitch,
  onRemove,
  onRename,
}: {
  rule: HostRow;
  onToggle: () => void;
  onSwitch: () => void;
  onRemove: () => void;
  onRename: (input: string) => string | null;
}) {
  return (
    <li className="grid grid-cols-[32px_52px_minmax(0,1fr)_96px_52px_28px] items-center gap-3 px-3 py-2 text-[12px]">
      <Toggle
        checked={rule.enabled}
        onChange={onToggle}
        label={`${rule.enabled ? "Turn off" : "Turn on"} ${rule.host}`}
      />
      <span className={clsx("flex", !rule.enabled && "opacity-50")}>
        <RouteGlyph action={rule.action} enabled={rule.enabled} />
      </span>
      <span className={clsx("flex min-w-0", !rule.enabled && "opacity-50")}>
        <HostName host={rule.host} onRename={onRename} />
      </span>
      <span className={clsx("truncate text-right font-mono tabular-nums text-muted", !rule.enabled && "opacity-50")}>
        {counterLabel(rule)}
      </span>
      <button
        type="button"
        onClick={onSwitch}
        aria-label={`Switch ${rule.host} to ${rule.action === "skip" ? "block" : "skip"}`}
        className={clsx(
          "focus-ring rounded-[6px] px-1.5 py-1 text-right text-[12px] font-medium text-muted transition-colors hover:text-txt motion-reduce:transition-none",
          !rule.enabled && "opacity-50",
        )}
      >
        {rule.action === "skip" ? "Skip" : "Block"}
      </button>
      <button
        type="button"
        onClick={onRemove}
        aria-label={`Remove ${rule.host}`}
        className="focus-ring flex h-7 w-7 items-center justify-center rounded-[6px] text-muted transition-colors hover:bg-danger/10 hover:text-danger motion-reduce:transition-none"
      >
        <Trash2 size={14} aria-hidden="true" />
      </button>
    </li>
  );
}

function appendRule(current: HostRulesState, input: string): HostRulesState {
  const next = addRule(current, input);
  return next.ok ? next.state : current;
}

function renamed(current: HostRulesState, host: string, input: string): HostRulesState {
  const next = renameRule(current, host, input);
  return next.ok ? next.state : current;
}

export function HostRulesPanelView({
  rules,
  failing,
  always,
  error,
  onCommit,
}: {
  rules: HostRuleStatus[];
  failing: string[];
  always: string[];
  error: string | null;
  onCommit: (change: (current: HostRulesState) => HostRulesState) => void;
}) {
  const [draft, setDraft] = useState("");
  const [inputError, setInputError] = useState<string | null>(null);
  const [chipError, setChipError] = useState<string | null>(null);
  const state: HostRulesState = { rules, always };
  const rows = rowsOf(state as { rules: HostRuleStatus[]; always: string[] });

  function submit(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key !== "Enter") return;
    event.preventDefault();
    const next = addRule(state, draft);
    if (!next.ok) {
      setInputError(next.error);
      return;
    }
    setInputError(null);
    setDraft("");
    onCommit((current) => appendRule(current, draft));
  }

  function skipFailing(host: string) {
    const next = addRule(state, host);
    if (!next.ok) {
      setChipError(next.error);
      return;
    }
    setChipError(null);
    onCommit((current) => appendRule(current, host));
  }

  function rename(host: string, input: string): string | null {
    const next = renameRule(state, host, input);
    if (!next.ok) return next.error;
    onCommit((current) => renamed(current, host, input));
    return null;
  }

  const shownError = inputError ?? chipError;

  return (
    <section aria-label="Host rules" className="flex flex-col gap-2 rounded-[10px] bg-surface-2/60 pb-1">
      <header className="flex min-w-0 flex-wrap items-baseline gap-x-3 px-3 pt-2">
        <h3 className="text-[12px] font-semibold text-txt">Host rules</h3>
        <p className="min-w-0 truncate text-[11px] text-muted">{summaryLabel(rows)}</p>
      </header>
      <div className="px-3">
        <Input
          mono
          aria-label="Add a host rule"
          aria-invalid={shownError !== null}
          placeholder="Add a host, like *.b2clogin.com, and press Enter"
          value={draft}
          onChange={(e) => {
            setDraft(e.target.value);
            setInputError(null);
          }}
          onKeyDown={submit}
          autoComplete="off"
          spellCheck={false}
        />
        {shownError && (
          <p role="alert" className="mt-1 text-[11px] text-danger">
            {shownError}
          </p>
        )}
      </div>
      {error && (
        <div className="px-3">
          <ErrorBox message={error} compact />
        </div>
      )}
      {failing.length > 0 && (
        <div className="flex flex-wrap items-center gap-2 px-3">
          <span className="text-[11px] text-muted">Failing in this capture</span>
          {failing.map((host) => (
            <button
              key={host}
              type="button"
              aria-label={`Skip ${host}`}
              title="Add as a skip rule"
              onClick={() => skipFailing(host)}
              className="focus-ring max-w-full truncate rounded-full bg-danger/14 px-2.5 py-1 font-mono text-[11px] text-danger transition-colors hover:bg-danger/20 motion-reduce:transition-none"
            >
              {host}
            </button>
          ))}
        </div>
      )}
      {rows.length === 0 ? (
        <p className="px-3 pb-2 text-[12px] text-muted">No rules yet. Everything is being captured.</p>
      ) : (
        <ul className="divide-y divide-line border-t border-line">
          {rows.map((rule) => (
            <RuleRow
              key={rule.host}
              rule={rule}
              onToggle={() => onCommit((current) => toggleRule(current, rule.host))}
              onSwitch={() => onCommit((current) => switchAction(current, rule.host))}
              onRemove={() => onCommit((current) => removeRule(current, rule.host))}
              onRename={(input) => rename(rule.host, input)}
            />
          ))}
        </ul>
      )}
    </section>
  );
}

export function HostRulesPanel() {
  const query = useHostRules();
  const save = useSetHostRules();
  const pending = useRef<HostRulesState | null>(null);
  if (query.isPending) return null;
  if (!query.data) return <ErrorBox message={qError(query.error) ?? "Could not load host rules"} />;
  return (
    <HostRulesPanelView
      rules={query.data.rules}
      failing={query.data.failing}
      always={query.data.always}
      error={qError(save.error)}
      onCommit={(change) => {
        const next = change(pending.current ?? { rules: query.data.rules, always: query.data.always });
        pending.current = next;
        save.mutate(next, {
          onSettled: () => {
            if (pending.current === next) pending.current = null;
          },
        });
      }}
    />
  );
}
