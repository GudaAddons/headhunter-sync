//! The sync engine: reads every account's HeadHunter.lua, builds one upload per
//! character (payload.rs), sends it (api.rs) and remembers what was sent (store.rs).
//! Runs when the game writes the file (after it settles), at start, on a timer and on
//! "Sync now"; retries later when the website cannot be reached.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use notify::{RecursiveMode, Watcher};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;

use crate::api::{Api, DownloadOutcome, ScreenshotOutcome, UploadOutcome, User};
use crate::installs::{self, Install};
use crate::payload::{self, Client, Context};
use crate::store::{self, DownloadResult, InstallSettings, Settings, State, SyncResult};
use crate::screenshots::{self, Shot};
use crate::{config, download, i18n, lua};

/// Waits after a change so the game has finished writing the file.
const SETTLE: Duration = Duration::from_secs(5);
/// Waits between tries while the website cannot be reached.
const RETRY_STEPS: [u64; 4] = [30, 120, 600, 1800];
/// Uploads of one character in one sync, each at most `payload::BATCH` records a list: a
/// first sync of a long history goes in parts, and what is left waits for the next sync.
const MAX_BATCHES: usize = 50;

#[derive(Default)]
struct Schedule {
    change_at: Option<Instant>,
    next_interval: Option<Instant>,
    retry_at: Option<Instant>,
    retry_step: usize,
}

