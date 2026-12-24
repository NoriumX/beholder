import { qError } from "../../lib/query";
import type { ToastTone } from "../../components/ui/toast";

export function defaultFileName(app: string): string {
  return `${app || "app"}.screenmap.json`;
}

export interface SaveDeps {
  pick: (fileName: string) => Promise<string | null>;
  write: (destination: string, app: string) => Promise<string>;
  notify: (text: string, tone?: ToastTone) => void;
}

export async function saveScreenMap(app: string, { pick, write, notify }: SaveDeps): Promise<void> {
  try {
    const destination = await pick(defaultFileName(app));
    if (destination == null) return;
    notify(`Saved ${await write(destination, app)}`);
  } catch (e) {
    notify(`Could not save the map: ${qError(e) ?? String(e)}`, "danger");
  }
}
