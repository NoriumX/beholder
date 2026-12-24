import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Check, Plus } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Input } from "../../components/ui/Input";
import { invoke } from "../../lib/tauri";
import { labQueryKey } from "../../queries/lab";
import { accountState, isSecretName, secretLabel, stored } from "./environment";
import type { LabEnvironment } from "./types";

export function TestAccount({ env, saved }: { env: LabEnvironment; saved: string[] }) {
  const client = useQueryClient();
  const [adding, setAdding] = useState("");
  const [pending, setPending] = useState("");
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const { names, unsupported, canUnlink } = accountState(env, saved);
  const valid = isSecretName(adding) && !names.includes(adding);
  const busy = !!pending;

  async function link(secrets: string[]) {
    await invoke("lab_save_environment", { file: env.file, environment: { ...stored(env), secrets } });
  }

  async function update(action: string, work: () => Promise<void>, message: string) {
    if (busy) return;
    setError("");
    setNotice("");
    setPending(action);
    try {
      await work();
      await client.invalidateQueries({ queryKey: labQueryKey });
      setNotice(message);
    } catch {
      setError("Could not finish saving. Check that the Lab folder is writable and try again.");
    } finally {
      setPending("");
    }
  }

  return (
    <div className="flex min-w-0 flex-col gap-3">
      <p className="text-[12px] text-muted">Save the user ID and password separately. Argent stores the values locally. A saved value still needs a sign-in test.</p>
      {unsupported && (
        <div role="alert" className="flex flex-wrap items-center gap-2 rounded-lg bg-warn/10 p-3 text-[12px] text-warn">
          <p className="min-w-[160px] flex-1">Argent cannot use a numeric ID as a key. Save both login fields, then unlink unsupported names. This keeps the original values on disk.</p>
          <Button size="sm" disabled={!canUnlink || busy} onClick={() => update("unlink", () => link(names), "Unsupported names unlinked.")}>
            Unlink unsupported names
          </Button>
        </div>
      )}
      {names.map((name) => (
        <SecretRow
          key={name}
          name={name}
          saved={saved.includes(name)}
          pending={pending}
          save={(value, clear) => update(name, async () => {
            await invoke("lab_set_secret", { name, value });
            if (!env.secrets?.includes(name)) await link([...(env.secrets ?? []), name]);
            clear();
          }, `${secretLabel(name)} saved.`)}
        />
      ))}
      {error && <ErrorBox message={error} />}
      {notice && <p className="anim-pop-in text-[12px] text-ok" role="status">{notice}</p>}
      <form
        className="flex items-end gap-2 border-t border-line pt-3"
        onSubmit={(event) => {
          event.preventDefault();
          if (!valid) return;
          void update("add", async () => {
            await link([...(env.secrets ?? []), adding]);
            setAdding("");
          }, "Key added. Enter its value above.");
        }}
      >
        <div className="min-w-0 flex-1">
          <Input mono label="Additional key name" placeholder="APP_API_KEY" disabled={busy} value={adding} onChange={(e) => setAdding(e.target.value.toUpperCase())} />
          {adding && !valid && (
            <span className="mt-1 block text-[11px] text-warn" role="status">
              {names.includes(adding) ? "This key already has a field." : "Use a name like APP_PIN. Enter the value after adding the key."}
            </span>
          )}
        </div>
        <Button type="submit" size="sm" icon={Plus} disabled={!valid || busy}>Add</Button>
      </form>
    </div>
  );
}

function SecretRow({ name, saved, pending, save }: {
  name: string;
  saved: boolean;
  pending: string;
  save: (value: string, clear: () => void) => void;
}) {
  const [value, setValue] = useState("");
  const label = secretLabel(name);
  return (
    <form
      className="flex items-end gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        if (value && !pending) save(value, () => setValue(""));
      }}
    >
      <div className="min-w-0 flex-1">
        <div className="mb-1 flex items-center justify-between gap-2 text-[11px]">
          <span className="break-all text-muted">{label}</span>
          {saved
            ? <span className="flex shrink-0 items-center gap-1 text-ok"><Check size={12} />Saved</span>
            : <span className="text-warn">Missing</span>}
        </div>
        <Input
          mono aria-label={label} type="password" value={value} disabled={!!pending}
          placeholder={saved ? "Replace stored value" : name.endsWith("_USER") ? "User ID or employee number" : "Enter value"}
          onChange={(event) => setValue(event.target.value)}
        />
      </div>
      <Button type="submit" aria-label={`Save ${label}`} size="sm" disabled={!value || !!pending}>
        {pending === name ? "Saving…" : "Save"}
      </Button>
    </form>
  );
}
