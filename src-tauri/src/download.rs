//! The way back into the game: the website's WANTED and Duels lists and the player's
//! own records (api.rs `download`) written as a small addon next to HeadHunter,
//! `Interface\AddOns\HeadHunter_Data\` (a .toc and Data.lua). The game loads it at
//! login as addon code, so it works on WoW Forever too, where saved variables are not
//! loaded back. HeadHunter lists it as an optional dependency and reads
//! `HeadHunter_SiteData`; the data keeps the website's names, the addon maps them.
//! Gangs (WEB-118) come as they are: `worlds.<key>.gangs` for WoW Forever worlds and
//! each character's `gang_results`, what came of its gang actions.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::installs;
use crate::{i18n, lua, payload};

pub const FOLDER: &str = "HeadHunter_Data";
pub const VARIABLE: &str = "HeadHunter_SiteData";
pub const DATA_FILE: &str = "Data.lua";
/// The answer's map of Forever server numbers to realm types.
pub const FOREVER_SERVERS: &str = "forever_servers";
/// Used when HeadHunter's own .toc cannot be read.
const FALLBACK_INTERFACE: &str = "11509, 16001";

/// `Interface\AddOns\HeadHunter_Data` of a game folder with HeadHunter installed.
pub fn data_dir(game: &Path) -> Option<PathBuf> {
    installs::addons_dir(game).map(|dir| dir.join(FOLDER))
}

/// Whether the data file is still there (the player may have deleted the folder).
pub fn written(game: &Path) -> bool {
    data_dir(game).is_some_and(|dir| dir.join(DATA_FILE).is_file())
}

pub fn toc(interface: &str, version: &str) -> String {
    format!(
        "## Interface: {interface}\n\
         ## Title: HeadHunter Data\n\
         ## Notes: The HeadHunter website's WANTED and Duels lists and your own records, written by HeadHunter Sync.\n\
         ## Author: Vati\n\
         ## Version: {version}\n\
         {DATA_FILE}\n"
    )
}

pub fn data_file(data: &Value) -> String {
    format!(
        "-- Written by HeadHunter Sync; the next sync replaces it.\n{}",
        lua::write_variable(VARIABLE, data)
    )
}

/// Writes the addon; returns false when the files already held this data.
pub fn write(game: &Path, data: &Value) -> Result<bool, String> {
    let dir = data_dir(game).ok_or_else(|| i18n::t("HeadHunter is not installed in this game folder."))?;
    let interface = installs::addon_toc(game)
        .and_then(|toc| installs::toc_field(&toc, "Interface"))
        .unwrap_or_else(|| FALLBACK_INTERFACE.to_string());
    let files = [
        (dir.join(format!("{FOLDER}.toc")), toc(&interface, env!("CARGO_PKG_VERSION"))),
        (dir.join(DATA_FILE), data_file(data)),
    ];
    if files.iter().all(|(path, text)| fs::read_to_string(path).is_ok_and(|old| &old == text)) {
        return Ok(false);
    }
    fs::create_dir_all(&dir).map_err(|e| i18n::tr("Cannot create :path: :error", &[("path", &dir.display().to_string()), ("error", &e.to_string())]))?;
    for (path, text) in files {
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, text)
            .and_then(|_| fs::rename(&tmp, &path))
            .map_err(|e| i18n::tr("Cannot write :path: :error", &[("path", &path.display().to_string()), ("error", &e.to_string())]))?;
    }
    Ok(true)
}

