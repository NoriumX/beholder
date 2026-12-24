import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "../lib/tauri";
import { qError } from "../lib/query";
import { toast } from "../components/ui/toast";
import { deviceChoices } from "../features/mocks/mocks";
import type { MockEntry } from "../features/mocks/types";
import { useAdbDevicesQuery } from "./devices";
import { useAvdsQuery } from "./emulators";

export const mocksQueryKey = ["mocks"] as const;

export function useMocks(live = false) {
  return useQuery({
    queryKey: mocksQueryKey,
    queryFn: () => invoke<MockEntry[]>("mocks_read"),
    refetchInterval: live ? 1500 : false,
    retry: 0,
  });
}

export function useMockDevices() {
  const mocks = useMocks();
  const avds = useAvdsQuery();
  const devices = useAdbDevicesQuery();
  return deviceChoices(avds.data ?? [], devices.data ?? [], (mocks.data ?? []).flatMap((m) => m.devices));
}

export function useDeviceNames(ids: string[]) {
  const avds = useAvdsQuery();
  const devices = useAdbDevicesQuery();
  const known = deviceChoices(avds.data ?? [], devices.data ?? [], ids);
  return (id: string) => known.find((d) => d.id === id)?.label ?? id;
}

export function useMockAction(command: "mocks_save" | "mocks_enable" | "mocks_remove") {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (args: Record<string, unknown>) => invoke<void>(command, args),
    onSettled: () => client.invalidateQueries({ queryKey: mocksQueryKey }),
    onError: (e) => toast(qError(e) ?? "Could not change the mock.", "danger"),
  });
}
