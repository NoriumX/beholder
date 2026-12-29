import type { Requirement } from "./androidPlan";
import type { CatalogModule } from "./catalog";
import type { Sample } from "./coverage";
import { campaigns, faultSuggestions, type Variation } from "./quality";
import type { Exploration } from "./QualitySummary";

export type Hold = {ref:string; revision:string; reason:string};
export type Audit = Exploration & {
  api:number; width:number; height:number;
  visual:{state:string; changed?:number; compared?:number; worst?:number};
  endurance?:{cycles:number;seconds:number;growth:number;suspected:boolean};
};

export function matchingPolicy(holds:Hold[],m:CatalogModule,id:string) {
  return holds.find(h=>h.ref===m.file+"#"+id && h.revision===m.revision);
}

export function formFields(m: CatalogModule,id:string) {
  const scenario=m.scenarios.find(s=>s.id===id);
  const steps=m.actions?.filter(a=>scenario?.actions?.includes(a.id)).flatMap(a=>a.steps)??[];
  return {inputs:[...new Set(steps.flatMap(s=>s.type_var??[]))], outputs:[...new Set(steps.flatMap(s=>s.equals_var??[]))]};
}

export function variants(m:CatalogModule,id:string,text:string,output:string,yes:string,no:string,existing:Requirement[]) {
  const fields=formFields(m,id);
  const scenario=m.scenarios.find(s=>s.id===id);
  if(!m.regressions?.includes(id)||!scenario||!fields.outputs.includes(output)||fields.inputs.includes(output)
      ||!yes.trim()||!no.trim()||yes===no||text.length>320) throw new Error("Choose distinct outcomes and a declared output.");
  const rules=new Map<string,[number,number]>();
  let remaining=text.trim();
  while(remaining) {
    const part=/^([\w-]+)\s+(?:between|entre)\s+(-?\d+)\s+(?:and|y)\s+(-?\d+)(?=\s|$)/i.exec(remaining);
    if(!part) throw new Error("Use a field followed by between, a lower limit, and an upper limit.");
    const [,field,lower,upper]=part;
    const a=Number(lower), b=Number(upper);
    if(rules.size>=2||!fields.inputs.includes(field)||rules.has(field)||a>b||a<=-999999999||b>=999999999)
      throw new Error("Choose up to two distinct numeric input fields with ordered limits.");
    rules.set(field,[a,b]);
    remaining=remaining.slice(part[0].length).trim();
    if(remaining) {
      if(!/^(?:and|y)\s+\S/i.test(remaining)) throw new Error("Unexpected rule text.");
      remaining=remaining.replace(/^(?:and|y)\s+/i,"");
    }
  }
  if(!rules.size)throw new Error("Enter a numeric rule.");
  let combinations:Record<string,string>[]=[{}];
  for(const [key,[a,b]] of rules) {
    const values=[...new Set([a-1,a,a+1,b-1,b,b+1])];
    combinations=combinations.flatMap(base=>values.map(n=>({...base,[key]:String(n)})));
  }
  const from=m.file+"#"+id;
  const used=new Set(existing.map(r=>r.id.toLowerCase()));
  return combinations.flatMap((inputs):Requirement[]=>{
    const inside=[...rules].every(([key,[a,b]])=>Number(inputs[key])>=a&&Number(inputs[key])<=b);
    const values={...inputs,[output]:inside?yes:no};
    const same=(other?:Record<string,string>)=>other && Object.entries(values).every(([k,v])=>v===other[k]);
    if(same(scenario.values)||existing.some(r=>r.generate?.from===from&&same(r.generate.values)))return [];
    let i=1;
    while(used.has("boundary-"+i))i++;
    used.add("boundary-"+i);
    return [{id:"boundary-"+i,title:Object.entries(inputs).map(([k,v])=>k+" "+v).join(" · ")+" → "+values[output],
      cases:[],priority:"normal",generate:{from,values}}];
  });
}

export function evidenceIdeas(m:CatalogModule,id:string,options:Variation[],existing:Requirement[]) {
  const scenario=m.scenarios.find(s=>s.id===id);
  const run=scenario?.last;
  if(!run?.ok || !run.revisionMatches || run.trafficTruncated || run.businessIncomplete || run.guard?.length) return [];
  const layers=new Set(run.businessChecks?.filter(c=>c.status==="passed").map(c=>String(c.layer)));
  if(!scenario?.expect?.requests?.length)layers.delete("HTTP");
  if(typeof run.runContext?.sqlite?.after!=="number")layers.delete("SQLite");
  return faultSuggestions(m.file+"#"+id, options.filter(v=>v.layer && layers.has(v.layer)),existing);
}

export function selectMatrix(catalog:CatalogModule[],id:string,base:CatalogModule) {
  const contract=(m:CatalogModule)=>JSON.stringify([m.app,m.version_name,m.block,m.inspect_only,m.local,m.actions,
    m.fresh_install?.apk,m.fresh_install?.version_code,m.fresh_install?.exercise,m.fresh_install?.grant,m.fresh_install?.location,
    m.fresh_install?.required_packages,m.scenarios.find(s=>s.id===id)?.actions,m.scenarios.find(s=>s.id===id)?.values,
    m.scenarios.find(s=>s.id===id)?.expect]);
  const profiles = new Set<string>();
  return [base,...catalog].filter(m=>{
    const profile=m.fresh_install?.avd.toLowerCase();
    if(!profile||profiles.has(profile)||!m.regressions?.includes(id)||contract(m)!==contract(base))return false;
    profiles.add(profile);
    return true;
  });
}

export function defects(history:Sample[]) {
  const records=new Map<string,{key:string;file:string;row:string;layer:string;state:string;failures:number;unstable:boolean;at:number}>();
  const seen=new Map<string, Set<boolean>>();
  for(const batch of campaigns(history).reverse()) {
    if(batch.mode==="probes")continue;
    for(const s of batch.entries) {
      if(s.blocked)continue;
      const key=JSON.stringify([s.scenario,s.row,s.conditions,s.revision]);
      const env=key+s.profile;
      const outcomes=seen.get(env)??new Set<boolean>();
      outcomes.add(s.ok);
      seen.set(env,outcomes);
      const layer=s.failureLayer??"Step";
      const record=records.get(key);
      if(s.ok&&!record)continue;
      if(record && !s.ok && record.layer!==layer) {
        records.set(key+record.layer,{...record,state:record.state==="fixed"?"fixed":"review"});
        records.delete(key);
      }
      const prev=records.get(key);
      records.set(key,{key,file:s.scenario,row:s.row,layer:prev?.layer??layer,
        state:s.ok?"fixed":prev?.state==="fixed"?"reopened":prev?"recurring":"open",
        failures:(prev?.failures??0)+Number(!s.ok),unstable:!!prev?.unstable||outcomes.size>1,at:s.at});
    }
  }
  return [...records.values()].sort((a,b)=>b.at-a.at);
}

export function score(outcomes:{probe:boolean;expected?:string;observed?:string;status:string}[]) {
  const totals={detected:0,missed:0,wrongLayer:0,falseAlarms:0,clean:0,inconclusive:0};
  for(const {probe,expected,observed,status} of outcomes) {
    if(status!=="passed"&&status!=="failed") totals.inconclusive++;
    else if(!probe) totals[status==="passed"?"clean":"falseAlarms"]++;
    else if(status==="passed")totals.missed++;
    else if(!observed)totals.inconclusive++;
    else if(expected && observed!==expected)totals.wrongLayer++;
    else totals.detected++;
  }
  return totals;
}
