import { t, num, size, duration, span, ago, setLang, getLang, texts } from "./i18n.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

/* ---------- small helpers ---------- */

// Builds an element. Text is always inserted as text, so file names cannot inject markup.
function h(tag, props = {}, ...kids) {
  const [name, ...classes] = tag.split(".");
  const el = document.createElement(name || "div");
  if (classes.length) el.className = classes.join(" ");
  for (const [k, v] of Object.entries(props)) {
    if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k in el && k !== "list") el[k] = v;
    else if (v !== false && v != null) el.setAttribute(k, v);
  }
  el.append(...kids.flat().filter((k) => k != null && k !== false));
  return el;
}

const icons = {
  arrow: "M4 12h15M13 6l6 6-6 6",
  check: "M5 13l5 5L20 7",
  alert: "M12 5v9M12 18.5v.5",
};
function icon(name) {
  const ns = "http://www.w3.org/2000/svg";
  const s = document.createElementNS(ns, "svg");
  s.setAttribute("viewBox", "0 0 24 24");
  s.setAttribute("aria-hidden", "true");
  const p = document.createElementNS(ns, "path");
  for (const [k, v] of Object.entries({ d: icons[name], fill: "none", stroke: "currentColor", "stroke-width": 2.4, "stroke-linecap": "round", "stroke-linejoin": "round" })) p.setAttribute(k, v);
  s.append(p);
  return s;
}

const reasonText = (r) => (!r ? "" : r.code === "other" ? r.text : t("r_" + r.code));

function errorText(e) {
  if (!e?.code) return t("e_internal", { text: String(e) });
  const key = "e_" + e.code + (e.side && ["notSelected", "missing", "wrongDisk", "notConnected", "lost"].includes(e.code) ? "_" + e.side : "");
  return t(key, { ...e, reason: reasonText(e.reason), size: size(e.missing ?? 0) });
}

function issueText(i) {
  const why = reasonText(i.reason);
  return (i.side === "target" ? t("inTarget") + ": " : "") + t("p_" + i.problem) + (why ? ` (${why})` : "");
}

function ask(title, text, yes, no, danger) {
  return new Promise((done) => {
    const d = h("dialog", { onclose: () => { d.remove(); done(d.returnValue === "yes"); } },
      h("h2", {}, title), h("p.dim", {}, text),
      h("div.actions", {},
        h("button.btn", { onclick: () => d.close("no") }, no),
        h("button.btn" + (danger ? ".danger" : ""), { onclick: () => d.close("yes") }, yes)));
    document.body.append(d);
    d.showModal();
  });
}

/* ---------- state ---------- */

const state = {
  profiles: [],
  id: null,
  view: "profile", // profile | busy | preview | result | overview | history
  status: null,
  plan: null,
  result: null,
  system: [],
  after: "nothing", // nothing | eject | shutdown: what to do once the running job ends
};
const profile = () => state.profiles.find((p) => p.id === state.id);
const side = document.getElementById("side");
const main = document.getElementById("main");

function setTheme(v) {
  document.documentElement.dataset.theme = v;
  localStorage.theme = v;
}

function render() {
  renderSide();
  ({ profile: renderProfile, busy: renderBusy, preview: renderPreview, result: renderResult, overview: renderOverview, history: renderHistory })[state.view]();
}

function show(view) {
  state.view = view;
  render();
}

/* ---------- sidebar ---------- */

function lastRun(p) {
  if (!p.lastRun) return t("never");
  const key = { ok: "lastOk", issues: "lastIssues" }[p.lastRun.result] ?? "lastIncomplete";
  return t(key, { when: ago(p.lastRun.at) });
}

function segment(options, value, pick, label) {
  return h("div.seg", { role: "group", "aria-label": label },
    options.map(([v, text]) => h("button", { type: "button", "aria-pressed": String(v === value), onclick: () => v !== value && pick(v) }, text)));
}

