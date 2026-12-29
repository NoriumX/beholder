import { crc32, deflateSync } from "node:zlib";
import { createServer } from "node:http";
import { randomUUID } from "node:crypto";
import { DatabaseSync } from "node:sqlite";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { once } from "node:events";

const paths = { identity: "/session", sync: "/sync", inventory: "/items", pricing: "/prices", draft: "/events", preview: "/preview" };
const pins = Object.fromEntries(Object.keys(paths).map(id => [id,"v1"]));
const host = "preview.test";
const local = port => "http://127.0.0.1:" + port;

const totals = {invalid:"invalid",negative:-1,zero:0,limit:2147483647};
export const variations = Object.entries({
  expired:"Detect an expired session during sync",
  invalid:"Reject a nonnumeric preview total",
  negative:"Detect a negative preview total",
  zero:"Detect a zero total for a priced item",
  limit:"Detect an out-of-range total at the integer limit",
  state:"Detect a wrong SQLite state behind a valid preview",
  double:"Keep one draft after a repeated click",
}).map(([mode,title]) => ({ from:"catalog/preview-A.toml#preview",title,fixture:"sample-" + mode,probe:mode !== "double",
  layer:mode === "state" || mode === "double" ? "SQLite" : "HTTP" }));

export function prepare(root, port) {
  const lab = join(root,"lab");
  const routes = join(root,"routes.json");
  const plan = join(root,"plan.json");
  const data = join(root,"Library","Application Support","dev.beholder.app");
  const config = join(data,"config.toml");
  const apks = join(root,"apks");
  for (const dir of [data,apks,join(lab,"catalog")]) mkdirSync(dir,{recursive:true,mode:0o700});
  const save = (path, value) => writeFileSync(path, value, {flag:"wx",mode:0o600});
  const json = JSON.stringify;
  save(config, `[agent]
enabled = false

[apks]
download_dir = ${json(apks)}

[routes]
files = [${json(routes)}]

[proxy]
rules = [
  { host = "connectivitycheck.gstatic.com", action = "block" },
  { host = "*.google.com", action = "block" },
  { host = "*.googleapis.com", action = "block" }
]

[screenmap]
app = "dev.example.preview"
taps = false
signal_host = "${host}"
signal_path = "/events"

[lab]
dir = ${json(lab)}

[lab.sqlite]
app = "dev.example.preview"
database = "sample.db"
table = "items"
`);
  const entries = Object.entries(paths).map(([id,pathPrefix]) => ({
    id, match:{host,pathPrefix}, target:local(port), stripPrefix:false, health:"/health"
  }));
  save(routes,json({version:1,name:"disposable",routes:entries},null,2));
  const source = readFileSync(new URL("../../../docs/public/lab/preview.toml",import.meta.url),"utf8");
  const pair = ["A","B"].map(side => {
    const name = "catalog/preview-" + side + ".toml";
    save(join(lab,name),source.replace("Synthetic preview","Synthetic preview " + side).replace("Preview_A","Preview_" + side));
    return name + "#preview";
  });
  save(plan,json([{pair}],null,2));
  const from = pair[0];
  const variant = (id,title,options,priority = "normal") => ({id,title,priority,cases:[],generate:{from,...options}});
  save(join(lab,"catalog/rules.toml"),source.replace("Synthetic preview","Transaction rehearsal")
    .replace('[[actions]]',`[[actions]]
id = "limits"
name = "Check quantity and units with rollback"
from = "launch"
to = "launch"
steps = [
  { visible = "estimate", tap = true },
  { visible = "quantity", type_var = "quantity" },
  { visible = "units", type_var = "units" },
  { visible = "check", tap = true },
  { visible = "decision", equals_var = "decision" },
  { visible = "rollback", equals = "Rollback confirmed" },
  { visible = "done", tap = true },
  { visible = "sign_in" }
]

[[actions]]`)
    .replace('actions = ["login"', 'values = {quantity = "2", units = "2", decision = "Accepted"}\nactions = ["limits", "limits", "login"'));
  const requirements = [
    {id:"limits",title:"Validate quantity and units and roll back the transaction",priority:"high",cases:["catalog/rules.toml#preview"]},
    {id:"draft",title:"Preview keeps the queue empty on both profiles",priority:"high",cases:pair},
    variant("resume","Keep the preview after leaving the app",{exercise:"resume"}),
    variant("rotate","Keep the preview through rotation",{exercise:"rotate"}),
    variant("restart","Restore the preview after a process restart",{exercise:"restart"}),
    variant("denied","Preview without notification permission",{exercise:"denied"}),
    variant("granted","Preview with notification permission",{exercise:"granted"}),
    {...variant("recovery","Recover once after a temporary service failure",{fixture:"sample-recovery",retryPath:"/preview"},"high"),
      cases:["catalog/recovery.toml#preview"]},
    {...variant("candidate","Detect incorrect total in build B",{apk:"candidate.apk"},"high"),probe:true,expected:"UI"},
    variant("latency","Finish despite a slow response",{fixture:"sample-slow"}),
    ...["queue","duplicate","total","offline","timeout","error","label"].map(mode =>
      ({...variant(mode,"Detect " + mode + " fault",{fixture:"sample-" + mode},"high"),probe:true,
        expected:["queue","duplicate"].includes(mode)?"Queue":mode==="label"?"UI":"HTTP"}))
  ];
  save(join(lab,"requirements.json"),json({version:1,requirements,variations},null,2));
  save(join(lab,"catalog/recovery.toml"),source.replace("Synthetic preview","Synthetic recovery")
    .replace("Preview_A","Preview_B").replace('id = "sample"','id = "sample-recovery"')
    .replace("timeout_ms = 10000","timeout_ms = 10000, retry_status = 503"));
  return {config,plan,lab,routes,apks};
}

