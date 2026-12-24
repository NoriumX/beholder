import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "../lib/tauri";
import { qError } from "../lib/query";
import { toast } from "../components/ui/toast";
import { useTraffic } from "../store/traffic";
import type { DataFolder, DataInUse } from "../features/data/types";

export const dataFolderKey = ["data", "folder"] as const;

export function dataInUseKey(serial: string | null, captureOn: boolean) {
  return ["data", "in-use", serial, captureOn] as const;
}

export function useDataFolder() {
  return useQuery({
    queryKey: dataFolderKey,
    queryFn: () => invoke<DataFolder>("data_read"),
    staleTime: 0,
    retry: 0,
  });
}

export function useDataInUse(live = false) {
  const serial = useTraffic((s) => s.targetSerial);
  const captureOn = useTraffic((s) => s.captureOn);
  return useQuery({
    queryKey: dataInUseKey(serial, captureOn),
    queryFn: () => invoke<DataInUse | null>("data_in_use"),
    enabled: captureOn,
    refetchInterval: live ? 1500 : false,
    staleTime: 0,
    retry: 0,
  });
}

export function useDataAction<T = void>(command: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (args: Record<string, unknown>) => invoke<T>(command, args),
    onSettled: () => client.invalidateQueries({ queryKey: ["data"] }),
    onError: (e) => toast(qError(e) ?? "Could not save the data.", "danger"),
  });
}
