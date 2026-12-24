import { useQuery } from "@tanstack/react-query";
import { invoke } from "../lib/tauri";
import type { DeviceReport } from "../store/types";
import { readDevices } from "./devices";

export function useDeviceProbeQuery(serial: string, online: boolean) {
  return useQuery({
    queryKey: ["device-probe", serial],
    queryFn: () => invoke<DeviceReport>("probe_device", { serial }),
    enabled: online,
    retry: 0,
    staleTime: 0,
  });
}

export function useDeviceAppsQuery(serial: string, enabled: boolean) {
  return useQuery({
    queryKey: ["device-apps", serial],
    queryFn: () => invoke<{ package: string }[]>("console_apps", { serial }),
    enabled,
  });
}

export function useWatchedDevicesQuery() {
  return useQuery({
    queryKey: ["adb-devices"],
    queryFn: ({ client }) => readDevices(client.getQueryData(["adb-devices"])),
    refetchInterval: 3000,
  });
}