/// The Forever server numbers the website knew at the last download, with its realm type
/// for each (`forever_servers` in Data.lua); empty before the first download.
pub fn known_servers(game: &Path) -> BTreeMap<i64, String> {
    data_dir(game)
        .and_then(|dir| fs::read_to_string(dir.join(DATA_FILE)).ok())
        .and_then(|text| lua::read_variable(&text, VARIABLE).ok())
        .and_then(|data| {
            data[FOREVER_SERVERS].as_object().map(|servers| {
                servers
                    .iter()
                    .filter_map(|(number, realm_type)| Some((number.parse::<i64>().ok()?, realm_type.as_str()?.to_string())))
                    .filter(|(number, realm_type)| *number >= payload::MIN_SERVER && payload::RULESETS.contains(&realm_type.as_str()))
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// WANTED entries across the worlds, for the status screen.
pub fn wanted_count(data: &Value) -> usize {
    data["worlds"]
        .as_object()
        .map(|worlds| worlds.values().map(|w| w["wanted"].as_array().map_or(0, Vec::len)).sum())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn game_with_addon(name: &str) -> PathBuf {
        let game = std::env::temp_dir().join(format!("hh-download-{name}-{}", std::process::id())).join("_classic_era_");
        let addon = game.join(r"Interface\AddOns\HeadHunter");
        fs::create_dir_all(&addon).unwrap();
        fs::write(addon.join("HeadHunter.toc"), "## Interface: 11508, 16001\n## Version: 0.1.6\n").unwrap();
        game
    }

    fn site_data() -> Value {
        json!({
            "format_version": 1,
            "generated_at": 1790300000,
            "worlds": { "era|eu|Firemaw": { "generated_at": 1790300000, "wanted": [{ "name": "Dusk Blade" }, { "name": "Grim Tusk" }], "duels": { "alliance": [], "horde": [] } } },
            "characters": []
        })
    }

    #[test]
    fn writes_the_addon_next_to_headhunter() {
        let game = game_with_addon("write");
        assert!(!written(&game));

        assert!(write(&game, &site_data()).unwrap(), "first write");
        let dir = game.join(r"Interface\AddOns\HeadHunter_Data");
        let toc = fs::read_to_string(dir.join("HeadHunter_Data.toc")).unwrap();
        assert!(toc.contains("## Interface: 11508, 16001"), "the interface follows HeadHunter's .toc");
        assert!(toc.ends_with("Data.lua\n"));
        let data = fs::read_to_string(dir.join(DATA_FILE)).unwrap();
        assert_eq!(lua::read_variable(&data, VARIABLE).unwrap(), site_data(), "Data.lua holds the website's answer");
        assert!(written(&game));

        assert!(!write(&game, &site_data()).unwrap(), "the same data is not written again");
        let mut changed = site_data();
        changed["generated_at"] = json!(1790300600);
        assert!(write(&game, &changed).unwrap(), "new data is written");

        let _ = fs::remove_dir_all(game.parent().unwrap());
    }

    #[test]
    fn reads_the_known_servers_back_from_data_lua() {
        let game = game_with_addon("servers");
        assert!(known_servers(&game).is_empty(), "no data file yet");

        let mut data = site_data();
        data["forever_servers"] = json!({ "4619": "pvp", "4620": "pve", "4621": "moon", "x": "pvp" });
        write(&game, &data).unwrap();
        assert_eq!(known_servers(&game), BTreeMap::from([(4619, "pvp".to_string()), (4620, "pve".to_string())]));

        write(&game, &site_data()).unwrap();
        assert!(known_servers(&game).is_empty(), "an answer without servers");

        let _ = fs::remove_dir_all(game.parent().unwrap());
    }

    #[test]
    fn writes_the_worlds_busted_and_punished_lists() {
        let game = game_with_addon("punished");
        let mut data = site_data();
        let world = &mut data["worlds"]["era|eu|Firemaw"];
        world["busted"] = json!([{ "name": "Dusk Blade", "caught_at": 1790200000, "map_id": 1434, "hunter": { "name": "Tessa" }, "killer_name": null, "glasses": 2 }]);
        world["punished"] = json!([
            { "name": "Grim Tusk", "realm": "Firemaw", "caught_at": 1790250000, "kind": "bully", "map_id": 1413, "hunter": { "name": "Tessa" }, "killer_name": "Tessa", "glasses": 1 },
            { "name": "Sly Fox", "caught_at": 1790240000, "kind": "deadbeat", "map_id": null, "hunter": null, "killer_name": null, "glasses": 0 }
        ]);
        write(&game, &data).unwrap();

        let text = fs::read_to_string(game.join(r"Interface\AddOns\HeadHunter_Data").join(DATA_FILE)).unwrap();
        let back = lua::read_variable(&text, VARIABLE).unwrap();
        let punished = &back["worlds"]["era|eu|Firemaw"]["punished"];
        assert_eq!(punished[0]["kind"], "bully");
        assert_eq!(punished[0]["caught_at"], 1790250000);
        assert_eq!(punished[0]["hunter"]["name"], "Tessa");
        assert_eq!(punished[1]["kind"], "deadbeat");
        assert_eq!(back["worlds"]["era|eu|Firemaw"]["busted"][0]["glasses"], 2, "the same shape as Busted");

        let _ = fs::remove_dir_all(game.parent().unwrap());
    }

    #[test]
    fn writes_the_worlds_gangs_and_each_characters_gang_results() {
        let game = game_with_addon("gangs");
        let mut data = site_data();
        data["worlds"]["forever|us|4620"] = json!({
            "wanted": [],
            "gangs": [{ "id": 7, "name": "Night Owls", "faction": "horde", "leader": "Tess Rider", "members": [
                { "name": "Tess Rider", "realm": null, "faction": "horde", "class": "warrior", "race": "orc", "sex": 3, "level": 20, "joined_at": 1790200000 },
                { "name": "Mira Vale", "realm": null, "faction": "horde", "class": "mage", "race": "troll", "sex": 2, "level": 18, "joined_at": 1790250000 }
            ] }]
        });
        data["characters"] = json!([{ "name": "Tess Rider", "world": "forever|us|4620", "gang_results": [
            { "uid": "Tess Rider:110:1", "kind": "invite", "status": "done", "reason": null, "gang": "Night Owls" },
            { "uid": "Tess Rider:100:1", "kind": "create", "status": "refused", "reason": "name_taken", "gang": null }
        ] }]);
        write(&game, &data).unwrap();

        let text = fs::read_to_string(game.join(r"Interface\AddOns\HeadHunter_Data").join(DATA_FILE)).unwrap();
        let back = lua::read_variable(&text, VARIABLE).unwrap();
        let gang = &back["worlds"]["forever|us|4620"]["gangs"][0];
        assert_eq!((gang["id"].as_i64(), gang["name"].as_str(), gang["leader"].as_str()), (Some(7), Some("Night Owls"), Some("Tess Rider")));
        assert_eq!(gang["members"][1]["name"], "Mira Vale", "members in the website's order");
        assert_eq!(gang["members"][1]["joined_at"], 1790250000);
        let results = &back["characters"][0]["gang_results"];
        assert_eq!(results[0], json!({ "uid": "Tess Rider:110:1", "kind": "invite", "status": "done", "gang": "Night Owls" }), "no reason: left out");
        assert_eq!((results[1]["status"].as_str(), results[1]["reason"].as_str()), (Some("refused"), Some("name_taken")));
        assert!(results[1].get("gang").is_none());

        let _ = fs::remove_dir_all(game.parent().unwrap());
    }

    #[test]
    fn needs_headhunter_installed() {
        let game = std::env::temp_dir().join(format!("hh-download-none-{}", std::process::id()));
        assert!(write(&game, &site_data()).is_err());
    }

    #[test]
    fn counts_wanted_across_worlds() {
        assert_eq!(wanted_count(&site_data()), 2);
        assert_eq!(wanted_count(&json!({})), 0);
    }
}
