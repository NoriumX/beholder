import { beforeEach, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ShareFailure, SharePreview, ShareStatus } from "../../store/types";
import type { JoinPhase } from "./shareStore";

vi.stubGlobal("window", {});
vi.stubGlobal("localStorage", {
  getItem: () => null,
  setItem: () => {},
  removeItem: () => {},
});

const { ConnectWizard } = await import("./ConnectWizard");
const { shareNotice } = await import("./TeammateTab");
const { useShare } = await import("./shareStore");
const { useConnect } = await import("./connectStore");
const { shareQueryKey } = await import("../../queries/share");
const TOKEN = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const LINK = `http://192.168.0.217:11900/${TOKEN}`;
const at = new Date(2026, 11, 9, 18, 30).getTime();

function previewOf(countries: string[]): SharePreview {
  return {
    name: "qa-bug-4412",
    description: "Cart total wrong with stacked promotions",
    host: "Javiers-MacBook",
    address: "192.168.0.217:11900 · …cdef",
    reach: "lan",
    expiresAtMs: at,
    remainingMs: 1000,
    gateways: countries.map((country) => ({
      country,
      routes: [
        { id: "carrito", pathPrefix: "/v1/micro-carrito", health: "up" as const },
        { id: "storage", pathPrefix: "/v1/storage", health: "down" as const },
      ],
    })),
  };
}

function status(patch: Partial<ShareStatus> = {}): ShareStatus {
  return {
    joined: true,
    configError: null,
    state: "joined",
    endReason: null,
    denyReason: null,
    reason: null,
    enabled: true,
    country: "mx",
    countries: ["mx"],
    name: "qa-bug-4412",
    description: "",
    host: "Javiers-MacBook",
    address: "192.168.0.217:11900 · …cdef",
    reach: "lan",
    expiresAtMs: at,
    remainingMs: 1000,
    routes: [],
    join: null,
    ...patch,
  };
}

function render(text: string, phase: JoinPhase, current: ShareStatus | null = null) {
  const share = { step: { kind: "open" as const, text, phase } };
  useShare.setState(share);
  Object.assign(useShare.getInitialState(), share);
  const connect = { step: { kind: "teammate" as const }, address: "http://localhost:8090" };
  useConnect.setState(connect);
  Object.assign(useConnect.getInitialState(), connect);
  const client = new QueryClient();
  if (current) client.setQueryData(shareQueryKey(false), current);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <ConnectWizard />
    </QueryClientProvider>,
  ).replace(/&#x27;/g, "'");
}

const ready = (countries: string[], country = countries[0], joining = false): JoinPhase => ({
  kind: "ready",
  preview: previewOf(countries),
  country,
  joining,
});

const failed = (kind: ShareFailure["kind"], message: string): JoinPhase => ({
  kind: "failed",
  failure: { kind, message },
});

const joinButton = (html: string) => html.match(/<button[^>]*type="submit"[^>]*>/)?.[0] ?? "";

beforeEach(() => {
  const share = { step: { kind: "closed" as const } };
  useShare.setState(share);
  Object.assign(useShare.getInitialState(), share);
  const connect = { step: { kind: "closed" as const } };
  useConnect.setState(connect);
  Object.assign(useConnect.getInitialState(), connect);
});