function renderSide() {
  const busy = state.view === "busy";
  const dark = document.documentElement.dataset.theme === "dark";
  side.replaceChildren(...[
    h("div.brand", {}, "One Way Mirror"),
    state.profiles.length > 0 && h("button.profile.all", { "aria-current": String(state.view === "overview"), disabled: busy, onclick: () => show("overview") }, h("b", {}, t("overview"))),
    h("div.profiles" + (busy ? ".locked" : ""), {},
      state.profiles.map((p) =>
        h("button.profile", { "aria-current": String(p.id === state.id && state.view !== "overview"), disabled: busy, onclick: () => open(p.id) },
          h("b", {}, p.name || t("unnamed")),
          h("small" + (p.lastRun && p.lastRun.result !== "ok" ? ".bad" : ""), {}, lastRun(p)))),
      h("button.btn.quiet.add", { disabled: busy, onclick: create }, "+ " + t("newProfile"))),
    h("div.side-foot", {},
      segment([["en", "EN"], ["cs", "CZ"]], getLang(), (l) => { setLang(l); localStorage.lang = l; render(); }, "Language"),
      segment([[false, t("themeLight")], [true, t("themeDark")]], dark, (d) => { setTheme(d ? "dark" : "light"); renderSide(); }, "Theme"))].filter(Boolean));
}

async function open(id) {
  state.id = id;
  state.status = state.plan = state.result = null;
  localStorage.last = id ?? "";
  show("profile");
  await refreshStatus();
}

async function refreshStatus() {
  const id = state.id;
  if (!id) return;
  const s = await invoke("profile_status", { id }).catch(() => null);
  if (state.id !== id) return;
  const changed = JSON.stringify(s) !== JSON.stringify(state.status);
  state.status = s;
  // Do not pull a field from under the user's hands.
  if (changed && state.view === "profile" && !main.querySelector("input:focus, textarea:focus")) renderProfile();
}

async function create() {
  const p = await invoke("save_profile", { profile: { name: "" } });
  state.profiles.push(p);
  await open(p.id);
  main.querySelector("input.title")?.focus();
}

/* ---------- profile ---------- */

async function save(change) {
  const p = profile();
  const saved = await invoke("save_profile", { profile: { ...p, ...change } });
  state.profiles[state.profiles.findIndex((x) => x.id === saved.id)] = saved;
  return saved;
}

function pane(which) {
  const p = profile();
  const path = p[which];
  const s = state.status?.[which];
  const v = s?.volume;
  const pick = async () => {
    const dir = await invoke("pick_folder", { start: path });
    if (!dir) return;
    await save({ [which]: dir });
    state.status = null;
    render();
    refreshStatus();
  };
  if (!path) {
    return h("section.pane.empty", {},
      h("div.top", {}, h("span", {}, t(which))),
      h("div.where.dim", {}, t("notChosen")),
      h("div", {}, h("button.btn", { onclick: pick }, t("choose"))));
  }
  const note = s && s.state !== "ok" ? t("state_" + s.state + (s.state === "missing" ? "_" + which : "")) : null;
  const bad = s && !(["ok", "moved"].includes(s.state) || (s.state === "missing" && which === "target"));
  return h("section.pane" + (bad ? ".bad" : ""), {},
    h("div.top", {}, h("span", {}, t(which)), h("button.btn.quiet.small", { onclick: pick }, t("change"))),
    h("div.where", {}, s?.path || path),
    note && h("div.note", {}, note),
    s?.state === "wrongDisk" && h("div", {}, h("button.btn.small", {
      onclick: async () => {
        await invoke("accept_disks", { id: p.id });
        state.profiles = await invoke("list_profiles");
        render();
        refreshStatus();
      },
    }, t("useThisDisk"))),
    v && v.total > 0 && h("div.disk", {}, [v.label, t("media_" + v.media), t("freeOf", { free: size(v.free), total: size(v.total) })].filter(Boolean).join(" · ")),
    v && v.total > 0 && h("div.meter", {}, h("i", { style: `width:${(100 * (1 - v.free / v.total)).toFixed(1)}%` })));
}

