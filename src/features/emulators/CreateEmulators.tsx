import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Check, Download, Loader2, Rocket, Smartphone, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Input } from "../../components/ui/Input";
import { Select } from "../../components/ui/Select";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { qError } from "../../lib/query";
import { invoke } from "../../lib/tauri";
import { useInvalidateDevices } from "../../queries/devices";
import { useAvdsQuery, useImagesQuery, useProfilesQuery } from "../../queries/emulators";
import { useTraffic } from "../../store/traffic";
import { openEmulator } from "../capture/startCapture";
import { clearBatch, emulatorNames, provision, useEmulatorBatch } from "./provision";

export function useProvision() {
  const refresh = useInvalidateDevices();
  const client = useQueryClient();
  return async (options: Parameters<typeof provision>[0]) => {
    if (useEmulatorBatch.getState().busy) return [];
    useTraffic.getState().setInstallLog(null);
    const ready = await provision(options);
    if (options.create && !options.create.image.installed) {
      void client.invalidateQueries({ queryKey: ["images"] });
    }
    await refresh();
    return ready;
  };
}

export function EmulatorProgress() {
  const { jobs, busy, installing, error } = useEmulatorBatch();
  const log = useTraffic((s) => s.installLog);
  if (!jobs.length && !error) return null;
  return (
    <div className="rounded-lg bg-surface-2 px-3 py-2 text-[12px]" aria-live="polite">
      <div className="flex items-center gap-2">
        {busy && <Loader2 size={13} className="animate-spin text-accent" />}
        <span className="min-w-0 flex-1 truncate font-medium">
          {installing ? log ?? "Installing system image…" : error ? "Image installation failed" : `${jobs.filter((j) => j.serial).length} of ${jobs.length} ${jobs.length === 1 ? "emulator" : "emulators"} ready`}
        </span>
        {!busy && <Button size="icon" icon={X} aria-label="Dismiss emulator status" onClick={clearBatch} />}
      </div>
      {error && <ErrorBox message={error} />}
      {jobs.map((job) => (
        <div key={job.name} className="mt-1">
          <div className="flex items-center gap-2">
            {job.serial ? <Check size={13} className="text-ok" /> : <Smartphone size={13} className="text-muted" />}
            <span className="min-w-0 flex-1 truncate font-mono">{job.name}</span>
            <span className={job.error ? "text-danger" : "text-muted"}>{job.serial ?? job.phase}</span>
          </div>
          {job.error && <ErrorBox className="mt-1" message={job.error} />}
        </div>
      ))}
    </div>
  );
}

