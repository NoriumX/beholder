import { useEffect, useRef, type KeyboardEvent } from "react";
import { FlaskConical, Smartphone } from "lucide-react";
import { useTraffic } from "../../store/traffic";
import { testName } from "../lab/summary";
import type { DeviceTab } from "./deviceTabs";
import { chooseTab } from "./useDeviceTabs";

function shortTest(path: string): string {
  return testName(path).replace(/\.toml$/, "").split("/").pop() ?? path;
}

export function DeviceStrip({ tabs, chosen, all, withAll }: {
  tabs: DeviceTab[];
  chosen: DeviceTab | null;
  all: boolean;
  withAll: boolean;
}) {
  const setAllDevices = useTraffic((s) => s.setAllDevices);
  const packages = useTraffic((s) => s.packages);
  const ref = useRef<HTMLDivElement>(null);
  const current = all ? "" : chosen?.id;

  useEffect(() => {
    ref.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [current]);

  function pick(tab: DeviceTab) {
    setAllDevices(false);
    chooseTab(tab);
  }

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (!step) return;
    const buttons = [...e.currentTarget.querySelectorAll<HTMLButtonElement>('[role="tab"]')];
    const at = buttons.indexOf(e.target as HTMLButtonElement);
    const next = buttons[(at + step + buttons.length) % buttons.length];
    e.preventDefault();
    next?.focus();
    next?.click();
  }

  return (
    <div ref={ref} role="tablist" aria-label="Device" onKeyDown={onKeyDown} className="device-strip">
      {withAll && (
        <button type="button" role="tab" aria-selected={all} tabIndex={all ? 0 : -1} onClick={() => setAllDevices(true)} className="device-tab focus-ring">
          All
        </button>
      )}
      {tabs.map((tab) => {
        const selected = !all && tab.id === chosen?.id;
        const { session } = tab;
        const app = session?.capturing ? session.package : tab.serial ? packages[tab.serial] : null;
        return (
          <button
            key={tab.id}
            type="button"
            role="tab"
            aria-selected={selected}
            tabIndex={selected ? 0 : -1}
            onClick={() => pick(tab)}
            title={app ? `Only ${app} is captured` : session?.test ? `${tab.name} is running ${testName(session.test)}` : undefined}
            className="device-tab focus-ring"
          >
            <span className="relative">
              <Smartphone size={15} aria-hidden="true" />
              {session?.capturing && <i role="img" aria-label="Capturing" />}
            </span>
            <span className="max-w-44 truncate">{tab.name}</span>
            {app && selected && <span className="max-w-36 truncate font-mono text-[11px] font-normal text-muted max-[1000px]:hidden">{app}</span>}
            {session?.testing && (
              <em>
                <FlaskConical size={13} aria-label="Lab test running" />
                {session.test && <span className="max-w-36 truncate">{shortTest(session.test)}</span>}
              </em>
            )}
          </button>
        );
      })}
    </div>
  );
}
