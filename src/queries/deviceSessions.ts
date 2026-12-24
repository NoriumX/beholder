import { useQuery } from "@tanstack/react-query";
import { invoke, isTauri } from "../lib/tauri";
import { queryClient } from "../lib/query";

export interface DeviceSession {
  serial: string;
  device: string;
  port: number | null;
  package: string | null;
  started_at: number;
  main: boolean;
  capturing: boolean;
  testing: boolean;
  test: string | null;
  mapping: boolean;
}

export const deviceSessionsKey = ["device-sessions"] as const;

const NONE: DeviceSession[] = [];

export function useDeviceSessions(): DeviceSession[] {
  const { data } = useQuery({
    queryKey: deviceSessionsKey,
    queryFn: () => invoke<DeviceSession[]>("device_sessions"),
    staleTime: Infinity,
    refetchInterval: isTauri ? false : 1000,
    retry: 0,
  });
  return data ?? NONE;
}

export function useCapturing(): boolean {
  return useDeviceSessions().some((session) => session.capturing);
}

export function refreshDeviceSessions() {
  return Promise.all([
    queryClient.invalidateQueries({ queryKey: deviceSessionsKey }),
    queryClient.invalidateQueries({ queryKey: ["screenmap-recording"] }),
  ]);
}

export function sessionOf(sessions: DeviceSession[], serial: string | null, avd: string | null): DeviceSession | null {
  if (avd) {
    return sessions.find((s) => s.device === avd) ?? sessions.find((s) => s.serial === serial && s.device === serial) ?? null;
  }
  return sessions.find((s) => s.serial === serial) ?? null;
}
