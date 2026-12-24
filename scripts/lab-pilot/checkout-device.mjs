import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";

const pkg = "dev.beholder.probe";
const guest = "tcp:18792";
const readDraft = `import json, sqlite3, sys
db = sqlite3.connect(":memory:")
db.deserialize(sys.stdin.buffer.read())
rows = db.execute("select item, price from draft where scope=?", (sys.argv[1],)).fetchall()
print(json.dumps({"draft.rows":len(rows), "draft.item":rows[0][0] if rows else "", "draft.price":rows[0][1] if rows else 0}))`;

async function command(file, args, input, binary = false) {
  const task = promisify(execFile)(file, args, { encoding: "buffer", maxBuffer: 8 << 20, timeout: 45000 });
  task.child.stdin.end(input);
  try {
    const { stdout } = await task;
    return binary ? stdout : stdout.toString().trim();
  } catch (e) {
    if (file === process.env.BEHOLDER_ENGINE && e.code === 1) return e.stdout.toString().trim();
    throw new Error(`${file} failed (${e.code ?? e.signal})\n${e.stdout ?? ""}${e.stderr ?? ""}`);
  }
}

export async function engine(args, value, execute = command) {
  const out = await execute(process.env.BEHOLDER_ENGINE, args, JSON.stringify(value));
  return out.split("\n").map((s) => JSON.parse(s));
}

export function targets(config, env, inventory) {
  assert(env.ARGENT_HOME_DIR && env.BEHOLDER_ENGINE, "Use a dedicated Argent home and local engine.");
  for (const digest of [config.build, config.helper, config.bundle]) assert.match(digest, /^[a-f0-9]{64}$/);
  return privateFleet(config, env, inventory, 4);
}

export function privateFleet({ devices, transports, port }, env, inventory, count) {
  assert(Number.isInteger(port) && port >= 1024 && port <= 65535 && port !== 5037);
  assert.equal(env.ADB_SERVER_SOCKET, `tcp:127.0.0.1:${port}`);
  assert.equal(env.ANDROID_ADB_SERVER_PORT, String(port));
  const serials = Object.keys(devices);
  assert.equal(serials.length, count);
  assert.equal(new Set(Object.values(devices)).size, count);
  assert.equal(new Set(serials.map((s) => transports[s])).size, count);
  for (const s of serials) {
    assert.match(s, /^emulator-[1-9]\d{3,4}$/);
    assert.match(devices[s], /^[\w.-]+$/);
    assert.match(transports[s], /^[1-9]\d*$/);
  }
  if (inventory !== undefined) {
    const lines = inventory.trim().split(/\r?\n/);
    assert.equal(lines.shift(), "List of devices attached");
    const entries = lines.map((line) => {
      const match = /^(emulator-\d+)\s+device\s+.*\btransport_id:(\d+)$/.exec(line.trim());
      assert(match, "Unexpected or unavailable device.");
      return [match[1], match[2]];
    });
    assert.equal(entries.length, count);
    assert.deepEqual(Object.fromEntries(entries), transports, "Private ADB inventory changed.");
  }
  return serials;
}

