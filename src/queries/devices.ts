import { useCallback } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "../lib/tauri";
import type { Device } from "../store/types";

export const DEVICES_STALE_MS = 30_000;
const DEVICES_WATCH_MS = 5_000;
const MISSED_READ_MS = 2_000;

const online = (devices: Device[]) => devices.filter((d) => d.state === "Online").map((d) => d.serial);

export async function readDevices(before: Device[] = []): Promise<Device[]> {
  const now = await invoke<Device[]>("list_devices");
  const seen = online(now);
  if (online(before).every((serial) => seen.includes(serial))) return now;
  await new Promise((done) => setTimeout(done, MISSED_READ_MS));
  return invoke<Device[]>("list_devices");
}

export function useAdbDevicesQuery(watch = false) {
  return useQuery({
    queryKey: ["adb-devices"],
    queryFn: ({ client }) => readDevices(client.getQueryData(["adb-devices"])),
    staleTime: DEVICES_STALE_MS,
    refetchInterval: watch ? DEVICES_WATCH_MS : false,
  });
}

export function useInvalidateDevices() {
  const queryClient = useQueryClient();
  return useCallback(
    () =>
      Promise.all([
        queryClient.invalidateQueries({ queryKey: ["adb-devices"] }),
        queryClient.invalidateQueries({ queryKey: ["avds"] }),
      ]),
    [queryClient],
  );
}