function renderProfile() {
  const p = profile();
  if (!p) {
    main.replaceChildren(h("div.center.welcome", {},
      h("h1", {}, t("welcomeTitle")), h("p.dim", {}, t("welcomeText")),
      h("button.btn.primary", { onclick: create }, t("newProfile"))));
    return;
  }
  const at = main.querySelector(".scroll")?.scrollTop ?? 0;
  const set = (change) => save(change).then(render);
  const rulesError = h("div.err", { hidden: true, role: "alert" });
  const w = state.status?.workers;
  const both = p.source && p.target && w;

  main.replaceChildren(
    h("div.scroll", {},
      h("div.head", {},
        h("input.title", { type: "text", value: p.name, placeholder: t("unnamed"), "aria-label": t("profileName"), spellcheck: false,
          onchange: (e) => save({ name: e.target.value.trim() }).then(renderSide),
          onkeydown: (e) => e.key === "Enter" && e.target.blur() }),
        h("button.btn.quiet.small", { onclick: () => { state.run = null; show("history"); } }, t("history")),
        h("button.btn.quiet.small", {
          onclick: async () => {
            if (!(await ask(t("deleteProfileQ", { name: p.name || t("unnamed") }), t("deleteProfileText"), t("deleteProfile"), t("cancel"), true))) return;
            await invoke("delete_profile", { id: p.id });
            state.profiles = state.profiles.filter((x) => x.id !== p.id);
            open(state.profiles[0]?.id ?? null);
          },
        }, t("deleteProfile"))),
      h("div.pair", {}, pane("source"), h("div.glass", {}, icon("arrow")), pane("target")),
      p.lastRun && h("p.dim.checked", {}, lastRun(p) + " · " + checkedText(p)),
      h("div.set", {}, h("b", {}, t("compareBy")), h("div", {},
        segment(["sizeTime", "content"].map((v) => [v, t("cmp_" + v)]), p.compare, (v) => set({ compare: v }), t("compareBy")),
        h("p.hint", {}, t("cmp_" + p.compare + "_hint")))),
      h("div.set", {}, h("b", {}, t("verify")), h("div", {},
        segment(["none", "copied", "all"].map((v) => [v, t("ver_" + v)]), p.verify, (v) => set({ verify: v }), t("verify")),
        h("p.hint", {}, t("ver_" + p.verify + "_hint")))),
      h("div.set", {}, h("b", {}, t("skip")), h("div", {},
        h("label.check", {},
          h("input", { type: "checkbox", checked: p.skipSystem, onchange: (e) => set({ skipSystem: e.target.checked }) }),
          h("span", {}, t("skipSystem"))),
        h("p.hint", { title: state.system.join(", ") }, t("skipHint", { list: ["Thumbs.db", "desktop.ini", "$RECYCLE.BIN", ".DS_Store"].join(", ") })),
        h("label.label", { htmlFor: "rules" }, t("ownRules")),
        h("textarea", { id: "rules", value: p.excludes.join("\n"), spellcheck: false,
          onchange: (e) => save({ excludes: e.target.value.split("\n").map((l) => l.trim()).filter(Boolean) })
            .then(() => (rulesError.hidden = true), (err) => { rulesError.textContent = errorText(err); rulesError.hidden = false; }) }),
        rulesError,
        h("p.hint", {}, t("rulesHint")))),
      h("div.set", {}, h("b", {}, t("atOnce")), h("div", {},
        h("div.row", {},
          segment([[true, t("auto")], [false, t("manual")]], p.parallel == null, (auto) => set({ parallel: auto ? null : w?.[0] ?? 1 }), t("atOnce")),
          p.parallel != null && h("input", { type: "number", min: 1, max: 32, value: p.parallel, "aria-label": t("atOnce"),
            onchange: (e) => set({ parallel: Math.min(32, Math.max(1, Math.round(+e.target.value) || 1)) }) })),
        p.parallel == null && h("p.hint", {}, both ? t("autoHint", { n: w[0] }) : t("autoUnknown"))))),
    h("div.foot", {},
      h("p", {}, t("compareNote")),
      h("button.btn.primary", {
        disabled: !p.source || !p.target,
        // A field that is still being edited is saved on blur; an invalid rule stays on screen.
        onclick: () => setTimeout(() => rulesError.hidden && compare(), 60),
      }, t("compare"))));
  main.querySelector(".scroll").scrollTop = at;
}

/* ---------- overview ---------- */

const MONTH = 30 * 86400;
const old = (at) => !at || Date.now() / 1000 - at > MONTH;
const checkedText = (p) => (p.checked ? t("checked", { when: ago(p.checked) }) : t("neverChecked"));

