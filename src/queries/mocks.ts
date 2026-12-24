import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "../lib/tauri";
import { qError } from "../lib/query";
import { toast } from "../components/ui/toast";
import type { MockEntry } from "../features/mocks/types";

export const mocksQueryKey = ["mocks"] as const;

export function useMocks(live = false) {
  return useQuery({
    queryKey: mocksQueryKey,
    queryFn: () => invoke<MockEntry[]>("mocks_read"),
    refetchInterval: live ? 1500 : false,
    retry: 0,
  });
}

export function useMockAction(command: "mock_save" | "mock_enable" | "mock_remove" | "mocks_off") {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (args: Record<string, unknown>) => invoke<void>(command, args),
    onSettled: () => client.invalidateQueries({ queryKey: mocksQueryKey }),
    onError: (e) => toast(qError(e) ?? "Could not change the mock.", "danger"),
  });
}
