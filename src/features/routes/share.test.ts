import { describe, expect, it } from "vitest";
import type { RouteFileStatus, ShareStatus } from "../../store/types";
import {
  approvedNow,
  checkLink,
  codePairs,
  denyMessage,
  countdown,
  forwards,
  formatRemaining,
  formatUntil,
  overriddenKeys,
  peerName,
  shareTone,
} from "./share";

const TOKEN = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

describe("checkLink", () => {
  it("accepts private IPv4 links with a trailing slash and surrounding whitespace", () => {
    for (const host of ["10.0.0.5:11900", "172.16.3.4:11900", "172.31.255.255:80", "192.168.0.217:11900"]) {
      expect(checkLink(`http://${host}/${TOKEN}`), host).toBe("valid");
    }
    expect(checkLink(`http://192.168.0.217:11900/${TOKEN}/`)).toBe("valid");
    expect(checkLink(`  http://192.168.0.217:11900/${TOKEN}\n`)).toBe("valid");
  });

  it("is empty for blank input", () => {
    expect(checkLink("")).toBe("empty");
    expect(checkLink("   ")).toBe("empty");
  });

  it("rejects hosts outside the private ranges as not private", () => {
    for (const host of [
      "8.8.8.8:80",
      "127.0.0.1:80",
      "169.254.1.1:80",
      "172.32.0.1:80",
      "172.15.0.1:80",
      "100.64.0.1:80",
      "192.169.0.1:80",
      "localhost:80",
      "example.com:80",
      "[::1]:80",
      "010.0.0.1:80",
      "10.0.0.256:80",
    ]) {
      expect(checkLink(`http://${host}/${TOKEN}`), host).toBe("notPrivate");
    }
  });

  it("rejects every other shape", () => {
    const good = "192.168.0.217:11900";
    for (const text of [
      "hello",
      `HTTP://${good}/${TOKEN}`,
      `HTTPS://x.trycloudflare.com/${TOKEN}`,
      `http://x.trycloudflare.com/${TOKEN}`,
      `https://x.trycloudflare.com`,
      `https://x.trycloudflare.com/`,
      `https://x.trycloudflare.com/${TOKEN.slice(0, 63)}`,
      `https://x.trycloudflare.com/${TOKEN}/extra`,
      `https://x.trycloudflare.com/${TOKEN}?x=1`,
      `https://x.trycloudflare.com/${TOKEN}#frag`,
      `https://user@x.trycloudflare.com/${TOKEN}`,
      `http://192.168.0.217/${TOKEN}`,
      `http://192.168.0.217:/${TOKEN}`,
      `http://192.168.0.217:0/${TOKEN}`,
      `http://192.168.0.217:70000/${TOKEN}`,
      `http://user@${good}/${TOKEN}`,
      `http://${good}`,
      `http://${good}/`,
      `http://${good}/${TOKEN.slice(0, 63)}`,
      `http://${good}/${TOKEN}0`,
      `http://${good}/${TOKEN.toUpperCase()}`,
      `http://${good}/${TOKEN}//`,
      `http://${good}/${TOKEN}/extra`,
      `http://${good}/extra/${TOKEN}`,
      `http://${good}/${TOKEN}?x=1`,
      `http://${good}/${TOKEN}#frag`,
      `http://${good}/${TOKEN} tail`,
    ]) {
      expect(checkLink(text), text).toBe("shape");
    }
  });

  it("accepts a single label trycloudflare link over https", () => {
    for (const host of ["x.trycloudflare.com", "random-words-here.trycloudflare.com", `${"a".repeat(63)}.trycloudflare.com`]) {
      expect(checkLink(`https://${host}/${TOKEN}`), host).toBe("valid");
    }
    expect(checkLink(`https://x.trycloudflare.com/${TOKEN}/`)).toBe("valid");
    expect(checkLink(`  https://x.trycloudflare.com/${TOKEN}\n`)).toBe("valid");
  });

  it("rejects lookalike and other https hosts as not private", () => {
    for (const host of [
      "trycloudflare.com",
      ".trycloudflare.com",
      "a.b.trycloudflare.com",
      "x.trycloudflare.com.evil.com",
      "x.trycloudflare.com.",
      "xtrycloudflare.com",
      "x.trycloudflare.co",
      "evil.com",
      "x.trycloudflare.com:8443",
      "x.trycloudflare.com:443",
      "X.trycloudflare.com",
      "x.TRYCLOUDFLARE.com",
      "x_y.trycloudflare.com",
      `${"a".repeat(64)}.trycloudflare.com`,
      "192.168.0.217:11900",
      "localhost",
      "",
    ]) {
      expect(checkLink(`https://${host}/${TOKEN}`), host).toBe("notPrivate");
    }
  });

  it("checks the shape before the host", () => {
    expect(checkLink(`http://8.8.8.8:80/${TOKEN.slice(0, 10)}`)).toBe("shape");
  });
});

