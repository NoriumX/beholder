import { create } from "zustand";
import { invoke } from "../../lib/tauri";
import { qError } from "../../lib/query";
import type { SystemImage } from "../../store/types";

export function emulatorNames(prefix: string, count: number, existing: string[]) {
  const name = prefix.trim();
  if (!Number.isInteger(count) || count < 1 || count > 4) return [];
  if (!/^[a-zA-Z0-9_][a-zA-Z0-9_.-]*$/.test(name)) return [];
  if (count === 1) return [name];
  const used = new Set(existing.map((item) => item.toLowerCase()));
  const names: string[] = [];
  for (let i = 1; names.length < count; i++) {
    const next = `${name}_${i}`;
    if (!used.has(next.toLowerCase())) names.push(next);
  }
  return names;
}

export async function resolveEmulator(name: string) {
  const started = Date.now();
  let lastError: unknown;
  do {
    try {
      const serial = await invoke<string>("resolve_serial_for_avd", { name });
      if (serial) return serial;
    } catch (e) {
      lastError = e;
    }
    await new Promise((resolve) => setTimeout(resolve, 2000));
  } while (Date.now() - started < 60_000);
  throw new Error(`${name} did not appear in adb within a minute. ${qError(lastError) ?? ""}`.trim());
}

type Job = {
  name: string;
  phase: "Queued" | "Creating" | "Starting" | "Booting" | "Ready" | "Failed";
  serial?: string;
  error?: string;
};

interface Batch {
  jobs: Job[];
  busy: boolean;
  installing: boolean;
  error: string | null;
}

const empty: Batch = { jobs: [], busy: false, installing: false, error: null };
export const useEmulatorBatch = create<Batch>(() => empty);

export function clearBatch() {
  if (!useEmulatorBatch.getState().busy) useEmulatorBatch.setState(empty);
}

interface ProvisionOptions {
  names: string[];
  create?: { image: SystemImage; profile: string };
  onboard?: (name: string) => void;
}

export async function provision({ names, create, onboard }: ProvisionOptions) {
  if (useEmulatorBatch.getState().busy || !names.length) return [];
  const set = useEmulatorBatch.setState;
  const installing = Boolean(create && !create.image.installed);
  set({ busy: true, installing, error: null, jobs: names.map((name) => ({ name, phase: "Queued" })) });
  function update(name: string, status: Omit<Job, "name">) {
    set(({ jobs }) => ({ jobs: jobs.map((job) => job.name === name ? { name, ...status } : job) }));
  }
  const queue = [...names];
  async function worker() {
    for (let name = queue.shift(); name; name = queue.shift()) {
      try {
        if (create) {
          update(name, { phase: "Creating" });
          await invoke("create_avd", { name, pkg: create.image.pkg, profile: create.profile });
        }
        update(name, { phase: "Starting" });
        await invoke("launch_avd", { name });
        if (onboard && names.length === 1) {
          onboard(name);
          set({ jobs: [] });
          return;
        }
        update(name, { phase: "Booting" });
        const serial = await resolveEmulator(name);
        await invoke("wait_booted", { serial });
        update(name, { phase: "Ready", serial });
      } catch (e) {
        update(name, { phase: "Failed", error: qError(e) ?? "Could not start the emulator" });
      }
    }
  }
  try {
    if (create && installing) {
      await invoke("install_image", { pkg: create.image.pkg });
      set({ installing: false });
    }
    const slots = names.length > 1 ? await invoke<number>("emulator_launch_slots").catch(() => 1) : 1;
    await Promise.all(slots === 2 ? [worker(), worker()] : [worker()]);
  } catch (e) {
    set({ jobs: [], error: qError(e) ?? "Could not install the system image" });
  } finally {
    set({ busy: false, installing: false });
  }
  return useEmulatorBatch.getState().jobs.flatMap((job) => job.serial ? [job.serial] : []);
}
