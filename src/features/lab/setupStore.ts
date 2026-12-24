import { create } from "zustand";

interface LabSetupState {
  open: boolean;
  show: () => void;
  hide: () => void;
}

export const useLabSetup = create<LabSetupState>((set) => ({
  open: false,
  show: () => set({ open: true }),
  hide: () => set({ open: false }),
}));

export type LabMode = "list" | "canvas";

interface LabSessionState {
  mode: LabMode;
  show: (mode: LabMode) => void;
  library: boolean;
  showLibrary: (library: boolean) => void;
  pendingTest: string | null;
  selectTest: (path: string | null) => void;
  allowWrites: boolean;
  setAllowWrites: (allow: boolean) => void;
  environment: string | null;
  setEnvironment: (file: string | null) => void;
}

const ENVIRONMENT_KEY = "beholder.lab.environment";

function storedEnvironment(): string | null {
  try {
    return localStorage.getItem(ENVIRONMENT_KEY);
  } catch {
    return null;
  }
}

export const useLabSession = create<LabSessionState>((set) => ({
  mode: "list",
  show: (mode) => set({ mode, library: false }),
  library: false,
  showLibrary: (library) => set({ library }),
  pendingTest: null,
  selectTest: (pendingTest) => set(pendingTest ? { pendingTest, library: true } : { pendingTest }),
  allowWrites: false,
  setAllowWrites: (allowWrites) => set({ allowWrites }),
  environment: storedEnvironment(),
  setEnvironment: (environment) => {
    try {
      if (environment !== null) localStorage.setItem(ENVIRONMENT_KEY, environment);
      else localStorage.removeItem(ENVIRONMENT_KEY);
    } catch {
      return set({ environment });
    }
    set({ environment });
  },
}));

export function useRunEnvironment<T extends { file: string }>(environments: T[]): T | undefined {
  const chosen = useLabSession((s) => s.environment);
  return chosen === "" ? undefined : (environments.find((e) => e.file === chosen) ?? environments[0]);
}
