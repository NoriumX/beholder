import { useEffect, useId, useRef, type FormEvent } from "react";
import clsx from "clsx";
import { Clock, Hourglass, UserX, Users } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { Badge } from "../../components/ui/primitives";
import { toast } from "../../components/ui/toast";
import { useShareStatus } from "../../queries/share";
import type { JoinStatus, SharePreview, ShareRouteStatus } from "../../store/types";
import { useConnect } from "./connectStore";
import { approvedNow, codePairs, denyMessage, formatUntil, peerName } from "./share";
import { leaveShare, useShare, type JoinPhase } from "./shareStore";
import { Footer, IconDisc, Spinner } from "./wizardParts";

export function shareNotice(host: string): string {
  return `Your app's calls to these services go to ${host !== "" ? host : "your teammate's machine"}.`;
}

export function ServiceChips({ routes }: { routes: ShareRouteStatus[] }) {
  if (routes.length === 0) return <p className="text-[11px] text-muted">No services listed</p>;
  return (
    <ul aria-label="Services" className="flex flex-wrap gap-1.5">
      {routes.map((route) => {
        const up = route.health === "up";
        return (
          <li key={route.id} title={route.pathPrefix}>
            <Badge tone={up ? "ok" : "muted"}>
              <span aria-hidden="true" className={clsx("mr-1 h-1.5 w-1.5 rounded-full", up ? "bg-ok" : "bg-muted/60")} />
              {route.id}
              {route.health !== null && <span className="sr-only">{up ? "running" : "not running"}</span>}
            </Badge>
          </li>
        );
      })}
    </ul>
  );
}

function PreviewCard({
  preview,
  country,
  joining,
}: {
  preview: SharePreview;
  country: string | null;
  joining: boolean;
}) {
  const setCountry = useShare((s) => s.setCountry);
  const reset = useShare((s) => s.setText);
  const gateway = preview.gateways.find((g) => g.country === country) ?? preview.gateways[0];
  return (
    <div className="flex flex-col gap-3 rounded-[10px] border border-line bg-surface px-3 py-3">
      <div className="flex min-w-0 items-center gap-3">
        <IconDisc icon={Users} />
        <div className="min-w-0 flex-1">
          <h3 className="truncate text-[13px] font-semibold text-txt">{preview.name}</h3>
          <p className="truncate text-[12px] text-muted">
            {`${peerName(preview)} · ${formatUntil(preview.expiresAtMs).toLowerCase()}`}
            {preview.reach === "internet" && " · over the internet"}
          </p>
        </div>
        <Button size="sm" disabled={joining} onClick={() => reset("")}>
          Change
        </Button>
      </div>
      {preview.description !== "" && <p className="truncate text-[12px] text-muted">{preview.description}</p>}
      {preview.gateways.length > 1 && (
        <SegmentedControl
          ariaLabel="Country"
          className="self-start"
          value={gateway?.country ?? ""}
          onChange={(value) => !joining && setCountry(value)}
          options={preview.gateways.map((g) => ({ value: g.country, label: g.country.toUpperCase() }))}
        />
      )}
      <ServiceChips routes={gateway?.routes ?? []} />
    </div>
  );
}

function problemOf(phase: JoinPhase): string | null {
  if (phase.kind === "invalid") return phase.message;
  if (phase.kind === "failed") return phase.failure.message;
  return null;
}

function LinkField({ text, phase, errorId }: { text: string; phase: JoinPhase; errorId: string }) {
  const setText = useShare((s) => s.setText);
  const retry = useShare((s) => s.retry);
  const problem = problemOf(phase);
  const retryable =
    phase.kind === "failed" &&
    (phase.failure.kind === "notReachable" || phase.failure.kind === "busy" || phase.failure.kind === "config");
  return (
    <div className="flex flex-col gap-1.5">
      <Input
        aria-label="Link from Cockpit"
        data-autofocus
        mono
        value={text}
        spellCheck={false}
        autoComplete="off"
        placeholder="Paste the link from Cockpit"
        trailingIcon={phase.kind === "checking" ? Spinner : undefined}
        aria-invalid={problem !== null}
        aria-describedby={problem !== null ? errorId : undefined}
        onChange={(e) => setText(e.target.value)}
      />
      {phase.kind === "checking" && (
        <span role="status" className="sr-only">
          Checking the link
        </span>
      )}
      {problem !== null && (
        <div className="flex items-center gap-2">
          <p id={errorId} role="alert" className="min-w-0 flex-1 text-[11px] text-danger">
            {problem}
          </p>
          {retryable && (
            <Button size="sm" onClick={retry}>
              Try again
            </Button>
          )}
        </div>
      )}
    </div>
  );
}

