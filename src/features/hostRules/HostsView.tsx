import { HostRulesPanel } from "./HostRulesPanel";

export function HostsView() {
  return (
    <section aria-label="Hosts" className="panel h-full overflow-y-auto">
      <div className="flex max-w-[1180px] flex-col gap-4 px-6 pb-6 pt-3">
        <h2 className="text-[13px] font-semibold text-txt">Hosts</h2>
        <HostRulesPanel />
      </div>
    </section>
  );
}
