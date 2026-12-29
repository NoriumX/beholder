import { useRef, useState, type ReactNode } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  ArrowLeft,
  ArrowUpRight,
  Bug,
  ChartNoAxesCombined,
  ChartPie,
  ChevronRight,
  ClipboardCheck,
  FileBarChart,
  FlaskConical,
  Layers,
  Library,
  ListChecks,
  MonitorSmartphone,
  Play,
  Plus,
  RefreshCw,
  Settings2,
  Smartphone,
  Wand2,
  Workflow,
} from "lucide-react";
import { Button } from "../../components/ui/Button";
import { labBusy, labQueryKey } from "../../queries/lab";
import { useTraffic } from "../../store/traffic";
import { AndroidPlan } from "./AndroidPlanPanel";
import { coverage, type Destination } from "./coverage";
import { CoveragePanel, useLabHistory } from "./CoveragePanel";
import { environmentTitle } from "./environment";
import { EnvironmentEditor, ProfileEditor } from "./LabEditor";
import type { OverviewTarget } from "./LabOverview";
import { LabSetup } from "./LabSetup";
import { FolderCard, LabView, RunBar, type LibraryAction } from "./LabView";
import { useLabSession, useLabSetup } from "./setupStore";
import { activeRuns } from "./summary";
import type { Lab } from "./types";

const sections = [
  ["overview", "Overview", ChartPie],
  ["requirements", "Requirements", ClipboardCheck],
  ["scenarios", "Scenarios", Workflow],
  ["suites", "Test suites", Layers],
  ["runs", "Test runs", Play],
  ["coverage", "Coverage", ChartNoAxesCombined],
  ["defects", "Defects", Bug],
  ["reports", "Reports", FileBarChart],
  ["devices", "Devices & environments", MonitorSmartphone],
  ["settings", "Settings", Settings2],
] as const;
export type Section = (typeof sections)[number][0] | "generate";

function Devices({ lab }: { lab: Lab }) {
  const [edit, setEdit] = useState<{ type: "environment" | "profile"; file?: string }>();
  const close = () => setEdit(undefined);
  const avds = [...new Set(lab.catalog?.map((m) => m.fresh_install?.avd).filter(Boolean))];
  const busy = labBusy(lab);
  return (
    <div className="max-w-3xl divide-y divide-line [&>section]:py-4">
      {!!avds.length && (
        <div className="pb-4">
          <h3 className="mb-3 font-semibold">Android emulators</h3>

          <div className="flex flex-wrap gap-3">
            {avds.map((avd) => (
              <span key={avd} className="flex min-w-0 items-center gap-2 break-all text-muted">
                <Smartphone size={15} />
                {avd}
              </span>
            ))}
          </div>
        </div>
      )}
      {(["environment", "profile"] as const).map((type) => {
        const list = (type === "environment" ? lab.environments : lab.profiles) ?? [];
        return (
          <section key={type}>
            <header className="flex flex-wrap items-center justify-between gap-2">
              <h3 className="font-semibold">
                {type === "environment" ? "Environments" : "Test profiles"}{" "}
                <span className="ml-1 font-normal text-muted">{list.length}</span>
              </h3>
              <Button disabled={busy} icon={Plus} onClick={() => setEdit({ type })}>
                New {type}
              </Button>
            </header>
            {list.map((item) => (
              <button
                type="button"
                key={item.file}
                disabled={busy}
                onClick={() => setEdit({ type, file: item.file })}
                className="focus-ring mt-1 flex w-full flex-wrap items-center gap-2 break-words rounded-lg px-2 py-2 text-left hover:bg-surface-2"
              >
                <span className="min-w-0 flex-1">{environmentTitle(item)}</span>
                {item.avd || "Default device"}
                <ChevronRight size={14} />
              </button>
            ))}
          </section>
        );
      })}
      {edit?.type === "environment" && (
        <EnvironmentEditor lab={lab} before={lab.environments?.find((e) => e.file === edit.file)} onClose={close} onSaved={close} />
      )}
      {edit?.type === "profile" && (
        <ProfileEditor lab={lab} before={lab.profiles?.find((e) => e.file === edit.file)} onClose={close} onSaved={close} />
      )}
    </div>
  );
}

