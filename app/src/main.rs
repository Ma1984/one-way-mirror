#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use mirror_core::control::Control;
use mirror_core::exec::{self, Options, Summary};
use mirror_core::filter::{Filter, SYSTEM_PATTERNS};
use mirror_core::history::{self, Journal, Line, Record};
use mirror_core::plan::{prepare_with, Action, Item, Plan, Stats, Why};
use mirror_core::power;
use mirror_core::profile::{Compare, LastRun, Profile, Store};
use mirror_core::sums::{self, Sums};
use mirror_core::volume::{self, shown, Binding, Resolved, Volume};
use mirror_core::{Error, Issue};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_dialog::DialogExt;

/// Errors reach the UI as `{ code, … }`, see `mirror_core::Error`.
type Fail = serde_json::Value;

fn fail(e: Error) -> Fail {
    serde_json::to_value(e).unwrap_or_default()
}
fn internal(e: impl ToString) -> Fail {
    json!({ "code": "internal", "text": e.to_string() })
}

mod notice;

struct App {
    /// Everything the program remembers.
    dir: PathBuf,
    store: Store,
    profiles: Mutex<Vec<Profile>>,
    /// Result of the last comparison and the profile it belongs to.
    plan: Mutex<Option<(String, Arc<Plan>)>>,
    /// Set while a comparison or a run is in progress.
    job: Mutex<Option<Arc<Control>>>,
}

impl App {
    fn profile(&self, id: &str) -> Result<Profile, Fail> {
        self.profiles.lock().unwrap().iter().find(|p| p.id == id).cloned().ok_or_else(|| internal("unknown profile"))
    }

    /// Lets a job use the remembered checksums and saves what it has learned, even when it was stopped.
    fn with_sums<T>(dir: &Path, id: &str, work: impl FnOnce(&Sums) -> T) -> T {
        let file = sums::file_name(dir, id);
        let sums = Sums::load(&file);
        let result = work(&sums);
        // Without them the program only knows less next time.
        let _ = sums.save(&file);
        result
    }

    /// Changes the list on disk first, so that the UI never shows something unsaved.
    fn update(&self, change: impl FnOnce(&mut Vec<Profile>)) -> Result<(), Fail> {
        let mut list = self.profiles.lock().unwrap();
        let mut new = list.clone();
        change(&mut new);
        self.store.save(&new).map_err(internal)?;
        *list = new;
        Ok(())
    }
}

#[tauri::command(async)]
fn list_profiles(app: State<App>) -> Vec<Profile> {
    app.profiles.lock().unwrap().clone()
}

#[tauri::command(async)]
fn system_patterns() -> &'static [&'static str] {
    SYSTEM_PATTERNS
}

#[tauri::command(async)]
fn save_profile(app: State<App>, mut profile: Profile) -> Result<Profile, Fail> {
    Filter::new(profile.skip_system, &profile.excludes).map_err(fail)?;
    let old = app.profiles.lock().unwrap().iter().find(|p| p.id == profile.id).cloned();
    if old.is_none() {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        profile.id = format!("{:x}", now.as_nanos());
    }
    let old = old.unwrap_or_default();
    profile.source_disk = if old.source == profile.source { old.source_disk } else { None };
    profile.target_disk = if old.target == profile.target { old.target_disk } else { None };
    // With different folders the next run is a first run again, including its deletion check.
    let same = old.source == profile.source && old.target == profile.target;
    profile.last_run = if same { old.last_run } else { None };
    profile.checked = if same { old.checked } else { None };
    if old.source != profile.source && !old.id.is_empty() {
        let _ = std::fs::remove_file(sums::file_name(&app.dir, &old.id));
    }
    bind(&mut profile);
    let saved = profile.clone();
    app.update(|list| match list.iter_mut().find(|p| p.id == profile.id) {
        Some(p) => *p = profile,
        None => list.push(profile),
    })?;
    Ok(saved)
}