describe("From a teammate tab", () => {
  it("asks for the link in one input and keeps Join disabled until there is a preview", () => {
    const html = render("", { kind: "idle" });
    expect(html).toContain('role="dialog"');
    expect(html).toContain('aria-label="Link from Cockpit"');
    expect(html).toContain('placeholder="Paste the link from Cockpit"');
    expect(html).toContain("data-autofocus");
    expect(html.match(/<input/g)).toHaveLength(1);
    expect(html).not.toContain(">Paste<");
    expect(joinButton(html)).toContain('disabled=""');
    expect(html).not.toContain(shareNotice("Javiers-MacBook"));
  });

  it("shows the two link problems as one inline line and keeps Join disabled", () => {
    const shape = render("hello", { kind: "invalid", problem: "shape", message: "This is not a share link from Cockpit" });
    expect(shape).toContain("This is not a share link from Cockpit");
    expect(shape).toContain('aria-invalid="true"');
    expect(shape).toContain('role="alert"');
    expect(joinButton(shape)).toContain('disabled=""');
    const remote = render("x", {
      kind: "invalid",
      problem: "notPrivate",
      message: "Share links only work on your local network or through a Cockpit internet link",
    });
    expect(remote).toContain("Share links only work on your local network or through a Cockpit internet link");
  });

  it("shows a spinner in the input row while the link is checked, keeping the input", () => {
    const html = render(LINK, { kind: "checking" });
    expect(html).toContain("animate-spin");
    expect(html).toContain("Checking the link");
    expect(html).toMatch(/<input/);
    expect(joinButton(html)).toContain('disabled=""');
  });

  it("replaces the input with a preview card and keeps the token out of the page", () => {
    const html = render(LINK, ready(["mx"]));
    expect(html).not.toMatch(/<input/);
    expect(html).not.toContain(TOKEN);
    expect(html).not.toContain(LINK);
    expect(html).toContain("qa-bug-4412");
    expect(html).toContain("Javiers-MacBook · until 18:30");
    expect(html).toContain(">Change<");
    expect(html).toContain("border-line bg-surface");
    expect(html).not.toContain("bg-accent/14");
    expect(html).not.toContain("over the internet");
    expect(joinButton(html)).not.toContain('disabled=""');
    expect(joinButton(html)).toContain("data-autofocus");
  });

  it("shows the description only when there is one", () => {
    expect(render(LINK, ready(["mx"]))).toContain("Cart total wrong with stacked promotions");
    const empty = { ...ready(["mx"]) } as Extract<JoinPhase, { kind: "ready" }>;
    empty.preview = { ...empty.preview, description: "" };
    expect(render(LINK, empty)).not.toContain("Cart total wrong");
  });

  it("shows one neutral line naming the host instead of a warning box", () => {
    const html = render(LINK, ready(["mx"]));
    expect(html).toContain("Your app's calls to these services go to Javiers-MacBook.");
    expect(html).not.toContain("bg-warn");
    expect(html).not.toContain("sign-in headers");
    expect(shareNotice("")).toBe("Your app's calls to these services go to your teammate's machine.");
  });

  it("lists the services as chips, green when up and grey when down", () => {
    const html = render(LINK, ready(["mx"]));
    const up = html.match(/<li[^>]*>(?:(?!<\/li>).)*bg-ok\/14.*?<\/li>/)?.[0] ?? "";
    const down = html.match(/<li[^>]*>(?:(?!<\/li>).)*bg-muted\/14.*?<\/li>/)?.[0] ?? "";
    expect(up).toContain("carrito");
    expect(up).toContain("running");
    expect(down).toContain("storage");
    expect(down).toContain("not running");
  });

  it("offers a country choice only when the manifest has more than one gateway", () => {
    expect(render(LINK, ready(["mx"]))).not.toContain('aria-label="Country"');
    const html = render(LINK, ready(["mx", "br"], "br"));
    expect(html).toContain('aria-label="Country"');
    expect(html).toMatch(/aria-checked="true"[^>]*>BR</);
    expect(html).toMatch(/aria-checked="false"[^>]*>MX</);
  });

  it("shows each failure kind inline, keeps the input and Join disabled", () => {
    const cases: [ShareFailure["kind"], string][] = [
      ["notReachable", "Can't reach the shared environment (timed out)"],
      ["ended", "This share has ended"],
      ["unsupported", "unsupported share protocol 1 (supported: 2)"],
      ["busy", "The host has too many requests waiting. Try again in a minute"],
    ];
    for (const [kind, message] of cases) {
      const html = render(LINK, failed(kind, message));
      expect(html, kind).toContain(message);
      expect(html, kind).toMatch(/<input/);
      expect(joinButton(html), kind).toContain('disabled=""');
    }
    expect(render(LINK, failed("notReachable", "x"))).toContain(">Try again<");
    expect(render(LINK, failed("busy", "x"))).toContain(">Try again<");
    expect(render(LINK, failed("ended", "x"))).not.toContain(">Try again<");
  });

  it("locks Change and Join while joining", () => {
    const html = render(LINK, ready(["mx"], "mx", true));
    expect(joinButton(html)).toContain('aria-busy="true"');
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*>Change</);
  });

  it("explains one share at a time instead of the input while connected", () => {
    const html = render("", { kind: "idle" }, status());
    expect(html).toContain("You're connected to qa-bug-4412. Leave it first to join another.");
    expect(html).toContain(">Leave<");
    expect(html).not.toMatch(/<input/);
    expect(html).not.toContain(">Join<");
  });

  it("offers the input again when the share ended", () => {
    const html = render("", { kind: "idle" }, status({ state: "ended", endReason: "expired" }));
    expect(html).toMatch(/<input/);
    expect(html).not.toContain("Leave it first");
  });

  it("renders nothing when the join step is closed", () => {
    useShare.setState({ step: { kind: "closed" } });
    Object.assign(useShare.getInitialState(), { step: { kind: "closed" } });
    expect(
      renderToStaticMarkup(
        <QueryClientProvider client={new QueryClient()}>
          <ConnectWizard />
        </QueryClientProvider>,
      ),
    ).toBe("");
  });
  it("shows services without a running state before the host approves anything", () => {
    const phase = ready(["mx"]) as Extract<JoinPhase, { kind: "ready" }>;
    phase.preview = {
      ...phase.preview,
      gateways: [{ country: "mx", routes: [{ id: "carrito", pathPrefix: "/v1/micro-carrito", health: null }] }],
    };
    const html = render(LINK, phase);
    expect(html).toContain("carrito");
    expect(html).not.toContain("not running");
    expect(html).not.toContain(">running<");
  });

  it("says over the internet on the preview of a tunnel share", () => {
    const phase = ready(["mx"]) as Extract<JoinPhase, { kind: "ready" }>;
    phase.preview = { ...phase.preview, reach: "internet" };
    expect(render(LINK, phase)).toContain("Javiers-MacBook · until 18:30 · over the internet");
  });
});