export function LabWorkspace({ lab, children, stop }: { lab: Lab; children: ReactNode; stop: ReactNode }) {
  const [page, setPage] = useState<Section>(() =>
    !lab.catalog?.length && (lab.suites?.length || lab.tests.length) ? "suites" : "overview",
  );
  const [link, setLink] = useState<{ initial?: OverviewTarget; action?: LibraryAction }>({});
  const { library, showLibrary } = useLabSession();
  const setup = useLabSetup((s) => s.show);
  const impact = useTraffic((s) => s.uiConfig?.lab?.impact);
  const client = useQueryClient();
  const history = useLabHistory(lab);
  const cases = coverage(lab, history.data ?? []);
  const active = activeRuns(lab);
  const busy = labBusy(lab) || !!active.length;
  const empty = cases.length === 0;
  const [scheduling, setScheduling] = useState(false);
  const resetRegression = useRef<() => void>(null);
  const suiteRunning = !!lab.queue && !lab.queue.done;
  const progress = suiteRunning ? "suites" : "runs";
  function openRegression() {
    if (!busy && !scheduling) resetRegression.current?.();
    setPage(progress);
  }
  const open = (initial?: OverviewTarget, action?: LibraryAction) => {
    if (scheduling) return;
    setLink({ initial, action });
    showLibrary(true);
  };
  const onOpen = (target: Destination) => open(target);
  const choose = (next: Section) => setPage(next);
  if (library)
    return (
      <div className="lab-workspace flex h-full min-h-0 flex-col">
        <header className="flex shrink-0 items-center gap-2 pb-2">
          <Button
            icon={ArrowLeft}
            onClick={() => {
              setLink({});
              showLibrary(false);
            }}
          >
            Back to Lab
          </Button>
          {lab.queue && !lab.queue.done && stop}
        </header>
        <div className="min-h-0 flex-1">
          <LabView {...link} />
        </div>
      </div>
    );
  const section = page === "generate" ? "scenarios" : page;
  const plans = ["overview", "requirements", "scenarios", "generate", "runs", "defects", "reports"].includes(page);
  return (
    <div className="lab-workspace @container/workspace flex h-full min-h-0 min-w-0 gap-2 text-[13px] text-txt">
      <nav
        aria-label="Lab navigation"
        className="flex w-[185px] shrink-0 flex-col gap-1 overflow-y-auto border-r border-line pr-2 @max-[960px]/workspace:w-[146px]"
      >
        <div className="mb-2 flex min-h-[52px] items-center gap-2 border-b border-line px-2.5 py-3 font-semibold">
          <FlaskConical className="text-accent" size={17} />
          Lab
        </div>
        {sections.map(([key, title, Icon]) => (
          <button
            type="button"
            key={key}
            aria-label={title}
            title={key === "devices" ? title : undefined}
            aria-current={section === key ? "page" : undefined}
            className={
              "focus-ring flex min-h-8 w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-[13px] " +
              (section === key ? "bg-surface-2 font-medium text-txt" : "text-txt hover:bg-surface-2") +
              (key === "devices" ? " mt-3" : "")
            }
            onClick={() => choose(key)}
          >
            <Icon size={15} className={section === key ? "shrink-0 text-accent" : "shrink-0 text-muted"} />
            {key === "devices" ? "Devices" : title}
            {key === progress && (busy || scheduling) && <span className="ml-auto text-accent">Live</span>}
          </button>
        ))}
        <button
          type="button"
          disabled={scheduling}
          onClick={() => open()}
          className="focus-ring mt-auto flex items-center gap-2 rounded-lg px-2.5 py-2 text-[13px] hover:bg-surface-2 disabled:opacity-50"
        >
          <Library size={15} />
          Library
          <ArrowUpRight className="ml-auto" size={13} />
        </button>
      </nav>
      <main className="panel flex min-h-0 min-w-0 flex-1 flex-col">
        <header className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-4 py-3">
          <h2 className="mr-auto text-[17px] font-semibold">
            {page === "generate" ? "Generate scenarios" : sections.find(([id]) => id === section)?.[1]}
          </h2>
          <Button
            icon={RefreshCw}
            size="icon"
            title="Refresh Lab"
            aria-label="Refresh Lab"
            onClick={() => void client.invalidateQueries({ queryKey: labQueryKey })}
          />
          {(page === "overview" || page === "scenarios" || page === "suites") && (
            <Button icon={Plus} disabled={busy || scheduling} onClick={() => open(undefined, "newTest")}>
              Create test
            </Button>
          )}
          {page === "suites" && (
            <Button icon={Plus} disabled={busy || scheduling} onClick={() => open(undefined, "newSuite")}>
              New suite
            </Button>
          )}
          {["overview", "requirements", "scenarios"].includes(page) && (
            <Button icon={Wand2} disabled={busy || scheduling} onClick={() => choose("generate")}>
              Generate scenarios
            </Button>
          )}
          {(suiteRunning ||
            (page !== progress && (busy || scheduling || !["devices", "settings", "generate", "suites"].includes(page)))) && (
            <Button icon={Play} variant="primary" onClick={openRegression}>
              {suiteRunning ? "View suite progress" : busy || scheduling ? "View progress" : "Run regression"}
            </Button>
          )}
        </header>
        {page === "suites" && (
          <div inert={scheduling} className="min-h-0 flex-1">
            {children}
          </div>
        )}
        {page === "coverage" && <CoveragePanel lab={lab} onOpen={onOpen} impact={impact} embedded />}
        {page !== "coverage" && page !== "suites" && (
          <div key={page} className="min-h-0 flex-1 space-y-5 overflow-y-auto p-4" hidden={plans}>
            {page === "devices" && <Devices lab={lab} />}
            {page === "settings" && (
              <section className="max-w-2xl space-y-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <h3 className="font-semibold">Lab folder</h3>
                  <Button icon={Wand2} disabled={busy || scheduling} onClick={setup}>
                    Set up Lab
                  </Button>
                </div>
                <FolderCard dir={lab.dir} />
              </section>
            )}
          </div>
        )}
        <div className="min-h-0 flex-1 overflow-y-auto p-4" hidden={!plans}>
          {page === "overview" && empty && (
            <section className="mb-5 space-y-3">
              <h3 className="text-lg font-semibold">Create your first test</h3>
              <div className="flex flex-wrap gap-2">
                <Button icon={Wand2} onClick={setup}>
                  Set up Lab
                </Button>
                <Button icon={ListChecks} onClick={() => open(undefined, "newSuite")}>
                  New suite
                </Button>
                <Button onClick={() => open(undefined, "newModule")}>Create catalog module</Button>
              </div>
            </section>
          )}
          {plans && history.error && (
            <p role="alert" className="text-danger">
              Campaign history unavailable. {String(history.error)}
            </p>
          )}
          {plans && active.length > 0 && <RunBar runs={active} />}
          <AndroidPlan
            resetRegression={resetRegression}
            lab={lab}
            page={page}
            onPage={choose}
            onBusy={setScheduling}
            history={history.data ?? []}
            historyUnavailable={!!history.error || history.isLoading}
            cases={cases}
            affected={new Map()}
            onOpen={onOpen}
            onCompose={(id) => open({ kind: "compose", id })}
            onModule={() => open(undefined, "newModule")}
            impact={impact}
          />
        </div>
        {page !== "suites" && <LabSetup />}
      </main>
    </div>
  );
}
