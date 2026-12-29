import { expect, it } from "vitest";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { prepare, serve } from "./setup.mjs";

it("injects the selected preview fault and permits one recovery in the original session", async () => {
  for (const mode of ["error", "offline", "timeout", "recovery", "total", "label"]) {
    const stack = await serve(0, mode);
    try {
      const headers = {"x-beholder-lab-run":"00000000-0000-4000-8000-000000000004"};
      const get = (path, signal) => fetch(stack.url + path, {headers, signal});
      headers["x-sample-session"] = (await (await get("/session")).json()).session;
      expect((await get("/sync")).ok).toBe(true);
      expect((await (await get("/items")).json()).item).toBe(mode === "label" ? "" : "Notebook");
      expect((await get("/prices")).ok).toBe(true);
      if (mode === "error") expect((await get("/preview")).status).toBe(500);
      if (mode === "offline") await expect(get("/preview")).rejects.toThrow();
      if (mode === "timeout") await expect(get("/preview",AbortSignal.timeout(120))).rejects.toMatchObject({name:"TimeoutError"});
      if (mode === "total") expect((await (await get("/preview")).json()).total).toBe(51);
      if (mode === "recovery") {
        expect((await get("/preview")).status).toBe(503);
        expect((await get("/preview")).status).toBe(200);
        expect((await get("/preview")).status).toBe(409);
        expect(stack.summary()).toEqual({sessions:1,previews:1,effects:0});
      }
    } finally {
      await stack.close();
    }
  }
});

it("creates an independent pair and refuses to overwrite a reviewed configuration", () => {
  const root = mkdtempSync(join(tmpdir(), "synthetic pair "));
  try {
    const { config, plan, lab, routes } = prepare(root, 43210);
    const inventory = JSON.parse(readFileSync(join(lab,"requirements.json"), "utf8"));
    expect(inventory.requirements.some(r => r.generate?.exercise === "resume")).toBe(true);
    expect(inventory.requirements.some(r => r.generate?.apk === "candidate.apk" && r.probe)).toBe(true);
    expect(inventory.requirements.some(r => r.generate?.fixture === "sample-queue")).toBe(true);
    const settings = readFileSync(config, "utf8");
    expect(settings).toContain("[lab.sqlite]");
    expect(settings).toContain('host = "connectivitycheck.gstatic.com", action = "block"');
    expect(settings).toContain('host = "*.googleapis.com", action = "block"');
    expect(settings).not.toContain('action = "skip"');
    expect(settings).toContain('database = "sample.db"');
    expect(settings).toContain('table = "items"');
    expect(settings).toContain(JSON.stringify(routes));
    const [{ pair }] = JSON.parse(readFileSync(plan,"utf8"));
    const [a,b] = pair.map((ref) => readFileSync(join(lab,ref.split("#")[0]),"utf8"));
    expect(a).toContain('avd = "Preview_A"');
    expect(b).toEqual(a.replace("Preview_A","Preview_B").replace("Synthetic preview A","Synthetic preview B"));
    expect(a).toContain('post_reads = [{ service = "draft", path = "/events" }]');
    expect(a).toContain('label_checks = ["sign_in", "select_item", "review", "submit"]');
    expect(a).toContain('timeout_ms = 10000');
    const recovery = readFileSync(join(lab,"catalog/recovery.toml"),"utf8");
    expect(recovery).toContain("retry_status = 503");
    expect(inventory.requirements.find(r=>r.id === "recovery")).toMatchObject({
      cases:["catalog/recovery.toml#preview"],generate:{from:pair[0],fixture:"sample-recovery"}
    });
    expect(recovery).toContain('avd = "Preview_B"');
    expect(recovery).toContain('id = "sample-recovery"');
    expect(a).not.toContain("retry_status");
    const entries = JSON.parse(readFileSync(routes,"utf8")).routes;
    expect(entries.map(r => r.id)).toEqual(["identity","sync","inventory","pricing","draft","preview"]);
    expect(entries.every(r => r.target === "http://127.0.0.1:43210" && r.stripPrefix === false)).toBe(true);
    writeFileSync(config, "reviewed");
    expect(() => prepare(root,43211)).toThrow();
    expect(readFileSync(config,"utf8")).toBe("reviewed");
  } finally {
    rmSync(root,{recursive:true, force:true});
  }
});