const attempt = (patch: Partial<NonNullable<ShareStatus["join"]>> = {}): ShareStatus =>
  status({
    joined: false,
    state: null,
    routes: [],
    join: {
      state: "awaitingApproval",
      name: "qa-bug-4412",
      host: "Javiers-MacBook",
      reach: "lan",
      code: "482713",
      denyReason: null,
      ...patch,
    },
  });

describe("waiting for approval", () => {
  it("replaces the card with the host, the share name, the code in pairs and Cancel", () => {
    const html = render(LINK, ready(["mx"]), attempt());
    expect(html).toContain("Waiting for Javiers-MacBook to approve");
    expect(html).toContain("qa-bug-4412 · tell them this code");
    expect(html).toContain('aria-label="Code 48 27 13"');
    const pairs = [...html.matchAll(/<span[^>]*aria-hidden="true"[^>]*>(\d\d)<\/span>/g)].map((m) => m[1]);
    expect(pairs).toEqual(["48", "27", "13"]);
    expect(html).toContain("font-mono");
    expect(html).toContain("lucide-hourglass");
    expect(html).toContain('role="status"');
    expect(html).not.toContain("Cart total wrong");
    expect(html).not.toMatch(/<input/);
    expect(html).not.toContain(">Join<");
    expect(html).not.toContain(TOKEN);
  });

  it("focuses Cancel and keeps the footer like the other steps", () => {
    const html = render(LINK, ready(["mx"]), attempt());
    expect(html).toMatch(/<button[^>]*data-autofocus[^>]*>Cancel</);
    expect(html).toContain("border-t border-line");
  });

  it("falls back to a neutral name when the host did not give one", () => {
    expect(render(LINK, ready(["mx"]), attempt({ host: "" }))).toContain("Waiting for your teammate to approve");
  });

  it("shows no code line when the backend sent none", () => {
    expect(render(LINK, ready(["mx"]), attempt({ code: "" }))).not.toContain('aria-label="Code');
  });
});

describe("not approved", () => {
  it("says the host did not approve and offers a new link instead of a retry", () => {
    const html = render(LINK, ready(["mx"]), attempt({ state: "denied", denyReason: "denied" }));
    expect(html).toContain("Javiers-MacBook didn't approve");
    expect(html).toContain(">Ask for a new link<");
    expect(html).not.toContain(">Try again<");
    expect(html).toMatch(/<button[^>]*data-autofocus[^>]*>Ask for a new link</);
    expect(html).toContain(">Cancel<");
    expect(html).not.toContain("Waiting for");
  });

  it("says the request expired and offers Try again", () => {
    const html = render(LINK, ready(["mx"]), attempt({ state: "denied", denyReason: "expired" }));
    expect(html).toContain("The request expired");
    expect(html).toMatch(/<button[^>]*data-autofocus[^>]*>Try again</);
    expect(html).not.toContain("Ask for a new link");
  });

  it("uses a neutral icon, not an error box", () => {
    const html = render(LINK, ready(["mx"]), attempt({ state: "denied", denyReason: "denied" }));
    expect(html).not.toContain("bg-danger");
    expect(html).not.toContain("text-danger");
    expect(html).toContain("bg-surface-2");
  });
});

describe("the dialog shell", () => {
  it("uses the shared dialog width and one source switch", () => {
    const html = render("", { kind: "idle" });
    expect(html).toContain("width:480px");
    expect(html).toContain("max-w-full!");
    expect(html).toContain('aria-label="Source"');
    expect(html).toContain('aria-label="Connect services"');
    expect(html).toContain('aria-label="Close"');
  });

  it("puts Cancel before the primary action in a bordered footer in every state", () => {
    for (const html of [
      render("", { kind: "idle" }),
      render(LINK, ready(["mx"])),
      render(LINK, ready(["mx"]), attempt()),
      render(LINK, ready(["mx"]), attempt({ state: "denied", denyReason: "denied" })),
    ]) {
      expect(html).toContain("flex items-center justify-end gap-2 border-t border-line px-4 py-3");
      expect(html.indexOf(">Cancel<")).toBeGreaterThan(-1);
    }
    const join = render(LINK, ready(["mx"]));
    expect(join.indexOf(">Cancel<")).toBeLessThan(join.indexOf(">Join<"));
  });
});
