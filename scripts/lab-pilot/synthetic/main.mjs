import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdirSync, mkdtempSync, readFileSync } from "node:fs";
import { createServer } from "node:net";
import { homedir } from "node:os";
import { join } from "node:path";
import { buildApk, profiles } from "./build.mjs";
import { prepare, serve } from "./setup.mjs";

const root = join(homedir(),".beholder-synthetic");
const sdk = process.env.ANDROID_HOME || process.env.ANDROID_SDK_ROOT || join(homedir(),"Library/Android/sdk");
const android = join(root,".android");
const binary = join(import.meta.dirname,"../../../target/debug/beholder");
const java = process.env.JAVA_HOME || execFileSync("/usr/libexec/java_home",{encoding:"utf8"}).trim();
const env = {
  HOME:root, CFFIXED_USER_HOME:root, JAVA_HOME:java, PATH:join(java,"bin") + ":" + process.env.PATH, SHELL:"/bin/zsh",
  TMPDIR:process.env.TMPDIR, LANG:"en_US.UTF-8", ANDROID_HOME:sdk, ANDROID_SDK_ROOT:sdk,
  ANDROID_USER_HOME:android, ANDROID_AVD_HOME:join(android,"avd"), ANDROID_EMULATOR_HOME:android,
  BEHOLDER_APP:binary, BEHOLDER_PLAN:join(root,"plan.json")
};

async function availablePort() {
  const server = createServer();
  server.listen(0,"127.0.0.1");
  await once(server,"listening");
  const port = server.address().port;
  await new Promise(resolve => server.close(resolve));
  return port;
}

async function start(mode) {
  const routes = JSON.parse(readFileSync(join(root,"routes.json"),"utf8"));
  const port = Number(new URL(routes.routes[0].target).port);
  if (!port || routes.routes.some(r => r.target !== "http://127.0.0.1:" + port)) throw new Error("Check the synthetic route targets.");
  const fault = mode === "open" ? process.argv[3] ?? "" : mode === "queue" ? "queue" : "";
  if (!["","queue","error","offline","timeout","total","recovery","assets","label"].includes(fault)) throw new Error("Unknown synthetic fault.");
  const stack = await serve(port,fault);
  const adb = join(sdk,"platform-tools","adb");
  const adbPort = String(await availablePort());
  const isolated = {...env,ANDROID_ADB_SERVER_PORT:adbPort,ADB_SERVER_SOCKET:"tcp:127.0.0.1:" + adbPort};
  const closeDriver = () => execFileSync("argent",["server","stop"],{env:isolated,timeout:10000,stdio:["ignore","ignore","inherit"]});
  let started = false;
  try {
    closeDriver();
    execFileSync(adb,["-P",adbPort,"start-server"],{env:{...env,ADB_LOCAL_TRANSPORT_MAX_PORT:"0",ADB_MDNS:"0"},timeout:15000});
    started = true;
    const interactive = mode === "open";
    const out = interactive ? null : mkdtempSync(join(root,"reports-"));
    const args = interactive ? [] : [join(import.meta.dirname,"../regression.mjs"),env.BEHOLDER_PLAN,out];
    console.log(interactive ? "Opening the isolated Lab." : "Synthetic reports in " + out);
    const child = spawn(interactive ? binary : process.execPath,args,{env:isolated,stdio:"inherit"});
    const [code] = await once(child,"exit");
    const evidence = stack.summary();
    console.log("Local evidence",evidence);
    if (!interactive && code === 0 && (mode === "queue" || evidence.sessions !== 4 || evidence.previews !== 4 || evidence.effects !== 0)) {
      throw new Error("The fixture does not corroborate the verdict.");
    }
    process.exitCode = code ?? 1;
  } finally {
    try {
      if (started) closeDriver();
    } finally {
      await stack.close();
      if (started) execFileSync(adb,["kill-server"],{env:isolated,timeout:10000});
    }
  }
}

const mode = process.argv[2];
if (process.platform !== "darwin") throw new Error("This local runner uses the macOS Beholder data directory.");
if (mode === "setup") {
  if (!existsSync(binary)) throw new Error("Build the desktop binary with the custom protocol first.");
  if (!existsSync(root)) {
    mkdirSync(root,{mode:0o700});
    prepare(root,await availablePort());
  } else if (!existsSync(env.BEHOLDER_PLAN) || !existsSync(join(root,"lab/catalog/preview-A.toml"))) {
    throw new Error("The selected folder is not a synthetic Lab.");
  }
  const apks = join(root,"apks");
  if (!existsSync(join(apks,"preview.apk"))) buildApk(apks,env);
  if (!existsSync(join(apks,"candidate.apk")) && existsSync(join(root,"lab","requirements.json"))) buildApk(apks,env,true);
  profiles(env);
  console.log("Synthetic Lab prepared in " + root);
} else if (["run","queue","open"].includes(mode)) {
  await start(mode);
} else {
  throw new Error("Choose setup, run, queue or open.");
}
