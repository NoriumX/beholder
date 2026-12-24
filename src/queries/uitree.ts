import { useQuery } from "@tanstack/react-query";
import { invoke } from "../lib/tauri";
import type { UiSnapshot } from "../features/uitree/types";

export function useUiTree(serial: string | null, avd: string | null) {
  return useQuery({
    queryKey: ["uitree", serial, avd],
    queryFn: async () => (await invoke<UiSnapshot | undefined>("ui_tree", { serial })) ?? { roots: [], screen: null },
    enabled: false,
    staleTime: Infinity,
    retry: 0,
  });
}
