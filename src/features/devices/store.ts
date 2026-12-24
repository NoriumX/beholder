import { create } from "zustand";

interface DeviceWizardState {
  serial: string | null;
  seen: ReadonlySet<string>;
  open: (serial: string) => void;
  close: () => void;
}

export const useDeviceWizard = create<DeviceWizardState>((set) => ({
  serial: null,
  seen: new Set(),
  open: (serial) => set((s) => ({ serial, seen: new Set(s.seen).add(serial) })),
  close: () => set({ serial: null }),
}));