function renderOverview() {
  const place = (p, which, box) => {
    if (!p[which]) return box.replaceChildren(h("span.dim", {}, t("notChosen")));
    const s = state.disks?.[p.id]?.[which];
    const ready = s && (["ok", "moved"].includes(s.state) || (s.state === "missing" && which === "target"));
    box.replaceChildren(
      h("span.path", {}, s?.path || p[which]),
      h("small" + (s && !ready ? ".bad" : ".dim"), {}, !s ? "\u00a0" : ready
        ? [t("connected"), s.volume?.label, s.volume?.total > 0 && t("freeOf", { free: size(s.volume.free), total: size(s.volume.total) })].filter(Boolean).join(" · ")
        : t("state_" + s.state + (s.state === "missing" ? "_" + which : ""))));
  };
  const rows = state.profiles.map((p) => {
    const boxes = { source: h("div.place"), target: h("div.place") };
    const fill = () => { place(p, "source", boxes.source); place(p, "target", boxes.target); };
    fill();
    // One disconnected network disk must not hold up the others.
    invoke("profile_status", { id: p.id }).then((s) => { (state.disks ??= {})[p.id] = s; fill(); }, () => {});
    const bad = !p.lastRun || p.lastRun.result !== "ok" || old(p.lastRun.at);
    return h("button.card", { onclick: () => open(p.id) },
      h("b", {}, p.name || t("unnamed")),
      h("div.times", {},
        h("span" + (bad ? ".bad" : ""), {}, lastRun(p)),
        h("span" + (old(p.checked) ? ".bad" : ""), {}, checkedText(p))),
      boxes.source, icon("arrow"), boxes.target);
  });
  main.replaceChildren(h("div.scroll", {}, h("div.head", {}, h("h1", {}, t("overview"))), h("div.cards", {}, rows)));
}

/* ---------- history ---------- */

async function renderHistory() {
  const p = profile();
  const { id } = p;
  const back = h("button.btn", { onclick: () => open(id) }, t("back"));
  const head = (title, ...rest) => h("div.head", {}, h("div", {}, h("h1", {}, title), ...rest));
  const when = (r) => new Date(r.at * 1000).toLocaleString(getLang(), { dateStyle: "medium", timeStyle: "short" });
  const numbers = (r) => ["copied", "moved", "overwritten", "deleted"].filter((k) => r[k]).map((k) => t("n_" + k) + " " + num(r[k]))
    .concat(r.issueCount ? t("issuesTitle", { n: r.issueCount }) : []).join(" · ") || t("noChanges");
  const result = (r) => h("span.act" + (r.result === "ok" ? ".new" : ".warn"), {}, t("run_" + r.result));

  if (state.run) {
    const r = state.run;
    const search = h("input.search", { type: "search", placeholder: t("searchRun"), "aria-label": t("searchRun") });
    const { list, reload } = pager(search, (offset, limit) => invoke("history_items", { id, run: r.id, search: search.value, offset, limit }), (l) => l.issue
      ? h("div.item", {}, h("span.act.warn", {}, t("problem")), h("span.path", {}, l.path || "/"), h("span.dim.wide", {}, issueText(l.issue)))
      : changeRow(l, ""));
    main.replaceChildren(
      h("div.preview", {},
        h("div.head", {}, h("div", {}, h("h1", {}, when(r)), h("p.dim", {}, `${r.source} → ${r.target}`), h("p.dim", {}, numbers(r))), search),
        list),
      h("div.foot", {}, h("p", {}, result(r)), h("div.actions", {},
        h("button.btn", { onclick: () => { state.run = null; renderHistory(); } }, t("allRuns")),
        h("button.btn.primary", { onclick: () => saveRun(id, r).catch(failed) }, t("saveList")))));
    reload();
    return;
  }
  main.replaceChildren(h("div.scroll", {}, head(t("history"))), h("div.foot", {}, h("p"), back));
  const runs = await invoke("list_history", { id });
  if (state.view !== "history" || state.id !== id || state.run) return;
  main.replaceChildren(
    h("div.scroll", {}, head(t("history"), h("p.dim", {}, p.name || t("unnamed"))),
      runs.length ? h("div.cards", {}, runs.map((r) => h("button.card.run", { onclick: () => { state.run = r; renderHistory(); } },
        h("b", {}, when(r)), result(r), h("span.dim", {}, numbers(r)))))
        : h("div.none", {}, t("noRuns"))),
    h("div.foot", {}, h("p"), back));
}

function saveRun(id, r) {
  const day = new Date(r.at * 1000 - new Date(r.at * 1000).getTimezoneOffset() * 60000).toISOString().slice(0, 16).replace("T", " ").replace(":", "-");
  const name = `${(profile().name || "One Way Mirror").replace(/[\\/:*?"<>|]/g, "_")} ${day}.csv`;
  return invoke("export_history", { id, run: r.id, name, texts: texts(/^(act|p|r|col)_/) });
}