describe("share time formatting", () => {
  const at = new Date(2026, 11, 9, 18, 30).getTime();

  it("formats the end as a local 24 hour time", () => {
    expect(formatUntil(at)).toBe("Until 18:30");
    expect(formatUntil(new Date(2026, 11, 9, 7, 5).getTime())).toBe("Until 07:05");
  });

  it("formats what is left", () => {
    expect(formatRemaining((7 * 60 + 42) * 60_000)).toBe("7 h 42 min left");
    expect(formatRemaining((2 * 60 + 5) * 60_000)).toBe("2 h 05 min left");
    expect(formatRemaining(42 * 60_000)).toBe("42 min left");
    expect(formatRemaining(20_000)).toBe("less than a minute left");
    expect(formatRemaining(-5)).toBe("less than a minute left");
  });

  it("combines both and counts down with the time since the status arrived", () => {
    const status = share({ expiresAtMs: at, remainingMs: (7 * 60 + 42) * 60_000 });
    expect(countdown(status, 0)).toBe("Until 18:30 · 7 h 42 min left");
    expect(countdown(status, 60_000)).toBe("Until 18:30 · 7 h 41 min left");
    expect(countdown(share({ expiresAtMs: null, remainingMs: null }), 0)).toBeNull();
  });
});

function share(patch: Partial<ShareStatus> = {}): ShareStatus {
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
    expiresAtMs: 1,
    remainingMs: 1,
    routes: [
      { id: "carrito", pathPrefix: "/v1/micro-carrito", health: "up" },
      { id: "storage", pathPrefix: "/v1/Storage/", health: "down" },
    ],
    join: null,
    ...patch,
  };
}

const files: RouteFileStatus[] = [
  {
    path: "/s/routes.json",
    name: "local",
    error: null,
    routes: [
      { key: "a", id: "carrito", path_prefix: "/V1/micro-carrito", host: null, target: "http://127.0.0.1:1", enabled: false },
      { key: "b", id: "files", path_prefix: "/v1/storage/files", host: "api.example.com", target: "http://127.0.0.1:2", enabled: false },
      { key: "c", id: "orders", path_prefix: "/v1/orders", host: null, target: "http://127.0.0.1:3", enabled: false },
      { key: "d", id: "near", path_prefix: "/v1/micro-carritoX", host: null, target: "http://127.0.0.1:4", enabled: false },
      { key: "e", id: "parent", path_prefix: "/v1", host: null, target: "http://127.0.0.1:5", enabled: false },
    ],
  },
];

describe("overriddenKeys", () => {
  it("marks local routes equal to or nested under a shared prefix, ignoring case", () => {
    expect([...overriddenKeys(files, share())].sort()).toEqual(["a", "b"]);
  });

  it("marks nothing unless the share is forwarding", () => {
    for (const patch of [
      { enabled: false },
      { state: "ended" as const },
      { joined: false, state: null },
    ]) {
      expect(overriddenKeys(files, share(patch)).size).toBe(0);
    }
    expect(overriddenKeys(files, undefined).size).toBe(0);
    expect([...overriddenKeys(files, share({ state: "notReachable" }))].sort()).toEqual(["a", "b"]);
  });
});

describe("share helpers", () => {
  it("knows when traffic is forwarded", () => {
    expect(forwards(share())).toBe(true);
    expect(forwards(share({ state: "notReachable" }))).toBe(true);
    expect(forwards(share({ state: "ended" }))).toBe(false);
    expect(forwards(share({ enabled: false }))).toBe(false);
    expect(forwards(null)).toBe(false);
  });

  it("picks a tone per state", () => {
    expect(shareTone(share())).toBe("accent");
    expect(shareTone(share({ state: "notReachable" }))).toBe("warn");
    expect(shareTone(share({ state: "ended" }))).toBe("muted");
    expect(shareTone(share({ enabled: false }))).toBe("muted");
  });

  it("names the peer by host, falling back to the address without the masked token", () => {
    expect(peerName(share())).toBe("Javiers-MacBook");
    expect(peerName(share({ host: "" }))).toBe("192.168.0.217:11900");
  });
});

describe("approval helpers", () => {
  it("splits the code into pairs", () => {
    expect(codePairs("482713")).toEqual(["48", "27", "13"]);
    expect(codePairs("007789")).toEqual(["00", "77", "89"]);
    expect(codePairs("")).toEqual([]);
  });

  it("words each denial neutrally with the host", () => {
    expect(denyMessage("denied", "Javiers-MacBook")).toBe("Javiers-MacBook didn't approve");
    expect(denyMessage("removed", "Javiers-MacBook")).toBe("Javiers-MacBook removed you");
    expect(denyMessage("expired", "Javiers-MacBook")).toBe("The request expired");
    expect(denyMessage("removed", "")).toBe("Your teammate removed you");
  });

  it("detects the moment a waiting request becomes a joined share", () => {
    const waiting = share({
      joined: false,
      state: null,
      join: { state: "awaitingApproval", name: "x", host: "h", reach: "lan", code: "482713", denyReason: null },
    });
    expect(approvedNow(waiting, share())).toBe(true);
    expect(approvedNow(waiting, waiting)).toBe(false);
    expect(approvedNow(waiting, share({ joined: false, state: null }))).toBe(false);
    expect(approvedNow(share(), share())).toBe(false);
    expect(approvedNow(undefined, share())).toBe(false);
    expect(approvedNow(waiting, undefined)).toBe(false);
  });

  it("keeps a removed device counted as forwarding so local routes stay overridden", () => {
    expect(forwards(share({ state: "denied", denyReason: "removed" }))).toBe(true);
    expect(shareTone(share({ state: "denied", denyReason: "removed" }))).toBe("muted");
  });
});
