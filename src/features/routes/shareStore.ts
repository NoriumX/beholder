import { create } from "zustand";
import { invoke } from "../../lib/tauri";
import { queryClient } from "../../lib/query";
import { toast } from "../../components/ui/toast";
import type { ShareFailure, SharePreview, ShareStatus } from "../../store/types";
import { shareQueryKey } from "../../queries/share";
import { checkLink, LINK_MESSAGES } from "./share";

export type JoinPhase =
  | { kind: "idle" }
  | { kind: "invalid"; problem: "shape" | "notPrivate"; message: string }
  | { kind: "checking" }
  | { kind: "ready"; preview: SharePreview; country: string | null; joining: boolean }
  | { kind: "failed"; failure: ShareFailure };

export type JoinStep = { kind: "closed" } | { kind: "open"; text: string; phase: JoinPhase };

interface ShareState {
  step: JoinStep;
  open: () => void;
  close: () => void;
  setText: (text: string) => void;
  setCountry: (country: string) => void;
  join: () => void;
  retry: () => void;
  cancelAttempt: () => void;
  tryAgain: () => void;
  newLink: () => void;
}

const CLOSED: JoinStep = { kind: "closed" };

function failureOf(error: unknown): ShareFailure {
  const candidate = error as Partial<ShareFailure> | null;
  if (candidate && typeof candidate.kind === "string" && typeof candidate.message === "string") {
    return candidate as ShareFailure;
  }
  return { kind: "notReachable", message: "Something went wrong while checking the link" };
}

export function refreshShare() {
  void queryClient.invalidateQueries({ queryKey: ["share"] });
}

function attemptOpen(): boolean {
  const data = queryClient.getQueryData<ShareStatus>(shareQueryKey(false));
  return !!data?.join;
}

function clearAttempt(): Promise<void> {
  queryClient.setQueryData<ShareStatus>(shareQueryKey(false), (data) =>
    data ? { ...data, join: null } : data,
  );
  return invoke("cancel_join")
    .then(refreshShare)
    .catch((e) => toast(`Could not cancel the request: ${failureOf(e).message}`, "danger"));
}

export const useShare = create<ShareState>((set, get) => {
  let run = 0;

  function open(text: string, phase: JoinPhase) {
    set({ step: { kind: "open", text, phase } });
  }

  async function check(text: string) {
    run += 1;
    const id = run;
    const verdict = checkLink(text);
    if (verdict === "empty") return open(text, { kind: "idle" });
    if (verdict !== "valid") {
      return open(text, { kind: "invalid", problem: verdict, message: LINK_MESSAGES[verdict] });
    }
    open(text, { kind: "checking" });
    try {
      const preview = await invoke<SharePreview>("preview_share", { link: text.trim() });
      if (id !== run) return;
      open(text, { kind: "ready", preview, country: preview.gateways[0]?.country ?? null, joining: false });
    } catch (error) {
      if (id !== run) return;
      open(text, { kind: "failed", failure: failureOf(error) });
    }
  }

  return {
    step: CLOSED,
    open: () => {
      run += 1;
      open("", { kind: "idle" });
    },
    close: () => {
      run += 1;
      set({ step: CLOSED });
      if (attemptOpen()) void clearAttempt();
    },
    cancelAttempt: () => void clearAttempt(),
    tryAgain: () => void clearAttempt().then(() => get().join()),
    newLink: () => void clearAttempt().then(() => get().setText("")),
    setText: (text) => void check(text),
    setCountry: (country) => {
      const { step } = get();
      if (step.kind !== "open" || step.phase.kind !== "ready" || step.phase.joining) return;
      open(step.text, { ...step.phase, country });
    },
    retry: () => {
      const { step } = get();
      if (step.kind === "open") void check(step.text);
    },
    join: () => {
      const { step } = get();
      if (step.kind !== "open" || step.phase.kind !== "ready" || step.phase.joining) return;
      const { text, phase } = step;
      run += 1;
      const id = run;
      open(text, { ...phase, joining: true });
      invoke<ShareStatus>("join_share", { link: text.trim(), country: phase.country })
        .then((status) => {
          queryClient.setQueryData(shareQueryKey(false), status);
          refreshShare();
          if (id !== run) return;
          if (status.join) {
            open(text, { ...phase, joining: false });
            return;
          }
          set({ step: CLOSED });
          toast(`Joined ${status.name}`);
        })
        .catch((error) => {
          if (id !== run) return;
          open(text, { kind: "failed", failure: failureOf(error) });
        });
    },
  };
});

export function leaveShare() {
  invoke("leave_share")
    .then(refreshShare)
    .catch((e) => toast(`Could not leave the shared environment: ${failureOf(e).message}`, "danger"));
}

export function setShareEnabled(enabled: boolean) {
  invoke("set_share_enabled", { enabled })
    .then(refreshShare)
    .catch((e) => toast(`Could not update the shared environment: ${failureOf(e).message}`, "danger"));
}

export function setShareCountry(country: string) {
  invoke("set_share_country", { country })
    .then(refreshShare)
    .catch((e) => toast(`Could not switch country: ${failureOf(e).message}`, "danger"));
}