export function CreateEmulators({ lab = false, onClose, onReady }: {
  lab?: boolean;
  onClose?: () => void;
  onReady: (serials: string[], firstName: string) => void;
}) {
  const [count, setCount] = useState(lab ? "2" : "1");
  const [typedName, setTypedName] = useState<string | null>(null);
  const [pkg, setPkg] = useState("");
  const [profile, setProfile] = useState("");
  const [installedOnly, setInstalledOnly] = useState(true);
  const [installing, setInstalling] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const avds = useAvdsQuery();
  const images = useImagesQuery(installedOnly);
  const profiles = useProfilesQuery();
  const client = useQueryClient();
  const start = useProvision();
  const busy = useEmulatorBatch((s) => s.busy);
  const log = useTraffic((s) => s.installLog);
  const gpu = useTraffic((s) => s.uiConfig?.emulator?.gpu);
  const existing = (avds.data ?? []).map((a) => a.name);
  const base = lab ? "Lab" : "Beholder_Dev";
  const taken = existing.some((name) => name.toLowerCase() === base.toLowerCase());
  const prefix = typedName ?? (count === "1" && taken ? emulatorNames(base, 2, existing)[0] : base);
  const names = emulatorNames(prefix, Number(count), existing);
  const collision = count === "1" && existing.some((a) => a.toLowerCase() === names[0]?.toLowerCase());
  const available = images.data ?? [];
  const image = available.find((i) => i.pkg === pkg) ?? available.find((i) => i.installed) ?? available[0];
  const devices = profiles.data ?? [];
  const selected = devices.includes(profile) ? profile : devices.find((p) => p === "pixel_9_pro") ?? devices[0];
  const capture = !lab && count === "1";
  const loading = avds.isPending || images.isPending || profiles.isPending;
  const problem = error ?? qError(avds.error ?? images.error ?? profiles.error);

  async function install(pkg: string) {
    setError(null);
    setInstalling(true);
    useTraffic.getState().setInstallLog(null);
    try {
      await invoke("install_image", { pkg });
      await client.invalidateQueries({ queryKey: ["images"] });
    } catch (e) {
      setError(qError(e));
    } finally {
      setInstalling(false);
    }
  }

  async function submit() {
    if (!image || !selected || !names.length || collision || busy) return;
    if (lab) onClose?.();
    const serials = await start({
      names,
      create: { image, profile: selected },
      onboard: capture ? (avdName) => {
        openEmulator(avdName, true);
        onReady([], avdName);
      } : undefined,
    });
    if (serials.length) {
      const first = useEmulatorBatch.getState().jobs.find((job) => job.serial === serials[0]);
      onReady(serials, first?.name ?? names[0]);
    }
  }

  return (
    <div id="create-avd" className="flex max-w-xl flex-col gap-4 py-4">
      <header className="flex items-center justify-between gap-3">
        <h2 className="text-[16px] font-semibold">{count === "1" ? "Create emulator" : "Create emulators"}</h2>
        {onClose && <Button size="icon" icon={X} aria-label="Close emulator setup" onClick={onClose} />}
      </header>
      <fieldset className="flex min-w-0 flex-col gap-3" disabled={installing || busy}>
        <div className="flex flex-wrap items-end gap-3">
          <div className="min-w-32 flex-1">
            <Input id="create-avd-name" label={count === "1" ? "Name" : "Name prefix"} mono value={prefix} onChange={(e) => setTypedName(e.target.value)} />
          </div>
          <div>
            <p className="mb-1 text-[11px] leading-none text-muted">Emulators</p>
            <SegmentedControl ariaLabel="Emulator count" value={count} onChange={setCount} options={["1","2","3","4"].map((value) => ({ value, label: value }))} />
          </div>
        </div>
        {!names.length || collision ? (
          <p role="alert" className="text-[12px] text-danger">
            {collision ? "This name is taken. Choose another name." : "Start with a letter, number or underscore. You can also use dots and hyphens after it."}
          </p>
        ) : count !== "1" && (
          <div className="flex flex-wrap gap-x-4 gap-y-1">
            {names.map((name) => <span key={name} className="flex min-w-0 items-center gap-1 text-[12px] text-muted"><Smartphone size={13} className="shrink-0 text-accent" /><span className="truncate font-mono">{name}</span></span>)}
          </div>
        )}
        <Select label="Device profile" value={selected ?? ""} onChange={(e) => setProfile(e.target.value)}>
          {devices.map((p) => <option key={p} value={p}>{p.replace(/_/g, " ")}</option>)}
        </Select>
        <Select label="System image" value={image?.pkg ?? ""} onChange={(e) => setPkg(e.target.value)}>
          {!image && <option value="">{images.isPending ? "Checking images…" : "No compatible images"}</option>}
          {available.map((i) => <option key={i.pkg} value={i.pkg}>API {i.api} · {i.tag} · {i.abi} · {i.installed ? "installed" : "download required"}</option>)}
        </Select>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p className="text-[12px] text-muted">{!image && !loading && installedOnly ? "Browse downloads to install a compatible image." : "Only rootable images for this computer."}</p>
          <Button size="sm" onClick={() => setInstalledOnly(!installedOnly)}>{installedOnly ? "Browse downloads" : "Show installed"}</Button>
        </div>
        {image && !image.installed && (
          <div className="flex items-center gap-2 text-[12px] text-warn">
            <span className="min-w-0 flex-1 truncate">{installing ? log ?? "Installing…" : "Downloads the image once and accepts Android SDK licenses."}</span>
            <Button size="sm" icon={Download} onClick={() => install(image.pkg)}>Install now</Button>
          </div>
        )}
        {problem && <ErrorBox message={problem} />}
        <div className="flex items-center justify-between border-t border-line pt-3 text-[12px]">
          <span className="text-muted">Graphics on launch</span>
          <span title="Set gpu under [emulator] in config.toml">{gpu ? { auto: "Automatic", host: "Host GPU", software: "Software" }[gpu] : "Emulator default"}</span>
        </div>
        <p className="text-[12px] leading-relaxed text-muted">
          {capture ? "After Android starts, Beholder sets up the certificate and starts capture." :
            "Each emulator keeps its own data. Up to two start at once. Capture stays off until you start it or run a suite that needs it."}
        </p>
        <div className="flex justify-end">
          <Button variant="primary" icon={Rocket} disabled={loading || busy || installing || !names.length || collision || !image || !selected || avds.isError} onClick={submit}>
            {capture ? "Create & launch" : `Create & launch ${count} ${count === "1" ? "emulator" : "emulators"}`}
          </Button>
        </div>
      </fieldset>
    </div>
  );
}