/* ---------- running jobs ---------- */

let job = null; // { sync, seenCopy, rate, last, quitting }

function renderBusy() {
  main.replaceChildren(
    h("div.center", {},
      h("h1", { id: "phase" }, job.sync ? t("ph_prepare") : t("comparing")),
      h("div.percent", { id: "percent" }, "\u00a0"),
      h("div.bar.wait", { id: "bar" }, h("i")),
      h("div.facts", {}, h("span", { id: "left" }), h("span", { id: "right" })),
      h("div.current", { id: "current" }),
      h("p.dim.awake", { id: "awake" }, "\u00a0"),
      job.sync && h("div.row", {}, h("span", {}, t("after")), afterChoice())),
    h("div.foot", {}, h("p", {}, job.sync ? "" : t("compareNote")),
      h("div.actions", {},
        job.sync && h("button.btn", { id: "pause", onclick: () => invoke("pause", { on: !job.paused }) }, t("pause")),
        h("button.btn", { onclick: stop }, job.sync ? t("stop") : t("cancel")))));
  if (job.progress) onProgress(job.progress);
}

function afterChoice() {
  const box = h("div");
  const draw = () => box.replaceChildren(segment(
    ["nothing", state.status?.target?.volume?.external && "eject", "shutdown"].filter(Boolean).map((v) => [v, t("after_" + v)]),
    state.after, (v) => { state.after = v; draw(); }, t("after")));
  draw();
  return box;
}

async function stop() {
  if (job?.sync && !(await ask(t("stopQ"), t("stopText"), t("stop"), t("keepGoing")))) return;
  invoke("cancel");
}

function onProgress(p) {
  if (!job || state.view !== "busy") return;
  job.progress = p;
  job.paused = p.paused;
  // Within a synchronization, reading folders again means the closing check.
  const phase = p.phase === "scan" && job.sync ? "final" : p.phase;
  const $ = (id) => document.getElementById(id);
  $("phase").textContent = p.paused ? t("paused") : t("ph_" + phase);
  if ($("pause")) $("pause").textContent = t(p.paused ? "resume" : "pause");
  $("current").textContent = p.current;
  // Give the system a moment to accept the request.
  job.since ??= performance.now();
  if (p.awake) $("awake").textContent = t("awake");
  else if (performance.now() - job.since > 4000) $("awake").textContent = t("notAwake");

  const known = p.bytesTotal > 0 || p.filesTotal > 0;
  const part = p.bytesTotal > 0 ? p.bytesDone / p.bytesTotal : p.filesTotal > 0 ? p.filesDone / p.filesTotal : 0;
  $("bar").className = "bar" + (known ? "" : " wait");
  $("bar").firstChild.style.width = known ? Math.min(100, part * 100) + "%" : "";
  $("percent").textContent = known ? Math.floor(Math.min(1, part) * 100) + "\u00a0%" : "\u00a0";
  $("left").textContent = known
    ? t("filesOf", { done: num(p.filesDone), total: num(p.filesTotal) }) + (p.bytesTotal ? " · " + t("bytesOf", { done: size(p.bytesDone), total: size(p.bytesTotal) }) : "")
    : p.filesDone ? t("found", { n: p.filesDone }) : "";

  const now = performance.now();
  if (!job.last || job.last.phase !== p.phase || p.paused) {
    job.last = { phase: p.phase, time: now, bytes: p.bytesDone };
    job.rate = null;
    $("right").textContent = "";
  } else if (now - job.last.time > 1000) {
    const r = (p.bytesDone - job.last.bytes) / ((now - job.last.time) / 1000);
    job.rate = job.rate == null ? r : job.rate * 0.8 + r * 0.2;
    job.last = { phase: p.phase, time: now, bytes: p.bytesDone };
    $("right").textContent = p.bytesTotal && job.rate > 0
      ? t("speed", { size: size(job.rate) }) + " · " + t("left", { time: duration((p.bytesTotal - p.bytesDone) / job.rate) }) : "";
  }
}

async function start(sync, command, args) {
  job = { sync };
  show("busy");
  try {
    return await invoke(command, args);
  } finally {
    const quitting = job.quitting;
    job = null;
    if (quitting) invoke("quit");
  }
}

