import { CirclePlay, Plus, Settings2 } from "lucide-react";
import type { MenuOption } from "../../components/ui/Menu";
import type { AvdInfo, Device } from "../../store/types";

export interface TargetItemsInput {
  avds: AvdInfo[];
  devices: Device[];
  targetSerial: string | null;
  adbError: string | null;
  onOpenAvd: (avd: AvdInfo) => void;
  onCreate: () => void;
  onSetup: (serial: string) => void;
}

const REASONS: Partial<Record<Device["state"], string>> = {
  Unauthorized: "accept the USB debugging prompt on the phone",
  Offline: "offline, reconnect the cable",
  Unknown: "state unknown, reconnect the cable",
};

function note(key: string, label: string, danger = false): MenuOption {
  return { key, label, danger, disabled: true, onSelect: () => {} };
}

export function buildTargetItems(input: TargetItemsInput): MenuOption[] {
  const items: MenuOption[] = [];
  const phones = input.devices.filter((d) => !d.is_emulator);
  const stopped = input.avds.filter((a) => !a.running);
  if (input.adbError) {
    items.push(note("adb-error", input.adbError, true));
  } else {
    for (const avd of stopped) {
      items.push({
        key: `open-${avd.name}`,
        label: `${avd.name.replace(/_/g, " ")} · ${avd.beholder_ready ? `API ${avd.api_level ?? "?"}` : "no root"}`,
        icon: CirclePlay,
        onSelect: () => input.onOpenAvd(avd),
      });
    }
    for (const phone of phones) {
      const reason = REASONS[phone.state];
      if (reason) items.push(note(`device-${phone.serial}`, `${phone.model ?? phone.serial} · ${reason}`));
    }
  }
  const chosen = phones.find((d) => d.serial === input.targetSerial);
  if (chosen) {
    items.push({ key: "device-setup", label: `Set up ${chosen.model ?? chosen.serial}`, icon: Settings2, onSelect: () => input.onSetup(chosen.serial) });
  }
  items.push({ key: "create-emulator", label: "Create emulator", icon: Plus, onSelect: input.onCreate });
  return items;
}
