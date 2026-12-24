import { useCallback } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "../lib/tauri";
import type { Device } from "../store/types";

export const DEVICES_STALE_MS = 30_000;
const DEVICES_WATCH_MS = 5_000;

export function useAdbDevicesQuery(watch = false) {
  return useQuery({
    queryKey: ["adb-devices"],
    queryFn: () => invoke<Device[]>("list_devices"),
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