pub struct Engine {
    data_dir: PathBuf,
    api: Api,
    settings: Mutex<Settings>,
    state: Mutex<State>,
    schedule: Mutex<Schedule>,
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
    problem: Mutex<Option<String>>,
    running: tokio::sync::Mutex<()>,
    syncing: AtomicBool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub build: &'static str,
    pub api_url: &'static str,
    pub version: &'static str,
    pub user: Option<User>,
    pub syncing: bool,
    pub last_run: Option<i64>,
    /// Seconds until the next timed sync, when the timer is on.
    pub next_run_in: Option<u64>,
    pub problem: Option<String>,
    /// The language in use: "en", "zh_CN", "ko", "ru" or "ja".
    pub language: &'static str,
    pub installs: Vec<InstallStatus>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallStatus {
    pub path: String,
    /// `None` until the addon saved data in this game.
    pub client: Option<Client>,
    pub addon_version: Option<String>,
    /// HeadHunter is installed in this game; without it nothing is synced there.
    pub has_addon: bool,
    pub settings: InstallSettings,
    pub accounts: Vec<AccountStatus>,
    /// The last download of the website's data into this game.
    pub download: Option<DownloadResult>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AccountStatus {
    pub name: String,
    pub characters: Vec<CharacterStatus>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CharacterStatus {
    pub key: String,
    /// "forever|4619"; `None` for an old flat file.
    pub home: Option<String>,
    /// Forever: the home's server and the ruleset the addon detected for it, so two
    /// characters of one name in two worlds can be told apart.
    pub server: Option<i64>,
    pub ruleset: Option<String>,
    pub last_played: bool,
    pub result: Option<SyncResult>,
}

impl Engine {
    pub fn new(data_dir: PathBuf) -> Arc<Self> {
        let settings: Settings = store::load(&data_dir.join("settings.json"));
        i18n::set(i18n::resolve(&settings.language, settings.system_language.as_deref()));
        let state: State = store::load(&data_dir.join("state.json"));
        Arc::new(Self {
            data_dir,
            api: Api::new(),
            settings: Mutex::new(settings),
            state: Mutex::new(state),
            schedule: Mutex::new(Schedule::default()),
            watcher: Mutex::new(None),
            problem: Mutex::new(None),
            running: tokio::sync::Mutex::new(()),
            syncing: AtomicBool::new(false),
        })
    }

    pub fn api(&self) -> &Api {
        &self.api
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    pub fn save_settings(self: &Arc<Self>, settings: Settings) -> Result<(), String> {
        store::save(&self.data_dir.join("settings.json"), &settings).map_err(|e| e.to_string())?;
        i18n::set(i18n::resolve(&settings.language, settings.system_language.as_deref()));
        *self.settings.lock().unwrap() = settings;
        self.plan_interval();
        self.rewatch();
        Ok(())
    }

    /// A folder the player picked: the WoW folder near it (`installs::wow_folder_near`) is kept
    /// in the settings at once. Returns that WoW folder, or the reason none was kept.
    pub fn add_wow_folder(self: &Arc<Self>, picked: &std::path::Path) -> Result<PathBuf, String> {
        let folder = installs::wow_folder_near(picked).ok_or_else(|| i18n::t("No WoW Forever game in this folder."))?;
        let mut settings = self.settings();
        let known = |f: &PathBuf| f.to_string_lossy().trim_end_matches(['\\', '/']).eq_ignore_ascii_case(folder.to_string_lossy().trim_end_matches(['\\', '/']));
        if !settings.wow_folders.iter().any(known) {
            settings.wow_folders.push(folder.clone());
            self.save_settings(settings)?;
        }
        Ok(folder)
    }

    /// The window's system language, for the "auto" setting. True when it changed.
    pub fn set_system_language(&self, language: &str) -> bool {
        let mut settings = self.settings();
        if settings.system_language.as_deref() == Some(language) {
            return false;
        }
        settings.system_language = Some(language.to_string());
        i18n::set(i18n::resolve(&settings.language, settings.system_language.as_deref()));
        let _ = store::save(&self.data_dir.join("settings.json"), &settings);
        *self.settings.lock().unwrap() = settings;
        true
    }

    fn save_state(&self) {
        let state = self.state.lock().unwrap().clone();
        let _ = store::save(&self.data_dir.join("state.json"), &state);
    }

    pub fn signed_in(&self, user: User) {
        let mut settings = self.settings();
        settings.user_name = Some(user.name);
        settings.email = user.email;
        let _ = store::save(&self.data_dir.join("settings.json"), &settings);
        *self.settings.lock().unwrap() = settings;
        *self.problem.lock().unwrap() = None;
    }

    pub fn signed_out(&self) {
        store::clear_token();
        let mut settings = self.settings();
        settings.user_name = None;
        let _ = store::save(&self.data_dir.join("settings.json"), &settings);
        *self.settings.lock().unwrap() = settings;
    }

    fn user(&self) -> Option<User> {
        let settings = self.settings();
        store::token()?;
        Some(User { name: settings.user_name.unwrap_or_default(), email: settings.email })
    }

    pub fn installs(&self) -> Vec<Install> {
        installs::find(&self.settings().wow_folders)
    }

    fn install_settings(&self, install: &Install) -> InstallSettings {
        self.settings().installs.get(&install.path.to_string_lossy().to_string()).cloned().unwrap_or_default()
    }

    // ------------------------------------------------------------------ status

    /// The games shown in the window.
    pub fn status(&self) -> Status {
        let state = self.state.lock().unwrap().clone();
        let installs = self
            .installs()
            .into_iter()
            .map(|install| {
                let path = install.path.to_string_lossy().to_string();
                let accounts = install
                    .accounts
                    .iter()
                    .map(|account| {
                        let (characters, error) = match read_db(&account.saved_file) {
                            Ok(db) => {
                                let context = context(&install, &self.install_settings(&install), Default::default(), Default::default());
                                let homes = payload::homes(&db);
                                let error = homes.iter().find_map(|home| payload::world_keys(&home.db, &context).err()).map(|e| e.to_string());
                                let characters = homes
                                    .iter()
                                    .flat_map(|home| {
                                        payload::characters_in(&home.db).into_iter().map(|(key, last_played)| CharacterStatus {
                                            result: state
                                                .results
                                                .get(&store::state_key(&path, &account.name, home.key.as_deref(), &key))
                                                .cloned(),
                                            home: home.key.clone(),
                                            server: home.server(),
                                            ruleset: home.ruleset(),
                                            key,
                                            last_played: last_played && home.last,
                                        })
                                    })
                                    .collect();
                                (characters, error)
                            }
                            Err(e) => (Vec::new(), Some(e)),
                        };
                        AccountStatus { name: account.name.clone(), characters, error }
                    })
                    .collect();
                InstallStatus {
                    settings: self.install_settings(&install),
                    download: state.downloads.get(&path).cloned(),
                    path,
                    client: install.client,
                    addon_version: install.addon_version.clone(),
                    has_addon: install.has_addon,
                    accounts,
                }
            })
            .collect();
        let next_run_in = self
            .schedule
            .lock()
            .unwrap()
            .next_interval
            .map(|at| at.saturating_duration_since(Instant::now()).as_secs());
        Status {
            build: config::BUILD,
            api_url: config::API_URL,
            version: env!("CARGO_PKG_VERSION"),
            user: self.user(),
            syncing: self.syncing.load(Ordering::SeqCst),
            last_run: state.last_run,
            next_run_in,
            problem: self.problem.lock().unwrap().clone(),
            language: i18n::current(),
            installs,
        }
    }

    // ---------------------------------------------------------------- the run

    /// One sync of every account. Returns false when another run was busy.
    pub async fn sync(self: &Arc<Self>, app: &AppHandle) -> bool {
        let Ok(_guard) = self.running.try_lock() else { return false };
        self.syncing.store(true, Ordering::SeqCst);
        let _ = app.emit("status-changed", ());

        let outcome = self.sync_all(app).await;
        let now = now();
        {
            let mut schedule = self.schedule.lock().unwrap();
            match &outcome {
                Err(Retry(_)) => {
                    let step = schedule.retry_step.min(RETRY_STEPS.len() - 1);
                    schedule.retry_at = Some(Instant::now() + Duration::from_secs(RETRY_STEPS[step]));
                    schedule.retry_step += 1;
                }
                _ => {
                    schedule.retry_at = None;
                    schedule.retry_step = 0;
                }
            }
        }
        *self.problem.lock().unwrap() = outcome.err().map(|Retry(message)| message);
        self.state.lock().unwrap().last_run = Some(now);
        self.save_state();
        self.plan_interval();

        self.syncing.store(false, Ordering::SeqCst);
        let _ = app.emit("status-changed", ());
        true
    }

    async fn sync_all(self: &Arc<Self>, app: &AppHandle) -> Result<(), Retry> {
        let started = now();
        let Some(token) = store::token() else {
            return Err(Retry(i18n::t("Sign in to start syncing.")));
        };
        let mut retry: Option<String> = None;
        let mut gang_actions_sent = false;

        for install in self.installs() {
            let install_settings = self.install_settings(&install);
            if !install_settings.enabled || !install.has_addon {
                continue;
            }
            let path = install.path.to_string_lossy().to_string();
            let mut worlds = std::collections::BTreeSet::new();
            let known_servers = download::known_servers(&install.path);
            for account in &install.accounts {
                let db = match read_db(&account.saved_file) {
                    Ok(db) => db,
                    Err(e) => {
                        retry.get_or_insert(e);
                        continue;
                    }
                };
                let context = context(&install, &install_settings, known_servers.clone(), installs::realm_ids(&account.saved_file));
                let mut stalled: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
                for _ in 0..MAX_BATCHES {
                let sent = self.state.lock().unwrap().sent.clone();
                let mut uploads = Vec::new();
                for home in payload::homes(&db) {
                    worlds.extend(payload::world_keys(&home.db, &context).unwrap_or_default());
                    // An unknown region needs the player (a login or a setting), not a retry;
                    // the account shows why on the status screen.
                    let Ok(built) = payload::build(&home.db, &context, |key| {
                        sent.get(&store::state_key(&path, &account.name, home.key.as_deref(), key)).cloned().unwrap_or_default()
                    }) else {
                        continue;
                    };
                    uploads.extend(built.into_iter().map(|upload| (home.key.clone(), upload)));
                }
                uploads.retain(|(home, upload)| !stalled.contains(&store::state_key(&path, &account.name, home.as_deref(), &upload.key)));
                if uploads.is_empty() {
                    break;
                }

                for (home, upload) in uploads {
                    let key = store::state_key(&path, &account.name, home.as_deref(), &upload.key);
                    let records = upload.payload.deaths.len()
                        + upload.payload.catches.len()
                        + upload.payload.punishments.len()
                        + upload.payload.duels.len()
                        + upload.payload.bounty_events.len();
                    let has_gang_actions = !upload.payload.gang_actions.is_empty();
                    let outcome = self.api.upload(&token, &upload.payload).await;
                    if has_gang_actions && matches!(outcome, UploadOutcome::Sent) {
                        gang_actions_sent = true;
                    }
                    let (name, message, keep) = match &outcome {
                        UploadOutcome::Sent => ("sent", None, true),
                        UploadOutcome::AlreadyThere => ("already_there", None, true),
                        UploadOutcome::Claimed(m) => ("claimed", Some(m.clone()), false),
                        UploadOutcome::Rejected(m) => ("rejected", Some(m.clone()), false),
                        UploadOutcome::SignedOut => ("error", Some(i18n::t("Signed out on the website. Sign in again.")), false),
                        UploadOutcome::Retry(m) => ("retry", Some(m.clone()), false),
                    };
                    {
                        let mut state = self.state.lock().unwrap();
                        if keep {
                            state.sent.insert(key.clone(), upload.sent_after.clone());
                        }
                        let sent_before = if matches!(outcome, UploadOutcome::Sent) {
                            state.results.get(&key).filter(|last| last.outcome == "sent" && last.at >= started).map_or(0, |last| last.records)
                        } else {
                            0
                        };
                        state.results.insert(key.clone(), SyncResult { at: now(), outcome: name.into(), message: message.clone(), records: records + sent_before, screenshots: 0 });
                    }
                    if !matches!(outcome, UploadOutcome::Sent) {
                        stalled.insert(key);
                    }
                    self.save_state();
                    let _ = app.emit("status-changed", ());

                    match outcome {
                        UploadOutcome::SignedOut => {
                            self.signed_out();
                            notify(app, &i18n::t("Signed out"), &i18n::t("HeadHunter Sync was signed out on the website. Sign in again to keep syncing."));
                            return Err(Retry(i18n::t("Signed out on the website. Sign in again.")));
                        }
                        UploadOutcome::Claimed(m) | UploadOutcome::Rejected(m) => {
                            notify(app, &i18n::tr(":name not synced", &[("name", &display_name(&upload.key))]), &m);
                        }
                        UploadOutcome::Retry(m) => {
                            retry.get_or_insert(m);
                        }
                        _ => {}
                    }
                }
                }

                // After the records, so the website knows the deaths and catches they show
                if self.send_screenshots(&token, &install, &path, &account.name, &db, &context, &mut retry).await.is_err() {
                    self.signed_out();
                    notify(app, &i18n::t("Signed out"), &i18n::t("HeadHunter Sync was signed out on the website. Sign in again to keep syncing."));
                    return Err(Retry(i18n::t("Signed out on the website. Sign in again.")));
                }
                let _ = app.emit("status-changed", ());
            }

            if install.addon_version.is_some() && !worlds.is_empty() {
                let worlds: Vec<String> = worlds.into_iter().collect();
                match self.download(&token, &install, &path, &worlds).await {
                    Err(DownloadStop::SignedOut) => {
                        self.signed_out();
                        notify(app, &i18n::t("Signed out"), &i18n::t("HeadHunter Sync was signed out on the website. Sign in again to keep syncing."));
                        return Err(Retry(i18n::t("Signed out on the website. Sign in again.")));
                    }
                    Err(DownloadStop::Retry(m)) => {
                        retry.get_or_insert(m);
                    }
                    Ok(()) => {}
                }
                let _ = app.emit("status-changed", ());
            }
        }
        if gang_actions_sent {
            self.request(GANG_RESULTS_AFTER);
        }
        match retry {
            Some(message) => Err(Retry(message)),
            None => Ok(()),
        }
    }

    /// Uploads the screenshots of one account's homes (screenshots.rs) and moves each
    /// character's screenshot watermark. Err when the website signed the app out.
    #[allow(clippy::too_many_arguments)]
    async fn send_screenshots(
        &self,
        token: &str,
        install: &Install,
        path: &str,
        account: &str,
        db: &serde_json::Value,
        context: &Context,
        retry: &mut Option<String>,
    ) -> Result<(), SignedOut> {
        let dir = screenshots::folder(&install.path);
        for home in payload::homes(db) {
            let state_key = |key: &str| store::state_key(path, account, home.key.as_deref(), key);
            let sent = self.state.lock().unwrap().sent.clone();
            let Ok(shots) = screenshots::pending(&home.db, context, |key| sent.get(&state_key(key)).cloned().unwrap_or_default()) else {
                continue;
            };
            let mut waiting: BTreeMap<String, Vec<i64>> = BTreeMap::new();
            let mut uploaded: BTreeMap<String, usize> = BTreeMap::new();
            for shot in shots {
                let waits = waiting.entry(shot.hunter.clone()).or_default();
                match self.send_screenshot(token, &dir, &shot).await {
                    Handled::Uploaded => *uploaded.entry(shot.hunter.clone()).or_default() += 1,
                    Handled::Done => {}
                    Handled::Waiting(message) => {
                        if let Some(message) = message {
                            retry.get_or_insert(message);
                        }
                        waits.push(shot.t);
                        continue;
                    }
                    Handled::SignedOut => return Err(SignedOut),
                }
                let mut state = self.state.lock().unwrap();
                screenshots::advance(state.sent.entry(state_key(&shot.hunter)).or_default(), [shot.t], waits);
            }
            {
                let mut state = self.state.lock().unwrap();
                for (hunter, count) in uploaded {
                    let result = state.results.entry(state_key(&hunter)).or_insert_with(|| SyncResult {
                        at: now(),
                        outcome: "sent".into(),
                        message: None,
                        records: 0,
                        screenshots: 0,
                    });
                    result.screenshots = count;
                }
            }
            self.save_state();
        }
        Ok(())
    }

    async fn send_screenshot(&self, token: &str, dir: &std::path::Path, shot: &Shot) -> Handled {
        if now() - shot.t > screenshots::MAX_AGE_SECONDS {
            return Handled::Done;
        }
        let uploaded = self.state.lock().unwrap().uploaded_screenshots.clone();
        // The game may not have written it yet: try next time
        let Some(file) = screenshots::find(dir, &shot.file, &uploaded) else {
            return Handled::Waiting(None);
        };
        let source = file.clone();
        let Ok(Ok(picture)) = tauri::async_runtime::spawn_blocking(move || screenshots::to_webp(&source)).await else {
            return Handled::Waiting(None);
        };
        match self.api.upload_screenshot(token, screenshots::fields(shot), screenshots::upload_name(shot), picture).await {
            ScreenshotOutcome::Saved => {
                let uploaded = {
                    let mut state = self.state.lock().unwrap();
                    screenshots::remember(&mut state.uploaded_screenshots, &file);
                    state.uploaded_screenshots.clone()
                };
                self.save_state();
                screenshots::delete_uploaded(&file, &uploaded, self.settings().delete_screenshots);
                Handled::Uploaded
            }
            // The website will never take it; the file stays for the player
            ScreenshotOutcome::Refused(_) => Handled::Done,
            ScreenshotOutcome::SignedOut => Handled::SignedOut,
            ScreenshotOutcome::Retry(message) => Handled::Waiting(Some(message)),
        }
    }

    /// Fetches the website's data for these worlds and writes it into the game
    /// (download.rs). The ETag is only sent while the data file is still there.
    async fn download(&self, token: &str, install: &Install, path: &str, worlds: &[String]) -> Result<(), DownloadStop> {
        let previous = self.state.lock().unwrap().downloads.get(path).cloned();
        let etag = previous.as_ref().and_then(|p| p.etag.clone()).filter(|_| download::written(&install.path));
        let mut result = DownloadResult {
            at: now(),
            outcome: "unchanged".into(),
            message: None,
            written_at: previous.as_ref().and_then(|p| p.written_at),
            wanted: previous.as_ref().map_or(0, |p| p.wanted),
            etag: etag.clone(),
        };
        let stop = match self.api.download(token, worlds, etag.as_deref()).await {
            DownloadOutcome::Fresh(data, etag) => {
                match download::write(&install.path, &data) {
                    Ok(changed) => {
                        result.outcome = if changed { "updated" } else { "unchanged" }.into();
                        if changed || result.written_at.is_none() {
                            result.written_at = Some(now());
                        }
                        result.wanted = download::wanted_count(&data);
                        result.etag = etag;
                    }
                    Err(e) => {
                        result.outcome = "error".into();
                        result.message = Some(e);
                        result.etag = None;
                    }
                }
                None
            }
            DownloadOutcome::Unchanged => None,
            DownloadOutcome::SignedOut => {
                result.outcome = "error".into();
                result.message = Some(i18n::t("Signed out on the website. Sign in again."));
                Some(DownloadStop::SignedOut)
            }
            DownloadOutcome::Retry(m) => {
                result.outcome = "retry".into();
                result.message = Some(m.clone());
                Some(DownloadStop::Retry(m))
            }
        };
        self.state.lock().unwrap().downloads.insert(path.to_string(), result);
        self.save_state();
        stop.map_or(Ok(()), Err)
    }

    // --------------------------------------------------------------- schedule

    pub fn plan_interval(&self) {
        let minutes = self.settings().interval_minutes;
        self.schedule.lock().unwrap().next_interval =
            (minutes > 0).then(|| Instant::now() + Duration::from_secs(u64::from(minutes) * 60));
    }

    /// Syncs soon: at start, after a change or when asked.
    pub fn request(&self, after: Duration) {
        let at = Instant::now() + after;
        let mut schedule = self.schedule.lock().unwrap();
        schedule.change_at = Some(schedule.change_at.map_or(at, |current| current.max(at)));
    }

    /// Checks every two seconds whether a sync is due.
    pub fn start_scheduler(self: &Arc<Self>, app: AppHandle) {
        if self.settings().sync_on_start {
            self.request(Duration::from_secs(3));
        }
        self.plan_interval();
        let engine = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                let due = {
                    let mut schedule = engine.schedule.lock().unwrap();
                    let now = Instant::now();
                    let due = [schedule.change_at, schedule.next_interval, schedule.retry_at]
                        .iter()
                        .any(|at| at.is_some_and(|at| at <= now));
                    if due {
                        schedule.change_at = None;
                        schedule.retry_at = None;
                    }
                    due
                };
                if due {
                    engine.sync(&app).await;
                }
            }
        });
    }

    /// Watches each account's SavedVariables folder (the game replaces the file).
    pub fn rewatch(self: &Arc<Self>) {
        let mut slot = self.watcher.lock().unwrap();
        *slot = None;
        if !self.settings().sync_on_change {
            return;
        }
        let engine = Arc::downgrade(self);
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let Ok(event) = event else { return };
            let ours = event
                .paths
                .iter()
                .any(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("HeadHunter.lua")));
            if ours && !event.kind.is_access() {
                if let Some(engine) = engine.upgrade() {
                    engine.request(SETTLE);
                }
            }
        });
        let Ok(mut watcher) = watcher else { return };
        for install in self.installs() {
            for account in install.accounts {
                if let Some(dir) = account.saved_file.parent() {
                    let _ = watcher.watch(dir, RecursiveMode::NonRecursive);
                }
            }
        }
        *slot = Some(watcher);
    }
}