async function compare() {
  state.plan = state.result = state.ejected = null;
  try {
    state.plan = await start(false, "compare", { id: state.id });
    // Finding both sides identical counts as a check of the content.
    state.profiles = await invoke("list_profiles");
    state.tab = "all";
    show("preview");
    notify(t("preview"), t("comparedText"));
  } catch (e) {
    show("profile");
    refreshStatus();
    if (e?.code !== "cancelled") failed(e);
  }
}

function failed(e) {
  const d = h("dialog", { onclose: () => d.remove() }, h("h2", {}, t("failed")), h("p", {}, errorText(e)),
    h("div.actions", {}, h("button.btn", { onclick: () => d.close() }, "OK")));
  document.body.append(d);
  d.showModal();
}

const notify = (title, text) => invoke("notify", { title: `${profile()?.name || "One Way Mirror"}: ${title}`, text }).catch(() => {});

async function synchronize(consent) {
  state.after = "nothing";
  try {
    const r = state.result = await start(true, "synchronize", { id: state.id, consent });
    state.profiles = await invoke("list_profiles");
    show("result");
    const [, title, text] = verdict(r);
    notify(title, text);
    // Not after a run that was stopped or broke off.
    if (r.remaining == null) return;
    if (state.after === "eject") ejectDisk();
    if (state.after === "shutdown") countdown();
  } catch (e) {
    show("profile");
    refreshStatus();
    failed(e);
  }
}

async function ejectDisk() {
  state.ejected = null;
  try {
    await invoke("eject", { id: state.id });
    state.ejected = true;
    notify(t("ejected"), t("ejectedText"));
  } catch (e) {
    failed(e);
  }
  if (state.view === "result") renderResult();
}

function countdown() {
  let left = 60;
  const text = h("p", {}, t("shutdownText", { n: left }));
  const d = h("dialog", { onclose: () => { clearInterval(timer); d.remove(); } }, h("h2", {}, t("shutdownTitle")), text,
    h("div.actions", {}, h("button.btn", { onclick: () => d.close() }, t("cancel")), h("button.btn.primary", { onclick: now }, t("shutdownNow"))));
  const timer = setInterval(() => { text.textContent = t("shutdownText", { n: --left }); if (left <= 0) now(); }, 1000);
  function now() {
    d.close();
    invoke("shut_down").catch(failed);
  }
  document.body.append(d);
  d.showModal();
}

/* ---------- preview ---------- */

function issuesBox(issues, count, open) {
  if (!count) return null;
  const copy = h("button.btn.small", {
    onclick: async (e) => {
      e.preventDefault();
      await navigator.clipboard.writeText(issues.map((i) => i.path + "\t" + issueText(i)).join("\n"));
      copy.textContent = t("copied");
    },
  }, t("copyList"));
  return h("details.issues", { open },
    h("summary", {}, t("issuesTitle", { n: count })),
    h("ul", {},
      issues.map((i) => h("li", {}, i.path || "/", h("div.dim", {}, issueText(i)))),
      count > issues.length && h("li.dim", {}, t("issuesMore", { n: num(issues.length) })),
      h("li", {}, copy)));
}

const group = { copy: "new", createDir: "new", move: "moved", overwrite: "changed", rename: "changed", delete: "delete", deleteDir: "delete" };
const PAGE = 200;

function changeRow(i, why) {
  return h("div.item", {},
    h("span.act." + group[i.action], {}, t("act_" + i.action)),
    h("span.path", {}, i.from ? `${i.from} → ${i.path}` : i.path),
    h("span.dim", {}, why),
    h("span.size.dim", {}, i.action.endsWith("Dir") || i.action === "rename" ? "" : size(i.size)));
}

// A list that loads more rows while scrolling. `load(offset, limit)` returns { total, items }.
function pager(search, load, row) {
  const list = h("div.list", { tabIndex: 0 });
  let timer, loaded = 0, total = 0, loading = false, version = 0;
  async function more() {
    if (loading) return;
    loading = true;
    const v = version;
    const page = await load(loaded, PAGE);
    if (v !== version) return;
    loading = false;
    total = page.total;
    loaded += page.items.length;
    list.append(...page.items.map(row));
    if (!total) list.append(h("div.none", {}, t("noMatch")));
  }
  function reload() {
    version++;
    loading = false;
    loaded = total = 0;
    list.replaceChildren();
    list.scrollTop = 0;
    more();
  }
  list.addEventListener("scroll", () => {
    if (loaded < total && list.scrollTop + list.clientHeight > list.scrollHeight - 600) more();
  });
  search.addEventListener("input", () => { clearTimeout(timer); timer = setTimeout(reload, 200); });
  return { list, reload };
}

