import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { invoke } from "../lib/tauri";
import type { ScreenMapApps, ScreenMapStatus } from "../features/screenmap/types";

export const SCREENMAP_INTERVAL_MS = 2000;

export const screenmapAppsQueryKey = ["screenmap-apps"] as const;

export function screenmapQueryKey(app: string | null) {
  return ["screenmap", app] as const;
}

export function useScreenMapApps() {
  return useQuery({
    queryKey: screenmapAppsQueryKey,
    queryFn: () => invoke<ScreenMapApps>("screenmap_apps"),
    refetchInterval: SCREENMAP_INTERVAL_MS,
    placeholderData: keepPreviousData,
    retry: 0,
  });
}

export function useScreenMap(app: string | null, poll = true) {
  return useQuery({
    queryKey: screenmapQueryKey(app),
    queryFn: () => invoke<ScreenMapStatus>("screenmap_current", { app }),
    refetchInterval: poll ? SCREENMAP_INTERVAL_MS : false,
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
    refetchInterval: SCREENMAP_INTERVAL_MS,
    placeholderData: keepPreviousData,
    retry: 0,
  });
}
