import { expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { variants, evidenceIdeas, defects, score, selectMatrix, matchingPolicy, type Audit } from "./assurance";
import { ExplorationMap } from "./QualitySummary";
import { AuditSummary } from "./AuditSummary";
import type { CatalogModule } from "./catalog";
import type { CaseSample } from "./quality";

vi.mock("../../lib/tauri",()=>({invoke:vi.fn()}));

const model = {file:"catalog/form.toml",revision:"rev",regressions:["form"],app:"dev.example",
  actions:[{id:"enter",steps:[{visible:"q",type_var:"quantity"},{visible:"u",type_var:"units"},{visible:"result",equals_var:"decision"}]}],
  fresh_install:{avd:"A",apk:"a.apk"},local:{fixture:{id:"sample"}},scenarios:[{id:"form",actions:["enter"],values:{quantity:"2",units:"2",decision:"Accepted"},
    expect:{requests:[{method:"GET",path:"/test"}],sqlite:{after:1}},last:{ok:true,revisionMatches:true,runContext:{sqlite:{after:1}},businessChecks:[
      {layer:"HTTP",status:"passed"},{layer:"SQLite",status:"passed"}]}}]} as unknown as CatalogModule;

it("turns two bounded natural language rules into reviewed positive and negative combinations",()=>{
  const rule="quantity between 1 and 3 and units between 1 and 2";
  const cases=variants(model,"form",rule,"decision","Accepted","Rejected",[]);
  const data=cases.map(s=>s.generate!.values!);
  expect(data).toContainEqual({quantity:"0",units:"1",decision:"Rejected"});
  expect(data).toContainEqual({quantity:"3",units:"2",decision:"Accepted"});
  expect(data).toContainEqual({quantity:"4",units:"3",decision:"Rejected"});
  expect(data).not.toContainEqual(model.scenarios[0].values);
  expect(new Set(data.map(v=>JSON.stringify(v))).size).toBe(data.length);
  expect(variants(model,"form","quantity entre 1 y 3 y units entre 1 y 2","decision","Accepted","Rejected",cases)).toEqual([]);
  for (const bad of ["other between 1 and 4","quantity between 1 and 3 then delete","units between 5 and 1","quantity between 0 and 99999999999999999"]) {
    expect(()=>variants(model,"form",bad,"decision","Accepted","Rejected",[])).toThrow();
  }
  expect(()=>variants(model,"form",rule,"quantity","Accepted","Rejected",[])).toThrow();
});
it("links observed HTTP and SQLite checks to available fixtures and ignores stale evidence",()=>{
  const from=model.file+"#form";
  const options=[{from,fixture:"bad-data",probe:true,title:"Unexpected state",layer:"SQLite"},{from,fixture:"expired",title:"Expiry",probe:true,layer:"HTTP"},
    {from,fixture:"irrelevant",title:"Unseen",probe:true,layer:"Events"}];
  expect(evidenceIdeas(model,"form",options,[]).map(r=>r.generate!.fixture)).toEqual(["bad-data","expired"]);
  const stale=structuredClone(model);
  stale.scenarios[0].last!.revisionMatches=false;
  expect(evidenceIdeas(stale,"form",options,[])).toEqual([]);
});
it("deduplicates device profiles and rejects drift in a cross-profile matrix",()=>{
  const b={...model,file:"catalog/b.toml",fresh_install:{...model.fresh_install!,avd:"B"}};
  expect(selectMatrix([model,b,b],"form",model)).toHaveLength(2);
  expect(selectMatrix([model,{...b,block:["/other"]}],"form",model)).toHaveLength(1);
});
const row=(at:number,ok:boolean):CaseSample=>({at,ok,ms:42,scenario:model.file,row:"form",scope:"s",verified:true,partial:false,revision:"case",conditions:"pin",profile:"one",build:"a",failureLayer:ok?null:"HTTP",
  campaign:{id:"c"+at,mode:"all",slot:1,total:1,round:1}});
it("tracks defects across attempts while separating unstable, unrelated and inconclusive evidence",()=>{
  const runs=[row(1,true),row(2,false),row(3,true),row(4,false),{...row(5,true),blocked:true}];
  const record=defects(runs)[0];
  expect(record).toMatchObject({state:"reopened",failures:2,unstable:true,layer:"HTTP"});
  expect(defects([...runs,{...row(6,true),campaign:{...row(6,true).campaign,mode:"probes"}}])[0]).toEqual(record);
  expect(defects([row(2,false),{...row(3,true),conditions:"new"}])[0].state).toBe("open");
  expect(defects([row(2,false),{...row(3,true),profile:"two",build:"new"}])[0]).toMatchObject({state:"fixed",unstable:false});
  expect(matchingPolicy([{ref:model.file+"#form",revision:"rev",reason:"intermittent"}],model,"form")).toBeTruthy();
  expect(matchingPolicy([{ref:model.file+"#form",revision:"old",reason:"intermittent"}],model,"form")).toBeFalsy();
});
it("measures wrong verdicts without counting missing observations as successful detection",()=>{
  expect(score([{probe:true,expected:"HTTP",observed:"HTTP",status:"failed"},{probe:true,expected:"Queue",observed:"HTTP",status:"failed"},
    {probe:true,status:"passed"},{probe:false,status:"failed"},{probe:false,status:"blocked"},{probe:false,status:"passed"}]))
    .toEqual({detected:1,missed:1,wrongLayer:1,falseAlarms:1,clean:1,inconclusive:1});
});
it("renders stress and accessibility evidence without treating missing references as visual passes",()=>{
  const audit:Audit={stop:"Done",api:35,width:720,height:1280,screens:[{screen:1,buttons:2,forms:1,protected:1,unexplored:0,requests:1,errors:0,rows:1,enqueued:0,small:1,unnamed:1,lowContrast:1,unfocusable:1}],visual:{state:"reference needed"},
    endurance:{cycles:12,seconds:60,growth:25,suspected:true}};
  const html=renderToStaticMarkup(<AuditSummary graph={audit}/>);
  const map=renderToStaticMarkup(<ExplorationMap graph={{...audit,screens:[{...audit.screens[0],filled:1,back:true}]}}/>);
  expect(map).toContain("1 filled");
  expect(map).toContain("Back");
  for(const label of ["reference needed","Potential memory growth","Contrast","Touch","Focus","API 35"])expect(html).toContain(label);
});
