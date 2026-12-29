import { ScreenMetrics } from "./SessionMap";
import { Copy, FlaskConical, ListTree, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { toast } from "../../components/ui/toast";
import { useScreenRequests, useScreenshot } from "../../queries/screenmap";
import { useTraffic } from "../../store/traffic";
import { ElementMap } from "./ElementMap";
import type { ScreenChecks } from "./labChecks";
import type { RouteChecks } from "./navigation";
import type { NextScreen } from "./testPath";
import { leadsTo, plural, relativeTime, stepsText, tappedElements } from "./summary";
import type { Screen, ScreenElement, ScreenMap } from "./types";

type Bounded = ScreenElement & { bounds: NonNullable<ScreenElement["bounds"]> };

function Heading({ children }: { children: string }) {
  return <h3 className="mb-1.5 text-[11px] font-semibold uppercase tracking-wide text-muted">{children}</h3>;
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0 rounded-[8px] bg-surface-2 px-2.5 py-1.5 shadow-[inset_0_0_0_1px_var(--line)]">
      <div className="truncate text-[13px] font-semibold tabular-nums text-txt" title={value}>
        {value}
      </div>
      <div className="truncate text-[11px] text-muted">{label}</div>
    </div>
  );
}

function Shot({ app, screen }: { app: string; screen: Screen }) {
  const shot = useScreenshot(app, screen.name, screen.lastSeen).data;
  const tapped = screen.elements.filter((e): e is Bounded => e.taps > 0 && e.bounds != null);
  const missed = screen.unresolved ?? [];
  if (shot == null) {
    return (
      <figure className="w-[128px] shrink-0">
        <div className="aspect-[9/19.5] overflow-hidden rounded-[10px] ring-1 ring-line">
          <ElementMap screen={screen} />
        </div>
        {screen.elements.some((e) => e.bounds) && (
          <figcaption className="mt-1 text-center text-[11px] text-muted">Taps per element</figcaption>
        )}
      </figure>
    );
  }
  return (
    <div className="relative w-[140px] shrink-0 overflow-hidden rounded-[8px] shadow-[inset_0_0_0_1px_var(--line)]">
      <img src={shot} alt={`Screenshot of ${screen.name}`} className="block h-auto w-full" />
      <div className="absolute inset-0" aria-hidden="true">
        {tapped.map((e) => (
          <span
            key={e.id}
            title={e.id}
            data-tapped={e.id}
            className="absolute rounded-[3px] border-2 border-accent bg-accent/15"
            style={{
              left: `${e.bounds[0] * 100}%`,
              top: `${e.bounds[1] * 100}%`,
              width: `${e.bounds[2] * 100}%`,
              height: `${e.bounds[3] * 100}%`,
            }}
          />
        ))}
        {missed.map(([x, y]) => (
          <span
            key={`${x}-${y}`}
            data-unresolved=""
            className="absolute size-2 -translate-x-1/2 -translate-y-1/2 rounded-full border border-warn bg-warn/60"
            style={{ left: `${x * 100}%`, top: `${y * 100}%` }}
          />
        ))}
      </div>
    </div>
  );
}

async function copySteps(steps: string[]) {
  try {
    await navigator.clipboard.writeText(stepsText(steps));
    toast("Steps copied");
  } catch {
    toast("Could not copy the steps", "danger");
  }
}