it("isolates sessions and exposes actual queue drift only in the exercised run", async () => {
  const stack = await serve(0, "queue");
  try {
    const get = async (path, run, session) => {
      const headers = {};
      if (run) headers["x-beholder-lab-run"] = run;
      if (session) headers["x-sample-session"] = session;
      return fetch(stack.url + path, { headers });
    };
    const a = "00000000-0000-4000-8000-000000000001";
    const b = "00000000-0000-4000-8000-000000000002";
    const snapshot = async id => (await get("/.well-known/beholder-lab",id)).json();
    expect((await get("/session")).status).toBe(403);
    expect(await snapshot(a)).toMatchObject({ready:true,version:2,runId:a,draft:{enqueued:0,orders:0}});
    const {session} = await (await get("/session",a)).json();
    expect((await get("/sync",b,session)).status).toBe(403);
    expect((await get("/preview",a,session)).status).toBe(409);
    for (const path of ["/sync","/items","/prices"]) expect((await get(path,a,session)).ok).toBe(true);
    expect(await (await get("/preview",a,session)).json()).toEqual({total:50});
    expect((await snapshot(a)).draft.enqueued).toBe(1);
    expect((await snapshot(b)).draft.enqueued).toBe(0);
    expect((await fetch(stack.url+"/submit",{method:"POST"})).status).toBe(403);
  } finally {
    await stack.close();
  }
});

