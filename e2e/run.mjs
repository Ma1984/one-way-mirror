// Drives the real application window.
// Usage: node e2e/run.mjs <path to the executable>
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn, spawnSync } from "node:child_process";

const [app] = process.argv.slice(2);
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "owm-e2e-"));
const shots = path.resolve("e2e/screenshots");
fs.rmSync(shots, { recursive: true, force: true });
fs.mkdirSync(shots, { recursive: true });

const src = path.join(dir, "Photos"), dst = path.join(dir, "Backup");
fs.mkdirSync(src);
fs.mkdirSync(dst);
const put = (root, rel, data, time = 1.7e9) => {
  const f = path.join(root, rel);
  fs.mkdirSync(path.dirname(f), { recursive: true });
  fs.writeFileSync(f, data);
  fs.utimesSync(f, time, time);
};
for (let i = 0; i < 300; i++) put(src, `2025/Léto ${i % 7}/IMG_${1000 + i}.jpg`, Buffer.alloc(40000 + i * 977, i));
put(src, "video.mp4", Buffer.alloc(400 << 20, 1));
put(src, "a & <b>.txt".replace(/[<>]/g, process.platform === "win32" ? "" : "$&"), "x");
put(src, "notes.txt", "v2");
put(dst, "notes.txt", "version 1", 1.69e9);
put(src, "edited.txt", "old");
put(dst, "edited.txt", "newer", 1.75e9);
for (let i = 0; i < 14; i++) put(dst, `old/scan ${i}.pdf`, Buffer.alloc(200000));

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const env = { ...process.env, OWM_CONFIG_DIR: path.join(dir, "config") };
const win = process.platform === "win32";

// Linux: WebDriver through tauri-driver.
async function webdriver() {
  const child = spawn("tauri-driver", [], { env, stdio: "inherit" });
  const call = async (method, url, body) => {
    const r = await fetch("http://127.0.0.1:4444" + url, { method, body: body && JSON.stringify(body), signal: AbortSignal.timeout(60000) });
    const { value } = await r.json();
    if (value?.error) throw Error(JSON.stringify(value).slice(0, 500));
    return value;
  };
  let id;
  for (let i = 0; !id; i++) {
    await sleep(1000);
    try {
      id = (await call("POST", "/session", { capabilities: { alwaysMatch: { "tauri:options": { application: path.resolve(app) } } } })).sessionId;
    } catch (e) {
      if (i > 8) throw e;
    }
  }
  return {
    run: (script, args) => call("POST", `/session/${id}/execute/sync`, { script, args }),
    png: () => call("GET", `/session/${id}/screenshot`),
    close: async () => {
      await call("DELETE", `/session/${id}`).catch(() => {});
      child.kill();
    },
  };
}

// Windows: the DevTools protocol of WebView2.
async function devtools() {
  const port = 9333;
  const child = spawn(path.resolve(app), [], {
    env: { ...env, OWM_BROWSER_ARGS: `--remote-debugging-port=${port}`, WEBVIEW2_USER_DATA_FOLDER: path.join(dir, "webview") },
    stdio: "inherit",
  });
  let page;
  for (let i = 0; !page; i++) {
    await sleep(1000);
    page = await fetch(`http://127.0.0.1:${port}/json`, { signal: AbortSignal.timeout(3000) })
      .then((r) => r.json()).then((l) => l.find((t) => t.type === "page"), () => null);
    if (!page && i > 30) throw Error("WebView2 does not answer");
  }
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((ok, no) => { socket.onopen = ok; socket.onerror = () => no(Error("cannot connect")); });
  const waiting = new Map();
  let last = 0;
  socket.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    waiting.get(m.id)?.(m);
    waiting.delete(m.id);
  };
  const call = (method, params) => new Promise((ok, no) => {
    const id = ++last;
    const timer = setTimeout(() => no(Error(method + " timed out")), 60000);
    waiting.set(id, (m) => { clearTimeout(timer); m.error ? no(Error(m.error.message)) : ok(m.result); });
    socket.send(JSON.stringify({ id, method, params }));
  });
  return {
    run: async (script, args) => {
      const r = await call("Runtime.evaluate", {
        expression: `(function () { ${script} }).apply(null, ${JSON.stringify(args)})`, returnByValue: true, awaitPromise: true,
      });
      if (r.exceptionDetails) throw Error(JSON.stringify(r.exceptionDetails).slice(0, 500));
      return r.result.value;
    },
    png: async () => (await call("Page.captureScreenshot", { format: "png" })).data,
    close: async () => {
      socket.close();
      spawnSync("taskkill", ["/pid", String(child.pid), "/t", "/f"]);
    },
  };
}

