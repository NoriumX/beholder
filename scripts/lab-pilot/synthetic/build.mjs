import { execFileSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";

const app = join(import.meta.dirname,"app");

export function buildApk(apks, env, candidate = false) {
  const tools = join(env.ANDROID_HOME,"build-tools","36.0.0");
  const platform = join(env.ANDROID_HOME,"platforms","android-36","android.jar");
  const work = mkdtempSync(join(tmpdir(),"beholder-apk-"));
  const output = join(apks,candidate ? "candidate.apk" : "preview.apk");
  const execute = (tool,...args) => execFileSync(tool,args,{cwd:work,env,stdio:"inherit"});
  if (existsSync(output)) throw new Error("The preview APK already exists.");
  try {
    mkdirSync(join(work,"classes"));
    const assets = candidate ? join(work,"assets") : join(app,"assets");
    if (candidate) {
      mkdirSync(assets);
      const script = readFileSync(join(app,"assets","preview.js"),"utf8");
      const altered = script.replace("data.total.toFixed(2)","(data.total + 1).toFixed(2)");
      if (script === altered) throw new Error("Missing candidate price calculation.");
      writeFileSync(join(assets,"preview.js"),altered);
    }
    execute(join(tools,"aapt"),"package","-M",join(app,"AndroidManifest.xml"),"-S",join(app,"res"),
      "-A",assets,"-I",platform,"-J",work,"-F","resources.apk");
    execute("javac","--release","11","-classpath",platform,
      "-d","classes","R.java",join(app,"Preview.java"),join(app,"Session.java"));
    const classes = "classes/dev/example/preview";
    execute(join(tools,"d8"),"--min-api","31","--lib",platform,"--output",work,...readdirSync(join(work,classes)).map(file => join(classes,file)));
    execute("zip","-q","-0","resources.apk","classes.dex");
    execute(join(tools,"zipalign"),"4","resources.apk","aligned.apk");
    const signing = {...env, SIGNING_PASS:randomBytes(24).toString("hex")};
    execFileSync("keytool",["-genkeypair","-keyalg","RSA","-keysize","2048","-dname","CN=Beholder Local Preview",
      "-validity","365","-alias","preview","-keystore","temporary.p12","-storepass:env","SIGNING_PASS"],{cwd:work,env:signing});
    execFileSync(join(tools,"apksigner"),["sign","--ks","temporary.p12","--ks-pass","env:SIGNING_PASS",
      "--v4-signing-enabled","false","--out",output,"aligned.apk"],{cwd:work,env:signing});
    execute(join(tools,"apksigner"),"verify",output);
  } finally {
    rmSync(work,{recursive:true,force:true});
  }
}

export function profiles(env) {
  const abi = process.arch === "arm64" ? "arm64-v8a" : "x86_64";
  const sdk = env.ANDROID_HOME;
  const manager = join(sdk,"cmdline-tools","latest","bin","avdmanager");
  if (!existsSync(join(sdk,"system-images","android-36","default",abi,"system.img"))) {
    throw new Error("Install the Android 36 default image for " + abi + " first.");
  }
  mkdirSync(env.ANDROID_AVD_HOME,{recursive:true,mode:0o700});
  for (const name of ["Preview_A","Preview_B"]) {
    if (existsSync(join(env.ANDROID_AVD_HOME,name + ".ini")) && existsSync(join(env.ANDROID_AVD_HOME,name + ".avd/config.ini"))) continue;
    execFileSync(manager,["create","avd","--name",name,"--package","system-images;android-36;default;" + abi,
      "--device","pixel_5"],{input:"no\n",env,timeout:60000});
  }
}