function image(size) {
  function chunk(type, bytes) {
    const data = Buffer.alloc(12 + bytes.length);
    data.writeUInt32BE(bytes.length);
    data.write(type,4);
    bytes.copy(data,8);
    data.writeUInt32BE(crc32(data.subarray(4,-4)),data.length-4);
    return data;
  }
  const header = Buffer.alloc(13);
  header.writeUInt32BE(size);
  header.writeUInt32BE(size,4);
  header[8] = 8;
  header[9] = 2;
  const pixels = Buffer.alloc(size * (size * 3 + 1));
  for (let y=0; y<size; y++) {
    for (let x=0; x<size; x++) {
      const i = y*(size*3+1)+1+x*3;
      const circle = Math.hypot(x-size*0.58,y-size*0.4) < size*0.22;
      pixels[i] = circle ? 252 : 25 + x*80/size;
      pixels[i+1] = circle ? 188 : 45 + y*130/size;
      pixels[i+2] = circle ? 89 : 209;
    }
  }
  return Buffer.concat([Buffer.from("89504e470d0a1a0a","hex"),chunk("IHDR",header),
    chunk("IDAT",deflateSync(pixels,{level:0})),chunk("IEND",Buffer.alloc(0))]);
}

export async function serve(port, fault = "") {
  const pictures = fault === "assets" ? new Map([["/items/art.png",image(512)],["/items/card.png",image(128)]]) : null;
  const db = new DatabaseSync(":memory:");
  db.exec("CREATE TABLE effects (run TEXT NOT NULL, kind TEXT NOT NULL)");
  const count = db.prepare("SELECT count(*) AS n FROM effects WHERE run=? AND kind=?");
  const sessions = new Map();
  const fixtures = new Map();
  const allowed = new Set(["sample", ...variations.map(v => v.fixture), ...["queue","duplicate","total","offline","timeout","error","label","slow","recovery"].map(name => "sample-" + name)]);
  const server = createServer(async (req,res) => {
    const send = (status,obj = {}) => {
      res.writeHead(status,{"content-type":"application/json","cache-control":"no-store"});
      res.end(JSON.stringify(obj));
    };
    const run = req.headers["x-beholder-lab-run"];
    const path = req.url;
    if (req.method === "GET" && path === "/health") return send(200,{ready:true});
    if (!/^[a-f0-9-]{36}$/i.test(run ?? "") || (req.method !== "GET" && !(req.method === "POST" && path === "/events"))) return send(403);
    if (path === "/.well-known/beholder-lab") {
      const selected = req.headers["x-beholder-lab-fixture"] ?? fixtures.get(run) ?? "sample";
      if (!allowed.has(selected)) return send(404);
      if (fixtures.has(run) && fixtures.get(run) !== selected) return send(409);
      fixtures.set(run,selected);
      const rows = kind => count.get(run,kind).n;
      return send(200,{version:2,runId:run,environment:"disposable",fixture:selected,ready:true,pending:0,
        postReads:[{service:"draft",path:"/events"}],serviceRevisions:pins,
        draft:{revision:"empty",routing:"draft-only",orders:rows("order"),outbox:rows("outbox"),pending:0,enqueued:rows("queue")}});
    }
    const mode = fixtures.get(run)?.slice(7) || fault;
    if (path === "/events" && req.method === "POST") {
      try {
        let body = "";
        for await (const chunk of req) {
          body += chunk;
          if (body.length > 2048) return send(413);
        }
        if (!Array.isArray(JSON.parse(body).events)) return send(400);
        return send(200,{accepted:true});
      } catch {
        return send(400);
      }
    }
    if (path === "/session") {
      if (sessions.has(run)) return send(409);
      const session = randomUUID();
      sessions.set(run,{session,step:0});
      return send(200,{authenticated:true,session});
    }
    const state = sessions.get(run);
    if (!state || state.session !== req.headers["x-sample-session"]) return send(403);
    if (pictures?.has(path)) {
      const etag = '"sample-v1"';
      const validated = req.headers["if-none-match"] === etag;
      res.writeHead(validated ? 304 : 200,{"content-type":"image/png","cache-control":"max-age=600",etag});
      return res.end(validated ? undefined : pictures.get(path));
    }
    if (mode === "expired" && path === "/sync") return send(401);
    if (path !== ["/sync","/items","/prices","/preview"][state.step]) return send(409);
    if (path === "/preview") {
      if (mode === "double" && req.headers["x-sample-clicks"] !== "2") return send(409);
      if (mode === "slow") await new Promise(done => setTimeout(done,1200));
      if (mode === "error") return send(500);
      if (mode === "offline") return res.destroy();
      if (mode === "timeout") return;
      if (mode === "recovery" && !state.retried) {
        state.retried = true;
        return send(503);
      }
    }
    state.step++;
    if (path === "/sync") return send(200,{synced:true,assets:pictures ? true : undefined});
    if (path === "/items") return send(200,{item:mode === "label" ? "" : "Notebook"});
    if (path === "/prices") return send(200,{price:50,...(mode === "state" ? {state:"unexpected"} : mode === "double" ? {double:true} : {})});
    if (mode === "queue" || mode === "duplicate") {
      const insert = db.prepare("INSERT INTO effects VALUES (?, 'queue')");
      insert.run(run);
      if (mode === "duplicate") insert.run(run);
    }
    return send(200,{total:mode === "total" ? 51 : Object.hasOwn(totals,mode) ? totals[mode] : 50});
  });
  server.listen(port,"127.0.0.1");
  await once(server,"listening");
  return {
    url:local(server.address().port),
    summary:() => ({sessions:sessions.size, previews:[...sessions.values()].filter(s => s.step === 4).length,
      effects:db.prepare("SELECT count(*) AS n FROM effects").get().n}),
    close:async () => {
      server.close();
      server.closeAllConnections();
      await once(server,"close");
      db.close();
    }
  };
}
