import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { SharePreview } from "../../store/types";

vi.stubGlobal("window", {});
vi.stubGlobal("localStorage", {
  getItem: () => null,
  setItem: () => {},
  removeItem: () => {},
});

const invoke = vi.fn();
vi.mock("../../lib/tauri", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { useShare } = await import("./shareStore");
const { queryClient } = await import("../../lib/query");
const { shareQueryKey } = await import("../../queries/share");

const TOKEN = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const LINK = `http://192.168.0.217:11900/${TOKEN}`;

const preview: SharePreview = {
  name: "qa-bug-4412",
  description: "Cart total wrong",
  host: "Javiers-MacBook",
  address: "192.168.0.217:11900 · …cdef",
  reach: "lan",
  expiresAtMs: 1,
  remainingMs: 1,
  gateways: [
    { country: "mx", routes: [{ id: "carrito", pathPrefix: "/v1/micro-carrito", health: "up" }] },
    { country: "br", routes: [] },
  ],
};

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const phase = () => {
  const { step } = useShare.getState();
  if (step.kind !== "open") throw new Error("closed");
  return step.phase;
};

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

beforeEach(() => {
  invoke.mockReset();
  useShare.getState().close();
});

describe("join share store", () => {
  it("opens empty and closes", () => {
    useShare.getState().open();
    expect(useShare.getState().step).toEqual({ kind: "open", text: "", phase: { kind: "idle" } });
    useShare.getState().close();
    expect(useShare.getState().step).toEqual({ kind: "closed" });
  });

  it("explains a text that is not a link without asking the backend", () => {
    useShare.getState().open();
    useShare.getState().setText("hello");
    expect(phase()).toEqual({
      kind: "invalid",
      problem: "shape",
      message: "This is not a share link from Cockpit",
    });
    useShare.getState().setText(`http://8.8.8.8:80/${TOKEN}`);
    expect(phase()).toEqual({
      kind: "invalid",
      problem: "notPrivate",
      message: "Share links only work on your local network or through a Cockpit internet link",
    });
    useShare.getState().setText("");
    expect(phase()).toEqual({ kind: "idle" });
    expect(invoke).not.toHaveBeenCalled();
  });

  it("previews as soon as the text is a valid link and picks the first country", async () => {
    invoke.mockResolvedValue(preview);
    useShare.getState().open();
    useShare.getState().setText(`  ${LINK}\n`);
    expect(phase()).toEqual({ kind: "checking" });
    await settle();
    expect(invoke).toHaveBeenCalledWith("preview_share", { link: LINK });
    expect(phase()).toEqual({ kind: "ready", preview, country: "mx", joining: false });
  });

  it("ignores a preview that arrives after the text changed", async () => {
    const first = deferred<SharePreview>();
    invoke.mockReturnValueOnce(first.promise);
    useShare.getState().open();
    useShare.getState().setText(LINK);
    useShare.getState().setText("nope");
    first.resolve(preview);
    await settle();
    expect(phase().kind).toBe("invalid");
  });

  it("shows the backend failure and can try again", async () => {
    invoke.mockRejectedValueOnce({ kind: "notReachable", message: "Can't reach the shared environment (timed out)" });
    useShare.getState().open();
    useShare.getState().setText(LINK);
    await settle();
    expect(phase()).toEqual({
      kind: "failed",
      failure: { kind: "notReachable", message: "Can't reach the shared environment (timed out)" },
    });
    invoke.mockResolvedValueOnce(preview);
    useShare.getState().retry();
    await settle();
    expect(phase().kind).toBe("ready");
  });

  it("keeps the country choice and joins with it", async () => {
    invoke.mockResolvedValueOnce(preview);
    useShare.getState().open();
    useShare.getState().setText(LINK);
    await settle();
    useShare.getState().setCountry("br");
    invoke.mockResolvedValueOnce({ name: "qa-bug-4412" });
    useShare.getState().join();
    expect(phase()).toMatchObject({ kind: "ready", country: "br", joining: true });
    await settle();
    expect(invoke).toHaveBeenLastCalledWith("join_share", { link: LINK, country: "br" });
    expect(useShare.getState().step).toEqual({ kind: "closed" });
  });

  it("only joins from a ready preview and only once", async () => {
    useShare.getState().open();
    useShare.getState().join();
    expect(invoke).not.toHaveBeenCalled();
    invoke.mockResolvedValueOnce(preview);
    useShare.getState().setText(LINK);
    await settle();
    const join = deferred<unknown>();
    invoke.mockReturnValueOnce(join.promise);
    useShare.getState().join();
    useShare.getState().join();
    expect(invoke.mock.calls.filter(([cmd]) => cmd === "join_share")).toHaveLength(1);
    join.resolve({ name: "x" });
    await settle();
  });

  it("returns to the modal with the failure when joining fails", async () => {
    invoke.mockResolvedValueOnce(preview);
    useShare.getState().open();
    useShare.getState().setText(LINK);
    await settle();
    invoke.mockRejectedValueOnce({ kind: "ended", message: "This share has ended" });
    useShare.getState().join();
    await settle();
    expect(phase()).toEqual({ kind: "failed", failure: { kind: "ended", message: "This share has ended" } });
  });

  it("never keeps the link anywhere but the input while open", async () => {
    invoke.mockResolvedValueOnce(preview);
    useShare.getState().open();
    useShare.getState().setText(LINK);
    await settle();
    useShare.getState().close();
    expect(JSON.stringify(useShare.getState().step)).not.toContain(TOKEN);
  });
});

const waitingStatus = {
  joined: false,
  state: null,
  join: { state: "awaitingApproval", name: "qa-bug-4412", host: "Javiers-MacBook", reach: "lan", code: "482713", denyReason: null },
};

async function ready() {
  invoke.mockResolvedValueOnce(preview);
  useShare.getState().open();
  useShare.getState().setText(LINK);
  await settle();
}

describe("join share store with approval", () => {
  afterEach(() => {
    queryClient.clear();
  });

  it("stays open on the preview and keeps the status when the host has to approve", async () => {
    await ready();
    invoke.mockResolvedValueOnce(waitingStatus);
    useShare.getState().join();
    await settle();
    expect(phase()).toMatchObject({ kind: "ready", country: "mx", joining: false });
    expect(queryClient.getQueryData(shareQueryKey(false))).toEqual(waitingStatus);
  });

  it("cancels the request without leaving the preview", async () => {
    await ready();
    queryClient.setQueryData(shareQueryKey(false), waitingStatus);
    invoke.mockResolvedValue(null);
    useShare.getState().cancelAttempt();
    await settle();
    expect(invoke).toHaveBeenCalledWith("cancel_join");
    expect((queryClient.getQueryData(shareQueryKey(false)) as { join: unknown }).join).toBeNull();
    expect(phase().kind).toBe("ready");
  });

  it("cancels a waiting request when the dialog is closed", async () => {
    await ready();
    queryClient.setQueryData(shareQueryKey(false), waitingStatus);
    invoke.mockResolvedValue(null);
    useShare.getState().close();
    await settle();
    expect(invoke).toHaveBeenCalledWith("cancel_join");
    expect(useShare.getState().step).toEqual({ kind: "closed" });
  });

  it("does not call the backend on close when nothing is waiting", async () => {
    await ready();
    invoke.mockClear();
    useShare.getState().close();
    await settle();
    expect(invoke).not.toHaveBeenCalled();
  });

  it("tries again by cancelling and joining with the same country", async () => {
    await ready();
    useShare.getState().setCountry("br");
    queryClient.setQueryData(shareQueryKey(false), waitingStatus);
    invoke.mockResolvedValueOnce(null);
    invoke.mockResolvedValueOnce(waitingStatus);
    useShare.getState().tryAgain();
    await settle();
    await settle();
    const commands = invoke.mock.calls.map(([cmd]) => cmd);
    expect(commands.slice(-2)).toEqual(["cancel_join", "join_share"]);
    expect(invoke).toHaveBeenLastCalledWith("join_share", { link: LINK, country: "br" });
  });

  it("asks for a new link by cancelling and clearing the input", async () => {
    await ready();
    queryClient.setQueryData(shareQueryKey(false), waitingStatus);
    invoke.mockResolvedValue(null);
    useShare.getState().newLink();
    await settle();
    await settle();
    expect(invoke).toHaveBeenCalledWith("cancel_join");
    expect(useShare.getState().step).toEqual({ kind: "open", text: "", phase: { kind: "idle" } });
  });

  it("previews an internet link as soon as it is valid", async () => {
    const tunnel = `https://x.trycloudflare.com/${TOKEN}`;
    invoke.mockResolvedValueOnce({ ...preview, reach: "internet" });
    useShare.getState().open();
    useShare.getState().setText(tunnel);
    await settle();
    expect(invoke).toHaveBeenCalledWith("preview_share", { link: tunnel });
    expect(phase().kind).toBe("ready");
  });
});