struct Retry(String);

struct SignedOut;

/// What became of one screenshot in this sync.
enum Handled {
    Uploaded,
    /// Refused by the website or too old: never tried again.
    Done,
    /// No file yet, or the website could not take it now (the message says why).
    Waiting(Option<String>),
    SignedOut,
}

enum DownloadStop {
    SignedOut,
    Retry(String),
}

/// What the saved file cannot say: the region comes from the setting, else from the
/// game (`SET portal`, else its Battle.net branch); the addon's saved region still wins.
/// The install's world goes only with Forever characters whose ruleset the addon did not
/// detect; the realm IDs come from the account's `character-list-order.txt`.
fn context(install: &Install, settings: &InstallSettings, known_servers: BTreeMap<i64, String>, realm_ids: BTreeMap<i64, i64>) -> Context {
    Context {
        client: install.client,
        region: settings.region.clone().or_else(|| install.game_region.clone()),
        world: settings.world.clone(),
        known_servers,
        realm_ids,
        addon_version: install.addon_version.clone().unwrap_or_else(|| "unknown".into()),
    }
}

fn read_db(path: &std::path::Path) -> Result<serde_json::Value, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| i18n::tr("Cannot read :path: :error", &[("path", &path.display().to_string()), ("error", &e.to_string())]))?;
    lua::read_variable(&text, "HeadHunter_DB").map_err(|e| format!("{}: {e}", path.display()))
}

/// "Name-Realm" shows as "Name".
fn display_name(key: &str) -> String {
    key.split('-').next().unwrap_or(key).to_string()
}

fn notify(app: &AppHandle, title: &str, body: &str) {
    let _ = app.notification().builder().title(title).body(body).show();
}

/// The website imports an upload from its queue a moment after taking it, so the download
/// right after an upload still has the gang actions waiting (APP-026): one more sync this
/// long after brings what came of them.
pub const GANG_RESULTS_AFTER: Duration = Duration::from_secs(15);

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or_default()
}

/// The name this PC signs in with (one token per device on the website).
pub fn device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .map(|name| format!("HeadHunter Sync on {name}"))
        .unwrap_or_else(|_| "HeadHunter Sync".into())
}
