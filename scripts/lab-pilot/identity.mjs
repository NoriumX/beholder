import { createHash, randomBytes, randomUUID } from "node:crypto";
import { listen } from "./service.mjs";

const lifetime = 300;
const scope = "lab.preview";

function exact(params, fields) {
  return params.size === fields.length && fields.every((key) => params.has(key));
}

function opaque() {
  return randomBytes(32).toString("base64url");
}

export async function syntheticIdentity(callback) {
  const target = new URL(callback);
  if (target.protocol !== "http:" || target.hostname !== "127.0.0.1" || Number(target.port) < 1024
    || callback !== `http://127.0.0.1:${target.port}/callback`) {
    throw new Error("Register a loopback callback on a dedicated port.");
  }
  const clientId = randomUUID();
  const subject = randomUUID();
  let grant;
  let session;
  let closed = false;
  function accepts(header) {
    return !closed && !!session && Date.now() < session.until && header === `Bearer ${session.token}`;
  }
  const server = await listen(async (req, res) => {
    res.setHeader("Cache-Control", "no-store");
    res.setHeader("Connection", "close");
    res.setHeader("Referrer-Policy", "no-referrer");
    res.setHeader("Content-Type", "application/json");
    const reject = (status, error) => res.writeHead(status).end(JSON.stringify({ error }));
    if (closed || req.headers.host !== `127.0.0.1:${server.port}`) return reject(403, "invalid_request");
    if (req.method === "GET" && req.url === "/health") return res.writeHead(204).end();
    if (req.method === "GET" && req.url === "/userinfo") {
      if (!accepts(req.headers.authorization)) return reject(401, "invalid_token");
      return res.end(JSON.stringify({ sub: subject }));
    }
    if (req.headers.authorization) return reject(400, "invalid_request");
    if (req.method === "GET" && req.url.startsWith("/authorize?")) {
      const p = new URLSearchParams(req.url.slice("/authorize?".length));
      if (!exact(p, ["response_type", "client_id", "redirect_uri", "scope", "state", "code_challenge_method", "code_challenge"])
        || p.get("client_id") !== clientId || p.get("redirect_uri") !== callback
        || p.get("response_type") !== "code" || p.get("scope") !== scope
        || p.get("code_challenge_method") !== "S256" || !/^[A-Za-z0-9_-]{43}$/.test(p.get("code_challenge"))
        || !/^[A-Za-z0-9._~-]{16,256}$/.test(p.get("state"))) return reject(400, "invalid_request");
      const now = Date.now();
      if ((grant && now < grant.until) || (session && now < session.until)) return reject(409, "session_active");
      grant = { code: opaque(), challenge: p.get("code_challenge"), until: now + 60000 };
      const query = new URLSearchParams({ code: grant.code, state: p.get("state") });
      return res.writeHead(302, { Location: `${callback}?${query}` }).end();
    }
    if (req.method !== "POST" || req.url !== "/token") return reject(404, "invalid_request");
    if (req.headers["content-type"]?.split(";")[0] !== "application/x-www-form-urlencoded"
      || !(Number(req.headers["content-length"]) <= 2048)) return reject(400, "invalid_request");
    let body = "";
    try {
      for await (const chunk of req) body += chunk.toString("latin1");
    } catch {
      return reject(400, "invalid_request");
    }
    const p = new URLSearchParams(body);
    if (!exact(p, ["grant_type", "client_id", "redirect_uri", "code", "code_verifier"])
      || p.get("grant_type") !== "authorization_code" || p.get("client_id") !== clientId
      || p.get("redirect_uri") !== callback || !/^[A-Za-z0-9._~-]{43,128}$/.test(p.get("code_verifier"))) {
      return reject(400, "invalid_request");
    }
    if (closed || !grant || Date.now() >= grant.until || grant.code !== p.get("code")
      || createHash("sha256").update(p.get("code_verifier")).digest("base64url") !== grant.challenge) {
      return reject(400, "invalid_grant");
    }
    grant = undefined;
    session = { token: opaque(), until: Date.now() + lifetime * 1000 };
    res.end(JSON.stringify({ access_token: session.token, token_type: "Bearer", expires_in: lifetime, scope }));
  });
  return {
    port: server.port,
    clientId,
    accepts,
    close() {
      closed = true;
      grant = session = undefined;
      return server.close();
    },
  };
}
