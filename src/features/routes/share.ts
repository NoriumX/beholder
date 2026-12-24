import type { DenyReason, RouteFileStatus, ShareStatus } from "../../store/types";

export type LinkCheck = "empty" | "shape" | "notPrivate" | "valid";

export const LINK_MESSAGES: Record<"shape" | "notPrivate", string> = {
  shape: "This is not a share link from Cockpit",
  notPrivate: "Share links only work on your local network or through a Cockpit internet link",
};

const TOKEN = /^[0-9a-f]{64}$/;
const TUNNEL_HOST = /^[a-z0-9-]{1,63}\.trycloudflare\.com$/;

function isPrivateIpv4(host: string): boolean {
  const parts = host.split(".");
  if (parts.length !== 4 || !parts.every((p) => /^(0|[1-9]\d{0,2})$/.test(p) && Number(p) <= 255)) {
    return false;
  }
  const [a, b] = parts.map(Number);
  return a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168);
}

function checkTunnel(rest: string): LinkCheck {
  const slash = rest.indexOf("/");
  if (slash < 0) return "shape";
  const path = rest.slice(slash + 1);
  const token = path.endsWith("/") ? path.slice(0, -1) : path;
  if (!TOKEN.test(token)) return "shape";
  return TUNNEL_HOST.test(rest.slice(0, slash)) ? "valid" : "notPrivate";
}

export function checkLink(input: string): LinkCheck {
  const text = input.trim();
  if (text === "") return "empty";
  const secure = text.startsWith("https://");
  const rest = secure ? text.slice("https://".length) : text.startsWith("http://") ? text.slice("http://".length) : null;
  if (rest === null || /[?#@\\\s\p{Cc}]/u.test(rest)) return "shape";
  if (secure) return checkTunnel(rest);
  const slash = rest.indexOf("/");
  if (slash < 0) return "shape";
  const authority = rest.slice(0, slash);
  const path = rest.slice(slash + 1);
  const colon = authority.lastIndexOf(":");
  if (colon <= 0) return "shape";
  const host = authority.slice(0, colon);
  const port = authority.slice(colon + 1);
  if (!/^\d+$/.test(port) || Number(port) < 1 || Number(port) > 65535) return "shape";
  const token = path.endsWith("/") ? path.slice(0, -1) : path;
  if (!TOKEN.test(token)) return "shape";
  return isPrivateIpv4(host) ? "valid" : "notPrivate";
}

export function formatUntil(expiresAtMs: number): string {
  return `Until ${new Date(expiresAtMs).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" })}`;
}

export function formatRemaining(remainingMs: number): string {
  const minutes = Math.floor(Math.max(0, remainingMs) / 60_000);
  if (minutes < 1) return "less than a minute left";
  if (minutes < 60) return `${minutes} min left`;
  return `${Math.floor(minutes / 60)} h ${String(minutes % 60).padStart(2, "0")} min left`;
}

export function countdown(status: ShareStatus, elapsedMs: number): string | null {
  if (status.expiresAtMs === null || status.remainingMs === null) return null;
  return `${formatUntil(status.expiresAtMs)} · ${formatRemaining(status.remainingMs - elapsedMs)}`;
}

export function peerName(status: Pick<ShareStatus, "host" | "address">): string {
  return status.host !== "" ? status.host : status.address.split(" ")[0];
}

export function denyMessage(reason: DenyReason, host: string): string {
  const who = host !== "" ? host : "Your teammate";
  if (reason === "removed") return `${who} removed you`;
  if (reason === "denied") return `${who} didn't approve`;
  return "The request expired";
}

export function codePairs(code: string): string[] {
  return code.match(/\d{1,2}/g) ?? [];
}

export function approvedNow(previous: ShareStatus | undefined | null, next: ShareStatus | undefined | null): boolean {
  return (
    previous?.join?.state === "awaitingApproval" &&
    !!next &&
    next.join === null &&
    next.joined &&
    next.state === "joined"
  );
}

export function forwards(status: ShareStatus | undefined | null): status is ShareStatus {
  return !!status && status.joined && status.enabled && status.state !== "ended" && status.state !== null;
}

function underPrefix(local: string, shared: string): boolean {
  const l = local.toLowerCase();
  const s = shared.toLowerCase().replace(/\/$/, "");
  return l === s || l.startsWith(`${s}/`);
}

export function overriddenKeys(files: RouteFileStatus[], status: ShareStatus | undefined | null): Set<string> {
  const keys = new Set<string>();
  if (!forwards(status)) return keys;
  for (const file of files) {
    for (const route of file.routes) {
      if (status.routes.some((shared) => underPrefix(route.path_prefix, shared.pathPrefix))) {
        keys.add(route.key);
      }
    }
  }
  return keys;
}

export type ShareTone = "accent" | "warn" | "muted";

export function shareTone(status: ShareStatus): ShareTone {
  if (status.state === "notReachable") return "warn";
  if (status.state === "denied") return "muted";
  if (status.state === "ended" || !status.enabled) return "muted";
  return "accent";
}
