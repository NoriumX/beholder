import { asKind } from "./answers";
import type { Answer, DataFolder, DataInUse } from "./types";

const answer = (id: string, method: string, path: string, body: unknown): Answer => ({
  id, method, path, query: {}, host: null, body_contains: null, status: 200, json: JSON.stringify(body, null, 2), lost: false, then: [], enabled: true,
});

const base = [
  answer("orders", "GET", "/v1/orders", [{ id: 7001, total: 420.5 }, { id: 7002, total: 80 }, { id: 7003, total: 1200 }]),
  answer("credit", "GET", "/v1/credit", { client: 1042, debt: 0, limit: 5000 }),
  answer("missions", "GET", "/v1/missions", { page: 1, missions: [{ id: 31, done: false }, { id: 32, done: false }] }),
  answer("mission-done", "POST", "/v1/missions/done", { accepted: true }),
  answer("flags", "GET", "/v1/flags", { orders: true, missions: true }),
];
const [orders, credit, missions, done] = base;

const folder: DataFolder = {
  dir: "/tests/shop",
  exists: true,
  hosts: ["api.example.com"],
  base,
  states: [
    { name: "no-orders", title: "No orders", group: "Orders", about: "The client has never ordered.", changes: [asKind("empty", orders, orders)] },
    { name: "orders-recover", title: "Orders fail, then recover", group: "Orders", about: "The first request fails. Retry brings the orders back.", changes: [asKind("recover", orders, orders)] },
    { name: "in-debt", title: "Client in debt", group: "Credit", about: "", changes: [{ ...credit, json: JSON.stringify({ client: 1042, debt: 4200, limit: 5000 }, null, 2) }] },
    { name: "sync-drops", title: "Connection drops during sync", group: "", about: "Missions stop answering together.", changes: [asKind("offline", missions, missions), asKind("offline", done, done)] },
  ],
  problems: [],
};
let inUse: DataInUse | null = null;

export const DATA_COMMANDS = [
  "data_read", "data_in_use", "data_use", "data_stop", "data_save_hosts", "data_save_answer", "data_remove_answer", "data_create_state", "data_delete_state",
];

export function mockData(command: string, args: Record<string, unknown> = {}): unknown {
  const changes = args.state ? folder.states.find((s) => s.name === args.state)?.changes : folder.base;
  switch (command) {
    case "data_read":
      return structuredClone(folder);
    case "data_in_use":
      return structuredClone(inUse);
    case "data_use":
      inUse = {
        serial: "emulator-5554", stale: false, name: String(args.state ?? "base"), unused: ["flags"],
        unknown: [{ method: "GET", host: "api.example.com", path: "/v1/targets" }, { method: "CONNECT", host: "pay.api.example.com", path: "" }],
      };
      return undefined;
    case "data_stop":
      inUse = null;
      return undefined;
    case "data_save_hosts":
      folder.hosts = args.hosts as string[];
      folder.exists = true;
      return undefined;
    case "data_save_answer": {
      const saved = args.answer as Answer;
      const at = changes?.findIndex((a) => a.id === saved.id) ?? -1;
      changes?.splice(at < 0 ? changes.length : at, at < 0 ? 0 : 1, saved);
      if (inUse) inUse.unknown = inUse.unknown.filter((u) => u.path !== saved.path);
      return undefined;
    }
    case "data_remove_answer": {
      const user = args.state ? undefined : folder.states.find((s) => s.changes.some((c) => c.id === args.id));
      if (user) throw new Error(`These states change this answer: ${user.title}. Remove it there first.`);
      const at = changes?.findIndex((a) => a.id === args.id) ?? -1;
      if (at >= 0) changes?.splice(at, 1);
      return undefined;
    }
    case "data_create_state": {
      const name = String(args.title).toLowerCase().replace(/[^a-z0-9]+/g, "-");
      folder.states.push({ name, title: String(args.title), group: String(args.group), about: String(args.about), changes: [] });
      return name;
    }
    case "data_delete_state":
      folder.states = folder.states.filter((s) => s.name !== args.name);
      return undefined;
  }
}