function renderPreview() {
  const { plan } = state;
  const s = plan.stats;
  const changes = s.newFiles + s.newDirs + s.movedFiles + s.changedFiles + s.renamed + plan.suspectCount + s.deleteFiles + s.deleteDirs;
  const back = h("button.btn", { onclick: () => open(state.id) }, t("back"));

  if (!changes) {
    main.replaceChildren(
      h("div.scroll", {},
        h("div.verdict", {}, icon("check"), h("div", {}, h("h1", {}, t("inSync")), h("p.dim", {}, t("inSyncText")))),
        issuesBox(plan.issues, plan.issueCount, true)),
      // Running is still useful here: it verifies the content and records the check.
      h("div.foot", {}, h("p", {}, t("unchanged") + ": " + num(s.sameFiles)),
        h("div.actions", {}, back, h("button.btn.primary", { onclick: () => synchronize({}) }, t(profile().verify === "all" ? "verify_now" : "check_now")))));
    return;
  }

  const search = h("input.search", { type: "search", placeholder: t("search"), "aria-label": t("search") });
  const { list, reload } = pager(search, (offset, limit) => invoke("plan_items", { group: state.tab, search: search.value, offset, limit }), (i) => changeRow(i, t("why_" + i.why, { by: span(i.newer) })));

  const tab = (key, n, detail) => h("button.tab." + key + (n || detail ? "" : ".zero"), {
    "aria-pressed": String(state.tab === key),
    onclick: (e) => {
      state.tab = state.tab === key ? "all" : key;
      for (const b of e.currentTarget.parentNode.children) b.setAttribute("aria-pressed", String(b.classList.contains(state.tab)));
      reload();
    },
  }, h("small", {}, t(key)), h("strong", {}, num(n)), h("small", {}, detail || ""));
  const join = (...parts) => parts.filter(Boolean).join(" · ");

  const short = plan.spaceNeeded > plan.free;
  const helps = short && plan.spaceNeededDeleteFirst <= plan.free;
  const consent = plan.massDelete && h("input", { type: "checkbox", onchange: check });
  const overwrite = plan.massOverwrite && h("input", { type: "checkbox", onchange: check });
  const trust = plan.suspectCount > 0 && h("input", { type: "checkbox" });
  const first = helps && h("input", { type: "checkbox", onchange: check });
  const go = h("button.btn.primary", { onclick: () => synchronize({ massDelete: !!consent?.checked, massOverwrite: !!overwrite?.checked, trustSource: !!trust?.checked, deleteFirst: !!first?.checked }) }, t("sync"));
  function check() {
    go.disabled = (consent && !consent.checked) || (overwrite && !overwrite.checked) || (short && !first?.checked);
  }
  check();

  main.replaceChildren(
    h("div.preview", {},
      h("div.head", {}, h("div", {}, h("h1", {}, t("preview")), h("p.dim", {}, `${plan.source} → ${plan.target}`)), search),
      h("div.tabs" + (s.movedFiles ? ".five" : ""), {},
        tab("new", s.newFiles, join(s.newBytes && size(s.newBytes), s.newDirs && t("folders", { n: s.newDirs }))),
        s.movedFiles > 0 && tab("moved", s.movedFiles, size(s.movedBytes)),
        tab("changed", s.changedFiles, join(s.changedBytes && size(s.changedBytes), s.renamed && t("renames", { n: s.renamed }))),
        tab("delete", s.deleteFiles, join(s.deleteBytes && size(s.deleteBytes), s.deleteDirs && t("folders", { n: s.deleteDirs }))),
        h("div.tab.zero", {}, h("small", {}, t("unchanged")), h("strong", {}, num(s.sameFiles)), h("small"))),
      s.targetNewer > 0 && h("div.box", {}, t("targetNewer", { n: s.targetNewer })),
      short && h("div.box", {}, h("b", {}, t("noSpace", { size: size(plan.spaceNeeded - plan.free) })),
        helps && h("p", {}, t("noSpaceDelete")), helps && h("label.check", {}, first, h("span", {}, t("deleteFirst")))),
      plan.suspectCount > 0 && h("div.box.delete", {}, h("p", {}, h("b", {}, t("suspects", { n: plan.suspectCount }))), h("p", {}, t("suspectsText")),
        h("ul.suspects", {}, plan.suspects.map((i) => h("li", {}, i.path, h("span.dim", {}, " · " + t("why_" + i.why)))),
          plan.suspectCount > plan.suspects.length && h("li.dim", {}, t("issuesMore", { n: num(plan.suspects.length) }))),
        h("label.check", {}, trust, h("span", {}, t("trustSource")))),
      plan.massOverwrite && h("div.box.delete", {}, h("p", {}, h("b", {}, t("overwriteMany"))),
        h("label.check", {}, overwrite, h("span", {}, t("consentOverwrite", { n: s.changedFiles, size: size(s.changedBytes) })))),
      plan.massDelete && h("div.box.delete", {}, h("p", {}, h("b", {}, t(plan.firstRun ? "consentFirst" : "consentMany"))),
        h("label.check", {}, consent, h("span", {}, t("consent", { n: s.deleteFiles, size: size(s.deleteBytes) })))),
      issuesBox(plan.issues, plan.issueCount, false),
      changes > plan.suspectCount && list),
    h("div.foot", {}, h("p", {}, t("toCopy", { size: size(s.newBytes + s.changedBytes) })), h("div.actions", {}, back, go)));
  reload();
}

