import { ChevronDown, Shield } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Menu } from "../../components/ui/Menu";
import { toast } from "../../components/ui/toast";
import { qError } from "../../lib/query";
import { useLab, useLabCommand } from "../../queries/lab";
import { environmentTitle, guardPath, stored } from "./environment";

export function GuardInLab({ method, path }: { method: string; path: string }) {
  const lab = useLab();
  const save = useLabCommand<{ file: string; environment: unknown }, string>("lab_save_environment");
  const environments = lab.data?.environments ?? [];
  if (environments.length === 0 || ["GET", "HEAD", "OPTIONS"].includes(method.toUpperCase())) return null;
  const pattern = guardPath(path);
  const rule = { method: method.toUpperCase(), path: pattern };
  return (
    <Menu
      items={environments.map((env) => {
        const requests = env.guard?.requests ?? [];
        const has = requests.some((r) => r.method === rule.method && r.path === rule.path);
        return {
          key: env.file,
          label: has ? `${environmentTitle(env.file)} (already blocked)` : `Block in ${environmentTitle(env.file)}`,
          icon: Shield,
          disabled: has,
          onSelect: () =>
            save.mutate(
              { file: env.file, environment: stored({ ...env, guard: { ...env.guard, requests: [...requests, rule] } }) },
              {
                onSuccess: () => toast(`Lab runs in ${environmentTitle(env.file)} now refuse ${rule.method} ${rule.path}`),
                onError: (e) => toast(qError(e) ?? "Could not block the request", "danger"),
              },
            ),
        };
      })}
      onClose={() => {}}
      trigger={(t) => (
        <Button
          ref={t.ref}
          size="sm"
          icon={Shield}
          onClick={t.onClick}
          aria-haspopup={t["aria-haspopup"]}
          aria-expanded={t["aria-expanded"]}
          title={`Refuse ${rule.method} ${pattern} during Lab runs`}
          className="shrink-0 whitespace-nowrap"
        >
          <span className="@max-[410px]/detail:sr-only">Block in Lab</span>
          <ChevronDown size={12} />
        </Button>
      )}
    />
  );
}
