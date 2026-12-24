import { create } from "zustand";
import type { HttpExchange } from "../../store/types";
import type { Mock } from "./types";

export interface MockTarget {
  exchange: HttpExchange | null;
  mock: Mock | null;
}

interface MockEditorState {
  target: MockTarget | null;
  openRequest: (exchange: HttpExchange) => void;
  openMock: (mock: Mock) => void;
  openNew: () => void;
  close: () => void;
}

export const useMockEditor = create<MockEditorState>((set) => ({
  target: null,
  openRequest: (exchange) => set({ target: { exchange, mock: null } }),
  openMock: (mock) => set({ target: { exchange: null, mock } }),
  openNew: () => set({ target: { exchange: null, mock: null } }),
  close: () => set({ target: null }),
}));
