import { randomUUID } from "node:crypto";
import { once } from "node:events";
import { createServer, request } from "node:http";
import { DatabaseSync } from "node:sqlite";

async function trial(lost, unique) {
  const db = new DatabaseSync(":memory:");
  const id = randomUUID();
  const rows = [];
  const server = createServer({ requestTimeout: 2000 }, (req, res) => {
    if (req.method !== "POST" || req.url !== "/orders" || req.headers["idempotency-key"] !== id ||
        req.headers.origin || req.headers["content-length"] !== "0") return res.writeHead(404).end();
    try {
      db.prepare("INSERT OR IGNORE INTO orders VALUES (?, ?)").run(id, randomUUID());
      rows.push(db.prepare("SELECT count(*) AS n FROM orders WHERE operation = ?").get(id).n);
      if (rows.length <= lost) return res.destroy();
      res.end(db.prepare("SELECT receipt FROM orders WHERE operation = ? ORDER BY rowid DESC LIMIT 1").get(id).receipt);
    } catch {
      res.writeHead(500).end();
    }
  });
  try {
    db.exec(`CREATE TABLE orders (operation TEXT NOT NULL ${unique ? "UNIQUE" : ""}, receipt TEXT NOT NULL)`);
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    const client = { hostname: "127.0.0.1", port: server.address().port, agent: false, method: "POST", path: "/orders",
      headers: { "Idempotency-Key": id, "Content-Length": "0" } };
    let received;
    for (let i = 0; i <= lost; i++) {
      const req = request({ ...client, signal: AbortSignal.timeout(2500) });
      const response = once(req, "response");
      req.end();
      try {
        const [res] = await response;
        if (i !== lost || res.statusCode !== 200) throw new Error("Unexpected response");
        received = "";
        for await (const chunk of res) received += chunk;
      } catch (error) {
        if (i >= lost || error.code !== "ECONNRESET" || rows.length !== i + 1) throw error;
      }
    }
    const match = db.prepare("SELECT count(*) AS n FROM orders WHERE operation = ? AND receipt = ?").get(id, received);
    if (match.n !== 1 || rows.length !== lost + 1) throw new Error("Incomplete fixture evidence");
    return { requests: rows.length, interruptions: lost, rows, receiptMatched: true };
  } finally {
    server.close();
    server.closeAllConnections();
    db.close();
  }
}

export async function retryFixture(lost) {
  if (!Number.isInteger(lost) || lost < 1 || lost > 3) throw new Error("Choose one to three interruptions.");
  const [control, perRequest, perId] = await Promise.all([trial(0, false), trial(lost, false), trial(lost, true)]);
  return { version: 1, control, perRequest, perId };
}

if (import.meta.main) {
  try {
    console.log(JSON.stringify(await retryFixture(Number(process.argv[2]))));
  } catch {
    console.error("Could not verify the local HTTP and SQLite retry fixture.");
    process.exitCode = 1;
  }
}
