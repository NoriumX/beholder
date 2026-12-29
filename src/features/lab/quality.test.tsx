import { expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { campaigns, coverageGaps, explain, faultSuggestions, readiness, stability, type CaseSample } from "./quality";
import { QualitySummary } from "./QualitySummary";
import type { CatalogModule } from "./catalog";
import type { LabRun } from "./types";

vi.mock("../../lib/tauri", () => ({ invoke: vi.fn() }));
const sample: CaseSample = { at: 101, scenario: "catalog/a.toml", row: "first", revision: "r", profile: "p", scope: "s",
  partial: false, ok: true, verified: true, ms: 120, scenarioMs: 100,
  campaign: { id: "one", slot: 1, total: 2, round: 1, mode: "stability" }, build: "b", conditions: "same" };
it("keeps partial campaigns, rejects duplicate slots and separates probes from release evidence", () => {
  const batches = campaigns([sample, sample, { ...sample, at: 300, ok: false, campaign: { ...sample.campaign, mode: "probes", id: "two", total: 1 } }]);
  expect(batches).toHaveLength(2);
  expect(batches[0]).toMatchObject({ mode: "probes", failed: 1 });
  expect(batches[1]).toMatchObject({ passed: 1, complete: false });
  expect(campaigns([{ ...sample, verified: false }])[0].blocked).toBe(1);
});
it("reports regressions, repeated defects and fixes only on comparable evidence", () => {
  const series = (build: string, at: number, ok: boolean): CaseSample => ({ ...sample, build, at, ok, failureLayer: ok ? undefined : "HTTP",
    campaign: { ...sample.campaign, id: String(at), total: 1 } });
  const history = [series("A",1,true),series("B",2,false),series("B",3,false),series("C",4,true)];
  expect(campaigns(history).map(b=>b.entries[0].change)).toEqual(["fixed","recurring","regression","first"]);
  for (const patch of [{ conditions: "another" }, { revision: "changed" }, { blocked: true }, { verified: false }]) {
    expect(campaigns([history[0],{...history[1], ...patch}])[0].entries[0].change).toBe("first");
  }
});
it("compares early and late samples per profile and distinguishes instability from missing evidence", () => {
  const samples = [1,2,3,4,5,6].map(i=>({ ...sample, at:i, peakRssBytes:i*100, scenarioMs:i*100 }));
  expect(stability([...samples,{...sample,ok:false},{...sample,blocked:true}])).toMatchObject({
    passed:6, failed:1, blocked:1, unstable:true, p50:350, p95:600, memoryChange:150, timeChange:150 });
  expect(stability([sample]).timeChange).toBeNull();
  expect(stability([...samples,{...sample,profile:"different"}]).memoryChange).toBeNull();
});
it("finds missing and unreachable catalog actions, unmapped cases and missing scenarios for connected transitions", () => {
  const actions = [["a","home","cart"],["b","cart","review"],["unused","cart","detail"],["isolated","other","end"]];
  const module = { file:"catalog/a.toml",actions:actions.map(([id,from,to])=>({id,from,to})),
    scenarios:[{id:"first",actions:["a"]},{id:"second",actions:["b"]}] } as CatalogModule;
  const data = coverageGaps([module], [{ id:"R", title:"Cart", priority:"high", cases:["catalog/a.toml#first"] }], {});
  expect(data).toMatchObject({ total:2, linked:1, unlinked:["catalog/a.toml#second"], unused:1, unreachable:1, transitions:1 });
  expect(readiness({high:1,verified:1,total:2,unlinked:0})).toBe("At risk");
  expect(readiness({high:0,verified:0,total:0,unlinked:0})).toBe("Incomplete");
  expect(readiness({high:0,verified:2,total:2,unlinked:0})).toBe("Verified");
});
it("identifies the first transport failure ahead of missing UI and distinguishes queue drift", () => {
  const run = { ok:false, businessChecks:[
    { layer:"UI",label:"Visible controls",expected:"3",observed:null,status:"missing" },
    { layer:"HTTP",label:"GET #2",expected:"200",observed:"HTTP 503",status:"failed" },
  ], steps:[{index:0,kind:"await",status:"pass"},{index:1,kind:"network",status:"fail",reason:"GET #2 · HTTP 503"}] } as LabRun;
  expect(explain(run)).toMatchObject({ layer:"HTTP", confidence:"high", step:2 });
  run.businessChecks!.push({layer:"Queue",label:"Enqueued",expected:"0",observed:"1",status:"failed"});
  expect(explain(run)?.layer).toBe("HTTP");
  expect(explain({...run,steps:[],businessChecks:run.businessChecks!.slice(-1)})).toMatchObject({layer:"Queue",confidence:"high"});
  expect(explain({...run,businessChecks:[],steps:[]})?.confidence).toBe("low");
});
it("suggests fixture-backed negative and boundary variants only once and for matching seeds", () => {
  const variations = [{ from:"catalog/a.toml#first", title:"Expired session", fixture:"expired", probe:true }];
  const suggestions = faultSuggestions("catalog/a.toml#first", variations, []);
  expect(suggestions[0]).toMatchObject({ probe:true, generate:{fixture:"expired"} });
  expect(faultSuggestions("catalog/a.toml#first",variations,suggestions)).toEqual([]);
  expect(faultSuggestions("catalog/b.toml#first",variations,[])).toEqual([]);
});
it("renders an empty quality dashboard without presenting unknown coverage as a pass", () => {
  const html = renderToStaticMarkup(<QualitySummary rows={[]} catalog={[]} inventory={{revision:"0",requirements:[],proposals:{}}} history={[]} />);
  for(const label of ["Incomplete","Quality overview"]) expect(html).toContain(label);
  expect(html).not.toMatch(/Verified|Campaign history|Coverage gaps/);
});
it("recognizes a defect that returns after a fix and keeps a changed layer separate", () => {
  const series = ["HTTP",null,"HTTP","SQLite"].map((layer,i)=>({ ...sample, at:i, ok:!layer, failureLayer:layer,
    campaign:{...sample.campaign,total:1,id:String(i)} }));
  expect(campaigns(series).map(b=>b.entries[0].change)).toEqual(["changed","reopened","fixed","first"]);
});
it("keeps a budget breach and missing campaign evidence visible in release readiness", () => {
  expect(readiness({high:0,verified:1,total:1,unlinked:0,overBudget:true})).toBe("At risk");
  expect(readiness({high:0,verified:1,total:1,unlinked:0,incomplete:true})).toBe("Incomplete");
});
it("shows a detected queue fault even when the contaminated baseline excludes comparison", () => {
  const probe: CaseSample = {...sample, ok:false, verified:false, profile:null, failureLayer:"Queue",
    campaign:{...sample.campaign,mode:"probes",total:1}};
  const html = renderToStaticMarkup(<QualitySummary rows={[]} catalog={[]} inventory={{revision:"0",requirements:[],proposals:{}}} history={[probe]} />);
  expect(html).toContain("1 detected");
  expect(html).toContain("Queue");
  expect(html).toContain("excluded from comparison");
  expect(campaigns([probe])[0].blocked).toBe(1);
});
