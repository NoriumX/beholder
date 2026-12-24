import { useState } from "react";
import clsx from "clsx";
import { ArrowRight, Play, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Select } from "../../components/ui/Select";
import { useAvdsQuery } from "../../queries/emulators";
import { useMocks } from "../../queries/mocks";
import { useTraffic } from "../../store/traffic";
import type { HttpExchange } from "../../store/types";
import { textMismatch } from "../canvas/canvas";
import { useMockEditor } from "../mocks/store";
import { columnTitle, expected, explain, isProblem, mainSteps, picture, pictures, readable, sameColumn, stepLine, subject, type Row } from "./combos";
import type { Named } from "./environment";
import { RequestLine, Shot, STATE_LABEL, StatePill } from "./LabPieces";
import { requestFailed, seconds, when } from "./summary";
import { useLabSession } from "./setupStore";
import type { LabColumn, LabRun, LabStep } from "./types";

const heading = "mb-2 font-medium text-txt";

function wanted(step: LabStep): string {
  const mismatch = textMismatch(step.reason);
  if (mismatch) return `“${mismatch.expected}”`;
  return /^hidden\s/.test(step.target ?? "") ? `No ${subject(step.target)}` : subject(step.target);
}

export function findExchange(exchanges: Iterable<HttpExchange>, line: string, run: Pick<LabRun, "startedAt" | "durationMs" | "device">, avds: { name: string; serial?: string | null }[] = []): HttpExchange | undefined {
  const names = [run.device, avds.find((a) => a.serial === run.device)?.name];
  let found: HttpExchange | undefined;
  for (const item of exchanges) {
    const { method, path, started_at } = item.request;
    if (item.device && !names.includes(item.device)) continue;
    if (started_at >= run.startedAt && started_at <= run.startedAt + run.durationMs && line.startsWith(`${method} ${path} `)) found = item;
  }
  return found;
}

function Why({ run }: { run: LabRun }) {
  const problem = explain(run);
  const { request } = problem;
  const mock = useMocks().data?.find((m) => m.id === request?.mock);
  const exchanges = useTraffic((s) => s.exchanges);
  const avds = useAvdsQuery().data;
  const exchange = request && !mock ? findExchange(exchanges.values(), request.line, run, avds) : undefined;
  function openMock() {
    if (!mock) return;
    useTraffic.getState().setActiveView("mocks");
    useMockEditor.getState().open({ mock });
  }
  return (
    <div>
      <p className={heading}>Why</p>
      <p className="break-words text-[13px] leading-relaxed text-txt">{problem.line}</p>
      {request && (
        <>
          <p className="mb-1.5 mt-3 text-muted">Last request that failed before that</p>
          <div className="flex min-h-10 items-center gap-2 rounded-[8px] bg-surface-2/60 py-1.5 pl-2.5 pr-1.5">
            <span className="min-w-0 flex-1"><RequestLine line={request.line} mock={Boolean(request.mock)} /></span>
            {mock && <Button onClick={openMock}>Open mock</Button>}
            {exchange && <Button onClick={() => useTraffic.getState().requestSelect(exchange.id)}>Open request</Button>}
          </div>
        </>
      )}
    </div>
  );
}

function Steps({ run }: { run: LabRun }) {
  const steps = mainSteps(run);
  if (!steps.length) return null;
  return (
    <div>
      <p className={heading}>{run.signIn ? "Sign-in steps" : "Steps"}</p>
      <ol className="overflow-hidden rounded-[10px] border border-line">
        {steps.map((step) => {
          const failed = step.status === "fail" || step.status === "error";
          const requests = step.requests ?? [];
          const shown = [...requests].sort((a, b) => Number(requestFailed(b)) - Number(requestFailed(a))).slice(0, 3);
          return (
            <li key={step.index} className={clsx("border-b border-line px-3 py-2.5 last:border-0", failed && "bg-danger/10", step.status === "skip" && "opacity-55")}>
              <span className="flex items-baseline gap-3">
                <span className={clsx("min-w-0 flex-1 break-words", step.kind === "echo" ? "text-muted" : "text-txt")}>{stepLine(step)}</span>
                {step.durationMs != null && step.kind !== "echo" && <span className="shrink-0 tabular-nums text-muted">{seconds(step.durationMs)}</span>}
              </span>
              {shown.length > 0 && (
                <span className="mt-1.5 flex flex-col gap-1">
                  {shown.map((line, i) => <RequestLine key={i} line={line} mock={Boolean(step.mocks?.[line])} />)}
                  {requests.length > shown.length && <span className="text-muted">and {requests.length - shown.length} more</span>}
                </span>
              )}
            </li>
          );
        })}
      </ol>
    </div>
  );
}

