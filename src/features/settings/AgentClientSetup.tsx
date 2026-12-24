import { useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import clsx from "clsx";
import { Copy } from "lucide-react";
import { toast } from "../../components/ui/toast";
import { Button } from "../../components/ui/Button";
import { bridgeDetailsLine, type AgentBridgeStatus } from "./agentBridge";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { buildMcpSnippets, tokenHandlingNote, type ClientProfile } from "./agentSnippets";
import { JsonCode } from "./JsonCode";
import {
  lastSnippetTab,
  nextSnippetTab,
  rememberSnippetTab,
  type SnippetTabId,
} from "./snippetTabs";

const TAB_NAV_KEYS = new Set([
  "ArrowDown",
  "ArrowUp",
  "ArrowLeft",
  "ArrowRight",
  "Home",
  "End",
]);

export function AgentClientSetup({ status }: { status: AgentBridgeStatus }) {
  const [profile, setProfile] = useState<ClientProfile>("full");
  const [activeTab, setActiveTab] = useState<SnippetTabId>(
    () => lastSnippetTab() ?? "generic",
  );
  const tabRefs = useRef<Record<string, HTMLButtonElement | null>>({});

  useEffect(() => {
    rememberSnippetTab(activeTab);
  }, [activeTab]);

  function copyText(text: string, message: string) {
    navigator.clipboard.writeText(text).then(
      () => toast(message),
      () => toast("Clipboard unavailable", "danger"),
    );
  }

  function onTabKeyDown(e: ReactKeyboardEvent<HTMLButtonElement>) {
    if (!TAB_NAV_KEYS.has(e.key)) return;
    e.preventDefault();
    const next = nextSnippetTab(activeTab, e.key);
    setActiveTab(next);
    tabRefs.current[next]?.focus();
  }

  const snippets = buildMcpSnippets({
    profile,
    command: status.mcp_command,
    discoveryPath: status.discovery_path,
  });
  const activeSnippet = snippets.find((s) => s.id === activeTab) ?? snippets[0];

  return (
    <section id="agent-client-setup" className="border-t border-line px-4 pb-4">
      <SegmentedControl<ClientProfile> className="mt-3" ariaLabel="Client tool scope" value={profile} onChange={setProfile}
        options={[{ value: "full", label: "Full bridge" }, { value: "lab", label: "Lab proposals" }, { value: "reports", label: "Lab read only" }]} />
      <p className="mt-1 text-[11px] text-muted">
        {profile === "full" ? "Includes sensitive inspection tools. Connect trusted clients only."
          : profile === "lab" ? "Review proposals in Lab. This client cannot save cases or control devices."
          : "Plan and review reports without sending proposals or controlling devices."}
        {" "}Changing this snippet leaves desktop permissions unchanged.
      </p>
      <div
        role="tablist"
        aria-label="Client formats"
        className="mt-3 flex flex-wrap gap-1 border-b border-line"
      >
        {snippets.map((snippet) => {
          const selected = snippet.id === activeSnippet?.id;
          return (
            <button
              key={snippet.id}
              ref={(el) => {
                tabRefs.current[snippet.id] = el;
              }}
              type="button"
              role="tab"
              id={`snippet-tab-${snippet.id}`}
              aria-selected={selected}
              aria-controls="snippet-panel"
              tabIndex={selected ? 0 : -1}
              onClick={() => setActiveTab(snippet.id as SnippetTabId)}
              onKeyDown={onTabKeyDown}
              className={clsx(
                "press focus-ring -mb-px rounded-t-md border border-b-0 px-2.5 py-1.5 text-[11px] font-medium",
                selected
                  ? "border-line bg-bg text-txt"
                  : "border-transparent text-muted hover:text-txt",
              )}
            >
              {snippet.label}
            </button>
          );
        })}
      </div>
      {activeSnippet && (
        <div
          role="tabpanel"
          id="snippet-panel"
          aria-labelledby={`snippet-tab-${activeSnippet.id}`}
          tabIndex={0}
          className="focus-ring rounded-b-md"
        >
          <div className="mt-2.5 flex items-center gap-2">
            <code className="font-mono text-[11px] text-muted">
              {activeSnippet.filename}
            </code>
            <Button
              variant="ghost"
              size="sm"
              icon={Copy}
              className="ml-auto shrink-0"
              aria-label={`Copy ${activeSnippet.label} snippet`}
              disabled={!status.enabled}
              onClick={() =>
                copyText(activeSnippet.code, `${activeSnippet.label} snippet copied to clipboard`)
              }
            >
              Copy
            </Button>
          </div>
          <JsonCode code={activeSnippet.code} className="mt-1.5" />
          <p className="mt-1.5 break-words text-[11px] leading-relaxed text-muted">
            {activeSnippet.note}
          </p>
        </div>
      )}
      <div className="mt-4 border-t border-line pt-3 text-[11px] text-muted">
        <p className="break-words">{tokenHandlingNote(status.discovery_path)}</p>
        <div className="mt-2 flex items-center gap-2">
          <code className="min-w-0 flex-1 truncate font-mono">{bridgeDetailsLine(status)}</code>
          <Button icon={Copy} size="sm" onClick={() => copyText(status.discovery_path, "Discovery path copied")}>
            Copy discovery path
          </Button>
        </div>
      </div>
    </section>
  );
}
