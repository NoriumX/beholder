import { randomBytes, timingSafeEqual } from "node:crypto";
import { constants, openSync, fstatSync, readFileSync, closeSync } from "node:fs";
import { createServer } from "node:http";
import { once } from "node:events";

function readReview(path) {
  if (!path?.endsWith(".html")) throw new Error("Choose an exported comparison.");
  const fd = openSync(path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const file = fstatSync(fd);
    if (!file.isFile() || file.size > 24 * 1024 * 1024) throw new Error("Invalid report size.");
    const html = readFileSync(fd, "utf8");
    if (Buffer.byteLength(html) !== file.size || !html.startsWith('<!doctype html><html lang="en"><meta charset="utf-8">') ||
        !html.includes("<title>Beholder · Run comparison</title>") || !html.endsWith("</footer></html>")) {
      throw new Error("Choose an exported comparison.");
    }
    return html;
  } finally {
    closeSync(fd);
  }
}

export async function session(path, minutes = 10) {
  if (!Number.isInteger(minutes) || minutes < 1 || minutes > 60) throw new Error("Use 1 to 60 minutes.");
  const html = readReview(path);
  const password = randomBytes(24).toString("base64url");
  const expected = Buffer.from("Basic " + Buffer.from("review:" + password).toString("base64"));
  const expires = Date.now() + minutes * 60000;
  let revoked = false;
  const server = createServer({ maxHeaderSize: 8192, headersTimeout: 5000, requestTimeout: 5000 }, (req, res) => {
    res.setHeader("Cache-Control", "private, no-store");
    res.setHeader("Connection", "close");
    res.setHeader("Referrer-Policy", "no-referrer");
    res.setHeader("X-Content-Type-Options", "nosniff");
    res.setHeader("Cross-Origin-Resource-Policy", "same-origin");
    res.setHeader("Content-Security-Policy", "sandbox; default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'");
    if (revoked || Date.now() >= expires) return res.writeHead(410).end();
    if (req.method !== "GET" || req.url !== "/" || req.headers.host !== host || req.headers.origin ||
        req.headers["sec-fetch-site"] === "cross-site") return res.writeHead(404).end();
    const auth = Buffer.from(req.headers.authorization ?? "");
    if (auth.length !== expected.length || !timingSafeEqual(auth, expected)) {
      return res.writeHead(401, { "WWW-Authenticate": 'Basic realm="Beholder review"' }).end();
    }
    res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" }).end(html);
  });
  server.maxConnections = 8;
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const host = "127.0.0.1:" + server.address().port;
  const timer = setTimeout(revoke, Math.max(1, expires - Date.now()));
  function revoke() {
    if (revoked) return;
    revoked = true;
    clearTimeout(timer);
    server.close();
    server.closeAllConnections();
  }
  return { url: "http://" + host + "/", password, expires, revoke };
}

if (import.meta.main) {
  try {
    if (!process.stderr.isTTY) throw new Error("Open an interactive terminal.");
    const [path, minutes = "10"] = process.argv.slice(2);
    const review = await session(path, Number(minutes));
    process.once("SIGINT", review.revoke);
    process.once("SIGTERM", review.revoke);
    console.error(`Open ${review.url} on this computer as review. Use temporary password ${review.password}`);
    console.error(`Expires at ${new Date(review.expires).toLocaleTimeString()}. Press Ctrl+C to revoke access.`);
  } catch (error) {
    console.error(error.code ? "Cannot open the review session." : error.message);
    process.exitCode = 1;
  }
}