export function device(config, serial, run = command) {
  assert(targets(config, process.env).includes(serial));
  const adb = (...args) => run("adb", ["-t", config.transports[serial], ...args]);
  const shell = (...args) => adb("shell", ...args);
  const bytes = (...args) => run("adb", ["-t", config.transports[serial], "exec-out", ...args], null, true);

  async function identity(ownOnly = false) {
    if (ownOnly) assert.equal(await adb("get-serialno"), serial, "Transport changed.");
    else targets(config, process.env, await run("adb", ["devices", "-l"]));
    const name = await run("adb", ["-s", serial, "emu", "avd", "name"]);
    assert.deepEqual(name.split(/\r?\n/), [config.devices[serial], "OK"], "AVD changed.");
  }
  async function verify(ownOnly = false) {
    await identity(ownOnly);
    for (const [app, digest] of [[pkg, config.build], ["com.argent.androiddevtools", config.helper]]) {
      const path = await shell("pm", "path", app);
      assert.match(path, /^package:\/data\/app\/[\w.=/~+-]+\/base\.apk$/, "Preinstall both approved APKs.");
      assert.equal((await shell("sha256sum", path.slice(8))).split(/\s+/)[0], digest, "Unexpected APK.");
    }
  }
  async function mapping() {
    return (await adb("reverse", "--list")).split("\n").map((row) => row.trim().split(/\s+/))
      .filter((row) => row.at(-2) === guest).map((row) => row.at(-1));
  }
  const screenMappings = async () => (await adb("reverse", "--list")).split("\n")
    .filter((line) => /\blocalabstract:screen-sharing-agent-\d+\s+tcp:\d+/.test(line));
  let driver;
  async function trackDriver(action) {
    try {
      return await action();
    } finally {
      if (driver === null) {
        const active = await screenMappings();
        if (active.length === 1) driver = active[0];
      }
    }
  }
  async function stopDriver() {
    if (!driver) return;
    const current = await screenMappings();
    if (!current.length) return;
    assert.deepEqual(current, [driver], "The screen capture changed owners.");
    await run("argent", ["run", "stop-all-simulator-servers", "--devices", serial, "--json"]);
    for (let i = 0; i < 50; i++) {
      if (!(await screenMappings()).includes(driver)) return;
      await delay(100);
    }
    throw new Error("The device screen capture did not close.");
  }
  async function foreground() {
    const windows = await shell("dumpsys", "window", "displays");
    assert(windows.split("\n").some((line) => line.includes("mCurrentFocus=") && line.includes(pkg + "/")), "Unexpected foreground.");
    const token = (await shell("run-as", pkg, "cat", "files/beholder-bundle-v1")).split(" ");
    const pid = await shell("pidof", pkg);
    assert.match(pid, /^\d+$/);
    const stat = await shell("cat", `/proc/${pid}/stat`);
    assert.deepEqual(token, [pid, stat.slice(stat.lastIndexOf(")") + 2).split(" ")[19], config.bundle], "Active bundle changed.");
  }
  async function context() {
    const locale = await shell("getprop", "ro.product.locale");
    const layout = await shell("wm", "size") + " / " + await shell("wm", "density");
    assert(locale && layout.includes("Physical size:") && layout.includes("Physical density:"), "Unknown display or locale.");
    return { build: config.build, bundle: config.bundle, helper: config.helper, locale, layout };
  }
  return {
    verify,
    context,
    async bind(port, managed = false) {
      await identity();
      if (managed && !(await screenMappings()).length) driver = null;
      await adb("reverse", "--no-rebind", guest, "tcp:" + port);
    },
    async unbind(port) {
      await identity(true);
      try {
        assert.deepEqual(await mapping(), ["tcp:" + port], "Refusing to remove a different mapping.");
        await adb("reverse", "--remove", guest);
      } finally {
        await stopDriver();
      }
    },
    async launch(service) {
      await verify(true);
      assert.deepEqual(await mapping(), ["tcp:" + service.port]);
      const result = await shell("am", "start", "-S", "-W", "-n", pkg + "/.MainActivity");
      assert(result.includes("Status: ok"), result);
      for (let i = 0; !service.state().ready && i < 100; i++) await delay(100);
      assert(service.state().ready, "No session established.");
      await delay(400);
      return context();
    },
    async observe(scope) {
      await foreground();
      const { description } = JSON.parse(await trackDriver(() => run("argent", ["run", "describe", "--udid", serial, "--json"])));
      const screens = [...description.matchAll(/StaticText "([^"]+)" id="status"/g)];
      const controls = [...description.matchAll(/ViewGroup "[^"]+" id="([a-z]+)" \[clickable\]/g)];
      assert(screens.length === 1 && controls.length <= 1, "Ambiguous screen.");
      const db = await bytes("run-as", pkg, "cat", "databases/probe.db");
      const draft = JSON.parse(await run("python3", ["-I", "-c", readDraft, scope], db));
      return { screen: screens[0][1], next: controls[0]?.[1] ?? "", ...draft };
    },
    async tap(port, plan, check) {
      await verify(true);
      await foreground();
      assert.deepEqual(await mapping(), ["tcp:" + port]);
      check?.();
      const started = Math.floor(performance.now());
      const output = await trackDriver(() => engine(["live", "-", "--serial", serial, "--app", pkg], plan, run));
      return { started, output };
    },
    async frame() {
      await foreground();
      return bytes("screencap", "-p");
    },
  };
}