function Waiting({ attempt }: { attempt: JoinStatus }) {
  const cancel = useShare((s) => s.cancelAttempt);
  const host = attempt.host !== "" ? attempt.host : "your teammate";
  const pairs = codePairs(attempt.code);
  return (
    <>
      <div role="status" className="flex flex-col items-center gap-3 px-6 py-8 text-center">
        <IconDisc icon={Hourglass} />
        <div className="flex flex-col gap-1">
          <p className="text-sm font-medium text-txt">{`Waiting for ${host} to approve`}</p>
          <p className="text-[12px] text-muted">{`${attempt.name} · tell them this code`}</p>
        </div>
        {pairs.length > 0 && (
          <p
            aria-label={`Code ${pairs.join(" ")}`}
            className="flex gap-3 font-mono text-[20px] font-semibold leading-7 tabular-nums text-txt"
          >
            {pairs.map((pair, index) => (
              <span key={index} aria-hidden="true">
                {pair}
              </span>
            ))}
          </p>
        )}
      </div>
      <Footer>
        <Button data-autofocus onClick={cancel}>
          Cancel
        </Button>
      </Footer>
    </>
  );
}

function Denied({ attempt }: { attempt: JoinStatus }) {
  const cancel = useShare((s) => s.cancelAttempt);
  const tryAgain = useShare((s) => s.tryAgain);
  const newLink = useShare((s) => s.newLink);
  const expired = attempt.denyReason === "expired";
  return (
    <>
      <div role="status" className="flex flex-col items-center gap-3 px-6 py-8 text-center">
        <IconDisc icon={expired ? Clock : UserX} />
        <div className="flex flex-col gap-1">
          <p className="text-sm font-medium text-txt">{denyMessage(attempt.denyReason ?? "denied", attempt.host)}</p>
          <p className="text-[12px] text-muted">{attempt.name}</p>
        </div>
      </div>
      <Footer>
        <Button onClick={cancel}>Cancel</Button>
        <Button variant="primary" data-autofocus onClick={expired ? tryAgain : newLink}>
          {expired ? "Try again" : "Ask for a new link"}
        </Button>
      </Footer>
    </>
  );
}

export function TeammateTab() {
  const step = useShare((s) => s.step);
  const join = useShare((s) => s.join);
  const close = useConnect((s) => s.close);
  const { data } = useShareStatus(false);
  const errorId = useId();
  const previous = useRef(data);
  const connected = !!data && data.joined && data.state !== "ended";
  const attempt = data?.join ?? null;

  useEffect(() => {
    if (data && approvedNow(previous.current, data)) {
      close();
      toast(`Joined ${data.name}`);
    }
    previous.current = data;
  }, [data, close]);

  if (connected) {
    return (
      <>
        <div className="flex items-center gap-3 px-4 py-4">
          <p className="min-w-0 flex-1 text-[12px] text-txt">
            {`You're connected to ${data.name || peerName(data)}. Leave it first to join another.`}
          </p>
          <Button size="sm" data-autofocus onClick={leaveShare}>
            Leave
          </Button>
        </div>
        <Footer>
          <Button onClick={close}>Cancel</Button>
        </Footer>
      </>
    );
  }

  if (attempt?.state === "awaitingApproval") return <Waiting attempt={attempt} />;
  if (attempt?.state === "denied") return <Denied attempt={attempt} />;
  if (step.kind === "closed") return null;
  const { text, phase } = step;
  const ready = phase.kind === "ready";
  const joining = ready && phase.joining;

  function submit(e: FormEvent) {
    e.preventDefault();
    join();
  }

  return (
    <form onSubmit={submit} className="flex flex-col">
      <div className="flex flex-col gap-3 px-4 py-4">
        {ready ? (
          <>
            <PreviewCard preview={phase.preview} country={phase.country} joining={joining} />
            <p className="text-[12px] text-muted">{shareNotice(phase.preview.host)}</p>
          </>
        ) : (
          <LinkField text={text} phase={phase} errorId={errorId} />
        )}
      </div>
      <Footer>
        <Button onClick={close}>Cancel</Button>
        <Button
          type="submit"
          variant="primary"
          data-autofocus={ready ? true : undefined}
          disabled={!ready || joining}
          icon={joining ? Spinner : undefined}
          aria-busy={joining}
        >
          Join
        </Button>
      </Footer>
    </form>
  );
}
