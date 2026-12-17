import { keepPreviousData, useQuery, type QueryClient } from "@tanstack/react-query";
import { useTraffic } from "../store/traffic";
import { invoke } from "../lib/tauri";
import type { ScreenMapApps, ScreenMapStatus } from "../features/screenmap/types";

export const SCREENMAP_INTERVAL_MS = 2000;

export const screenmapAppsQueryKey = ["screenmap-apps"] as const;

export function screenmapQueryKey(app: string | null) {
  return ["screenmap", app] as const;
}

const recordingKey = ["screenmap-recording"] as const;

export function updateRecording(client: QueryClient, active: boolean) {
  if (client.getQueryData(recordingKey) === active) return;
  client.setQueryData(recordingKey, active);
  void client.invalidateQueries({ queryKey: screenmapAppsQueryKey });
  void client.invalidateQueries({ queryKey: ["screenmap"] });
}

export function useRecording() {
  const captureOn = useTraffic((s) => s.captureOn);
  return useQuery({
    queryKey: recordingKey,
    queryFn: () => invoke<boolean>("screenmap_recording"),
    enabled: captureOn,
    staleTime: Infinity,
    retry: 0,
  });
}

export function useScreenMapApps(poll = false) {
  return useQuery({
    queryKey: screenmapAppsQueryKey,
    queryFn: () => invoke<ScreenMapApps>("screenmap_apps"),
    refetchInterval: poll ? SCREENMAP_INTERVAL_MS : false,
    refetchOnWindowFocus: false,
    placeholderData: keepPreviousData,
    retry: 0,
  });
}

export function useScreenMap(app: string | null, poll = false, enabled = true) {
  return useQuery({
    queryKey: screenmapQueryKey(app),
    enabled,
    queryFn: () => invoke<ScreenMapStatus>("screenmap_current", { app }),
    refetchInterval: poll ? SCREENMAP_INTERVAL_MS : false,
    refetchOnWindowFocus: false,
    placeholderData: keepPreviousData,
    retry: 0,
  });
}

export function screenshotQueryKey(app: string, name: string, version: number) {
  return ["screenmap-screen", app, name, version] as const;
}

export function useScreenshot(app: string, name: string, version: number) {
  return useQuery({
    queryKey: screenshotQueryKey(app, name, version),
    queryFn: () => invoke<string | null>("screenmap_screen", { mapApp: app, name }),
    enabled: version > 0,
    staleTime: Infinity,
    retry: 0,
  });
}

export function screenRequestsQueryKey(app: string, screen: string) {
  return ["screenmap-requests", app, screen] as const;
}

export function useScreenRequests(app: string, screen: string, enabled: boolean) {
  return useQuery({
    queryKey: screenRequestsQueryKey(app, screen),
    queryFn: () => invoke<number[]>("screenmap_requests", { app, screen }),
    enabled,
    refetchInterval: enabled ? SCREENMAP_INTERVAL_MS : false,
    refetchOnWindowFocus: false,
    placeholderData: keepPreviousData,
    retry: 0,
  });
}
