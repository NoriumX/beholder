import type { AvdInfo, Device } from "../../store/types";
import type { TargetKind, View } from "../../store/traffic";
import { sessionOf, type DeviceSession } from "../../queries/deviceSessions";

export interface Target {
  serial: string | null;
  avd: string | null;
  name: string | null;
  kind: TargetKind | null;
  chosenAt: number;
}

export interface DeviceTab {
  id: string;
  serial: string | null;
  avd: string | null;
  name: string;
  kind: TargetKind;
  session: DeviceSession | null;
}

const MIXED: View[] = ["requests", "websockets", "metrics"];
const SINGLE: View[] = ["apks", "database", "console", "uitree"];

export const canMix = (view: View) => MIXED.includes(view);
export const hasTabs = (view: View) => canMix(view) || SINGLE.includes(view);

export const spaced = (avd: string | null) => avd?.replace(/_/g, " ");

export function isTarget(tab: DeviceTab, target: Target): boolean {
  return target.avd ? tab.avd === target.avd : target.serial != null && tab.serial === target.serial;
}

export function sameDevice(a: DeviceTab | null, b: DeviceTab | null): boolean {
  return a?.id === b?.id && a?.serial === b?.serial;
}

export function isConnected(tabs: DeviceTab[], device: DeviceTab): boolean {
  return tabs.some((tab) => tab.serial != null && sameDevice(tab, device));
}

export function deviceName(tab: DeviceTab): string | null {
  return tab.kind === "emulator" ? tab.avd : tab.id;
}

export function isFrom(tab: DeviceTab, serial: string, device: string | null): boolean {
  const name = deviceName(tab);
  return tab.serial === serial && (device == null || name == null || device === name);
}

export function deviceTabs(
  { devices, avds, sessions, target, booting, readAt }:
  { devices: Device[]; avds: AvdInfo[]; sessions: DeviceSession[]; target: Target; booting: string | null; readAt: number },
): DeviceTab[] {
  const tabs = devices.filter((d) => d.state === "Online").map((device): DeviceTab => {
    const { serial } = device;
    if (!device.is_emulator) {
      return { id: serial, serial, avd: null, name: device.model ?? serial, kind: "device", session: sessionOf(sessions, serial, null) };
    }
    const avd = avds.find((a) => a.serial === serial)?.name ?? (serial === target.serial ? target.avd : null);
    return { id: avd ?? serial, serial, avd, name: spaced(avd) ?? device.model ?? serial, kind: "emulator", session: sessionOf(sessions, serial, avd) };
  });
  const online = new Set(tabs.map((tab) => tab.serial));
  const free = (serial: string | null) => (online.has(serial) ? null : serial);
  for (const session of sessions) {
    if (tabs.some((tab) => tab.session === session)) continue;
    const { serial, device } = session;
    const emulator = serial.startsWith("emulator-");
    tabs.push({ id: device, serial: free(serial), avd: emulator && device !== serial ? device : null, name: spaced(device) ?? device, kind: emulator ? "emulator" : "device", session });
  }
  const opening = target.serial == null ? target.avd != null : readAt <= target.chosenAt;
  if (opening && !tabs.some((tab) => isTarget(tab, target))) {
    const id = target.avd ?? target.serial;
    if (id) tabs.push({ id, serial: free(target.serial), avd: target.avd, name: spaced(target.avd) ?? target.name ?? id, kind: target.kind ?? "emulator", session: null });
  }
  if (booting && !tabs.some((tab) => tab.avd === booting)) {
    tabs.push({ id: booting, serial: null, avd: booting, name: spaced(booting) ?? booting, kind: "emulator", session: null });
  }
  return tabs;
}

export function keepOrder(tabs: DeviceTab[], seen: string[]): DeviceTab[] {
  for (const { id } of tabs) if (!seen.includes(id)) seen.push(id);
  return [...tabs].sort((a, b) => seen.indexOf(a.id) - seen.indexOf(b.id));
}

export function nextTarget(tabs: DeviceTab[], target: Target): DeviceTab | null {
  const chosen = tabs.find((tab) => isTarget(tab, target));
  if (chosen) return chosen.serial === target.serial && chosen.avd === target.avd ? null : chosen;
  return tabs.find((tab) => tab.session?.capturing) ?? tabs[0] ?? null;
}