export function ScreenDetails({
  map,
  screen,
  evidence,
  routes,
  pathCases,
  onExtend,
  steps,
  now = Date.now(),
  live = false,
  onCreate,
  onClose,
}: {
  map: ScreenMap;
  screen: Screen;
  evidence?: ScreenChecks;
  routes?: RouteChecks;
  pathCases?: string[];
  onExtend?: (next: NextScreen) => void;
  steps: string[] | undefined;
  now?: number;
  live?: boolean;
  onCreate?: () => void;
  onClose?: () => void;
}) {
  const outgoing = [...(routes ?? [])].filter(([edge]) => edge.from === screen.name);
  const requests = useScreenRequests(map.app, screen.name, live).data ?? [];
  const openRequests = useTraffic((s) => s.openScreenRequests);
  const tapped = screen.elements.filter((e) => e.taps > 0).sort((a, b) => b.taps - a.taps || a.id.localeCompare(b.id));
  const untapped = screen.elements.filter((e) => e.taps === 0);
  const missed = screen.unresolved?.length ?? 0;
  const path = steps ?? [];
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-start gap-2 border-b border-line px-3 py-2">
        <div className="min-w-0 flex-1">
          <h2 className="break-all text-[13px] font-semibold text-txt">{screen.name}</h2>
          <p className="text-[11px] text-muted">
            {[screen.navigator, screen.visits === 0 ? "not visited" : plural(screen.visits, "visit")]
              .filter(Boolean)
              .join(" · ")}
          </p>
        </div>
        {onClose && (
          <Button variant="ghost" size="icon" aria-label="Close details" title="Close (Esc)" onClick={onClose}>
            <X size={14} />
          </Button>
        )}
      </div>
      <div className="border-b border-line px-3 py-2.5">
        {onCreate ? (
          <Button variant="primary" className="w-full" icon={FlaskConical} onClick={onCreate}>Create test from map</Button>
        ) : (
          <p className="text-[12px] text-muted">To build a test, capture a path from the app launch to this screen.</p>
        )}
      </div>
      <div className="anim-view-enter flex min-h-0 flex-1 flex-col gap-4 overflow-auto px-3 py-3">
        <ScreenMetrics app={map.app} screen={screen.name} />
        {(pathCases || outgoing.length > 0) && (
          <section aria-label="Route evidence" className="space-y-2 text-[12px]">
            <Heading>Route evidence</Heading>
            {pathCases && (pathCases.length ? (
              <p className="break-words"><span className="font-medium text-ok">From launch</span> · {pathCases.join(" · ")}</p>
            ) : <p className="text-warn">No single case verifies the highlighted path from launch.</p>)}
            {outgoing.map(([edge, cases]) => {
              const next = map.screens.find((s) => s.name === edge.to);
              return (
                <div key={edge.to} className="rounded-lg bg-surface-2 px-2.5 py-2">
                  <div className="flex items-center justify-between gap-2">
                    <span className="break-words font-medium">→ {edge.to}</span>
                    {cases.size ? <span className="shrink-0 text-ok">Checked</span> : <span className="shrink-0 text-warn">Needs test</span>}
                  </div>
                  {[...cases].map(([id, names]) => (
                    <p key={id} className="mt-1 break-all text-muted"><code className="text-txt">{id}</code> · {[...names].join(" · ")}</p>
                  ))}
                  {!cases.size && onExtend && next && (
                    <Button className="mt-2 w-full" size="sm" icon={FlaskConical}
                      onClick={() => onExtend({ screen: next, tap: edge.via.length === 1 ? edge.via[0].element : null })}>
                      Draft test for this transition
                    </Button>
                  )}
                </div>
              );
            })}
          </section>
        )}
        {evidence && (
          <section aria-label="Lab checks">
            <Heading>Lab checks</Heading>
            {evidence.checks.length === 0 && <p className="text-[12px] text-muted">No passing checks match a unique ID here.</p>}
            {evidence.checks.map(({ id, kind, cases }) => (
              <div key={kind + id} className="mb-1.5 rounded-lg bg-surface-2 px-2.5 py-2 text-[12px]">
                <div className="flex items-baseline gap-2">
                  <span className="font-medium text-accent">{kind}</span>
                  <code className="break-all">{id}</code>
                </div>
                <p className="mt-1 break-words text-muted">{[...cases].join(" · ")}</p>
              </div>
            ))}
          </section>
        )}
        <div className="flex gap-3">
          <Shot app={map.app} screen={screen} />
          <div className="flex min-w-0 flex-1 flex-col gap-1.5">
            <Stat label="Elements tapped" value={String(tappedElements(screen))} />
            <Stat label="Visits" value={String(screen.visits)} />
            <Stat label="Last seen" value={relativeTime(screen.lastSeen, now)} />
          </div>
        </div>
        {live && (
          <Button
            variant="subtle"
            icon={ListTree}
            disabled={requests.length === 0}
            onClick={() => openRequests(screen.name, requests)}
          >
            {requests.length === 0 ? "No requests made here" : `Open ${plural(requests.length, "request")} made here`}
          </Button>
        )}
        {!!screen.readOnlyIds?.length && (
          <section aria-label="Read-only IDs">
            <Heading>Read-only IDs</Heading>
            <ul className="flex flex-wrap gap-1.5">
              {screen.readOnlyIds.map((id) => (
                <li key={id} title={id} className="max-w-full truncate rounded-full bg-accent/10 px-2 py-0.5 font-mono text-[11px] text-accent">
                  {id}
                </li>
              ))}
            </ul>
          </section>
        )}
        <section aria-label="Tapped here">
          <Heading>Tapped here</Heading>
          {tapped.length === 0 ? (
            <p className="text-[12px] text-muted">Nothing tapped yet</p>
          ) : (
            <ul className="flex flex-col gap-1">
              {tapped.map((e) => {
                const to = leadsTo(map, screen.name, e.id);
                return (
                  <li key={e.id} className="flex items-baseline gap-2 text-[12px]">
                    <span className="min-w-0 truncate font-mono text-txt" title={e.id}>
                      {e.id}
                    </span>
                    {to != null && (
                      <span className="min-w-0 shrink truncate font-mono text-[11px] text-muted" title={to}>
                        {`→ ${to}`}
                      </span>
                    )}
                    <span className="ml-auto shrink-0 tabular-nums text-muted">{`×${e.taps}`}</span>
                  </li>
                );
              })}
            </ul>
          )}
        </section>
        <section aria-label="Not tapped yet">
          <Heading>Not tapped yet</Heading>
          {untapped.length === 0 ? (
            <p className="text-[12px] text-muted">Every known element was tapped</p>
          ) : (
            <ul className="flex flex-wrap gap-1.5">
              {untapped.map((e) => (
                <li
                  key={e.id}
                  title={e.id}
                  className="max-w-full truncate rounded-full bg-warn/14 px-2 py-0.5 font-mono text-[11px] text-warn"
                >
                  {e.id}
                </li>
              ))}
            </ul>
          )}
        </section>
        {missed > 0 && (
          <section aria-label="Taps with no element">
            <Heading>Taps with no element</Heading>
            <p className="text-[12px] text-warn">
              {`${plural(missed, "tap")} landed where no element could be named. Add a testID to the control under each mark on the screenshot.`}
            </p>
          </section>
        )}
        <section aria-label="Steps to reach">
          <div className="mb-1.5 flex items-center justify-between">
            <h3 className="text-[11px] font-semibold uppercase tracking-wide text-muted">Steps to reach</h3>
            {path.length > 0 && (
              <Button variant="ghost" size="sm" icon={Copy} onClick={() => void copySteps(path)}>
                Copy
              </Button>
            )}
          </div>
          {path.length === 0 ? (
            <p className="text-[12px] text-muted">No recorded path to this screen</p>
          ) : (
            <ol className="flex flex-col gap-0.5 font-mono text-[11px] text-txt">
              {path.map((step, i) => (
                <li key={`${i}-${step}`} className="flex gap-2">
                  <span className="w-4 shrink-0 text-right text-muted">{i + 1}</span>
                  <span className="min-w-0 break-all">{step}</span>
                </li>
              ))}
            </ol>
          )}
        </section>
      </div>
    </div>
  );
}
