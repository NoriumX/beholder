import { create } from "zustand";
import type { Answer } from "./types";

interface DataViewState {
  state: string | null;
  answer: string | null;
  drafts: Record<string, Answer>;
  openState: (state: string | null, answer?: string | null) => void;
  openAnswer: (answer: string) => void;
  setDraft: (key: string, draft: Answer | null) => void;
}

export function draftKey(state: string | null, id: string): string {
  return `${state ?? "base"}/${id}`;
}

export const useDataView = create<DataViewState>((set) => ({
  state: null,
  answer: null,
  drafts: {},
  openState: (state, answer = null) => set({ state, answer }),
  openAnswer: (answer) => set({ answer }),
  setDraft: (key, draft) =>
    set((s) => {
      const drafts = { ...s.drafts };
      if (draft) drafts[key] = draft;
      else delete drafts[key];
      return { drafts };
    }),
}));
