import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "../lib/tauri";
import type { Lab, LabArgent, LabReadyCheck, LabRunOptions, LabRunning } from "../features/lab/types";

export const labQueryKey = ["lab"] as const;

type Progress = Pick<Lab, "dir" | "running" | "runs">;

export async function readLab(previous?: Lab | null): Promise<Lab | null> {
  const runs = previous?.runs;
  if (previous && runs?.some((r) => !r.done)) {
    const progress = await invoke<Progress | null>("lab_progress");
    if (progress?.dir === previous.dir && progress.runs?.length === runs.length &&
      progress.runs.every((run, i) => {
        const last = runs[i];
        return run.runId === last.runId && run.serial === last.serial && run.startedAt === last.startedAt &&
          run.done === last.done && run.results?.length === last.results?.length;
      })) {
      return { ...previous, running: progress.running, runs: progress.runs };
    }
  }
  return invoke<Lab | null>("lab_read");
}

export function useLab(live = false, enabled = true) {
  return useQuery({
    queryKey: labQueryKey,
    enabled,
    queryFn: ({ client }) => {
      const cached = client.getQueryState<Lab | null>(labQueryKey);
      return readLab(live && !cached?.isInvalidated ? cached?.data : undefined);
    },
    refetchInterval: (query) => (live && query.state.data?.runs?.some((r) => !r.done) ? 1000 : false),
    refetchOnMount: live ? "always" : true,
    refetchIntervalInBackground: false,
    refetchOnWindowFocus: (query) => live && query.state.data?.runs?.some((r) => !r.done) ? "always" : true,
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

export function useLabArgent(enabled = true) {
  return useQuery({
    queryKey: ["lab", "argent"],
    enabled,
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
export function stopTarget(run: LabRunning) {
  if (run.runId != null) return { runId: run.runId };
  const serial = run.serial || run.device;
  return serial ? { serial } : null;
}

export const useStopLab = () => useLabCommand<{ serial?: string } | { runId: number }>("lab_stop");

export interface LabAssignment {
  serial: string;
  suite?: string;
  matrices?: string[];
  environment?: string;
  allowWrites?: boolean;
}

export const useRunLabParallel = () => useLabCommand<{ assignments: LabAssignment[] }>("lab_run_parallel");