/* ---------- result ---------- */

function verdict(r) {
  let kind = "ok", title = t("res_ok"), text = t("res_ok_text");
  if (r.cancelled) [kind, title, text] = ["incomplete", t("res_cancelled"), t("res_cancelled_text")];
  else if (r.stopped) [kind, title, text] = ["incomplete", t("res_stopped"), errorText(r.stopped)];
  else if (r.remaining > 0) [kind, title, text] = ["issues", t("res_issues"), t("res_diff", { n: r.remaining })];
  else if (r.issueCount) [kind, title, text] = ["issues", t("res_issues"), t("res_issues_text")];
  return [kind, title, text];
}

function renderResult() {
  const r = state.result;
  const [kind, title, text] = verdict(r);
  const canEject = state.status?.target?.volume?.external && !state.ejected;
  const n = (key, value) => h("div", {}, h("strong", {}, value), h("span", {}, t("n_" + key)));
  main.replaceChildren(
    h("div.scroll", {},
      h("div.verdict." + kind, { role: "status" }, icon(kind === "ok" ? "check" : "alert"), h("div", {}, h("h1", {}, title), h("p.dim", {}, text))),
      h("div.numbers", {},
        n("copied", num(r.copied)), r.moved > 0 && n("moved", num(r.moved)), n("overwritten", num(r.overwritten)), n("deleted", num(r.deleted)),
        n("verified", num(r.verified)), n("bytes", size(r.bytes)), n("time", duration(r.seconds))),
      issuesBox(r.issues, r.issueCount, true)),
    h("div.foot", {}, h("p", { role: "status" }, state.ejected ? t("ejectedText") : ""), h("div.actions", {},
      canEject && h("button.btn", { onclick: ejectDisk }, t("after_eject")),
      h("button.btn", { onclick: compare }, t("again")),
      h("button.btn.primary", { onclick: () => open(state.id) }, t("done")))));
}

/* ---------- start ---------- */

setTheme(localStorage.theme ?? "light");
setLang(localStorage.lang ?? (navigator.language.startsWith("cs") ? "cs" : "en"));

listen("progress", (e) => onProgress(e.payload));
listen("close-requested", async () => {
  if (document.querySelector("dialog")) return;
  if (await ask(t("closeQ"), t("closeText"), t("stopClose"), t("keepGoing"), true)) {
    if (!job) return invoke("quit");
    job.quitting = true;
    invoke("cancel");
  }
});
// The disk may have been plugged in while the window was in the background.
window.addEventListener("focus", () => (state.view === "profile" ? refreshStatus() : state.view === "overview" && renderOverview()));

[state.profiles, state.system] = await Promise.all([invoke("list_profiles"), invoke("system_patterns")]);
const wanted = state.profiles.find((p) => p.id === localStorage.last) ?? state.profiles[0];
await open(wanted?.id ?? null);
