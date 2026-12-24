import { create } from "zustand";
import type { HttpExchange } from "../../store/types";
import type { Mock } from "./types";

export interface MockTarget {
  exchange?: HttpExchange;
  mock?: Mock;
  copy?: boolean;
}

interface MockEditorState {
  target: MockTarget | null;
  open: (target: MockTarget) => void;
  close: () => void;
}

export const useMockEditor = create<MockEditorState>((set) => ({
  target: null,
  open: (target) => set({ target }),
  close: () => set({ target: null }),
}));