let page;
const js = (script, ...args) => page.run(script, args);
// Results are left in the page and picked up later; both protocols can do that.
async function command(name, args = {}) {
  await js("window.__r = null; window.__TAURI__.core.invoke(arguments[0], arguments[1]).then((ok) => (window.__r = { ok }), (err) => (window.__r = { err }))", name, args);
  for (;; await sleep(20)) {
    const r = await js("return window.__r");
    if (r) return r;
  }
}
const text = () => js("return document.body?.innerText ?? ''");
let n = 0;
async function shot(name) {
  await sleep(300);
  fs.writeFileSync(path.join(shots, `${String(++n).padStart(2, "0")}-${name}.png`), Buffer.from(await page.png(), "base64"));
}
async function until(what, ms = 30000) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(50)) if ((await text()).includes(what)) return;
  throw Error(`"${what}" did not appear:\n${await text()}`);
}
async function click(label) {
  const done = await js("const b = [...document.querySelectorAll('button')].filter((b) => b.innerText.trim() === arguments[0]).pop(); if (!b || b.disabled) return false; b.click(); return true", label);
  if (!done) throw Error(`cannot click "${label}":\n${await text()}`);
}
function check(ok, what) {
  console.log((ok ? "ok    " : "FAIL  ") + what);
  if (!ok) process.exitCode = 1;
}

try {
  page = await (win ? devtools() : webdriver());
  await until("One Way Mirror");
  await click("EN");
  await click("Light");
  await until("One folder, one exact copy");
  await shot("welcome");

  await click("New profile");
  await until("No folder chosen");
  const id = (await command("list_profiles")).ok[0].id;
  check((await command("save_profile", { profile: { id, excludes: ["*"] } })).err?.code === "patternMatchesAll", "a rule matching everything is refused");
  await command("save_profile", { profile: { id, name: "Photos", source: src, target: dst } });
  await js("location.reload()");
  await until("free of");
  await shot("profile");

  await click("Compare");
  await until("Preview of changes");
  await until("IMG_1000.jpg");
  await shot("preview");
  check(await js("return document.querySelector('.foot .primary').disabled"), "synchronizing waits for consent to delete");
  check((await command("synchronize", { id, allowMassDelete: false, deleteFirst: false })).err?.code === "massDeleteNotConfirmed", "the backend insists on consent too");
  check(fs.existsSync(path.join(dst, "old")), "nothing deleted so far");
  await js("const l = document.querySelector('.list'); l.scrollTop = l.scrollHeight");
  let rows = 0;
  for (let i = 0; i < 100 && rows <= 300; i++, await sleep(50)) rows = await js("return document.querySelectorAll('.item').length");
  check(rows > 300, "scrolling loads the rest");

  await click("Back to profile");
  await until("free of");
  await click("Compare");
  await until("I understand that 14 files");
  await js("document.querySelector('.box.delete input').click()");
  await click("Synchronize");
  await until("Compare again", 120000);
  await shot("result");
  check((await text()).includes("The target is an exact copy"), "result: exact copy");
  const list = (d) => fs.readdirSync(d, { recursive: true }).sort().join("\n");
  check(list(src) === list(dst), "both folders hold the same names");
  check(fs.readFileSync(path.join(dst, "edited.txt"), "utf8") === "old", "the source always wins");

  await click("CZ");
  await until("Cíl je přesná kopie");
  await click("Porovnat znovu");
  await until("Už je to stejné");
  await click("Tmavý");
  await click("Zpět na profil");
  await until("volno");
  await shot("czech-dark");

  fs.renameSync(src, src + "2");
  fs.mkdirSync(src);
  await click("Porovnat");
  await until("nic nesmaže");
  await shot("empty-source");
  check(list(src + "2") === list(dst), "an empty source leaves the target alone");
} catch (e) {
  check(false, e.message);
  if (page) await shot("error").catch(() => {});
} finally {
  await page?.close();
  await sleep(1000);
  try {
    fs.rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
  } catch (e) {
    // WebView2 may hold its files a little longer.
    console.log("left behind:", dir, e.code);
  }
}
process.exit();