it("serves a complete preview without business writes and rejects repeated steps", async () => {
  const stack = await serve(0);
  try {
    const headers = {"x-beholder-lab-run":"00000000-0000-4000-8000-000000000003"};
    const call = path => fetch(stack.url+path,{headers});
    expect((await call("/health")).ok).toBe(true);
    const {session,authenticated} = await (await call("/session")).json();
    expect(authenticated).toBe(true);
    headers["x-sample-session"] = session;
    expect((await call("/session")).status).toBe(409);
    for (const path of ["/sync","/items","/prices","/preview"]) expect((await call(path)).ok).toBe(true);
    expect((await call("/preview")).status).toBe(409);
    const send = body => fetch(stack.url+"/events",{method:"POST",headers,body});
    expect((await send("invalid")).status).toBe(400);
    expect((await send(JSON.stringify({events:[{event_type:"screen_viewed"}]}))).status).toBe(200);
    expect(stack.summary()).toEqual({sessions:1,previews:1,effects:0});
    const inventory = await (await call("/.well-known/beholder-lab")).json();
    expect(inventory.draft).toMatchObject({orders:0,outbox:0,pending:0,enqueued:0});
  } finally {
    await stack.close();
  }
});
it("pins fixture selection to the attempt and restores clean data on the next run", async () => {
  const stack = await serve(0);
  try {
    for (const [index, mode] of ["sample-queue","sample-recovery","sample-duplicate","sample"].entries()) {
      const headers = { "x-beholder-lab-run": "00000000-0000-4000-8000-00000000000" + index };
      const inventory = fixture => fetch(stack.url + "/.well-known/beholder-lab", { headers: { ...headers, "x-beholder-lab-fixture": fixture } });
      expect((await (await inventory(mode)).json()).fixture).toBe(mode);
      expect((await inventory("sample-total")).status).toBe(409);
      const get = path => fetch(stack.url + path, { headers });
      headers["x-sample-session"] = (await (await get("/session")).json()).session;
      for (const step of ["/sync","/items","/prices"]) expect((await get(step)).ok).toBe(true);
      if (mode === "sample-recovery") expect((await get("/preview")).status).toBe(503);
      expect((await get("/preview")).ok).toBe(true);
      expect((await get("/preview")).status).toBe(409);
      const data = await (await inventory(mode)).json();
      expect(data.draft.enqueued).toBe([1,0,2,0][index]);
    }
  } finally { await stack.close(); }
});
it("offers bounded local variations with an explicit expected outcome", async () => {
  const root = mkdtempSync(join(tmpdir(),"lab variations "));
  try {
    const { lab } = prepare(root,43210);
    const { variations } = JSON.parse(readFileSync(join(lab,"requirements.json"),"utf8"));
    expect(variations.map(v => v.fixture)).toEqual(expect.arrayContaining(["sample-expired","sample-invalid","sample-negative","sample-zero","sample-limit","sample-state","sample-double"]));
    for (const variation of variations) {
      const mode = variation.fixture.slice(7);
      const stack = await serve(0,mode);
      try {
        const headers = {"x-beholder-lab-run":"00000000-0000-4000-8000-000000000005"};
        const get = path => fetch(stack.url + path,{headers});
        headers["x-sample-session"] = (await (await get("/session")).json()).session;
        const sync = await get("/sync");
        expect(sync.status).toBe(mode === "expired" ? 401 : 200);
        if (!sync.ok) continue;
        await get("/items");
        const price = await (await get("/prices")).json();
        if (mode === "state") expect(price.state).toBe("unexpected");
        if (mode === "double") {
          expect(price.double).toBe(true);
          expect(variation.probe).toBe(false);
          expect((await get("/preview")).status).toBe(409);
          headers["x-sample-clicks"] = "2";
          expect((await get("/preview")).status).toBe(200);
        } else {
          expect(variation.probe).toBe(true);
          if(mode !== "state") expect((await (await get("/preview")).json()).total).toEqual(
            {invalid:"invalid",negative:-1,zero:0,limit:2147483647}[mode]);
        }
      } finally { await stack.close(); }
    }
  } finally { rmSync(root,{recursive:true,force:true}); }
});
it("adds a guarded multi-input transaction rehearsal, linked to synthetic truth",()=>{
  const root=mkdtempSync(join(tmpdir(),"rule-lab-"));
  try{
    const {lab}=prepare(root,43210);
    const inventory=JSON.parse(readFileSync(join(lab,"requirements.json"),"utf8"));
    expect(inventory.requirements.find(r=>r.id==="limits").cases).toEqual(["catalog/rules.toml#preview"]);
    const source=readFileSync(join(lab,"catalog/rules.toml"),"utf8");
    expect(source).toContain('actions = ["limits", "limits", "login", "select", "review"]');
    for(const spec of ['type_var = "quantity"','type_var = "units"','equals_var = "decision"','inspect_only = ["submit"]','scoped_draft = true'])expect(source).toContain(spec);
    expect(inventory.variations.find(v=>v.fixture==="sample-state").layer).toBe("SQLite");
    expect(inventory.requirements.find(r=>r.id==="queue").expected).toBe("Queue");
  }finally{rmSync(root,{recursive:true,force:true});}
});

it("serves a local image twice and validates its ETag only for the synthetic session", async () => {
  const stack = await serve(0,"assets");
  try {
    const headers = {"x-beholder-lab-run":"00000000-0000-4000-8000-000000000007"};
    const get = path => fetch(stack.url + path, {headers});
    expect((await get("/items/art.png")).status).toBe(403);
    headers["x-sample-session"] = (await (await get("/session")).json()).session;
    expect((await (await get("/sync")).json()).assets).toBe(true);
    const img = await get("/items/art.png");
    expect(img.headers.get("content-type")).toBe("image/png");
    const bytes = Buffer.from(await img.arrayBuffer());
    expect(bytes.readUInt32BE(16)).toBe(512);
    expect(bytes.length).toBeGreaterThan(512000);
    expect(Buffer.from(await (await get("/items/art.png")).arrayBuffer()).equals(bytes)).toBe(true);
    const card = await get("/items/card.png");
    const small = Buffer.from(await card.arrayBuffer());
    expect(small.length).toBeLessThan(256 * 1024);
    expect(small.readUInt32BE(16)).toBe(128);
    headers["if-none-match"] = img.headers.get("etag");
    expect((await get("/items/art.png")).status).toBe(304);
    expect(stack.summary().effects).toBe(0);
  } finally {
    await stack.close();
  }
});
