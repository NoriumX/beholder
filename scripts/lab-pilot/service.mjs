import { randomUUID } from "node:crypto";
import { createServer } from "node:http";
import { once } from "node:events";

export const variants = ["control", "empty", "server", "loss"];

export function reply(variant, path, first) {
  const error = variant === "server" && first && path === "catalog";
  const body = path === "payment" ? "ok" : error ? "unavailable" : variant === "empty" ? "empty" : "042 / 100";
  return { path, status: error ? 500 : 200, body };
}

export async function listen(handler, port = 0) {
  const server = createServer(handler);
  server.listen({ host: "127.0.0.1", port, exclusive: true });
  await once(server, "listening");
  return {
    port: server.address().port,
    close() {
      return new Promise((resolve, reject) => {
        server.close((error) => error ? reject(error) : resolve());
        server.closeAllConnections();
      });
    },
  };
}

export async function checkoutService(variant, defect = false, backend, identity) {
  if (!variants.includes(variant) || (defect && variant !== "server")) throw new Error("Invalid checkout variant.");
  if (identity !== undefined && typeof identity?.accepts !== "function") throw new Error("Invalid checkout identity.");
  const scope = randomUUID();
  const events = [];
  let ready = false;
  let rejected = 0;
  let dropped = 0;
  let pending = 0;
  let route = "";
  let offline = false;
  let closed = false;
  let upstream;
  const server = await listen(async (req, res) => {
    res.setHeader("Connection", "close");
    if (identity) {
      res.setHeader("Cache-Control", "no-store");
      if (!identity.accepts(req.headers.authorization)) {
        return res.writeHead(401, { "WWW-Authenticate": "Bearer" }).end();
      }
    }
    pending++;
    res.once("close", () => pending--);
    const session = !ready && req.url === "/session";
    if (rejected || pending > 1 || req.method !== "GET" || (!session && !(ready && route && req.url === `/${route}/${scope}`))) {
      rejected++;
      res.writeHead(req.method === "GET" ? 404 : 405).end();
    } else if (session) {
      ready = true;
      res.end(`${scope},${defect ? "bug" : "ok"}`);
    } else if (offline) {
      dropped++;
      req.socket.destroy();
    } else {
      const path = route;
      route = "";
      try {
        const event = upstream ? await upstream.request(path) : reply(variant, path, !events.length);
        if (closed || rejected || res.destroyed) throw new Error("Checkout request expired.");
        events.push(event);
        res.writeHead(event.status).end(event.body);
      } catch {
        rejected++;
        res.writeHead(502).end();
      }
    }
  });
  try {
    upstream = backend?.open(scope, variant);
  } catch (error) {
    await server.close();
    throw error;
  }
  return {
    port: server.port,
    scope,
    state: () => ({ ready, rejected, pending, dropped, offline, events: structuredClone(events) }),
    verifyReceipts() {
      if (!ready || pending || rejected || closed || route || offline) throw new Error("Checkout is incomplete.");
      return upstream?.verify(events);
    },
    arm(action) {
      if (!ready || pending || rejected || closed || (route && !offline)) throw new Error("Fixture is not ready.");
      if (offline && (action !== "recover" || !dropped)) throw new Error("Missing interruption.");
      offline = variant === "loss" && action === "payment";
      if (action === "lookup" || action === "retry") route = "catalog";
      else if (action === "payment" || action === "recover") route = "payment";
      else if (action === "save") route = "";
      else throw new Error("Unsupported checkout action.");
    },
    close() {
      closed = true;
      upstream?.close();
      return server.close();
    },
  };
}
