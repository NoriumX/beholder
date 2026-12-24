import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "../lib/tauri";
import { useTraffic } from "../store/traffic";
import { optimisticSnapshot, toPayload, type HostRulesSnapshot, type HostRulesState } from "../features/hostRules/rules";

export const HOST_RULES_POLL_MS = 2000;

export const hostRulesQueryKey = ["host-rules"] as const;
const hostRulesMutationKey = ["set-host-rules"] as const;

export function useHostRules() {
  const captureOn = useTraffic((s) => s.captureOn);
  return useQuery({
    queryKey: hostRulesQueryKey,
    queryFn: () => invoke<HostRulesSnapshot>("host_rules"),
    refetchInterval: captureOn ? HOST_RULES_POLL_MS : false,
    retry: 0,
  });
}

export function useSetHostRules() {
  const client = useQueryClient();
  return useMutation({
    mutationKey: hostRulesMutationKey,
    mutationFn: (state: HostRulesState) => invoke<HostRulesSnapshot>("set_host_rules", toPayload(state)),
    onMutate: async (rules) => {
      await client.cancelQueries({ queryKey: hostRulesQueryKey });
      const previous = client.getQueryData<HostRulesSnapshot>(hostRulesQueryKey);
      if (previous) client.setQueryData(hostRulesQueryKey, optimisticSnapshot(previous, rules));
      return { previous };
    },
    onError: (_error, _rules, context) => {
      if (context?.previous) client.setQueryData(hostRulesQueryKey, context.previous);
    },
    onSuccess: (snapshot) => {
      if (client.isMutating({ mutationKey: hostRulesMutationKey }) <= 1) {
        client.setQueryData(hostRulesQueryKey, snapshot);
      }
    },
  });
}
