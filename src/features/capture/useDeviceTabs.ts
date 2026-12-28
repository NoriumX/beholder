import { useMemo } from "react";
import { useAdbDevicesQuery } from "../../queries/devices";
import { useDeviceSessions } from "../../queries/deviceSessions";
import { useAvdsQuery } from "../../queries/emulators";
import { useDeviceNames } from "../../queries/mocks";
import { useTraffic } from "../../store/traffic";
import type { AvdInfo, Device } from "../../store/types";
import { deviceTabs, isTarget, keepOrder, type DeviceTab, type Target } from "./deviceTabs";

const NO_DEVICES: Device[] = [];
const NO_AVDS: AvdInfo[] = [];
const seenTabs: string[] = [];

export function useTarget(): Target {
  const serial = useTraffic((s) => s.targetSerial);
  const avd = useTraffic((s) => s.targetAvd);
  const name = useTraffic((s) => s.targetName);
  const kind = useTraffic((s) => s.targetKind);
  const chosenAt = useTraffic((s) => s.targetAt);
  return useMemo(() => ({ serial, avd, name, kind, chosenAt }), [serial, avd, name, kind, chosenAt]);
}

export function chooseTab(tab: DeviceTab) {
  useTraffic.getState().setTarget(tab.serial, tab.kind === "emulator" ? tab.avd : tab.name, tab.kind);
}

export function useDeviceTabs() {
  const target = useTarget();
  const sessions = useDeviceSessions();
  const { data: devices = NO_DEVICES, dataUpdatedAt: readAt } = useAdbDevicesQuery();
  const { data: avds = NO_AVDS } = useAvdsQuery();
  const seen = useTraffic((s) => Object.keys(s.deviceTotals).join("\n"));
  const all = useTraffic((s) => s.allDevices);
  const booting = useTraffic((s) => (s.onboarding?.booted ? null : s.onboarding?.avdName ?? null));
  const tabs = useMemo(
    () => keepOrder(deviceTabs({ devices, avds, sessions, target, booting, readAt }), seenTabs),
    [devices, avds, sessions, target, booting, readAt],
  );
  const chosen = tabs.find((tab) => isTarget(tab, target)) ?? null;
  const several = new Set([...tabs.map((tab) => tab.session?.device ?? tab.id), ...seen.split("\n").filter(Boolean)]).size > 1;
  return { target, tabs, chosen, several, all: several && (all || !chosen) };
}

export function useDeviceFilter() {
  const { chosen, several, all } = useDeviceTabs();
  const seen = useTraffic((s) => Object.keys(s.deviceTotals).join("\n"));
  const deviceName = useDeviceNames(seen.split("\n"));
  const device = all || !several || !chosen ? null : chosen.session?.device ?? chosen.id;
  return { device, several, deviceName };
}