fn bind(p: &mut Profile) {
    if p.source_disk.is_none() && !p.source.is_empty() {
        p.source_disk = Binding::of(Path::new(&p.source));
    }
    if p.target_disk.is_none() && !p.target.is_empty() {
        p.target_disk = Binding::of(Path::new(&p.target));
    }
}

/// The user confirmed that the disk connected now is the right one.
#[tauri::command(async)]
fn accept_disks(app: State<App>, id: String) -> Result<(), Fail> {
    let mut p = app.profile(&id)?;
    (p.source_disk, p.target_disk, p.last_run, p.checked) = (None, None, None, None);
    bind(&mut p);
    app.update(|list| {
        if let Some(old) = list.iter_mut().find(|x| x.id == id) {
            *old = p;
        }
    })
}

#[tauri::command(async)]
fn delete_profile(app: State<App>, id: String) -> Result<(), Fail> {
    app.update(|list| list.retain(|p| p.id != id))?;
    history::forget(&app.dir, &id);
    Ok(())
}

#[tauri::command(async)]
fn pick_folder(handle: AppHandle, start: String) -> Option<String> {
    let mut d = handle.dialog().file();
    if Path::new(&start).is_dir() {
        d = d.set_directory(start);
    }
    if let Some(w) = handle.get_webview_window("main") {
        d = d.set_parent(&w);
    }
    let path = d.blocking_pick_folder()?.into_path().ok()?;
    Some(path.to_string_lossy().into_owned())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FolderStatus {
    /// "none", "ok", "missing", "moved", "wrongDisk" or "notConnected"
    state: &'static str,
    /// Where the folder is now, if the disk is mounted elsewhere than last time.
    path: String,
    volume: Option<Volume>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProfileStatus {
    source: FolderStatus,
    target: FolderStatus,
    /// Small and large files copied at once in automatic mode.
    workers: (usize, usize),
}

fn folder_status(path: &str, disk: Option<&Binding>) -> FolderStatus {
    if path.is_empty() {
        return FolderStatus { state: "none", path: String::new(), volume: None };
    }
    let (mut state, at) = match volume::resolve(Path::new(path), disk) {
        Resolved::Here(p) => ("ok", p),
        Resolved::Moved(p) => ("moved", p),
        Resolved::WrongDisk => ("wrongDisk", path.into()),
        Resolved::NotConnected => ("notConnected", path.into()),
    };
    if matches!(state, "ok" | "moved") && !at.is_dir() {
        state = "missing";
    }
    let volume = if state == "notConnected" { None } else { volume::volume(&at) };
    FolderStatus { state, path: shown(&at), volume }
}

#[tauri::command(async)]
fn profile_status(app: State<App>, id: String) -> Result<ProfileStatus, Fail> {
    let p = app.profile(&id)?;
    let source = folder_status(&p.source, p.source_disk.as_ref());
    let target = folder_status(&p.target, p.target_disk.as_ref());
    let media = |f: &FolderStatus| f.volume.as_ref().map(|v| v.media).unwrap_or_default();
    let workers = volume::workers(media(&source), media(&target));
    Ok(ProfileStatus { source, target, workers })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PlanView {
    source: String,
    target: String,
    stats: Stats,
    issues: Vec<Issue>,
    issue_count: usize,
    mass_delete: bool,
    mass_overwrite: bool,
    /// Files whose source may be damaged.
    suspects: Vec<ItemView>,
    suspect_count: usize,
    first_run: bool,
    free: u64,
    space_needed: u64,
    space_needed_delete_first: u64,
    workers: (usize, usize),
}

/// Longer lists would only slow the UI down.
const MAX_ISSUES: usize = 1000;

/// Runs a long job outside the UI thread and reports its progress.
async fn job<T: Send + 'static>(
    handle: &AppHandle,
    work: impl FnOnce(&Control) -> Result<T, Error> + Send + 'static,
) -> Result<T, Fail> {
    let ctl = Arc::new(Control::default());
    {
        let app = handle.state::<App>();
        let mut slot = app.job.lock().unwrap();
        if slot.is_some() {
            return Err(internal("another job is running"));
        }
        *slot = Some(ctl.clone());
    }
    let done = Arc::new(AtomicBool::new(false));
    let (h, c, d) = (handle.clone(), ctl.clone(), done.clone());
    std::thread::spawn(move || {
        while !d.load(Relaxed) {
            let _ = h.emit("progress", c.progress());
            std::thread::sleep(Duration::from_millis(120));
        }
    });
    let result = tauri::async_runtime::spawn_blocking(move || work(&ctl)).await;
    done.store(true, Relaxed);
    *handle.state::<App>().job.lock().unwrap() = None;
    result.map_err(internal)?.map_err(fail)
}

#[tauri::command]
async fn compare(handle: AppHandle, id: String) -> Result<PlanView, Fail> {
    let p = {
        let app = handle.state::<App>();
        *app.plan.lock().unwrap() = None;
        app.profile(&id)?
    };
    let first_run = p.last_run.is_none();
    let by_content = p.compare == Compare::Content;
    let (dir, owner) = (handle.state::<App>().dir.clone(), id.clone());
    let plan = Arc::new(job(&handle, move |ctl| App::with_sums(&dir, &owner, |sums| prepare_with(&p, sums, ctl))).await?);
    if by_content && plan.items.is_empty() && plan.suspects.is_empty() && plan.issues.is_empty() {
        let _ = handle.state::<App>().update(|list| {
            if let Some(p) = list.iter_mut().find(|p| p.id == id) {
                p.checked = Some(now());
            }
        });
    }
    let view = PlanView {
        source: shown(&plan.source),
        target: shown(&plan.target),
        stats: plan.stats.clone(),
        issues: plan.issues.iter().take(MAX_ISSUES).cloned().collect(),
        issue_count: plan.issues.len(),
        mass_delete: plan.mass_delete,
        mass_overwrite: plan.mass_overwrite,
        suspects: plan.suspects.iter().take(MAX_ISSUES).map(ItemView::of).collect(),
        suspect_count: plan.suspects.len(),
        first_run,
        free: plan.target_volume.free,
        space_needed: plan.space_needed,
        space_needed_delete_first: plan.space_needed_delete_first,
        workers: plan.workers,
    };
    *handle.state::<App>().plan.lock().unwrap() = Some((id, plan));
    Ok(view)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ItemView {
    action: Action,
    why: Why,
    path: String,
    from: Option<String>,
    size: u64,
    old_size: u64,
    /// By how many milliseconds the copy in the target is newer.
    newer: i64,
}

impl ItemView {
    fn of(i: &Item) -> ItemView {
        ItemView {
            action: i.action,
            why: i.why,
            path: i.rel.to_string_lossy().into_owned(),
            from: i.from.as_ref().map(|f| f.to_string_lossy().into_owned()),
            size: i.size,
            old_size: i.old_size,
            newer: i.old_mtime - i.mtime,
        }
    }
}

#[derive(Serialize)]
struct Page<T> {
    total: usize,
    items: Vec<T>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// One page of the preview. `group` is "all", "new", "moved", "changed" or "delete".
#[tauri::command(async)]
fn plan_items(app: State<App>, group: String, search: String, offset: usize, limit: usize) -> Page<ItemView> {
    let Some((_, plan)) = app.plan.lock().unwrap().clone() else { return Page { total: 0, items: vec![] } };
    let needle = search.to_lowercase();
    let hits = plan.items.iter().filter(|i| {
        let g = match i.action {
            Action::Copy | Action::CreateDir => "new",
            Action::Move => "moved",
            Action::Overwrite | Action::Rename => "changed",
            Action::Delete | Action::DeleteDir => "delete",
        };
        (group == "all" || group == g)
            && (needle.is_empty() || i.rel.to_string_lossy().to_lowercase().contains(&needle))
    });
    let mut page = Page { total: 0, items: Vec::new() };
    for i in hits {
        if page.total >= offset && page.items.len() < limit {
            page.items.push(ItemView::of(i));
        }
        page.total += 1;
    }
    page
}

/// What the user agreed to in the preview.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Consent {
    mass_delete: bool,
    mass_overwrite: bool,
    trust_source: bool,
    delete_first: bool,
}

/// Carries out exactly the plan the user has seen.
#[tauri::command]
async fn synchronize(handle: AppHandle, id: String, consent: Consent) -> Result<Summary, Fail> {
    let (p, plan) = {
        let app = handle.state::<App>();
        let plan = app.plan.lock().unwrap().clone();
        match plan {
            Some((owner, plan)) if owner == id => (app.profile(&id)?, plan),
            _ => return Err(internal("compare first")),
        }
    };
    let options = Options {
        allow_mass_delete: consent.mass_delete,
        allow_mass_overwrite: consent.mass_overwrite,
        trust_source: consent.trust_source,
        delete_first: consent.delete_first,
    };
    let (dir, owner) = (handle.state::<App>().dir.clone(), id.clone());
    let mut s = job(&handle, move |ctl| {
        // No room for a history is no reason to skip a backup.
        let journal = Journal::start(&dir, &owner, &plan.source, &plan.target).ok();
        let done = App::with_sums(&dir, &owner, |sums| exec::run_with(&plan, &p, options, sums, journal.as_ref(), ctl));
        match (&done, journal) {
            (Ok(s), Some(j)) => j.finish(s, history::result(s.remaining, &s.issues)),
            (Err(_), Some(j)) => j.discard(),
            _ => {}
        }
        done
    })
    .await?;
    // A refused run changed nothing and keeps its preview; a finished one has used it up.
    *handle.state::<App>().plan.lock().unwrap() = None;
    let (result, at) = (history::result(s.remaining, &s.issues), now());
    let _ = handle.state::<App>().update(|list| {
        if let Some(p) = list.iter_mut().find(|p| p.id == id) {
            // An unfinished first run stays a first run.
            if s.remaining.is_some() || p.last_run.is_some() {
                p.last_run = Some(LastRun { at, result: result.into() });
            }
            if s.all_checked {
                p.checked = Some(at);
            }
        }
    });
    s.issue_count = s.issues.len();
    s.issues.truncate(MAX_ISSUES);
    Ok(s)
}

#[tauri::command(async)]
fn cancel(app: State<App>) {
    if let Some(c) = app.job.lock().unwrap().as_ref() {
        c.cancel();
    }
}

#[tauri::command(async)]
fn pause(app: State<App>, on: bool) {
    if let Some(c) = app.job.lock().unwrap().as_ref() {
        c.set_paused(on);
    }
}

#[tauri::command(async)]
fn list_history(app: State<App>, id: String) -> Vec<Record> {
    history::list(&app.dir, &id)
}

/// One page of what a run did.
#[tauri::command(async)]
fn history_items(app: State<App>, id: String, run: String, search: String, offset: usize, limit: usize) -> Page<Line> {
    let needle = search.to_lowercase();
    let mut lines = history::lines(&app.dir, &id, &run);
    lines.retain(|l| needle.is_empty() || l.path.to_lowercase().contains(&needle));
    Page { total: lines.len(), items: lines.into_iter().skip(offset).take(limit).collect() }
}

/// Saves what a run did as a table. `texts` holds the UI's names of actions and problems.
#[tauri::command(async)]
fn export_history(handle: AppHandle, id: String, run: String, name: String, texts: HashMap<String, String>) -> Result<bool, Fail> {
    let mut d = handle.dialog().file().set_file_name(name).add_filter("CSV", &["csv"]);
    if let Some(w) = handle.get_webview_window("main") {
        d = d.set_parent(&w);
    }
    let Some(to) = d.blocking_save_file().and_then(|f| f.into_path().ok()) else { return Ok(false) };
    let get = |k: String| texts.get(&k).cloned().unwrap_or(k);
    let text = |l: &Line| match (&l.action, &l.issue) {
        (Some(a), _) => get(format!("act_{a}")),
        (None, Some(i)) => {
            let what = get(format!("p_{}", i["problem"].as_str().unwrap_or_default()));
            match i["reason"]["code"].as_str() {
                Some("other") => format!("{what} ({})", i["reason"]["text"].as_str().unwrap_or_default()),
                Some(r) => format!("{what} ({})", get(format!("r_{r}"))),
                None => what,
            }
        }
        _ => String::new(),
    };
    let head = ["col_what", "col_path", "col_from", "col_bytes"].map(|k| get(k.into()));
    let lines = history::lines(&handle.state::<App>().dir, &id, &run);
    history::export(&lines, [&head[0], &head[1], &head[2], &head[3]], text, &to).map_err(internal)?;
    Ok(true)
}

/// Tells the user that a job is over, unless they are looking at the window. Returns whether it did.
#[tauri::command(async)]
fn notify(handle: AppHandle, title: String, text: String) -> Result<bool, Fail> {
    if let Some(w) = handle.get_webview_window("main") {
        // Tests want to see the message in any case.
        if w.is_focused().unwrap_or(false) && std::env::var_os("OWM_CONFIG_DIR").is_none() {
            return Ok(false);
        }
        let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
    }
    notice::show(&title, &text).map(|_| true).map_err(internal)
}

/// Lets the user unplug the disk with the target.
#[tauri::command(async)]
fn eject(app: State<App>, id: String) -> Result<(), Fail> {
    if app.job.lock().unwrap().is_some() {
        return Err(internal("a job is running"));
    }
    let p = app.profile(&id)?;
    let target = folder_status(&p.target, p.target_disk.as_ref());
    if !target.volume.is_some_and(|v| v.external) {
        return Err(internal("not an external disk"));
    }
    power::eject(Path::new(&target.path)).map_err(|e| fail(Error::EjectFailed { reason: (&e).into() }))
}

#[tauri::command(async)]
fn shut_down(app: State<App>) -> Result<(), Fail> {
    if app.job.lock().unwrap().is_some() {
        return Err(internal("a job is running"));
    }
    // Tests must not turn their computer off.
    if std::env::var_os("OWM_CONFIG_DIR").is_some() {
        return std::fs::write(app.dir.join("shutdown"), "").map_err(internal);
    }
    power::shut_down().map_err(internal)
}

#[tauri::command]
fn quit(handle: AppHandle) {
    handle.exit(0);
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // The override keeps automated tests away from real profiles.
            let dir: PathBuf = match std::env::var_os("OWM_CONFIG_DIR") {
                Some(d) => d.into(),
                None => app.path().app_config_dir()?,
            };
            let store = Store::new(&dir);
            // Starting with an empty list would overwrite a damaged file on the first save.
            let profiles = store.load()?;
            app.manage(App { dir, store, profiles: Mutex::new(profiles), plan: Mutex::new(None), job: Mutex::new(None) });
            let config = app.config().app.windows[0].clone();
            let mut window = WebviewWindowBuilder::from_config(app.handle(), &config)?;
            // Automated tests open a debugging port this way; only WebView2 on Windows uses it.
            if let Ok(args) = std::env::var("OWM_BROWSER_ARGS") {
                window = window.additional_browser_args(&args);
            }
            window.build()?;
            Ok(())
        })
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                if w.state::<App>().job.lock().unwrap().is_some() {
                    api.prevent_close();
                    let _ = w.emit("close-requested", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            list_profiles, system_patterns, save_profile, accept_disks, delete_profile, pick_folder, profile_status,
            compare, plan_items, synchronize, cancel, pause, list_history, history_items, export_history, notify,
            eject, shut_down, quit
        ])
        .run(tauri::generate_context!())
        .expect("failed to start");
}
