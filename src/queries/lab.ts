import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "../lib/tauri";
import type { Lab, LabArgent, LabReadyCheck, LabRunOptions } from "../features/lab/types";

export const labQueryKey = ["lab"] as const;

export function useLab() {
  return useQuery({
    queryKey: labQueryKey,
    queryFn: () => invoke<Lab | null>("lab_read"),
    refetchInterval: (query) => ((query.state.data?.runs ?? []).some((r) => !r.done) ? 1000 : false),
    refetchIntervalInBackground: true,
    refetchOnWindowFocus: true,
    placeholderData: keepPreviousData,
    retry: 0,
  });
}

export interface LabRunArgs {
  matrix?: string;
  matrices?: string[];
  suite?: string;
  test?: string;
  rows: string[];
  serial: string | null;
  options: LabRunOptions;
  environment?: string;
  allowWrites?: boolean;
}

export function useLabArgent() {
  return useQuery({
    queryKey: ["lab", "argent"],
    queryFn: () => invoke<LabArgent>("lab_argent"),
    staleTime: 60_000,
    retry: 0,
  });
}

export function useLabReady(environment: string | undefined, serial: string | null, version: unknown) {
  return useQuery({
    queryKey: ["lab", "ready", environment, serial, version],
    queryFn: () => invoke<LabReadyCheck[]>("lab_ready", { environment, serial }),
    enabled: Boolean(environment),
    refetchInterval: 15_000,
    retry: 0,
  });
}

export function useLabCommand<A extends object, R = void>(command: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (args: A) => invoke<R>(command, args as Record<string, unknown>),
    onSettled: () => client.invalidateQueries({ queryKey: labQueryKey }),
  });
}

export const useRunLab = () => useLabCommand<LabRunArgs>("lab_run");
export const useStopLab = () => useLabCommand<{ serial?: string }>("lab_stop");

export interface LabAssignment {
  serial: string;
  suite?: string;
  matrices?: string[];
  environment?: string;
  allowWrites?: boolean;
}

export const useRunLabParallel = () => useLabCommand<{ assignments: LabAssignment[] }>("lab_run_parallel");
