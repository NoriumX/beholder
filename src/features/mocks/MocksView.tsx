import { useState } from "react";
import clsx from "clsx";
import { ArrowLeftRight, Plus, PowerOff, Replace, RotateCcw } from "lucide-react";
import { qError } from "../../lib/query";
import { useTraffic } from "../../store/traffic";
import { useMockAction, useMocks } from "../../queries/mocks";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Input } from "../../components/ui/Input";
import { Toggle } from "../../components/ui/Toggle";
import { canRepeat, describeMock, joinPath } from "./mocks";
import { useMockEditor } from "./store";
import type { MockEntry } from "./types";

function MockRow({ mock, captureOn }: { mock: MockEntry; captureOn: boolean }) {
  const enable = useMockAction("mock_enable");
  const openMock = useMockEditor((s) => s.openMock);
  const name = `${mock.method} ${joinPath(mock)}`;
  return (
    <li className="flex items-center gap-3 px-3 hover:bg-surface-2/60">
      <Toggle checked={mock.enabled} disabled={enable.isPending} label={`Mock ${name}`} onChange={(enabled) => enable.mutate({ id: mock.id, enabled })} />
      <button type="button" onClick={() => openMock(mock)} aria-label={`Edit mock ${name}`} className="focus-ring flex min-w-0 flex-1 items-center gap-3 rounded-[8px] py-2.5 text-left">
        <span className={clsx("min-w-0 flex-1", !mock.enabled && "opacity-60")}>
          <span className="block break-words font-mono text-txt"><span className="text-muted">{mock.method}</span> {joinPath(mock)}</span>
          <span className="mt-0.5 block break-words text-muted">
            {mock.host ?? "Any server"}
            {mock.body_contains && <> · contains <span className="font-mono">{mock.body_contains}</span></>}
          </span>
        </span>
        <span className="w-[170px] shrink-0 text-right">
          <span className="block text-txt">{mock.enabled ? describeMock(mock) : "Real server"}</span>
          <span className="mt-0.5 block text-muted">
            {!mock.enabled ? `Off: ${describeMock(mock)}` : mock.hits > 0 ? `Used ${mock.hits} ${mock.hits === 1 ? "time" : "times"}` : captureOn ? "Not used yet" : "Waiting for a capture"}
          </span>
        </span>
      </button>
      {canRepeat(mock) && (
        <Button icon={RotateCcw} title="The next request gets the first answer" disabled={enable.isPending} onClick={() => enable.mutate({ id: mock.id, enabled: true })}>Start again</Button>
      )}
    </li>
  );
}

export function MocksView() {
  const captureOn = useTraffic((s) => s.captureOn);
  const query = useMocks(captureOn);
  const off = useMockAction("mocks_off");
  const openNew = useMockEditor((s) => s.openNew);
  const [search, setSearch] = useState("");
  const mocks = query.data ?? [];
  const on = mocks.filter((m) => m.enabled).length;
  const text = search.trim().toLowerCase();
  const shown = mocks.filter((m) => `${m.method} ${m.host ?? ""}${joinPath(m)} ${describeMock(m)}`.toLowerCase().includes(text));

  if (query.isPending) return <div role="status" className="p-5 text-[12px] text-muted">Loading…</div>;
  return (
    <section aria-label="Mocks" className="panel h-full overflow-y-auto text-[12px]">
      <div className="mx-auto flex min-h-full max-w-[860px] flex-col gap-4 px-6 py-5">
        {query.isError ? (
          <ErrorBox message={qError(query.error) ?? "Could not read the mocks."} />
        ) : mocks.length === 0 ? (
          <div className="m-auto flex max-w-[400px] flex-col items-center gap-4 pb-16 text-center">
            <span className="grid h-12 w-12 place-items-center rounded-full bg-surface-2 text-accent"><Replace size={22} aria-hidden="true" /></span>
            <div>
              <h2 className="text-[15px] font-semibold text-txt">Change what your app gets</h2>
              <p className="mt-1.5 text-[13px] leading-relaxed text-muted">Open any request your app made and press Mock. Beholder answers that one, and everything else keeps using the real server.</p>
            </div>
            <div className="flex gap-2">
              <Button variant="primary" icon={ArrowLeftRight} onClick={() => useTraffic.getState().setActiveView("requests")}>Choose a request</Button>
              <Button icon={Plus} onClick={openNew}>Write one by hand</Button>
            </div>
          </div>
        ) : (
          <>
            <header className="flex flex-wrap items-center gap-2">
              <div className="min-w-[220px] flex-1">
                <h2 className="text-[15px] font-semibold text-txt">Mocks</h2>
                <p className="mt-0.5 text-muted">{on === 0 ? "All off. Your app uses the real server." : "Beholder answers these. Everything else uses the real server."}</p>
              </div>
              {on > 0 && <Button icon={PowerOff} disabled={off.isPending} onClick={() => off.mutate({})}>Turn all off</Button>}
              <Button icon={Plus} onClick={openNew}>New mock</Button>
            </header>
            {mocks.length > 8 && <Input type="search" aria-label="Search mocks" placeholder="Search mocks" value={search} onChange={(e) => setSearch(e.target.value)} />}
            <ul className="-mx-3 flex flex-col divide-y divide-line">
              {shown.map((mock) => <MockRow key={mock.id} mock={mock} captureOn={captureOn} />)}
            </ul>
            {shown.length === 0 && <p className="text-muted">No mock matches your search.</p>}
          </>
        )}
      </div>
    </section>
  );
}