export function LabDetail({ lab, row, column, busy, onClose, onRun }: { lab: Named; row: Row; column?: LabColumn; busy: boolean; onClose: () => void; onRun: () => void }) {
  const results = row.cells.flatMap((cell) => cell.results.flatMap((result) => (result.run ? [{ ...result, run: result.run, column: cell.column }] : [])));
  const first = results.findIndex((r) => (!column || sameColumn(r.column, column)) && isProblem(r.state));
  const start = first >= 0 ? first : Math.max(0, results.findIndex((r) => !column || sameColumn(r.column, column)));
  const [chosen, setChosen] = useState<number | null>(null);
  const result = results[chosen ?? start] ?? results[start];
  const run = result?.run;
  const bad = run && isProblem(result.state);
  const { step } = bad ? explain(run) : { step: null };
  const screens = run ? pictures(run) : [];
  const showed = step ? (picture(step) ?? [...screens].reverse().map(picture)[0]) : undefined;
  const openLibrary = useLabSession((s) => s.selectTest);
  return (
    <section aria-label={row.title} className="panel anim-slide-in-right flex w-[430px] shrink-0 flex-col text-[12px]">
      <header className="flex h-[51px] shrink-0 items-center gap-2.5 border-b border-line px-4">
        <StatePill state={result?.state ?? row.state} />
        <h3 title={row.id} className="min-w-0 flex-1 truncate text-[13px] font-semibold text-txt">{row.title}</h3>
        <Button icon={Play} disabled={busy} onClick={onRun}>{run ? "Run again" : "Run"}</Button>
        <Button size="icon" icon={X} aria-label="Close" title="Close" onClick={onClose} />
      </header>
      <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto p-4">
        {results.length > 1 && (
          <Select aria-label="Result" value={chosen ?? start} onChange={(e) => setChosen(Number(e.target.value))}>
            {results.map((r, i) => (
              <option key={i} value={i}>{[`${STATE_LABEL[r.state]}: ${columnTitle(lab, r.column)}`, r.variant && readable(r.variant)].filter(Boolean).join(", ")}</option>
            ))}
          </Select>
        )}
        {!run && <p className="text-muted">Not run yet.</p>}
        {step && showed && (
          <div className="grid grid-cols-2 gap-3">
            {([["Should show", expected(row, run!, step), wanted(step)], ["Showed", { path: showed, taken: run!.startedAt }, ""]] as const).map(([label, shot, text], i) => (
              <figure key={label} className="flex flex-col items-center gap-2.5 rounded-[10px] bg-surface-2/60 pb-4 pt-3">
                <figcaption className={clsx("font-medium", i ? "text-danger" : "text-txt")}>{label}</figcaption>
                <Shot {...shot} label={label} width={126} bad={Boolean(i)}>{shot ? undefined : text}</Shot>
              </figure>
            ))}
          </div>
        )}
        {bad && <Why key={run.startedAt} run={run} />}
        {screens.length > 0 && (
          <div>
            <p className={heading}>Screens</p>
            <div className="map-canvas flex items-center gap-1.5 overflow-x-auto rounded-[10px] border border-line p-4">
              {screens.map((s, i) => (
                <div key={s.index} className="flex shrink-0 items-center gap-1.5">
                  <Shot path={picture(s)} taken={run!.startedAt} label={stepLine(s)} width={82} bad={s === step} />
                  {i < screens.length - 1 && <ArrowRight size={14} className="text-muted" />}
                </div>
              ))}
            </div>
          </div>
        )}
        {run && <Steps run={run} />}
        <div className="flex items-center gap-2 text-muted">
          <span className="min-w-0 flex-1 truncate">{run?.durationMs ? `Ran ${when(run.startedAt)}${run.device ? ` on ${run.device}` : ""}` : ""}</span>
          <Button onClick={() => openLibrary(row.matrix?.test ?? row.id)}>Open in Library</Button>
        </div>
      </div>
    </section>
  );
}
