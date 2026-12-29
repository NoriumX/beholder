import { useQuery } from "@tanstack/react-query";
import { invoke, isTauri } from "../../lib/tauri";
import { labQueryKey } from "../../queries/lab";
import type { Inventory } from "./androidPlan";

export function useLabInventory(dir: string, enabled = true) {
  return useQuery({
    queryKey: [...labQueryKey, "requirements", dir],
    queryFn: async (): Promise<Inventory> => ({
      ...(await invoke<Inventory>("lab_requirements", { dir })),
      buildChanges: await invoke<string[]>("lab_changed_builds", { dir }),
    }),
    enabled: isTauri && enabled,
    initialData: !isTauri ? { revision: "", requirements: [], proposals: {} } : undefined,
    retry: false,
  });
}
