//! What the app keeps on disk: settings (settings.json), what was sent and the last
//! result per character (state.json), both in the app's data folder, and the sign-in
//! token in the system credential store (Windows Credential Manager).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::config;
use crate::payload::Sent;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// WoW folders the player picked, next to the ones found automatically.
    pub wow_folders: Vec<PathBuf>,
    /// Per install folder (e.g. `...\_classic_forever_`): what the saved data cannot say.
    pub installs: BTreeMap<String, InstallSettings>,
    /// Upload a few seconds after the game writes HeadHunter.lua.
    pub sync_on_change: bool,
    pub sync_on_start: bool,
    /// 0 = off.
    pub interval_minutes: u32,
    pub start_with_system: bool,
    /// Deletes a screenshot HeadHunter took once the website has it.
    pub delete_screenshots: bool,
    /// "auto" (the system's), "en", "zh_CN", "ko", "ru" or "ja".
    pub language: String,
    /// The system language the window last reported, for "auto" before the window loads.
    pub system_language: Option<String>,
    /// Shown on the status screen; the token itself is in the credential store.
    pub user_name: Option<String>,
    pub email: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            wow_folders: Vec::new(),
            installs: BTreeMap::new(),
            sync_on_change: true,
            sync_on_start: true,
            interval_minutes: 60,
            start_with_system: true,
            delete_screenshots: true,
            language: crate::i18n::AUTO.into(),
            system_language: None,
            user_name: None,
            email: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(from = "StoredInstallSettings")]
pub struct InstallSettings {
    pub enabled: bool,
    /// Used until the addon saves its region (addon 0.1.3+ does).
    pub region: Option<String>,
    /// Forever only: pvp, pve, roleplay, rppvp or hardcore, for the characters whose ruleset
    /// the addon cannot tell (addons before HH-177); None ("From the game", the default):
    /// the website's own type for the server is sent back, which is no vote.
    pub world: Option<String>,
}

impl Default for InstallSettings {
    fn default() -> Self {
        Self { enabled: true, region: None, world: None }
    }
}

/// The install settings as stored; before 1.0.9 the world was `realm_type`, "pvp" unless
/// the player chose another, so a stored "pvp" becomes "From the game" and any other stays.
#[derive(Deserialize, Default)]
#[serde(default)]
struct StoredInstallSettings {
    enabled: Option<bool>,
    region: Option<String>,
    world: Option<String>,
    realm_type: Option<String>,
}

impl From<StoredInstallSettings> for InstallSettings {
    fn from(stored: StoredInstallSettings) -> Self {
        Self {
            enabled: stored.enabled.unwrap_or(true),
            region: stored.region,
            world: stored.world.or(stored.realm_type.filter(|realm_type| realm_type != "pvp")),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// "install|account|home|character" ("install|account|character" for an old flat file) -> what was sent.
    pub sent: BTreeMap<String, Sent>,
    /// Same key -> the last result.
    pub results: BTreeMap<String, SyncResult>,
    pub last_run: Option<i64>,
    /// Install folder -> the last download of the website's data into the game.
    pub downloads: BTreeMap<String, DownloadResult>,
    /// The screenshot files uploaded last (full paths, newest last), so none is sent or
    /// deleted twice.
    pub uploaded_screenshots: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DownloadResult {
    pub at: i64,
    /// updated, unchanged, retry, error
    pub outcome: String,
    pub message: Option<String>,
    /// When the data in the game was last written.
    pub written_at: Option<i64>,
    pub wanted: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SyncResult {
    pub at: i64,
    /// sent, already_there, nothing_new, claimed, rejected, retry, error
    pub outcome: String,
    pub message: Option<String>,
    pub records: usize,
    /// Screenshots uploaded in the last sync.
    #[serde(default)]
    pub screenshots: usize,
}

/// An old flat file has no home, so its key stays as before and its state is kept.
pub fn state_key(install: &str, account: &str, home: Option<&str>, character: &str) -> String {
    match home {
        Some(home) => format!("{install}|{account}|{home}|{character}"),
        None => format!("{install}|{account}|{character}"),
    }
}

pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
    fs::rename(tmp, path)
}

fn token_entry() -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(config::keyring_service(), "sync-token")
}

pub fn token() -> Option<String> {
    token_entry().ok()?.get_password().ok()
}

pub fn set_token(token: &str) -> Result<(), String> {
    token_entry().and_then(|e| e.set_password(token)).map_err(|e| e.to_string())
}

pub fn clear_token() {
    if let Ok(entry) = token_entry() {
        let _ = entry.delete_credential();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_default_and_survive_a_round_trip() {
        let dir = std::env::temp_dir().join(format!("hh-sync-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        let missing: Settings = load(&path);
        assert_eq!(missing, Settings::default());
        assert!(missing.sync_on_change && missing.sync_on_start && missing.interval_minutes == 60);

        let mut settings = Settings::default();
        settings.interval_minutes = 15;
        settings.installs.insert("G:/WoW/_classic_forever_".into(), InstallSettings { world: Some("hardcore".into()), ..Default::default() });
        save(&path, &settings).unwrap();
        assert_eq!(load::<Settings>(&path), settings);

        std::fs::write(&path, "{ \"interval_minutes\": 30 }").unwrap();
        let partial: Settings = load(&path);
        assert_eq!(partial.interval_minutes, 30);
        assert!(partial.sync_on_change, "missing fields take their defaults");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_old_pvp_world_becomes_from_the_game_and_another_stays() {
        let old: Settings = serde_json::from_str(r#"{ "installs": {
            "a": { "enabled": true, "region": "eu", "realm_type": "pvp" },
            "b": { "enabled": false, "region": null, "realm_type": "roleplay" },
            "c": { "enabled": true, "region": null, "world": "pvp" }
        } }"#).unwrap();
        assert_eq!(old.installs["a"], InstallSettings { enabled: true, region: Some("eu".into()), world: None });
        assert_eq!(old.installs["b"], InstallSettings { enabled: false, region: None, world: Some("roleplay".into()) });
        assert_eq!(old.installs["c"].world.as_deref(), Some("pvp"), "a PvP chosen from 1.0.9 on stays");
    }

    #[test]
    fn state_keys_keep_the_old_form_without_a_home() {
        assert_eq!(state_key("G:/WoW/_classic_", "ACC1", None, "Tessa-Firemaw"), "G:/WoW/_classic_|ACC1|Tessa-Firemaw");
        assert_eq!(
            state_key("G:/WoW/_classic_forever_", "ACC1", Some("forever|4619"), "Grim Pvp"),
            "G:/WoW/_classic_forever_|ACC1|forever|4619|Grim Pvp"
        );
    }
}
