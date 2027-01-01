//! Turns the addon's `HeadHunter_DB` into the website's sync uploads
//! (`StoreUploadRequest` in the website repo), one upload per character.
//!
//! The saved data is account-wide: own deaths name their victim, catches their hunter,
//! bounty events their hunter (addon 0.1.4+). `meta.player` is the character played
//! last; witnessed duels, learned zones, bounty events without a hunter, the deaths other
//! HeadHunters shared and the players' bounty posters and payments (addon HH-118,
//! 0.2.2+) go with it, and so do the enemies the addon saw up close (their sex, race and
//! class fill in what the website does not know about them yet).
//! Each character's own honorable kills (addon `honorKills`, by map and time) and finished
//! wars (addon `wars`, HH-136) go with that character, so a character with kills or wars
//! but no deaths uploads too.
//! Each character's own punishments (addon `punishments`: a Bully or a Deadbeat killed
//! who was not WANTED) go with that character like its catches; the ones other
//! HeadHunters' addons told ours about go like their catches, naming their punisher.
//! The catches other HeadHunters' addons told ours about in game (origin `peer`, and
//! relayed ones the addon confirmed from a second source; website WEB-123) go with the
//! last played character, naming their hunter.
//! Each WoW Forever character's own gang actions (addon `gangActions`, HH-155) go with
//! that character, each once; what came of them comes back with the download.
//! A character's own bounty poster whose end moved after it was sent (removed in game,
//! the addon's `Bounties:Remove`) goes again with that character, whose copy is the
//! owner's own that the website takes an earlier end from (`Sent::poster_ends`).
//! Demo and simulated records are never sent.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const FORMAT_VERSION: u8 = 1;
/// The records of one list in one upload; the rest go in the next upload of the same sync
/// (`sync.rs` sends until a character is caught up). The website takes more (500 to 2000
/// a list, `StoreUploadRequest`), but checking a full upload of every list took it over a
/// minute (a first sync of 2156 records timed out, 2026-12-04).
pub const BATCH: usize = 100;
pub const MAX_DEATHS: usize = BATCH;
pub const MAX_CATCHES: usize = BATCH;
pub const MAX_PUNISHMENTS: usize = BATCH;
pub const MAX_DUELS: usize = BATCH;
pub const MAX_BOUNTY_EVENTS: usize = BATCH;
pub const MAX_ZONES: usize = BATCH;
pub const MAX_POSTERS: usize = BATCH;
pub const MAX_PAYMENTS: usize = BATCH;
pub const MAX_SHARED_DEATHS: usize = BATCH;
pub const MAX_EVENT_RESULTS: usize = BATCH;
pub const MAX_KNOWN_PLAYERS: usize = BATCH;
pub const MAX_GLASSES: usize = BATCH;
pub const MAX_HONOR_KILLS: usize = BATCH;
pub const MAX_WARS: usize = BATCH;
pub const MAX_WITNESSES: usize = BATCH;
pub const MAX_GANG_ACTIONS: usize = BATCH;
/// What a gang action can be (the website's `GangActionKind`).
const GANG_ACTION_KINDS: [&str; 7] = ["create", "invite", "accept", "leave", "kick", "rename", "lead"];
/// The addon keeps at most 300 fighters a war (its Alerts/Wars.lua).
pub const MAX_WAR_FIGHTERS: usize = 300;
/// A war's highest fire level, from a Skirmish (1) to a Great War (4), as the addon's Alerts/Hotspots.lua counts them.
const MAX_PEAK_FIRE: i64 = 4;
/// The addon's field for the Forever server number (`meta.player`, `deaths[].victim`).
const SERVER_FIELD: &str = "server";
/// The screenshot statuses the addon writes on a death (Sync/Screenshots.lua STATUS).
const SHOT_STATUSES: [&str; 5] = ["taken", "off", "limit", "no_app", "failed"];
pub const MIN_SERVER: i64 = 1;
/// Addon schema 2 keeps each home's tables under `homes["forever|4619"]`.
const HOMES_FIELD: &str = "homes";
/// The Forever ruleset the addon detected from the game rules (addon HH-177), in the
/// website's words: on each home and on `meta.player`.
const RULESET_FIELD: &str = "ruleset";
/// The website's Forever realm types (`RealmType`), the only rulesets taken from the addon.
pub const RULESETS: [&str; 5] = ["pvp", "pve", "roleplay", "rppvp", "hardcore"];
/// The region, in `meta` for the account and, from addon 0.5.1, in each home.
const REGION_FIELD: &str = "region";
const META_FIELD: &str = "meta";
const PLAYER_FIELD: &str = "player";
/// `meta.home`: the home played last.
const HOME_FIELD: &str = "home";
/// Map names stay at the root in every schema.
const ZONES_FIELD: &str = "zones";
/// The game's faction on a character, an enemy entry or a duel ("Alliance" or "Horde").
const FACTION_FIELD: &str = "faction";
const ALLIANCE: &str = "alliance";
const HORDE: &str = "horde";
const FACTIONS: [&str; 2] = [ALLIANCE, HORDE];
/// The addon's race tokens, the website's names and the faction the race tells
/// (none when both factions can play it).
const RACES: &[(&str, &str, Option<&str>)] = &[
    ("Human", "human", Some(ALLIANCE)),
    ("Dwarf", "dwarf", Some(ALLIANCE)),
    ("NightElf", "night_elf", Some(ALLIANCE)),
    ("Gnome", "gnome", Some(ALLIANCE)),
    ("Draenei", "draenei", Some(ALLIANCE)),
    ("Orc", "orc", Some(HORDE)),
    ("Scourge", "undead", Some(HORDE)),
    ("Undead", "undead", Some(HORDE)),
    ("Tauren", "tauren", Some(HORDE)),
    ("Troll", "troll", Some(HORDE)),
    ("BloodElf", "blood_elf", Some(HORDE)),
    ("Skyborne", "skyborne", None),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Client {
    Era,
    Forever,
}

/// Where a Forever character's `realm_type` came from (`character.ruleset_source`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RulesetSource {
    /// The addon's game rules (addon HH-177).
    Detected,
    /// The install's setting: the addon could not tell.
    Setting,
    /// "From the game" and the addon could not tell: the website's own type for the
    /// server sent back, which is no vote (website WEB-144).
    Website,
}

/// What the file does not say but the upload needs.
#[derive(Debug, Clone)]
pub struct Context {
    /// The install's client (another saved file's `meta.client`); the file's own wins.
    pub client: Option<Client>,
    /// Used when the addon has not saved `meta.region` yet: the setting, else the game's region.
    pub region: Option<String>,
    /// The install's Forever world setting (pvp, pve, roleplay, rppvp, hardcore), None for
    /// "From the game": used only for a character whose ruleset the addon did not detect.
    pub world: Option<String>,
    /// Forever server numbers the website knows, with its realm type for each
    /// (`forever_servers` of its last download).
    pub known_servers: BTreeMap<i64, String>,
    /// The realm ID of each Forever server number, from the account's
    /// `character-list-order.txt` (`installs::realm_ids`); empty when the file is not there.
    pub realm_ids: BTreeMap<i64, i64>,
    pub addon_version: String,
}

/// What was already sent for one character: the newest time per list, zones by id.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Sent {
    pub deaths: i64,
    pub catches: i64,
    pub duels: i64,
    pub bounty: i64,
    #[serde(default)]
    pub zones: BTreeSet<i64>,
    #[serde(default)]
    pub posters: i64,
    /// The end each of this character's own posters had when it was last sent (the addon's
    /// `posters[].t` -> `until`): a poster whose end moved since (removed in game, the
    /// addon's `Bounties:Remove`) goes again, as the cursor on `t` never sends it twice. Only
    /// the posters the addon still keeps stay.
    #[serde(default)]
    pub poster_ends: BTreeMap<i64, i64>,
    #[serde(default)]
    pub payments: i64,
    #[serde(default)]
    pub shared_deaths: i64,
    #[serde(default)]
    pub event_results: i64,
    /// The newest enemy sighting sent (the addon's `enemies[].lastSeen`).
    #[serde(default)]
    pub known_players: i64,
    /// The newest glass sent (the addon's `glasses[].t`).
    #[serde(default)]
    pub glasses: i64,
    /// The newest honorable kill sent (the addon's `honorKills[].t`).
    #[serde(default)]
    pub honor_kills: i64,
    /// The newest war end sent (the addon's `wars[].ended`).
    #[serde(default)]
    pub wars: i64,
    /// The newest witness record sent (the addon's `witness[].t`).
    #[serde(default)]
    pub witnesses: i64,
    /// The newest punishment sent (the addon's `punishments[].t`).
    #[serde(default)]
    pub punishments: i64,
    /// The newest catch heard from another HeadHunter that 1.0.3 sent (the addon's
    /// `justice[].t`, origin `peer`): a peer's catch from then or before went already. No
    /// longer moves; `heard_catches` took its place.
    #[serde(default)]
    pub peer_catches: i64,
    /// The heard catches sent (the addon's `justice[].id`), peer and confirmed relayed ones:
    /// by id, as a relayed one is confirmed, or turns into a peer's, after newer ones went.
    /// Every character's ids count, so playing another one sends nothing twice; only the
    /// ids the addon still keeps stay.
    #[serde(default)]
    pub heard_catches: BTreeSet<String>,
    /// The heard punishments sent (the addon's `punishments[].id`), as `heard_catches`.
    #[serde(default)]
    pub heard_punishments: BTreeSet<String>,
    /// The newest gang action sent (the addon's `gangActions[].t`).
    #[serde(default)]
    pub gang_actions: i64,
    /// The Forever server sent last: a new one is sent even with no new records, so the
    /// website files the character under its server's realm type.
    #[serde(default)]
    pub server: Option<i64>,
    /// The detected Forever ruleset sent last: a new one is sent even with no new records.
    #[serde(default)]
    pub ruleset: Option<String>,
    /// The Forever realm ID sent last: a new one is sent even with no new records.
    #[serde(default)]
    pub realm_id: Option<i64>,
    /// The newest screenshot handled (the addon's `screenshots.shots[].t`): it and every
    /// older one was uploaded, refused by the website or too old.
    #[serde(default)]
    pub screenshots: i64,
    /// Screenshots handled after an older one that still waits for its file.
    #[serde(default)]
    pub screenshots_done: BTreeSet<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Payload {
    pub format_version: u8,
    pub addon_version: String,
    pub character: Character,
    pub deaths: Vec<Death>,
    pub catches: Vec<Catch>,
    pub duels: Vec<Duel>,
    pub bounty_events: Vec<BountyEvent>,
    pub zones: Vec<Zone>,
    pub bounty_posters: Vec<BountyPoster>,
    pub bounty_payments: Vec<BountyPayment>,
    pub shared_deaths: Vec<SharedDeath>,
    pub event_results: Vec<EventResult>,
    /// The enemies the addon saw up close, newest sighting first: the website fills in
    /// their sex, race and class on players it already has.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub known_players: Vec<PlayerRef>,
    /// Glasses raised to catches in game, ours and other HeadHunters' (the addon's
    /// Sync/Glasses.lua): the website counts them with its own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub glasses: Vec<Glass>,
    /// The character's own honorable kills (the addon's Detection/HonorKills.lua): the
    /// website adds them up as shootouts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub honor_kills: Vec<HonorKill>,
    /// The character's finished wars (the addon's Alerts/Wars.lua): the website merges
    /// every HeadHunter's report of one war.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub wars: Vec<War>,
    /// The hunted players the character saw die (the addon's Sync/Witness.lua): the
    /// website takes another account's witness as proof of a catch or a bounty claim.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub witnesses: Vec<WitnessRecord>,
    /// The Bullies and Deadbeats the character punished (the addon's Sync/Justice.lua): the
    /// website lists them as Punished, next to Busted.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub punishments: Vec<Punishment>,
    /// The character's gang actions (the addon's `gangActions`, HH-155, WoW Forever only):
    /// the website imports them from its queue and says what came of each in the download's
    /// `characters[].gang_results`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gang_actions: Vec<GangAction>,
}

/// One gang action of a character, as the addon keeps it in `HeadHunter_DB.gangActions`
/// (in each home): `{ uid = "Tess Rider:1790300000:1", by = "Tess Rider", kind = "invite",
/// t = 1790300000, name = "Night Owls", player = "Mira Vale", leader = "Grim Tusk" }`.
/// `kind` is "create" or "rename" with `name`, "invite", "kick" or "lead" with `player`,
/// "accept" with `leader` (the gang that player leads), "leave" with neither. "create" and
/// "kick" also carry the chat channel and password the leader's addon made and joined at once
/// (`chatChannel`, `chatPassword`), which the website keeps for the gang.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct GangAction {
    pub uid: String,
    pub kind: String,
    pub t: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<PlayerRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leader: Option<PlayerRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_channel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_password: Option<String>,
}

/// A hunted player the character saw die: when, where, and who landed the blow when the
/// game told (Classic Era).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct WitnessRecord {
    pub t: i64,
    pub outlaw: PlayerRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub killer: Option<PlayerRef>,
}

/// One HeadHunter's record of a war: a hotzone's fight from its start to its end, the
/// players seen fighting on both sides, and our own kills, honor and deaths in it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct War {
    pub uid: String,
    pub map_id: i64,
    pub started: i64,
    pub ended: i64,
    pub peak_fire: i64,
    pub layers: Vec<i64>,
    pub kills: i64,
    pub honor: i64,
    pub deaths: i64,
    /// Whether the character was in the war's zone during it (addon 0.5.2, HH-140); none
    /// from older addons, which also recorded wars they only heard of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub present: Option<bool>,
    pub fighters: Vec<WarFighter>,
}

/// A player seen fighting in a war: "ally" fought for our side, "enemy" for the other.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct WarFighter {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realm: Option<String>,
    pub side: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub faction: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub race: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guild: Option<String>,
    pub first: i64,
    pub last: i64,
    /// Seen hitting the other side, not only targeting (addon HH-165, APP-028); none from
    /// older addons, which keep the website's earlier rules.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proven: Option<bool>,
}

/// An honorable kill the game gave the character: `seq` tells apart kills in the same
/// second; the victim only when the game's line names them (Classic Era).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct HonorKill {
    pub t: i64,
    pub seq: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub victim: Option<PlayerRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub honor: Option<i64>,
}

/// A glass raised to a catch: the catch is its outlaw and time, `by` who raised it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Glass {
    pub outlaw: PlayerRef,
    pub caught_at: i64,
    pub by: PlayerRef,
    pub t: i64,
    /// Raised from the popup at the moment of the bust: the only glasses the Barflies
    /// ranking counts.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub popup: bool,
}

/// A tournament match result the character confirmed in game as host or co-organizer
/// (addon Tournament/Matches.lua); the website checks it is theirs to set.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct EventResult {
    pub tournament: String,
    pub round: i64,
    pub r#match: i64,
    pub entrant_a: String,
    pub entrant_b: String,
    pub wins_a: i64,
    pub wins_b: i64,
    pub forfeit: Option<String>,
    pub t: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Character {
    pub client: Client,
    pub region: String,
    pub realm: Option<String>,
    pub realm_type: Option<String>,
    /// Forever server number (the middle part of the character GUID).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<i64>,
    /// Forever only: where `realm_type` came from, `detected` (the addon's game rules) or
    /// `setting` (the install's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ruleset_source: Option<RulesetSource>,
    /// Forever only: the realm ID of the character's server from `character-list-order.txt`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realm_id: Option<i64>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub faction: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub race: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sex: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<i64>,
    /// `Some(None)` is sent as null: the character is in no guild (it left one).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guild: Option<Option<String>>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct PlayerRef {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realm: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub faction: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub race: Option<String>,
    /// 2 male, 3 female (the game's UnitSex): the website shows the race icon of that gender.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sex: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Death {
    pub uid: String,
    pub t: i64,
    pub victim_level: i64,
    pub victim_class: Option<String>,
    pub victim_race: Option<String>,
    pub map_id: Option<i64>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub layer: Option<i64>,
    pub confidence: String,
    pub classification: String,
    pub attackers: Vec<Attacker>,
    /// What happened with the screenshot of this death (addon HH-132): taken, off, limit,
    /// no_app or failed; none from older addons and for deaths others shared
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shot: Option<String>,
    /// Pressed (addon HH-166, APP-029): the victim's HP percent at the enemy's first hit when
    /// it was low, and whether mobs were on them; none when not pressed or not known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pressed_hp: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pressed_mobs: Option<bool>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Attacker {
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realm: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub given_name: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub skull: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub race: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sex: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub faction: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Catch {
    pub t: i64,
    pub outlaw: PlayerRef,
    pub map_id: Option<i64>,
    pub killer_name: Option<String>,
    /// Another HeadHunter who made a catch the addon heard about in game (origin `peer`, or
    /// `relay` once confirmed; website WEB-123); none for our own catches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hunter: Option<PlayerRef>,
}

/// A catch of a Hall of Shame player who was not WANTED, with its kind ("bully" or "deadbeat").
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Punishment {
    pub t: i64,
    pub outlaw: PlayerRef,
    pub kind: String,
    pub map_id: Option<i64>,
    pub killer_name: Option<String>,
    /// Another HeadHunter who punished them, heard about in game like a catch's hunter (a
    /// punisher may never sync); none for our own punishments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hunter: Option<PlayerRef>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Duel {
    pub t: i64,
    pub winner: PlayerRef,
    pub loser: PlayerRef,
    pub winner_level: i64,
    pub loser_level: i64,
    pub map_id: Option<i64>,
    pub retreat: bool,
    pub faction: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BountyEvent {
    pub t: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub bounty: i64,
    pub total_after: Option<i64>,
    pub outlaw_name: Option<String>,
    pub outlaw_rank: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outlaw: Option<PlayerRef>,
}

/// Another HeadHunter's death the addon took in (addon `db.reports`, origin peer or
/// relay): the website needs them for the same WANTED list as in the game.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SharedDeath {
    pub victim: PlayerRef,
    #[serde(flatten)]
    pub death: Death,
    /// "peer" (live from the victim) or "relay" (passed on at login catch-up)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relayed_by: Option<String>,
    /// Our character that got it, when and where (addon 0.4.2 on)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub received_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub received_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub received_map_id: Option<i64>,
}

/// A player's bounty on their killer (addon `db.posters`).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BountyPoster {
    pub t: i64,
    pub owner: PlayerRef,
    pub target: PlayerRef,
    pub reason: i64,
    /// Copper
    pub gold: i64,
    pub until: i64,
}

/// A bounty claimed, paid or unpaid (addon `db.bountyPay`); `t` is when it got this status.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BountyPayment {
    pub t: i64,
    pub poster_owner: PlayerRef,
    pub poster_t: i64,
    pub hunter: PlayerRef,
    pub status: String,
    pub claimed_at: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Zone {
    pub map_id: i64,
    pub name: String,
    pub continent_map_id: Option<i64>,
    pub locale: Option<String>,
}

/// One character's upload and what it will have sent once accepted.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterUpload {
    /// The addon's player key ("Name-Realm" on Era, "Given Family" on Forever).
    pub key: String,
    pub payload: Payload,
    pub sent_after: Sent,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PayloadError {
    #[error("{}", crate::i18n::t("Region unknown: log in to the game once with the addon, or pick the region in Settings"))]
    UnknownRegion,
    #[error("{}", crate::i18n::t("Game unknown: log in to the game once with the addon"))]
    UnknownClient,
}

/// One home of the saved file as a flat file: its tables, the root zones and the root
/// meta with the home's own player and, from addon 0.5.1 (HH-139), the home's own region:
/// the root region is the account's last one, so a US server's characters were filed in
/// China after playing there.
#[derive(Debug, Clone, PartialEq)]
pub struct Home {
    /// "forever|4619"; `None` for an old flat file.
    pub key: Option<String>,
    /// The home played last.
    pub last: bool,
    pub db: Value,
}

impl Home {
    /// The Forever server of the home ("forever|4619" is 4619).
    pub fn server(&self) -> Option<i64> {
        self.key.as_deref()?.strip_prefix(client_name(Client::Forever))?.strip_prefix('|')?.parse().ok()
    }

    /// The ruleset the addon detected for the home (`homes()` gives it the root player's
    /// when that player is on the home's server).
    pub fn ruleset(&self) -> Option<String> {
        ruleset(&self.db[RULESET_FIELD])
    }
}

/// Every home in the file (addon schema 2); an old flat file is one home without a key.
/// A home without its own ruleset takes the one on the root `meta.player` when that
/// character's server is the home's.
pub fn homes(db: &Value) -> Vec<Home> {
    let Some(homes) = db[HOMES_FIELD].as_object() else {
        return vec![Home { key: None, last: true, db: db.clone() }];
    };
    let last_home = text(&db[META_FIELD][HOME_FIELD]);
    homes
        .iter()
        .filter_map(|(key, home)| {
            let mut view = home.as_object()?.clone();
            let mut meta = db[META_FIELD].as_object().cloned().unwrap_or_default();
            meta.remove(PLAYER_FIELD);
            if let Some(player) = view.remove(PLAYER_FIELD) {
                meta.insert(PLAYER_FIELD.into(), player);
            }
            if let Some(region) = view.remove(REGION_FIELD).filter(Value::is_string) {
                meta.insert(REGION_FIELD.into(), region);
            }
            let home_server = key.strip_prefix(client_name(Client::Forever)).and_then(|rest| rest.strip_prefix('|')).and_then(|server| server.parse().ok());
            if view.get(RULESET_FIELD).and_then(ruleset).is_none() {
                if let Some(detected) = player_ruleset(&db[META_FIELD][PLAYER_FIELD], home_server) {
                    view.insert(RULESET_FIELD.into(), Value::String(detected));
                }
            }
            view.insert(META_FIELD.into(), Value::Object(meta));
            view.insert(ZONES_FIELD.into(), db[ZONES_FIELD].clone());
            Some(Home { key: Some(key.clone()), last: last_home.as_deref() == Some(key.as_str()), db: Value::Object(view) })
        })
        .collect()
}

/// Every character's upload with records newer than `sent(key)`; characters with
/// nothing new are left out.
pub fn build(db: &Value, ctx: &Context, sent: impl Fn(&str) -> Sent) -> Result<Vec<CharacterUpload>, PayloadError> {
    let (client, region) = client_and_region(db, ctx)?;
    let deaths = own_deaths(db);
    let (keys, last_player) = character_keys(db, &deaths);

    let own = keys.clone();
    let peer_catches_sent = keys.iter().map(|key| sent(key).peer_catches).max().unwrap_or(0);
    let heard_catches_sent: BTreeSet<String> = keys.iter().flat_map(|key| sent(key).heard_catches).collect();
    let heard_punishments_sent: BTreeSet<String> = keys.iter().flat_map(|key| sent(key).heard_punishments).collect();
    let mut uploads = Vec::new();
    for key in keys {
        let is_last = last_player.as_deref() == Some(key.as_str());
        let already = sent(&key);
        let mut after = already.clone();

        let character = character(db, &key, is_last, client, &region, ctx, &deaths);

        let my_deaths = newest_first_limited(
            deaths.iter().copied().filter(|d| text(&d["victim"]["key"]).as_deref() == Some(&key)),
            already.deaths,
            MAX_DEATHS,
        );
        let deaths_out: Vec<Death> = my_deaths.iter().filter_map(|d| death(d, client)).collect();
        after.deaths = my_deaths.iter().map(|d| int(&d["t"]).unwrap_or(0)).max().unwrap_or(already.deaths).max(already.deaths);

        let catches_src = newest_first_limited(
            values(&db["justice"]).filter(|j| {
                text(&j["origin"]).as_deref() == Some("local")
                    && !flag(&j["demo"])
                    && text(&j["hunter"]).as_deref() == Some(&key)
            }),
            already.catches,
            MAX_CATCHES,
        );
        let mut catches: Vec<Catch> = catches_src.iter().filter_map(|j| catch(j, client)).collect();
        after.catches = max_t(&catches_src, already.catches);

        after.peer_catches = peer_catches_sent;
        if is_last {
            let heard = Heard { table: "justice", hunter_field: "hunter", sent: &heard_catches_sent, peer_sent_before: peer_catches_sent };
            let (heard_src, sent_after) = heard.unsent(db, &own, MAX_CATCHES - catches.len());
            catches.extend(heard_src.iter().filter_map(|j| heard_catch(j, client)));
            after.heard_catches = sent_after;
        }

        let punishments_src = newest_first_limited(
            values(&db["punishments"]).filter(|p| {
                matches!(text(&p["origin"]).as_deref(), None | Some("local"))
                    && !flag(&p["demo"])
                    && text(&p["by"]).as_deref() == Some(&key)
            }),
            already.punishments,
            MAX_PUNISHMENTS,
        );
        let mut punishments: Vec<Punishment> = punishments_src.iter().filter_map(|p| punishment(p, client)).collect();
        after.punishments = max_t(&punishments_src, already.punishments);

        if is_last {
            let heard = Heard { table: "punishments", hunter_field: "by", sent: &heard_punishments_sent, peer_sent_before: 0 };
            let (heard_src, sent_after) = heard.unsent(db, &own, MAX_PUNISHMENTS - punishments.len());
            punishments.extend(heard_src.iter().filter_map(|p| heard_punishment(p, client)));
            after.heard_punishments = sent_after;
        }

        let (duels, duels_src) = if is_last {
            let src = newest_first_limited(
                // Every duel in the addon's Duels (author, 2026-09-26): our own, shared by other
                // HeadHunters and relayed at login; the website merges copies of one duel
                values(&db["duels"]).filter(|d| !from_website(d) && !flag(&d["demo"])),
                already.duels,
                MAX_DUELS,
            );
            (src.iter().filter_map(|d| duel(d, client)).collect(), src)
        } else {
            (Vec::new(), Vec::new())
        };
        after.duels = max_t(&duels_src, already.duels);

        let events_src = newest_first_limited(
            values(&db["marks"]["events"]).filter(|e| {
                !from_website(e)
                    && match text(&e["hunter"]) {
                        Some(hunter) => hunter == key,
                        None => is_last,
                    }
            }),
            already.bounty,
            MAX_BOUNTY_EVENTS,
        );
        let bounty_events: Vec<BountyEvent> = events_src.iter().filter_map(|e| bounty_event(e, client)).collect();
        after.bounty = max_t(&events_src, already.bounty);

        let zones: Vec<Zone> = if is_last {
            zone_list(db).into_iter().filter(|z| !already.zones.contains(&z.map_id)).take(MAX_ZONES).collect()
        } else {
            Vec::new()
        };
        after.zones.extend(zones.iter().map(|z| z.map_id));

        // Players' bounties (HH-118): every poster and payment the addon knows, like duels
        let (posters_src, payments_src) = if is_last {
            (
                newest_first_limited(values(&db["posters"]), already.posters, MAX_POSTERS),
                newest_first_limited(values(&db["bountyPay"]), already.payments, MAX_PAYMENTS),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        let own_posters: Vec<&Value> =
            values(&db["posters"]).filter(|p| !from_website(p) && text(&p["owner"]).as_deref() == Some(&key)).collect();
        let mut moved: Vec<&Value> = own_posters
            .iter()
            .copied()
            .filter(|p| match (int(&p["t"]), int(&p["until"])) {
                (Some(t), Some(until)) => {
                    already.poster_ends.get(&t) != Some(&until) && !posters_src.iter().any(|s| std::ptr::eq(*s, *p))
                }
                _ => false,
            })
            .collect();
        moved.sort_by_key(|p| int(&p["t"]));
        moved.truncate(MAX_POSTERS);
        let bounty_posters: Vec<BountyPoster> = posters_src
            .iter()
            .chain(moved.iter())
            .filter(|p| !from_website(p))
            .filter_map(|p| bounty_poster(p, client))
            .collect();
        let sent_now = |p: &Value| posters_src.iter().chain(moved.iter()).any(|s| std::ptr::eq(*s, p));
        after.poster_ends = own_posters
            .iter()
            .filter_map(|p| {
                let (t, until) = (int(&p["t"])?, int(&p["until"])?);
                if sent_now(*p) { Some((t, until)) } else { already.poster_ends.get(&t).map(|old| (t, *old)) }
            })
            .collect();
        let bounty_payments: Vec<BountyPayment> = payments_src.iter().filter_map(|p| bounty_payment(p, client)).collect();
        after.posters = max_t(&posters_src, already.posters);
        after.payments = max_t(&payments_src, already.payments);

        let shared_src = if is_last {
            newest_first_limited(shared_deaths(db, &own), already.shared_deaths, MAX_SHARED_DEATHS)
        } else {
            Vec::new()
        };
        let shared_out: Vec<SharedDeath> = shared_src.iter().filter_map(|d| shared_death(d, client)).collect();
        after.shared_deaths = max_t(&shared_src, already.shared_deaths);

        // Tournament results this character confirmed as an organizer (theirs only)
        let results_src = newest_first_limited(
            values(&db["eventResults"]).filter(|r| {
                text(&r["origin"]).as_deref() == Some("local") && text(&r["organizer"]).as_deref() == Some(&key)
            }),
            already.event_results,
            MAX_EVENT_RESULTS,
        );
        let event_results: Vec<EventResult> = results_src.iter().filter_map(|r| event_result(r)).collect();
        after.event_results = max_t(&results_src, already.event_results);

        // The enemies seen since last time; and what a killer's record lacks, from them
        let enemies = &db["enemies"];
        let (known_players, known_src) = if is_last {
            let src = oldest_seen_limited(enemies, already.known_players, MAX_KNOWN_PLAYERS);
            (src.iter().filter_map(|(key, e)| known_player(key, e, client)).collect(), src)
        } else {
            (Vec::new(), Vec::new())
        };
        after.known_players = known_src.iter().map(|(_, e)| int(&e["lastSeen"]).unwrap_or(0)).max().unwrap_or(0).max(already.known_players);

        // Glasses raised to catches, every HeadHunter's the addon knows, with the last character
        let glasses_src = if is_last {
            newest_first_limited(
                values(&db["glasses"]).filter(|g| text(&g["origin"]).as_deref() != Some("website")),
                already.glasses,
                MAX_GLASSES,
            )
        } else {
            Vec::new()
        };
        let glasses: Vec<Glass> = glasses_src.iter().filter_map(|g| glass(g, client)).collect();
        after.glasses = max_t(&glasses_src, already.glasses);

        let honor_src = whole_seconds_limited(
            values(&db["honorKills"]).filter(|k| text(&k["by"]).as_deref() == Some(&key)),
            already.honor_kills,
            MAX_HONOR_KILLS,
        );
        let honor_kills: Vec<HonorKill> = honor_src.iter().filter_map(|k| honor_kill(k, client)).collect();
        after.honor_kills = max_t(&honor_src, already.honor_kills);

        let witness_src = newest_first_limited(
            values(&db["witness"]).filter(|w| {
                text(&w["by"]).as_deref() == Some(&key) && text(&w["origin"]).as_deref() == Some("local")
            }),
            already.witnesses,
            MAX_WITNESSES,
        );
        let witnesses: Vec<WitnessRecord> = witness_src.iter().filter_map(|w| witness_record(w, client)).collect();
        after.witnesses = max_t(&witness_src, already.witnesses);

        let gang_src = if client == Client::Forever {
            whole_seconds_limited(
                values(&db["gangActions"]).filter(|a| text(&a["by"]).as_deref() == Some(&key)),
                already.gang_actions,
                MAX_GANG_ACTIONS,
            )
        } else {
            Vec::new()
        };
        let gang_actions: Vec<GangAction> = gang_src.iter().filter_map(|a| gang_action(a, client)).collect();
        after.gang_actions = max_t(&gang_src, already.gang_actions);

        let wars_src = ended_wars(&db["wars"], &key, already.wars, MAX_WARS);
        let wars: Vec<War> = wars_src.iter().filter_map(|w| war(w, client)).collect();
        after.wars = wars_src.iter().filter_map(|w| int(&w["ended"])).max().unwrap_or(already.wars).max(already.wars);
        let mut deaths_out = deaths_out;
        let mut shared_out = shared_out;
        for death in deaths_out.iter_mut().chain(shared_out.iter_mut().map(|s| &mut s.death)) {
            for attacker in death.attackers.iter_mut() {
                fill_from_enemy(attacker, enemies, client);
            }
        }

        let new_server = character.server.is_some() && character.server != already.server;
        after.server = character.server.or(already.server);
        let detected = detected_ruleset(&character);
        let new_ruleset = detected.is_some() && detected != already.ruleset;
        after.ruleset = detected.or(already.ruleset.clone());
        let new_realm_id = character.realm_id.is_some() && character.realm_id != already.realm_id;
        after.realm_id = character.realm_id.or(already.realm_id);

        if !new_server
            && !new_ruleset
            && !new_realm_id
            && deaths_out.is_empty()
            && shared_out.is_empty()
            && catches.is_empty()
            && punishments.is_empty()
            && duels.is_empty()
            && bounty_events.is_empty()
            && zones.is_empty()
            && bounty_posters.is_empty()
            && bounty_payments.is_empty()
            && event_results.is_empty()
            && known_players.is_empty()
            && glasses.is_empty()
            && honor_kills.is_empty()
            && wars.is_empty()
            && witnesses.is_empty()
            && gang_actions.is_empty()
        {
            continue;
        }

        uploads.push(CharacterUpload {
            key: key.clone(),
            payload: Payload {
                format_version: FORMAT_VERSION,
                addon_version: ctx.addon_version.clone(),
                character,
                deaths: deaths_out,
                catches,
                duels,
                bounty_events,
                zones,
                bounty_posters,
                bounty_payments,
                shared_deaths: shared_out,
                event_results,
                known_players,
                glasses,
                honor_kills,
                wars,
                witnesses,
                punishments,
                gang_actions,
            },
            sent_after: after,
        });
    }
    Ok(uploads)
}

/// The world key of every character in the file, as the website's download takes it:
/// "era|eu|Firemaw"; on Forever the ruleset the addon detected ("forever|us|rppvp"), else
/// "forever|us|4620" for a server the website knows. The game's own rules win over the
/// website's type for the server, which votes can have got wrong. A Forever character
/// with neither has no world (the install's setting is no evidence, website WEB-144).
pub fn world_keys(db: &Value, ctx: &Context) -> Result<BTreeSet<String>, PayloadError> {
    let (client, characters) = characters(db, ctx)?;
    Ok(characters
        .into_values()
        .filter_map(|character| {
            let known = character.server.filter(|s| ctx.known_servers.contains_key(s)).map(|s| s.to_string());
            let place = character.realm.clone().or_else(|| detected_ruleset(&character)).or(known)?;
            Some(format!("{}|{}|{}", client_name(client), character.region, place))
        })
        .collect())
}

/// Every character of the file by key, named as the upload names it.
pub fn characters(db: &Value, ctx: &Context) -> Result<(Client, BTreeMap<String, Character>), PayloadError> {
    let (client, region) = client_and_region(db, ctx)?;
    let deaths = own_deaths(db);
    let (keys, last_player) = character_keys(db, &deaths);
    let characters = keys
        .into_iter()
        .map(|key| {
            let is_last = last_player.as_deref() == Some(key.as_str());
            let character = character(db, &key, is_last, client, &region, ctx, &deaths);
            (key, character)
        })
        .collect();
    Ok((client, characters))
}

pub fn client_name(client: Client) -> &'static str {
    match client {
        Client::Era => "era",
        Client::Forever => "forever",
    }
}

fn client_and_region(db: &Value, ctx: &Context) -> Result<(Client, String), PayloadError> {
    let client = match text(&db[META_FIELD]["client"]).as_deref() {
        Some("era") => Client::Era,
        Some("forever") => Client::Forever,
        _ => ctx.client.ok_or(PayloadError::UnknownClient)?,
    };
    let region = text(&db[META_FIELD]["region"]).or_else(|| ctx.region.clone()).ok_or(PayloadError::UnknownRegion)?;
    Ok((client, region))
}

/// Every character with own deaths, honorable kills, wars or gang actions, plus the one played last
/// (and which one that is).
fn character_keys(db: &Value, deaths: &[&Value]) -> (BTreeSet<String>, Option<String>) {
    let last_player = text(&db[META_FIELD][PLAYER_FIELD]["key"])
        .or_else(|| deaths.iter().max_by_key(|d| int(&d["t"])).and_then(|d| text(&d["victim"]["key"])));
    let mut keys: BTreeSet<String> = deaths.iter().filter_map(|d| text(&d["victim"]["key"])).collect();
    keys.extend(values(&db["honorKills"]).filter_map(|k| text(&k["by"])));
    keys.extend(values(&db["wars"]).filter_map(|w| text(&w["by"])));
    keys.extend(values(&db["gangActions"]).filter_map(|a| text(&a["by"])));
    keys.extend(last_player.clone());
    (keys, last_player)
}

fn character(db: &Value, key: &str, is_last: bool, client: Client, region: &str, ctx: &Context, deaths: &[&Value]) -> Character {
    let (name, realm) = split_key(key, client);
    let snapshot = if is_last {
        db[META_FIELD][PLAYER_FIELD].clone()
    } else {
        deaths
            .iter()
            .filter(|d| text(&d["victim"]["key"]).as_deref() == Some(key))
            .max_by_key(|d| int(&d["t"]))
            .map(|d| d["victim"].clone())
            .unwrap_or(Value::Null)
    };
    let race = text(&snapshot["race"]);
    let server = match client {
        Client::Forever => int(&snapshot[SERVER_FIELD]).filter(|s| *s >= MIN_SERVER),
        Client::Era => None,
    };
    let (realm_type, ruleset_source) = match client {
        Client::Forever => {
            let (realm_type, source) = forever_realm_type(db, is_last, server, ctx);
            (Some(realm_type), Some(source))
        }
        Client::Era => (None, None),
    };
    Character {
        client,
        region: region.to_string(),
        realm: match client {
            Client::Era => text(&snapshot["realm"]).or(realm),
            Client::Forever => None,
        },
        realm_type,
        server,
        ruleset_source,
        realm_id: server.and_then(|s| ctx.realm_ids.get(&s).copied()),
        name,
        faction: player_faction(&snapshot[FACTION_FIELD], race.as_deref()),
        class: text(&snapshot["class"]).map(|c| c.to_lowercase()),
        race: race.as_deref().and_then(map_race),
        sex: sex(&snapshot["sex"]),
        level: int(&snapshot["level"]).filter(|l| (1..=100).contains(l)),
        // The last character's own record (saved at logout) also tells "no guild" (null);
        // a death's victim record only tells a guild it saw
        guild: {
            let guild = text(&snapshot["guild"]).map(|g| g.chars().take(64).collect());
            if is_last { Some(guild) } else { guild.map(Some) }
        },
    }
}

/// A Forever character's realm type: the one the addon detected, else the install's
/// world, else ("From the game") the website's own type for the server, sent back as no
/// vote; a server the website does not know yet gets the old default, PvP, as a setting.
fn forever_realm_type(db: &Value, is_last: bool, server: Option<i64>, ctx: &Context) -> (String, RulesetSource) {
    if let Some(detected) = forever_ruleset(db, is_last, server) {
        return (detected, RulesetSource::Detected);
    }
    if let Some(world) = &ctx.world {
        return (world.clone(), RulesetSource::Setting);
    }
    match server.and_then(|s| ctx.known_servers.get(&s)) {
        Some(website) => (website.clone(), RulesetSource::Website),
        None => ("pvp".into(), RulesetSource::Setting),
    }
}

/// The ruleset the addon detected for a Forever character: its home's, else the one on
/// `meta.player` when it is that character or plays on the same server.
fn forever_ruleset(db: &Value, is_last: bool, server: Option<i64>) -> Option<String> {
    let player = &db[META_FIELD][PLAYER_FIELD];
    ruleset(&db[RULESET_FIELD])
        .or_else(|| player_ruleset(player, server))
        .or_else(|| if is_last { ruleset(&player[RULESET_FIELD]) } else { None })
}

/// The ruleset on a `meta.player` for a character on `server`: every character of one
/// server shares its world, so only when the player's server is that one.
fn player_ruleset(player: &Value, server: Option<i64>) -> Option<String> {
    let same_server = server.is_some() && server == int(&player[SERVER_FIELD]);
    if same_server { ruleset(&player[RULESET_FIELD]) } else { None }
}

/// One of the website's realm types; anything else is no ruleset.
fn ruleset(value: &Value) -> Option<String> {
    text(value).filter(|r| RULESETS.contains(&r.as_str()))
}

/// The character's realm type when the addon detected it, not the install's setting.
fn detected_ruleset(character: &Character) -> Option<String> {
    character.realm_type.clone().filter(|_| character.ruleset_source == Some(RulesetSource::Detected))
}

/// The account's own deaths (the `deaths` list), without demo or simulated ones and
/// without those the website sent back.
fn own_deaths(db: &Value) -> Vec<&Value> {
    values(&db["deaths"])
        .filter(|d| {
            !flag(&d["demo"])
                && !from_website(d)
                && matches!(text(&d["confidence"]).as_deref(), Some("exact") | Some("inferred"))
        })
        .collect()
}

/// Deaths other HeadHunters shared with us or passed on at login, not our own characters'.
fn shared_deaths<'a>(db: &'a Value, own: &'a BTreeSet<String>) -> impl Iterator<Item = &'a Value> + 'a {
    values(&db["reports"]).filter(move |d| {
        matches!(text(&d["origin"]).as_deref(), Some("peer") | Some("relay"))
            && !flag(&d["demo"])
            && matches!(text(&d["confidence"]).as_deref(), Some("exact") | Some("inferred"))
            && text(&d["victim"]["key"]).is_some_and(|key| !own.contains(&key))
    })
}

fn shared_death(d: &Value, client: Client) -> Option<SharedDeath> {
    let key = text(&d["victim"]["key"])?;
    let (name, realm) = split_key(&key, client);
    let race = text(&d["victim"]["race"]);
    Some(SharedDeath {
        victim: PlayerRef {
            name,
            realm,
            class: text(&d["victim"]["class"]).map(|c| c.to_lowercase()),
            faction: player_faction(&d["victim"][FACTION_FIELD], race.as_deref()),
            race: race.as_deref().and_then(map_race),
            sex: sex(&d["victim"]["sex"]),
        },
        death: death(d, client)?,
        via: text(&d["origin"]),
        relayed_by: text(&d["relayedBy"]).map(|k| split_key(&k, client).0),
        received_by: text(&d["receivedBy"]).map(|k| split_key(&k, client).0),
        received_at: int(&d["receivedAt"]),
        received_map_id: int(&d["receivedMap"]),
    })
}

/// Records the HeadHunter_Data addon brought back; the website has them already.
fn from_website(record: &Value) -> bool {
    text(&record["origin"]).as_deref() == Some("website")
}

fn death(d: &Value, client: Client) -> Option<Death> {
    let victim_level = int(&d["victim"]["level"]).filter(|l| (1..=100).contains(l))?;
    let mut attackers = Vec::new();
    if let Some(killer) = attacker(&d["killer"], "killer", client) {
        attackers.push(killer);
    }
    attackers.extend(values(&d["assists"]).filter_map(|a| attacker(a, "assist", client)));
    if attackers.is_empty() {
        return None;
    }
    attackers.truncate(10);
    let classification = text(&d["classification"])
        .filter(|c| matches!(c.as_str(), "coward" | "fair" | "giant" | "normal" | "unknown"))
        .unwrap_or_else(|| "unknown".into());
    Some(Death {
        uid: text(&d["id"]).map(|id| id.chars().take(160).collect()).unwrap_or_default(),
        t: int(&d["t"])?,
        victim_level,
        victim_class: text(&d["victim"]["class"]).map(|c| c.to_lowercase()),
        victim_race: text(&d["victim"]["race"]).as_deref().and_then(map_race),
        map_id: int(&d["mapID"]).filter(|m| *m >= 1),
        x: float(&d["x"]).filter(|v| (0.0..=1.0).contains(v)),
        y: float(&d["y"]).filter(|v| (0.0..=1.0).contains(v)),
        layer: int(&d["layer"]).filter(|l| *l >= 1),
        confidence: text(&d["confidence"])?,
        classification,
        attackers,
        shot: text(&d["shot"]).filter(|s| SHOT_STATUSES.contains(&s.as_str())),
        pressed_hp: int(&d["pressed"]["hp"]).filter(|hp| (0..=100).contains(hp)),
        pressed_mobs: d["pressed"]["mobs"].as_bool().filter(|mobs| *mobs),
    })
}

fn attacker(enemy: &Value, role: &str, client: Client) -> Option<Attacker> {
    if !enemy.is_object() {
        return None;
    }
    let level = int(&enemy["level"]);
    let race = text(&enemy["race"]);
    let mut out = Attacker {
        role: role.into(),
        skull: level == Some(-1),
        level: level.filter(|l| (1..=100).contains(l)),
        class: text(&enemy["class"]).map(|c| c.to_lowercase()),
        race: race.as_deref().and_then(map_race),
        sex: sex(&enemy["sex"]),
        faction: player_faction(&enemy[FACTION_FIELD], race.as_deref()),
        ..Attacker::default()
    };
    match text(&enemy["key"]) {
        Some(key) => {
            let (name, realm) = split_key(&key, client);
            out.name = Some(name);
            out.realm = realm;
        }
        None => {
            out.given_name = text(&enemy["name"]).map(|n| n.chars().take(40).collect());
            out.guid = text(&enemy["guid"]);
            out.guid.as_ref()?;
        }
    }
    Some(out)
}

fn catch(j: &Value, client: Client) -> Option<Catch> {
    let outlaw = text(&j["outlaw"]).filter(|o| !o.starts_with("guid:"))?;
    let (name, realm) = split_key(&outlaw, client);
    Some(Catch {
        t: int(&j["t"])?,
        outlaw: PlayerRef { name, realm, ..PlayerRef::default() },
        map_id: int(&j["mapID"]).filter(|m| *m >= 1),
        killer_name: text(&j["killer"]).map(|k| split_key(&k, client).0),
        hunter: None,
    })
}

/// The records of one addon table other HeadHunters' addons told ours about in game (website
/// WEB-123): `peer` ones, heard straight from their author, and `relay` ones passed on at
/// login catch-up that the addon confirmed from a second source (author, 2026-11-13); not
/// our own characters' and no demo ones. They go with the last played character, after
/// its own, within what an upload takes, each once by id.
struct Heard<'a> {
    table: &'static str,
    /// The field naming the HeadHunter who made it: a catch's `hunter`, a punishment's `by`.
    hunter_field: &'static str,
    sent: &'a BTreeSet<String>,
    /// A peer's record from then or before went already (`Sent.peer_catches`).
    peer_sent_before: i64,
}

impl Heard<'_> {
    /// The records not sent yet, oldest first, at most `limit`, and the ids sent after this
    /// upload: the ones sent before that the addon still keeps, and these.
    fn unsent<'v>(&self, db: &'v Value, own: &BTreeSet<String>, limit: usize) -> (Vec<&'v Value>, BTreeSet<String>) {
        let mut records: Vec<&Value> = values(&db[self.table])
            .filter(|r| {
                let origin = text(&r["origin"]);
                let heard = match origin.as_deref() {
                    Some("peer") => int(&r["t"]).is_some_and(|t| t > self.peer_sent_before),
                    Some("relay") => flag(&r["confirmed"]),
                    _ => false,
                };
                heard
                    && !flag(&r["demo"])
                    && text(&r[self.hunter_field]).is_some_and(|hunter| !own.contains(&hunter))
                    && !self.sent.contains(&id_of(r))
            })
            .collect();
        records.sort_by_key(|r| int(&r["t"]));
        records.truncate(limit);
        let kept: BTreeSet<String> = values(&db[self.table]).map(id_of).collect();
        let sent_after = self.sent.intersection(&kept).cloned().chain(records.iter().map(|r| id_of(r))).collect();
        (records, sent_after)
    }
}

/// A record's id in the addon: its `id`, else as the addon makes it, "outlaw:t" for a
/// catch and "outlaw:t:by" for a punishment.
fn id_of(r: &Value) -> String {
    text(&r["id"]).unwrap_or_else(|| {
        let id = format!("{}:{}", text(&r["outlaw"]).unwrap_or_default(), int(&r["t"]).unwrap_or(0));
        match text(&r["by"]) {
            Some(by) => format!("{id}:{by}"),
            None => id,
        }
    })
}

/// A heard catch with its hunter; one whose outlaw or hunter is known only by GUID is left out.
fn heard_catch(j: &Value, client: Client) -> Option<Catch> {
    let hunter = player_ref(&text(&j["hunter"])?, client)?;
    Some(Catch { hunter: Some(hunter), ..catch(j, client)? })
}

fn punishment(p: &Value, client: Client) -> Option<Punishment> {
    let kind = text(&p["kind"]).filter(|k| matches!(k.as_str(), "bully" | "deadbeat"))?;
    let outlaw = text(&p["outlaw"]).filter(|o| !o.starts_with("guid:"))?;
    let (name, realm) = split_key(&outlaw, client);
    Some(Punishment {
        t: int(&p["t"])?,
        outlaw: PlayerRef { name, realm, ..PlayerRef::default() },
        kind,
        map_id: int(&p["map"]).or_else(|| int(&p["mapID"])).filter(|m| *m >= 1),
        killer_name: text(&p["killer"]).map(|k| split_key(&k, client).0),
        hunter: None,
    })
}

/// Another HeadHunter's punishment with its punisher; one whose outlaw or punisher is
/// known only by GUID is left out.
fn heard_punishment(p: &Value, client: Client) -> Option<Punishment> {
    let hunter = player_ref(&text(&p["by"])?, client)?;
    Some(Punishment { hunter: Some(hunter), ..punishment(p, client)? })
}

fn duel(d: &Value, client: Client) -> Option<Duel> {
    let player = |side: &str| -> Option<PlayerRef> {
        let (name, realm) = split_key(&text(&d[side])?, client);
        let race = text(&d[format!("{side}Race")]);
        Some(PlayerRef {
            name,
            realm,
            class: text(&d[format!("{side}Class")]).map(|c| c.to_lowercase()),
            faction: duelist_faction(&d[FACTION_FIELD], race.as_deref()),
            race: race.as_deref().and_then(map_race),
            sex: sex(&d[format!("{side}Sex")]),
        })
    };
    Some(Duel {
        t: int(&d["t"])?,
        winner: player("winner")?,
        loser: player("loser")?,
        winner_level: int(&d["winnerLevel"]).filter(|l| (1..=100).contains(l))?,
        loser_level: int(&d["loserLevel"]).filter(|l| (1..=100).contains(l))?,
        map_id: int(&d["mapID"]).filter(|m| *m >= 1),
        retreat: flag(&d["retreat"]),
        faction: faction(&d[FACTION_FIELD]),
    })
}

fn bounty_event(e: &Value, client: Client) -> Option<BountyEvent> {
    let kind = match text(&e["reason"])?.as_str() {
        reason @ ("join" | "catch" | "decline") => reason.to_string(),
        "bully" | "deadbeat" => "punish".to_string(),
        _ => return None,
    };
    let outlaw_name = text(&e["outlaw"]).filter(|o| o != "?");
    Some(BountyEvent {
        t: int(&e["t"])?,
        bounty: int(&e["delta"])?.clamp(-1, 20),
        total_after: int(&e["total"]).filter(|t| *t >= 0),
        outlaw_rank: text(&e["rank"]).as_deref().and_then(map_outlaw_rank),
        outlaw: outlaw_name.as_ref().map(|o| {
            let (name, realm) = split_key(o, client);
            PlayerRef { name, realm, ..PlayerRef::default() }
        }),
        outlaw_name: outlaw_name.map(|o| o.chars().take(80).collect()),
        kind,
    })
}

/// A plain player key; a Forever killer known only by the given name ("guid:...") is left out.
pub(crate) fn player_ref(key: &str, client: Client) -> Option<PlayerRef> {
    if key.starts_with("guid:") {
        return None;
    }
    let (name, realm) = split_key(key, client);
    Some(PlayerRef { name, realm, ..PlayerRef::default() })
}

fn bounty_poster(p: &Value, client: Client) -> Option<BountyPoster> {
    Some(BountyPoster {
        t: int(&p["t"])?,
        owner: player_ref(&text(&p["owner"])?, client)?,
        target: player_ref(&text(&p["target"])?, client)?,
        reason: int(&p["reason"]).filter(|r| (1..=4).contains(r))?,
        gold: int(&p["gold"]).filter(|g| *g >= 1)?,
        until: int(&p["until"])?,
    })
}

fn bounty_payment(p: &Value, client: Client) -> Option<BountyPayment> {
    // The poster id is "<owner>:<time>"; player keys never hold a colon
    let (owner, poster_t) = text(&p["posterId"])?.rsplit_once(':').map(|(o, t)| (o.to_string(), t.to_string()))?;
    Some(BountyPayment {
        t: int(&p["t"])?,
        poster_owner: player_ref(&owner, client)?,
        poster_t: poster_t.parse().ok()?,
        hunter: player_ref(&text(&p["hunter"])?, client)?,
        status: text(&p["status"]).filter(|s| matches!(s.as_str(), "claimed" | "paid" | "unpaid"))?,
        claimed_at: int(&p["claimedAt"])?,
    })
}

fn event_result(r: &Value) -> Option<EventResult> {
    Some(EventResult {
        tournament: text(&r["tournament"])?,
        round: int(&r["round"]).filter(|n| *n >= 1)?,
        r#match: int(&r["match"]).filter(|n| *n >= 1)?,
        entrant_a: text(&r["a"])?,
        entrant_b: text(&r["b"])?,
        wins_a: int(&r["winsA"]).unwrap_or(0),
        wins_b: int(&r["winsB"]).unwrap_or(0),
        forfeit: text(&r["forfeit"]).filter(|f| f == "a" || f == "b"),
        t: int(&r["t"])?,
    })
}

fn zone_list(db: &Value) -> Vec<Zone> {
    let Some(map) = db[ZONES_FIELD].as_object() else { return Vec::new() };
    let mut zones: Vec<Zone> = map
        .iter()
        .filter_map(|(id, z)| {
            Some(Zone {
                map_id: id.parse().ok().filter(|m: &i64| *m >= 1)?,
                name: text(&z["name"])?.chars().take(80).collect(),
                continent_map_id: int(&z["continent"]).filter(|c| *c >= 1),
                locale: text(&z["locale"]).map(|l| l.chars().take(8).collect()),
            })
        })
        .collect();
    zones.sort_by_key(|z| z.map_id);
    zones
}

/// Records newer than `after`, oldest first, at most `limit` (the rest go next time).
fn newest_first_limited<'a>(records: impl Iterator<Item = &'a Value>, after: i64, limit: usize) -> Vec<&'a Value> {
    let mut list: Vec<&Value> = records.filter(|r| int(&r["t"]).is_some_and(|t| t > after)).collect();
    list.sort_by_key(|r| int(&r["t"]));
    list.truncate(limit);
    list
}

fn glass(g: &Value, client: Client) -> Option<Glass> {
    Some(Glass {
        outlaw: player_ref(&text(&g["outlaw"])?, client)?,
        caught_at: int(&g["caughtAt"])?,
        by: player_ref(&text(&g["by"])?, client)?,
        t: int(&g["t"])?,
        popup: g["popup"].as_bool().unwrap_or(false),
    })
}

/// Like `newest_first_limited`, but a cut never splits one second: the kills after the
/// cut that share its last second would never be sent (`sent` keeps only the time), so
/// that second waits for the next upload, unless it alone is over the limit.
fn whole_seconds_limited<'a>(records: impl Iterator<Item = &'a Value>, after: i64, limit: usize) -> Vec<&'a Value> {
    let mut list: Vec<&Value> = records.filter(|r| int(&r["t"]).is_some_and(|t| t > after)).collect();
    list.sort_by_key(|r| (int(&r["t"]), int(&r["seq"])));
    if list.len() > limit {
        let cut = int(&list[limit]["t"]);
        let whole = list[..limit].iter().filter(|r| int(&r["t"]) != cut).count();
        list.truncate(if whole > 0 { whole } else { limit });
    }
    list
}

fn honor_kill(k: &Value, client: Client) -> Option<HonorKill> {
    Some(HonorKill {
        t: int(&k["t"])?,
        seq: int(&k["seq"]).filter(|s| (1..=1000).contains(s)).unwrap_or(1),
        map_id: int(&k["mapID"]).filter(|m| *m >= 1),
        x: float(&k["x"]).filter(|v| (0.0..=1.0).contains(v)),
        y: float(&k["y"]).filter(|v| (0.0..=1.0).contains(v)),
        layer: int(&k["layer"]).filter(|l| *l >= 1),
        victim: text(&k["victim"]).and_then(|v| player_ref(&v, client)),
        honor: int(&k["honor"]).filter(|h| (0..=10000).contains(h)),
    })
}

fn witness_record(w: &Value, client: Client) -> Option<WitnessRecord> {
    Some(WitnessRecord {
        t: int(&w["t"])?,
        outlaw: player_ref(&text(&w["outlaw"])?, client)?,
        map_id: int(&w["mapID"]).filter(|m| *m >= 1),
        x: float(&w["x"]).filter(|v| (0.0..=1.0).contains(v)),
        y: float(&w["y"]).filter(|v| (0.0..=1.0).contains(v)),
        killer: text(&w["killer"]).and_then(|k| player_ref(&k, client)),
    })
}

fn gang_action(a: &Value, client: Client) -> Option<GangAction> {
    let player = |field: &str| text(&a[field]).and_then(|p| player_ref(&p, client)).filter(|p| p.name.chars().count() <= 80);
    Some(GangAction {
        uid: text(&a["uid"]).filter(|u| u.chars().count() <= 96)?,
        kind: text(&a["kind"]).filter(|k| GANG_ACTION_KINDS.contains(&k.as_str()))?,
        t: int(&a["t"]).filter(|t| *t >= 1)?,
        name: text(&a["name"]).map(|n| n.chars().take(64).collect()),
        player: player("player"),
        leader: player("leader"),
        chat_channel: text(&a["chatChannel"]).filter(|c| c.chars().count() <= 32),
        chat_password: text(&a["chatPassword"]).filter(|c| c.chars().count() <= 32),
    })
}

/// The character's finished wars ended after `after`, the oldest first, at most `limit`.
/// A war still going has no end and waits for it.
fn ended_wars<'a>(wars: &'a Value, key: &str, after: i64, limit: usize) -> Vec<&'a Value> {
    let mut list: Vec<&Value> = values(wars)
        .filter(|w| text(&w["by"]).as_deref() == Some(key) && int(&w["ended"]).is_some_and(|e| e > after))
        .collect();
    list.sort_by_key(|w| int(&w["ended"]));
    list.truncate(limit);
    list
}

fn war(w: &Value, client: Client) -> Option<War> {
    let mut layers: Vec<i64> = values(&w["layers"]).filter_map(int).filter(|l| *l >= 1).collect();
    layers.sort_unstable();
    layers.dedup();
    layers.truncate(20);
    let mut fighters: Vec<WarFighter> = w["fighters"]
        .as_object()
        .map(|fighters| fighters.iter().filter_map(|(key, f)| war_fighter(key, f, client)).collect())
        .unwrap_or_default();
    fighters.sort_by(|a, b| (a.first, &a.name).cmp(&(b.first, &b.name)));
    fighters.truncate(MAX_WAR_FIGHTERS);
    Some(War {
        uid: text(&w["id"])?.chars().take(160).collect(),
        map_id: int(&w["zone"]).filter(|m| *m >= 1)?,
        started: int(&w["started"])?,
        ended: int(&w["ended"])?,
        peak_fire: int(&w["peak"]).map(|p| p.clamp(1, MAX_PEAK_FIRE)).unwrap_or(1),
        layers,
        kills: int(&w["kills"]).filter(|k| *k >= 0).unwrap_or(0),
        honor: int(&w["honor"]).filter(|h| *h >= 0).unwrap_or(0),
        deaths: int(&w["deaths"]).filter(|d| *d >= 0).unwrap_or(0),
        present: w["present"].as_bool(),
        fighters,
    })
}

fn war_fighter(key: &str, f: &Value, client: Client) -> Option<WarFighter> {
    let player = player_ref(key, client)?;
    let side = text(&f["side"]).filter(|s| s == "ally" || s == "enemy")?;
    let race = text(&f["race"]);
    Some(WarFighter {
        name: player.name,
        realm: player.realm,
        side,
        faction: faction(&f[FACTION_FIELD]),
        class: text(&f["class"]).map(|c| c.to_lowercase()),
        race: race.as_deref().and_then(map_race),
        level: int(&f["level"]).filter(|l| (1..=100).contains(l)),
        guild: text(&f["guild"]).map(|g| g.chars().take(64).collect()),
        first: int(&f["first"])?,
        last: int(&f["last"])?,
        proven: f["proven"].as_bool(),
    })
}

fn max_t(records: &[&Value], already: i64) -> i64 {
    records.iter().filter_map(|r| int(&r["t"])).max().unwrap_or(already).max(already)
}

/// "Name-Realm" on Era; Forever keys ("Given Family") have no realm.
pub fn split_key(key: &str, client: Client) -> (String, Option<String>) {
    match (client, key.split_once('-')) {
        (Client::Era, Some((name, realm))) if !realm.is_empty() => (name.to_string(), Some(realm.to_string())),
        _ => (key.to_string(), None),
    }
}

fn race_entry(race: &str) -> Option<&'static (&'static str, &'static str, Option<&'static str>)> {
    RACES.iter().find(|(token, _, _)| *token == race)
}

/// The addon's enemies (key -> record) seen after `after`, oldest first, at most `limit`,
/// so the next upload goes on from the last one sent.
fn oldest_seen_limited(enemies: &Value, after: i64, limit: usize) -> Vec<(String, Value)> {
    let Some(map) = enemies.as_object() else { return Vec::new() };
    let mut seen: Vec<(String, Value)> = map
        .iter()
        .filter(|(_, e)| int(&e["lastSeen"]).unwrap_or(0) > after)
        .map(|(key, e)| (key.clone(), e.clone()))
        .collect();
    seen.sort_by_key(|(_, e)| int(&e["lastSeen"]).unwrap_or(0));
    seen.truncate(limit);
    seen
}

/// An enemy the addon saw, for the website to fill in what it lacks; only one with
/// something to tell (sex, race or class).
fn known_player(key: &str, enemy: &Value, client: Client) -> Option<PlayerRef> {
    let (name, realm) = split_key(key, client);
    let race = text(&enemy["race"]);
    let player = PlayerRef {
        name,
        realm,
        class: text(&enemy["class"]).map(|c| c.to_lowercase()),
        faction: player_faction(&enemy[FACTION_FIELD], race.as_deref()),
        race: race.as_deref().and_then(map_race),
        sex: sex(&enemy["sex"]),
    };
    (player.sex.is_some() || player.race.is_some() || player.class.is_some()).then_some(player)
}

/// What a killer's or assist's record lacks (sex, race, class), from the addon's enemy
/// record of that player: it may have seen them up close after the death.
fn fill_from_enemy(attacker: &mut Attacker, enemies: &Value, client: Client) {
    let Some(name) = attacker.name.as_ref() else { return };
    let key = match (client, attacker.realm.as_ref()) {
        (Client::Era, Some(realm)) => format!("{name}-{realm}"),
        _ => name.clone(),
    };
    let enemy = &enemies[key.as_str()];
    if !enemy.is_object() {
        return;
    }
    attacker.sex = attacker.sex.or_else(|| sex(&enemy["sex"]));
    if attacker.race.is_none() {
        attacker.race = text(&enemy["race"]).as_deref().and_then(map_race);
    }
    if attacker.class.is_none() {
        attacker.class = text(&enemy["class"]).map(|c| c.to_lowercase());
    }
}

/// The game's sex as the website takes it: 2 male, 3 female, else nothing.
fn sex(value: &Value) -> Option<i64> {
    int(value).filter(|s| *s == 2 || *s == 3)
}

/// The addon's race tokens to the website's names.
pub fn map_race(race: &str) -> Option<String> {
    race_entry(race).map(|(_, name, _)| name.to_string())
}

pub fn faction_of_race(race: &str) -> Option<String> {
    race_entry(race).and_then(|(_, _, faction)| faction.map(String::from))
}

/// The game's faction as the website names it; anything else is dropped.
fn faction(v: &Value) -> Option<String> {
    text(v).map(|f| f.to_lowercase()).filter(|f| FACTIONS.contains(&f.as_str()))
}

/// The faction the game gave, else the one the race tells.
fn player_faction(given: &Value, race: Option<&str>) -> Option<String> {
    faction(given).or_else(|| race.and_then(faction_of_race))
}

/// A duel names one faction for both sides and duels can cross factions, so the race
/// wins; the duel's faction only when the race does not tell (Skyborne).
fn duelist_faction(duel_faction: &Value, race: Option<&str>) -> Option<String> {
    race.and_then(faction_of_race).or_else(|| faction(duel_faction))
}

fn map_outlaw_rank(rank: &str) -> Option<String> {
    let mapped = match rank {
        "ganker" => "ganker",
        "outlaw" => "outlaw",
        "desperado" => "desperado",
        "mostwanted" => "most_wanted",
        "deadoralive" => "dead_or_alive",
        _ => return None,
    };
    Some(mapped.into())
}

pub(crate) fn values(v: &Value) -> Box<dyn Iterator<Item = &Value> + '_> {
    match v {
        Value::Array(list) => Box::new(list.iter()),
        Value::Object(map) => Box::new(map.values()),
        _ => Box::new(std::iter::empty()),
    }
}

pub(crate) fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

pub(crate) fn int(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))
}

fn float(v: &Value) -> Option<f64> {
    v.as_f64()
}

fn flag(v: &Value) -> bool {
    v.as_bool().unwrap_or(false)
}

/// Grouping helper for the status screen: characters found in a file.
pub fn characters_in(db: &Value) -> BTreeMap<String, bool> {
    let mut found: BTreeMap<String, bool> = own_deaths(db).iter().filter_map(|d| text(&d["victim"]["key"])).map(|k| (k, false)).collect();
    if let Some(last) = text(&db[META_FIELD][PLAYER_FIELD]["key"]) {
        found.insert(last, true);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ctx(client: Client) -> Context {
        Context { client: Some(client), region: Some("us".into()), world: Some("pvp".into()), known_servers: BTreeMap::new(), realm_ids: BTreeMap::new(), addon_version: "0.1.4".into() }
    }

    /// Servers the website knows, all PvP.
    fn known(numbers: &[i64]) -> BTreeMap<i64, String> {
        numbers.iter().map(|number| (*number, "pvp".to_string())).collect()
    }

    /// Made-up players only (never the author's characters).
    fn era_db() -> Value {
        json!({
            "meta": {
                "region": "eu", "client": "era",
                "player": { "key": "Tessa-Firemaw", "realm": "Firemaw", "class": "PRIEST", "race": "Scourge", "sex": 3, "level": 42, "faction": "Horde", "guild": "Night Watch" }
            },
            "deaths": [
                { "id": "Tessa-Firemaw:100", "t": 100, "victim": { "key": "Tessa-Firemaw", "level": 41, "class": "PRIEST", "race": "Scourge" },
                  "killer": { "key": "Brute-Firemaw", "level": -1, "class": "WARRIOR", "race": "Human", "sex": 3 },
                  "assists": [ { "name": "Sly", "guid": "Player-1-ABC", "level": 58, "class": "ROGUE", "race": "NightElf" } ],
                  "mapID": 1434, "x": 0.5, "y": 0.25, "confidence": "exact", "classification": "coward", "shot": "taken",
                  "pressed": { "hp": 20, "mobs": true } },
                { "id": "Alt-Firemaw:200", "t": 200, "victim": { "key": "Alt-Firemaw", "level": 20, "class": "MAGE", "race": "Troll" },
                  "killer": { "key": "Brute-Firemaw", "level": 30, "race": "Human" },
                  "mapID": 1413, "confidence": "inferred", "classification": "normal", "shot": "bogus" },
                { "id": "Tessa-Firemaw:300", "t": 300, "victim": { "key": "Tessa-Firemaw", "level": 42 },
                  "killer": { "key": "Fake-Firemaw", "level": 60 }, "confidence": "sim", "classification": "fair" },
                { "id": "Tessa-Firemaw:400:demo", "t": 400, "demo": true, "victim": { "key": "Tessa-Firemaw", "level": 42 },
                  "killer": { "key": "Demo-Firemaw", "level": 60 }, "confidence": "exact", "classification": "fair" }
            ],
            "justice": {
                "Brute-Firemaw:150": { "outlaw": "Brute-Firemaw", "t": 150, "mapID": 1434, "killer": "Tessa-Firemaw", "hunter": "Tessa-Firemaw", "origin": "local" },
                "guid:X:160": { "outlaw": "guid:Player-1-X", "t": 160, "hunter": "Tessa-Firemaw", "origin": "local" },
                "Other-Firemaw:170": { "outlaw": "Other-Firemaw", "t": 170, "hunter": "Someone-Firemaw", "origin": "peer" }
            },
            "duels": {
                "A-Firemaw>B-Firemaw:120": { "winner": "A-Firemaw", "loser": "B-Firemaw", "t": 120, "faction": "Horde",
                  "winnerClass": "SHAMAN", "winnerRace": "Orc", "winnerSex": 2, "winnerLevel": 40, "loserClass": "MAGE", "loserRace": "Troll", "loserLevel": 38, "mapID": 1413, "origin": "local", "retreat": true },
                "C-Firemaw>D-Firemaw:130": { "winner": "C-Firemaw", "loser": "D-Firemaw", "t": 130, "winnerLevel": 40, "loserLevel": 40, "origin": "peer" },
                "E-Firemaw>F-Firemaw:140": { "winner": "E-Firemaw", "loser": "F-Firemaw", "t": 140, "winnerLevel": 40, "loserLevel": 40, "origin": "local", "demo": true }
            },
            "marks": { "total": 6, "events": [
                { "t": 150, "delta": 5, "reason": "catch", "outlaw": "Brute", "rank": "outlaw", "total": 5, "hunter": "Tessa-Firemaw" },
                { "t": 155, "delta": 1, "reason": "join", "outlaw": "Brute", "rank": "mostwanted", "total": 6 },
                { "t": 156, "delta": 0, "reason": "skip", "outlaw": "Low", "total": 6 },
                { "t": 157, "delta": 1, "reason": "join", "outlaw": "X", "total": 7, "hunter": "Alt-Firemaw" }
            ] },
            "demoMarks": { "total": 99, "events": [] },
            "zones": { "1434": { "name": "Stranglethorn Vale", "continent": 1415, "locale": "enUS" }, "1413": { "name": "The Barrens", "continent": 1414 } }
        })
    }

    fn by_key<'a>(uploads: &'a [CharacterUpload], key: &str) -> &'a CharacterUpload {
        uploads.iter().find(|u| u.key == key).expect(key)
    }

    #[test]
    fn one_upload_per_character_with_the_right_records() {
        let uploads = build(&era_db(), &ctx(Client::Era), |_| Sent::default()).unwrap();
        assert_eq!(uploads.len(), 2);

        let main = &by_key(&uploads, "Tessa-Firemaw").payload;
        assert_eq!(main.character.name, "Tessa");
        assert_eq!(main.character.realm.as_deref(), Some("Firemaw"));
        assert_eq!(main.character.region, "eu");
        assert_eq!(main.character.faction.as_deref(), Some("horde"));
        assert_eq!(main.character.race.as_deref(), Some("undead"));
        assert_eq!(main.character.class.as_deref(), Some("priest"));
        assert_eq!(main.character.realm_type, None);
        assert_eq!(main.deaths.len(), 1, "sim and demo deaths stay home");
        assert_eq!(main.catches.len(), 2, "our own and a peer's catch, no guid outlaw");
        assert_eq!(main.duels.len(), 2, "our own and shared duels, no demo");
        assert_eq!(main.bounty_events.len(), 2, "own and hunter-less events, no skip");
        assert_eq!(main.zones.len(), 2);

        let alt = &by_key(&uploads, "Alt-Firemaw").payload;
        assert_eq!(alt.character.name, "Alt");
        assert_eq!(alt.character.faction.as_deref(), Some("horde"));
        assert_eq!(alt.deaths.len(), 1);
        assert_eq!(alt.bounty_events.len(), 1);
        assert!(alt.duels.is_empty() && alt.zones.is_empty(), "duels and zones go with the last played character");
    }

    #[test]
    fn sends_the_catches_heard_from_peers_with_their_hunter_once() {
        let mut db = era_db();
        let justice = db["justice"].as_object_mut().unwrap();
        justice.insert("Relayed-Firemaw:180".into(), json!({ "outlaw": "Relayed-Firemaw", "t": 180, "hunter": "Someone-Firemaw", "origin": "relay" }));
        justice.insert("Confirmed-Firemaw:120".into(), json!({ "id": "Confirmed-Firemaw:120", "outlaw": "Confirmed-Firemaw", "t": 120, "hunter": "Other-Firemaw", "origin": "relay", "confirmed": true }));
        justice.insert("Demo-Firemaw:190".into(), json!({ "outlaw": "Demo-Firemaw", "t": 190, "hunter": "Someone-Firemaw", "origin": "peer", "demo": true }));
        justice.insert("Mine-Firemaw:195".into(), json!({ "outlaw": "Mine-Firemaw", "t": 195, "hunter": "Alt-Firemaw", "origin": "peer" }));

        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        let main = by_key(&uploads, "Tessa-Firemaw");
        let own = main.payload.catches.iter().find(|c| c.t == 150).unwrap();
        let heard = main.payload.catches.iter().find(|c| c.t == 170).unwrap();
        assert_eq!(main.payload.catches.len(), 3, "a confirmed relayed one, no unconfirmed relayed, demo or own characters' peer catches");
        let relayed = main.payload.catches.iter().find(|c| c.t == 120).unwrap();
        assert_eq!(relayed.hunter.as_ref().map(|h| h.name.as_str()), Some("Other"));
        assert!(main.sent_after.heard_catches.contains("Confirmed-Firemaw:120"));
        assert!(main.sent_after.heard_catches.contains("Other-Firemaw:170"), "a peer's by its id too");
        assert_eq!(own.hunter, None);
        assert_eq!(heard.outlaw.name, "Other");
        assert_eq!(heard.hunter.as_ref().map(|h| h.name.as_str()), Some("Someone"));
        assert_eq!(heard.hunter.as_ref().and_then(|h| h.realm.as_deref()), Some("Firemaw"));
        assert_eq!(main.sent_after.peer_catches, 0, "no longer moves");
        assert_eq!(main.sent_after.catches, 160);
        assert!(by_key(&uploads, "Alt-Firemaw").payload.catches.is_empty(), "only with the last character");

        let sent: BTreeMap<String, Sent> = uploads.iter().map(|u| (u.key.clone(), u.sent_after.clone())).collect();
        let again = build(&db, &ctx(Client::Era), |key| sent.get(key).cloned().unwrap_or_default()).unwrap();
        assert!(again.iter().all(|u| u.payload.catches.is_empty()), "each catch once");

        db["meta"]["player"]["key"] = json!("Alt-Firemaw");
        let switched = build(&db, &ctx(Client::Era), |key| sent.get(key).cloned().unwrap_or_default()).unwrap();
        assert!(switched.iter().all(|u| u.payload.catches.is_empty()), "not again after playing another character");

        let mut later = db.clone();
        later["justice"]["Relayed-Firemaw:180"]["confirmed"] = json!(true);
        let confirmed_later = build(&later, &ctx(Client::Era), |key| sent.get(key).cloned().unwrap_or_default()).unwrap();
        let late = by_key(&confirmed_later, "Alt-Firemaw");
        assert_eq!(late.payload.catches.iter().map(|c| c.t).collect::<Vec<_>>(), vec![180], "confirmed after newer catches went, still sent once");
    }

    #[test]
    fn sends_a_relayed_catch_turned_into_a_peers_after_newer_ones_went_and_no_peer_catch_1_0_3_sent() {
        let mut db = era_db();
        let justice = db["justice"].as_object_mut().unwrap();
        justice.insert("Old-Firemaw:110".into(), json!({ "outlaw": "Old-Firemaw", "t": 110, "hunter": "Someone-Firemaw", "origin": "peer" }));
        justice.insert("Late-Firemaw:130".into(), json!({ "outlaw": "Late-Firemaw", "t": 130, "hunter": "Someone-Firemaw", "origin": "relay" }));
        let sent_by_1_0_3 = Sent { peer_catches: 120, ..Sent::default() };

        let uploads = build(&db, &ctx(Client::Era), |_| sent_by_1_0_3.clone()).unwrap();
        let main = by_key(&uploads, "Tessa-Firemaw");
        assert_eq!(main.payload.catches.iter().filter(|c| c.hunter.is_some()).map(|c| c.t).collect::<Vec<_>>(), vec![170], "not the 1.0.3 one, nor the unconfirmed relayed one");

        let sent: BTreeMap<String, Sent> = uploads.iter().map(|u| (u.key.clone(), u.sent_after.clone())).collect();
        db["justice"]["Late-Firemaw:130"]["origin"] = json!("peer");
        let later = build(&db, &ctx(Client::Era), |key| sent.get(key).cloned().unwrap_or_default()).unwrap();
        let late = by_key(&later, "Tessa-Firemaw");
        assert_eq!(late.payload.catches.iter().map(|c| c.t).collect::<Vec<_>>(), vec![130], "heard first-hand after a newer peer's went");
    }

    #[test]
    fn maps_deaths_attackers_and_events_to_the_website_names() {
        let uploads = build(&era_db(), &ctx(Client::Era), |_| Sent::default()).unwrap();
        let main = &by_key(&uploads, "Tessa-Firemaw").payload;

        let death = &main.deaths[0];
        assert_eq!(death.uid, "Tessa-Firemaw:100");
        assert_eq!(death.victim_race.as_deref(), Some("undead"));
        assert_eq!(death.map_id, Some(1434));
        let killer = &death.attackers[0];
        assert_eq!((killer.role.as_str(), killer.name.as_deref(), killer.realm.as_deref()), ("killer", Some("Brute"), Some("Firemaw")));
        assert!(killer.skull && killer.level.is_none());
        assert_eq!(killer.faction.as_deref(), Some("alliance"));
        assert_eq!(killer.sex, Some(3), "the killer's sex, for the race icon by gender");
        let assist = &death.attackers[1];
        assert_eq!((assist.name.as_deref(), assist.given_name.as_deref(), assist.guid.as_deref()), (None, Some("Sly"), Some("Player-1-ABC")));
        assert_eq!(assist.race.as_deref(), Some("night_elf"));

        let duel = &main.duels[0];
        assert_eq!((duel.winner.name.as_str(), duel.winner.race.as_deref(), duel.faction.as_deref()), ("A", Some("orc"), Some("horde")));
        assert!(duel.retreat);
        assert_eq!((duel.winner.sex, duel.loser.sex), (Some(2), None), "a sex the addon did not see stays out");

        let join = main.bounty_events.iter().find(|e| e.kind == "join").unwrap();
        assert_eq!(join.outlaw_rank.as_deref(), Some("most_wanted"));
        assert_eq!(join.outlaw.as_ref().unwrap().name, "Brute");

        let json = serde_json::to_value(main).unwrap();
        assert_eq!(json["bounty_events"][0]["type"], "catch");
        assert_eq!(json["character"]["realm_type"], serde_json::Value::Null);
        assert!(json["deaths"][0]["attackers"][1].get("skull").is_none(), "skull only when true");
        assert_eq!(death.shot.as_deref(), Some("taken"), "the screenshot status of the death");
        assert_eq!((death.pressed_hp, death.pressed_mobs), (Some(20), Some(true)), "Pressed from the addon");
        let alt = &by_key(&uploads, "Alt-Firemaw").payload;
        assert_eq!(alt.deaths[0].shot, None, "an unknown status stays out");
        assert_eq!((alt.deaths[0].pressed_hp, alt.deaths[0].pressed_mobs), (None, None), "not pressed");
        assert!(serde_json::to_value(alt).unwrap()["deaths"][0].get("shot").is_none(), "left out, not null");
    }

    #[test]
    fn sends_only_what_is_newer_than_last_time() {
        let first = build(&era_db(), &ctx(Client::Era), |_| Sent::default()).unwrap();
        let sent: BTreeMap<String, Sent> = first.iter().map(|u| (u.key.clone(), u.sent_after.clone())).collect();

        let again = build(&era_db(), &ctx(Client::Era), |key| sent.get(key).cloned().unwrap_or_default()).unwrap();
        assert!(again.is_empty(), "nothing new, nothing sent");

        let mut db = era_db();
        db["deaths"].as_array_mut().unwrap().push(json!({ "id": "Tessa-Firemaw:900", "t": 900, "victim": { "key": "Tessa-Firemaw", "level": 42 },
            "killer": { "key": "New-Firemaw", "level": 44 }, "confidence": "exact", "classification": "fair" }));
        let later = build(&db, &ctx(Client::Era), |key| sent.get(key).cloned().unwrap_or_default()).unwrap();
        assert_eq!(later.len(), 1);
        assert_eq!(later[0].payload.deaths.len(), 1);
        assert_eq!(later[0].payload.deaths[0].t, 900);
        assert!(later[0].payload.zones.is_empty(), "zones already sent");
    }

    #[test]
    fn sends_the_players_bounties_with_the_last_character() {
        let mut db = era_db();
        db["posters"] = json!({
            "Tessa-Firemaw:500": { "id": "Tessa-Firemaw:500", "owner": "Tessa-Firemaw", "target": "Brute-Firemaw", "reason": 1,
              "gold": 20000, "until": 259700, "t": 500, "origin": "local" },
            "Tessa-Firemaw:600": { "owner": "Tessa-Firemaw", "target": "guid:Player-1-X", "reason": 2, "gold": 20000, "until": 9000, "t": 600 },
            "Mira-Firemaw:550": { "id": "Mira-Firemaw:550", "owner": "Mira-Firemaw", "target": "Brute-Firemaw", "reason": 3,
              "gold": 30000, "until": 90000, "t": 550, "origin": "website" }
        });
        db["bountyPay"] = json!({
            "Tessa-Firemaw:500": { "posterId": "Tessa-Firemaw:500", "hunter": "Kestrel-Firemaw", "status": "unpaid",
              "claimedAt": 700, "t": 800, "origin": "peer" }
        });
        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        let main = by_key(&uploads, "Tessa-Firemaw");
        assert_eq!(main.payload.bounty_posters.len(), 1, "a given-name-only target and a website poster are left out");
        let poster = &main.payload.bounty_posters[0];
        assert_eq!((poster.owner.name.as_str(), poster.target.name.as_str()), ("Tessa", "Brute"));
        assert_eq!((poster.gold, poster.until, poster.reason), (20000, 259700, 1));
        let pay = &main.payload.bounty_payments[0];
        assert_eq!((pay.poster_owner.name.as_str(), pay.poster_t), ("Tessa", 500));
        assert_eq!((pay.hunter.name.as_str(), pay.status.as_str(), pay.claimed_at, pay.t), ("Kestrel", "unpaid", 700, 800));
        assert_eq!((main.sent_after.posters, main.sent_after.payments), (600, 800));
        assert!(by_key(&uploads, "Alt-Firemaw").payload.bounty_posters.is_empty(), "only with the last character");
    }

    #[test]
    fn sends_an_own_poster_again_once_its_end_moved() {
        let mut db = era_db();
        db["posters"] = json!({
            "Tessa-Firemaw:500": { "id": "Tessa-Firemaw:500", "owner": "Tessa-Firemaw", "target": "Brute-Firemaw", "reason": 1,
              "gold": 20000, "until": 259700, "t": 500, "origin": "local" }
        });
        let first = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        assert_eq!(by_key(&first, "Tessa-Firemaw").sent_after.poster_ends.get(&500), Some(&259700), "its end kept");
        let sent: BTreeMap<String, Sent> = first.iter().map(|u| (u.key.clone(), u.sent_after.clone())).collect();

        let again = build(&db, &ctx(Client::Era), |key| sent.get(key).cloned().unwrap_or_default()).unwrap();
        assert!(again.iter().all(|u| u.payload.bounty_posters.is_empty()), "nothing moved, nothing sent again");

        db["posters"]["Tessa-Firemaw:500"]["until"] = json!(900);
        let later = build(&db, &ctx(Client::Era), |key| sent.get(key).cloned().unwrap_or_default()).unwrap();
        let main = by_key(&later, "Tessa-Firemaw");
        assert_eq!(main.payload.bounty_posters.len(), 1, "removed in game: sent again");
        assert_eq!(main.payload.bounty_posters[0].until, 900);
        assert_eq!(main.sent_after.poster_ends.get(&500), Some(&900));
    }

    #[test]
    fn sends_an_own_poster_sent_before_its_end_was_kept_once_more() {
        let mut db = era_db();
        db["posters"] = json!({
            "Tessa-Firemaw:500": { "id": "Tessa-Firemaw:500", "owner": "Tessa-Firemaw", "target": "Brute-Firemaw", "reason": 1,
              "gold": 20000, "until": 900, "t": 500, "origin": "local" },
            "Alt-Firemaw:520": { "id": "Alt-Firemaw:520", "owner": "Alt-Firemaw", "target": "Brute-Firemaw", "reason": 1,
              "gold": 20000, "until": 950, "t": 520, "origin": "local" }
        });
        let uploads = build(&db, &ctx(Client::Era), |_| Sent { posters: 600, ..Sent::default() }).unwrap();
        let main = by_key(&uploads, "Tessa-Firemaw");
        assert_eq!(main.payload.bounty_posters.len(), 1, "an older version's upload kept no end: once more");
        assert_eq!(main.payload.bounty_posters[0].until, 900);
        let alt = by_key(&uploads, "Alt-Firemaw");
        assert_eq!(alt.payload.bounty_posters.len(), 1, "an alt's own poster goes with the alt, its owner");
        assert_eq!(alt.payload.bounty_posters[0].owner.name, "Alt");
    }

    #[test]
    fn sends_the_tournament_results_the_character_confirmed() {
        let mut db = era_db();
        db["eventResults"] = json!({
            "gatebrawl:1:2": { "tournament": "gatebrawl", "round": 1, "match": 2, "a": "p1", "b": "p2", "winsA": 2, "winsB": 1,
              "t": 900, "organizer": "Tessa-Firemaw", "origin": "local" },
            "gatebrawl:1:3": { "tournament": "gatebrawl", "round": 1, "match": 3, "a": "p5", "b": "p6", "winsA": 0, "winsB": 0,
              "forfeit": "b", "t": 950, "organizer": "Tessa-Firemaw", "origin": "local" },
            "gatebrawl:1:4": { "tournament": "gatebrawl", "round": 1, "match": 4, "a": "p7", "b": "p8", "winsA": 2, "winsB": 0,
              "t": 960, "organizer": "Other-Firemaw", "origin": "peer" }
        });
        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        let main = by_key(&uploads, "Tessa-Firemaw");
        assert_eq!(main.payload.event_results.len(), 2, "only our own, confirmed here");
        let no_show = main.payload.event_results.iter().find(|r| r.r#match == 3).unwrap();
        assert_eq!((no_show.forfeit.as_deref(), no_show.entrant_a.as_str()), (Some("b"), "p5"));
        assert_eq!(main.sent_after.event_results, 950);
        let json = serde_json::to_value(&main.payload).unwrap();
        assert!(json["event_results"][0]["match"].is_number(), "sent as \"match\"");
        let again = build(&db, &ctx(Client::Era), |_| main.sent_after.clone()).unwrap();
        assert!(again.iter().find(|u| u.key == "Tessa-Firemaw").is_none_or(|u| u.payload.event_results.is_empty()), "not twice");
    }

    #[test]
    fn sends_the_deaths_other_headhunters_shared_with_the_last_character() {
        let mut db = era_db();
        db["reports"] = json!({
            "Rowena-Firemaw:500": { "id": "Rowena-Firemaw:500", "t": 500, "origin": "peer",
              "receivedBy": "Tessa-Firemaw", "receivedAt": 502, "receivedMap": 1413,
              "victim": { "key": "Rowena-Firemaw", "level": 30, "class": "HUNTER", "race": "Troll" },
              "killer": { "key": "Brute-Firemaw", "level": 45, "class": "WARRIOR", "race": "Human" },
              "mapID": 1413, "confidence": "exact", "classification": "coward" },
            "Tessa-Firemaw:100": { "id": "Tessa-Firemaw:100", "t": 100, "origin": "local",
              "victim": { "key": "Tessa-Firemaw", "level": 41 }, "killer": { "key": "Brute-Firemaw", "level": 60 },
              "confidence": "exact", "classification": "coward" },
            "Alt-Firemaw:600": { "id": "Alt-Firemaw:600", "t": 600, "origin": "relay",
              "victim": { "key": "Alt-Firemaw", "level": 20 }, "killer": { "key": "Brute-Firemaw", "level": 30 },
              "confidence": "exact", "classification": "normal" },
            "Sim-Firemaw:700": { "id": "Sim-Firemaw:700", "t": 700, "origin": "peer",
              "victim": { "key": "Sim-Firemaw", "level": 20 }, "killer": { "key": "Brute-Firemaw", "level": 30 },
              "confidence": "sim", "classification": "normal" }
        });
        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        let main = by_key(&uploads, "Tessa-Firemaw");
        assert_eq!(main.payload.shared_deaths.len(), 1, "not our own, not a simulation");
        let shared = &main.payload.shared_deaths[0];
        assert_eq!(shared.victim.name, "Rowena");
        assert_eq!(shared.victim.faction.as_deref(), Some("horde"));
        assert_eq!((shared.death.t, shared.death.victim_level), (500, 30));
        assert_eq!(shared.death.attackers[0].name.as_deref(), Some("Brute"));
        assert_eq!(shared.via.as_deref(), Some("peer"));
        assert_eq!(shared.received_by.as_deref(), Some("Tessa"));
        assert_eq!((shared.received_at, shared.received_map_id), (Some(502), Some(1413)));
        assert_eq!(shared.relayed_by, None);
        assert_eq!(main.sent_after.shared_deaths, 500);
        assert!(by_key(&uploads, "Alt-Firemaw").payload.shared_deaths.is_empty(), "only with the last character");
    }

    #[test]
    fn sends_who_passed_on_a_relayed_death() {
        let mut db = era_db();
        db["reports"] = json!({
            "Rowena-Firemaw:500": { "id": "Rowena-Firemaw:500", "t": 500, "origin": "relay", "relayedBy": "Corin-Firemaw",
              "victim": { "key": "Rowena-Firemaw", "level": 30 }, "killer": { "key": "Brute-Firemaw", "level": 45 },
              "confidence": "exact", "classification": "coward" }
        });
        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        let shared = &by_key(&uploads, "Tessa-Firemaw").payload.shared_deaths[0];
        assert_eq!(shared.via.as_deref(), Some("relay"));
        assert_eq!(shared.relayed_by.as_deref(), Some("Corin"));
        assert_eq!(shared.received_by, None, "older addon data has no receiver");
        let json = serde_json::to_value(shared).unwrap();
        assert!(json.get("received_by").is_none(), "left out, not null");
    }

    #[test]
    fn world_keys_name_every_character_world() {
        let era = world_keys(&era_db(), &ctx(Client::Era)).unwrap();
        assert_eq!(era.into_iter().collect::<Vec<_>>(), vec!["era|eu|Firemaw".to_string()], "both characters live on Firemaw");

        let mut forever = json!({ "meta": { "client": "forever", "player": { "key": "Tess Rider" } } });
        let context = Context { world: Some("hardcore".into()), ..ctx(Client::Forever) };
        assert!(world_keys(&forever, &context).unwrap().is_empty(), "the install's realm type is no world");

        forever["meta"]["player"]["ruleset"] = json!("rppvp");
        let keys = world_keys(&forever, &context).unwrap();
        assert_eq!(keys.into_iter().collect::<Vec<_>>(), vec!["forever|us|rppvp".to_string()], "Forever takes the detected ruleset");
    }

    fn forever_db() -> Value {
        json!({
            "meta": { "client": "forever", "player": { "key": "Tess Rider", "level": 14, "server": 4620 } },
            "deaths": [
                { "id": "Mira Vale:100", "t": 100, "victim": { "key": "Mira Vale", "level": 10, "server": 4619 },
                  "killer": { "key": "Grim Tusk", "level": 12 }, "confidence": "exact", "classification": "normal" },
                { "id": "Mira Vale:200", "t": 200, "victim": { "key": "Mira Vale", "level": 11, "server": 4621 },
                  "killer": { "key": "Grim Tusk", "level": 12 }, "confidence": "exact", "classification": "normal" },
                { "id": "Tess Rider:150", "t": 150, "victim": { "key": "Tess Rider", "level": 13, "server": 4620 },
                  "killer": { "key": "Grim Tusk", "level": 12 }, "confidence": "exact", "classification": "normal" }
            ]
        })
    }

    #[test]
    fn a_duelist_takes_the_faction_of_the_race_first() {
        let d = json!({ "winner": "Troll Axe", "loser": "Wing Talon", "t": 100, "faction": "Alliance",
            "winnerRace": "Troll", "loserRace": "Skyborne", "winnerLevel": 14, "loserLevel": 14 });
        let duel = duel(&d, Client::Forever).unwrap();
        assert_eq!(duel.winner.faction.as_deref(), Some("horde"), "a Troll is Horde, whatever the duel says");
        assert_eq!(duel.loser.faction.as_deref(), Some("alliance"), "Skyborne: the duel's faction");
    }

    #[test]
    fn sends_the_enemies_seen_up_close_and_fills_a_killer_from_them() {
        let db = json!({
            "meta": { "client": "forever", "player": { "key": "Wren Gale", "level": 14, "server": 4620, "race": "Human", "faction": "Alliance" } },
            "deaths": [
                { "id": "Wren Gale:100", "t": 100, "victim": { "key": "Wren Gale", "level": 13, "race": "Human" },
                  "killer": { "key": "Sickgirl Fs", "level": 15 },
                  "confidence": "exact", "classification": "normal" }
            ],
            "enemies": {
                "Sickgirl Fs": { "key": "Sickgirl Fs", "class": "PRIEST", "race": "NightElf", "sex": 3, "faction": "Alliance", "lastSeen": 500 },
                "Grim Reaver": { "key": "Grim Reaver", "class": "WARRIOR", "race": "Orc", "sex": 2, "lastSeen": 400 },
                "Nobody Known": { "key": "Nobody Known", "lastSeen": 300 }
            }
        });
        let uploads = build(&db, &ctx(Client::Forever), |_| Sent::default()).unwrap();
        let wren = &by_key(&uploads, "Wren Gale");
        let killer = &wren.payload.deaths[0].attackers[0];
        assert_eq!((killer.sex, killer.race.as_deref(), killer.class.as_deref()), (Some(3), Some("night_elf"), Some("priest")), "filled from the enemy record");

        let known: Vec<(&str, Option<i64>)> = wren.payload.known_players.iter().map(|p| (p.name.as_str(), p.sex)).collect();
        assert_eq!(known, vec![("Grim Reaver", Some(2)), ("Sickgirl Fs", Some(3))], "oldest first, only enemies with something to tell");
        assert_eq!(wren.sent_after.known_players, 500);

        let later = build(&db, &ctx(Client::Forever), |_| wren.sent_after.clone()).unwrap();
        assert!(later.is_empty(), "nothing new: no upload");
    }

    #[test]
    fn a_long_history_goes_in_batches_and_none_is_lost() {
        let enemies: serde_json::Map<String, Value> = (1..=250)
            .map(|i| (format!("Foe {i}"), json!({ "key": format!("Foe {i}"), "race": "Orc", "lastSeen": i })))
            .collect();
        let db = json!({ "meta": { "client": "forever", "player": { "key": "Wren Gale", "level": 14, "server": 4620 } }, "enemies": enemies });
        let mut sent = Sent::default();
        let mut batches = Vec::new();
        let mut names = BTreeSet::new();
        while let Some(upload) = build(&db, &ctx(Client::Forever), |_| sent.clone()).unwrap().into_iter().next() {
            batches.push(upload.payload.known_players.len());
            names.extend(upload.payload.known_players.iter().map(|p| p.name.clone()));
            sent = upload.sent_after;
            assert!(batches.len() <= 4, "it ends");
        }
        assert_eq!(batches, vec![BATCH, BATCH, 50]);
        assert_eq!(names.len(), 250, "every enemy went once");
    }

    #[test]
    fn skyborne_takes_the_faction_the_game_gave() {
        let db = json!({
            "meta": { "client": "forever", "player": { "key": "Wren Gale", "level": 14, "server": 4620, "race": "Skyborne", "faction": "Alliance" } },
            "deaths": [
                { "id": "Wren Gale:100", "t": 100, "victim": { "key": "Wren Gale", "level": 13, "race": "Skyborne" },
                  "killer": { "key": "Storm Crest", "level": 15, "race": "Skyborne", "faction": "Horde" },
                  "assists": [
                      { "key": "Cloud Drifter", "level": 14, "race": "Skyborne" },
                      { "key": "Bone Grinder", "level": 16, "race": "Troll" }
                  ],
                  "confidence": "exact", "classification": "normal" }
            ]
        });
        let uploads = build(&db, &ctx(Client::Forever), |_| Sent::default()).unwrap();
        let wren = &by_key(&uploads, "Wren Gale").payload;
        assert_eq!((wren.character.race.as_deref(), wren.character.faction.as_deref()), (Some("skyborne"), Some("alliance")));

        let death = &wren.deaths[0];
        assert_eq!(death.victim_race.as_deref(), Some("skyborne"));
        let [killer, drifter, grinder] = &death.attackers[..] else { panic!("three attackers") };
        assert_eq!((killer.race.as_deref(), killer.faction.as_deref()), (Some("skyborne"), Some("horde")));
        assert_eq!((drifter.race.as_deref(), drifter.faction.as_deref()), (Some("skyborne"), None), "both factions play Skyborne");
        assert_eq!((grinder.race.as_deref(), grinder.faction.as_deref()), (Some("troll"), Some("horde")), "the race still tells");
    }

    #[test]
    fn a_new_forever_server_is_sent_once_even_without_records() {
        let db = json!({ "meta": { "client": "forever", "player": { "key": "Nib Sprocket", "level": 1, "server": 4620 } } });

        let uploads = build(&db, &ctx(Client::Forever), |_| Sent::default()).unwrap();
        let nib = by_key(&uploads, "Nib Sprocket");
        assert_eq!(nib.payload.character.server, Some(4620), "a character with nothing new still goes once");
        assert_eq!(nib.sent_after.server, Some(4620), "and the server is remembered");

        let same = build(&db, &ctx(Client::Forever), |_| Sent { server: Some(4620), ..Sent::default() }).unwrap();
        assert!(same.is_empty(), "the same server again: nothing to send");

        let moved = build(&db, &ctx(Client::Forever), |_| Sent { server: Some(4619), ..Sent::default() }).unwrap();
        assert_eq!(moved.len(), 1, "another server: sent again");
    }

    fn homes_db() -> Value {
        json!({
            "schemaVersion": 2,
            "meta": { "client": "forever", "home": "forever|4620", "player": { "key": "Nib Sprocket", "level": 1, "server": 4620 } },
            "zones": { "1429": { "name": "Elwynn Forest", "continent": 1415 } },
            "homes": {
                "forever|4619": {
                    "player": { "key": "Grim Pvp", "level": 20, "server": 4619, "race": "Orc", "class": "WARRIOR" },
                    "deaths": [
                        { "id": "Grim Pvp:100", "t": 100, "victim": { "key": "Grim Pvp", "level": 19, "server": 4619 },
                          "killer": { "key": "Tall Shadow", "level": 22 }, "confidence": "exact", "classification": "normal" }
                    ]
                },
                "forever|4620": {
                    "player": { "key": "Nib Sprocket", "level": 1, "server": 4620, "race": "Gnome", "class": "MAGE" }
                }
            }
        })
    }

    fn build_homes(db: &Value, context: &Context) -> Vec<(Option<String>, CharacterUpload)> {
        homes(db)
            .into_iter()
            .flat_map(|home| build(&home.db, context, |_| Sent::default()).unwrap().into_iter().map(move |u| (home.key.clone(), u)))
            .collect()
    }

    #[test]
    fn each_home_is_a_flat_file_with_its_own_player() {
        let list = homes(&homes_db());
        let keys: Vec<Option<&str>> = list.iter().map(|h| h.key.as_deref()).collect();
        assert_eq!(keys, vec![Some("forever|4619"), Some("forever|4620")]);
        assert_eq!(list.iter().map(|h| h.last).collect::<Vec<_>>(), vec![false, true], "meta.home is the home played last");

        let grim = &list[0].db;
        assert_eq!(grim["meta"]["player"]["key"], "Grim Pvp", "the home's player, not the root one");
        assert_eq!(grim["meta"]["client"], "forever");
        assert_eq!(grim["zones"]["1429"]["name"], "Elwynn Forest", "zones come from the root");
        assert!(grim.get("player").is_none() && grim.get("homes").is_none());

        let flat = forever_db();
        assert_eq!(homes(&flat), vec![Home { key: None, last: true, db: flat.clone() }], "an old flat file is one home without a key");
    }

    #[test]
    fn a_home_without_a_player_has_meta_without_a_player() {
        let db = json!({ "meta": { "client": "forever", "player": { "key": "Nib Sprocket" } }, "homes": { "forever|4621": { "deaths": [] } } });
        let list = homes(&db);
        assert_eq!(list.len(), 1);
        assert!(list[0].db["meta"].get("player").is_none());
        assert_eq!(list[0].db["meta"]["client"], "forever");
    }

    #[test]
    fn every_home_uploads_its_own_characters() {
        let uploads = build_homes(&homes_db(), &ctx(Client::Forever));
        assert_eq!(uploads.len(), 2);

        let (home, grim) = uploads.iter().find(|(_, u)| u.key == "Grim Pvp").expect("Grim Pvp");
        assert_eq!(home.as_deref(), Some("forever|4619"));
        assert_eq!(grim.payload.character.server, Some(4619));
        assert_eq!(grim.payload.deaths.len(), 1);
        assert_eq!(grim.payload.deaths[0].uid, "Grim Pvp:100");
        assert_eq!(grim.payload.character.race.as_deref(), Some("orc"));

        let (home, nib) = uploads.iter().find(|(_, u)| u.key == "Nib Sprocket").expect("Nib Sprocket");
        assert_eq!(home.as_deref(), Some("forever|4620"));
        assert_eq!(nib.payload.character.server, Some(4620));
        assert_eq!(nib.payload.character.level, Some(1));
        assert!(nib.payload.deaths.is_empty() && nib.payload.duels.is_empty(), "only the server goes");
        assert_eq!(nib.sent_after.server, Some(4620));
    }

    #[test]
    fn world_keys_come_from_every_home() {
        let context = Context { known_servers: known(&[4619, 4620]), ..ctx(Client::Forever) };
        let keys: BTreeSet<String> = homes(&homes_db()).iter().flat_map(|home| world_keys(&home.db, &context).unwrap()).collect();
        assert_eq!(keys.into_iter().collect::<Vec<_>>(), vec!["forever|us|4619".to_string(), "forever|us|4620".to_string()]);

        let characters: Vec<String> = homes(&homes_db()).iter().flat_map(|home| characters_in(&home.db).into_keys()).collect();
        assert_eq!(characters, vec!["Grim Pvp".to_string(), "Nib Sprocket".to_string()]);
    }

    #[test]
    fn an_old_flat_file_builds_as_before() {
        let direct = build(&forever_db(), &ctx(Client::Forever), |_| Sent::default()).unwrap();
        let through_homes: Vec<CharacterUpload> = build_homes(&forever_db(), &ctx(Client::Forever))
            .into_iter()
            .map(|(home, upload)| {
                assert_eq!(home, None);
                upload
            })
            .collect();
        assert_eq!(through_homes, direct);
    }

    #[test]
    fn forever_characters_send_their_server() {
        let uploads = build(&forever_db(), &ctx(Client::Forever), |_| Sent::default()).unwrap();
        let tess = &by_key(&uploads, "Tess Rider").payload.character;
        assert_eq!(tess.server, Some(4620), "the last player's server from meta.player");
        assert_eq!(tess.realm_type.as_deref(), Some("pvp"), "the realm type is still sent");
        assert_eq!(tess.ruleset_source, Some(RulesetSource::Setting), "from the install, the addon detected none");
        assert_eq!(by_key(&uploads, "Mira Vale").payload.character.server, Some(4621), "from the newest own death");

        let mut db = forever_db();
        db["meta"]["player"]["server"] = json!(0);
        let uploads = build(&db, &ctx(Client::Forever), |_| Sent::default()).unwrap();
        let json = serde_json::to_value(&by_key(&uploads, "Tess Rider").payload).unwrap();
        assert!(json["character"].get("server").is_none(), "no server when it is not a positive number");

        let mut db = era_db();
        db["meta"]["player"]["server"] = json!(4620);
        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        assert_eq!(by_key(&uploads, "Tessa-Firemaw").payload.character.server, None, "Era has realms, not servers");
    }

    #[test]
    fn from_the_game_sends_the_websites_type_back_as_no_vote() {
        let context = Context { world: None, known_servers: BTreeMap::from([(4620, "rppvp".to_string())]), ..ctx(Client::Forever) };
        let uploads = build(&forever_db(), &context, |_| Sent::default()).unwrap();
        let tess = &by_key(&uploads, "Tess Rider").payload.character;
        assert_eq!((tess.realm_type.as_deref(), tess.ruleset_source), (Some("rppvp"), Some(RulesetSource::Website)), "a server the website knows");
        let mira = &by_key(&uploads, "Mira Vale").payload.character;
        assert_eq!((mira.realm_type.as_deref(), mira.ruleset_source), (Some("pvp"), Some(RulesetSource::Setting)), "one it does not know yet");
        let json = serde_json::to_value(&by_key(&uploads, "Tess Rider").payload).unwrap();
        assert_eq!(json["character"]["ruleset_source"], "website");

        let chosen = Context { world: Some("roleplay".into()), ..context.clone() };
        let uploads = build(&forever_db(), &chosen, |_| Sent::default()).unwrap();
        let tess = &by_key(&uploads, "Tess Rider").payload.character;
        assert_eq!((tess.realm_type.as_deref(), tess.ruleset_source), (Some("roleplay"), Some(RulesetSource::Setting)), "a chosen world wins over the website's");

        let mut db = forever_db();
        db["meta"]["player"]["ruleset"] = json!("pve");
        let uploads = build(&db, &context, |_| Sent::default()).unwrap();
        let tess = &by_key(&uploads, "Tess Rider").payload.character;
        assert_eq!((tess.realm_type.as_deref(), tess.ruleset_source), (Some("pve"), Some(RulesetSource::Detected)), "the game wins over both");
    }

    #[test]
    fn forever_world_keys_use_the_servers_the_website_knows() {
        let context = Context { known_servers: known(&[4620, 4621]), ..ctx(Client::Forever) };
        let keys: Vec<String> = world_keys(&forever_db(), &context).unwrap().into_iter().collect();
        assert_eq!(keys, vec!["forever|us|4620".to_string(), "forever|us|4621".to_string()]);

        let context = Context { known_servers: known(&[4620]), ..ctx(Client::Forever) };
        let keys: Vec<String> = world_keys(&forever_db(), &context).unwrap().into_iter().collect();
        assert_eq!(keys, vec!["forever|us|4620".to_string()], "an unknown server without a detected ruleset has no world");

        let mut db = forever_db();
        db["meta"]["player"]["ruleset"] = json!("rppvp");
        let keys: Vec<String> = world_keys(&db, &context).unwrap().into_iter().collect();
        assert_eq!(keys, vec!["forever|us|rppvp".to_string()], "the detected ruleset wins over a known server; another unknown server's character has none");

        let both = Context { known_servers: known(&[4620, 4621]), ..context.clone() };
        let keys: Vec<String> = world_keys(&db, &both).unwrap().into_iter().collect();
        assert_eq!(
            keys,
            vec!["forever|us|4621".to_string(), "forever|us|rppvp".to_string()],
            "server 4620 is known (the website may have it as pvp) but the game says rppvp; 4621 has no detected ruleset"
        );

        let context = Context { known_servers: BTreeMap::new(), ..context };
        let keys: Vec<String> = world_keys(&db, &context).unwrap().into_iter().collect();
        assert_eq!(keys, vec!["forever|us|rppvp".to_string()], "an unknown server takes the detected ruleset");

        let context = Context { known_servers: known(&[4620]), ..context };
        let no_server = json!({ "meta": { "client": "forever", "player": { "key": "Tess Rider" } } });
        assert!(world_keys(&no_server, &context).unwrap().is_empty(), "no server and no detected ruleset: no world");

        let mut era = era_db();
        era["meta"]["player"]["server"] = json!(4620);
        let context = Context { known_servers: known(&[4620]), ..ctx(Client::Era) };
        let keys: Vec<String> = world_keys(&era, &context).unwrap().into_iter().collect();
        assert_eq!(keys, vec!["era|eu|Firemaw".to_string()], "Era keeps the realm");
    }

    #[test]
    fn forever_sends_the_detected_ruleset_before_the_setting() {
        let mut db = forever_db();
        db["meta"]["player"]["ruleset"] = json!("rppvp");
        db["deaths"].as_array_mut().unwrap().push(json!(
            { "id": "Lia Moss:300", "t": 300, "victim": { "key": "Lia Moss", "level": 9, "server": 4620 },
              "killer": { "key": "Grim Tusk", "level": 12 }, "confidence": "exact", "classification": "normal" }
        ));
        let uploads = build(&db, &ctx(Client::Forever), |_| Sent::default()).unwrap();
        let json = serde_json::to_value(&by_key(&uploads, "Tess Rider").payload).unwrap();
        assert_eq!(json["character"]["realm_type"], "rppvp");
        assert_eq!(json["character"]["ruleset_source"], "detected");
        assert_eq!(by_key(&uploads, "Tess Rider").sent_after.ruleset.as_deref(), Some("rppvp"));
        let lia = &by_key(&uploads, "Lia Moss").payload.character;
        assert_eq!((lia.realm_type.as_deref(), lia.ruleset_source), (Some("rppvp"), Some(RulesetSource::Detected)), "same server as the last player");
        let mira = &by_key(&uploads, "Mira Vale").payload.character;
        assert_eq!((mira.realm_type.as_deref(), mira.ruleset_source), (Some("pvp"), Some(RulesetSource::Setting)), "another server: the setting");

        db["meta"]["player"]["ruleset"] = json!("rp");
        let uploads = build(&db, &ctx(Client::Forever), |_| Sent::default()).unwrap();
        let tess = &by_key(&uploads, "Tess Rider").payload.character;
        assert_eq!((tess.realm_type.as_deref(), tess.ruleset_source), (Some("pvp"), Some(RulesetSource::Setting)), "not a website realm type");

        let uploads = build(&era_db(), &ctx(Client::Era), |_| Sent::default()).unwrap();
        let json = serde_json::to_value(&by_key(&uploads, "Tessa-Firemaw").payload).unwrap();
        assert!(json["character"].get("ruleset_source").is_none() && json["character"].get("realm_id").is_none(), "Era unchanged");
    }

    #[test]
    fn a_home_tells_its_server_and_detected_ruleset() {
        let mut db = homes_db();
        db["meta"]["player"]["ruleset"] = json!("rppvp");
        let found = homes(&db);
        let world: Vec<(Option<i64>, Option<String>)> = found.iter().map(|home| (home.server(), home.ruleset())).collect();
        assert_eq!(world, vec![(Some(4619), None), (Some(4620), Some("rppvp".to_string()))]);
        let flat = homes(&era_db());
        assert_eq!((flat[0].server(), flat[0].ruleset()), (None, None), "an old flat file has neither");
    }

    #[test]
    fn each_home_takes_its_own_ruleset() {
        let mut db = homes_db();
        db["homes"]["forever|4619"]["ruleset"] = json!("pvp");
        db["meta"]["player"]["ruleset"] = json!("rppvp");
        let uploads = build_homes(&db, &ctx(Client::Forever));
        let grim = &uploads.iter().find(|(_, u)| u.key == "Grim Pvp").unwrap().1.payload.character;
        assert_eq!((grim.realm_type.as_deref(), grim.ruleset_source), (Some("pvp"), Some(RulesetSource::Detected)));
        let nib = &uploads.iter().find(|(_, u)| u.key == "Nib Sprocket").unwrap().1.payload.character;
        assert_eq!(nib.realm_type.as_deref(), Some("rppvp"), "the root player's ruleset goes to its own home");

        db["homes"]["forever|4619"]["ruleset"] = Value::Null;
        let uploads = build_homes(&db, &ctx(Client::Forever));
        let grim = &uploads.iter().find(|(_, u)| u.key == "Grim Pvp").unwrap().1.payload.character;
        assert_eq!(grim.ruleset_source, Some(RulesetSource::Setting), "not the root player's ruleset: another server");
    }

    #[test]
    fn forever_sends_the_realm_id_of_its_server() {
        let context = Context { realm_ids: BTreeMap::from([(4620, 139)]), ..ctx(Client::Forever) };
        let uploads = build(&forever_db(), &context, |_| Sent::default()).unwrap();
        let json = serde_json::to_value(&by_key(&uploads, "Tess Rider").payload).unwrap();
        assert_eq!(json["character"]["realm_id"], 139);
        assert_eq!(by_key(&uploads, "Tess Rider").sent_after.realm_id, Some(139));
        let json = serde_json::to_value(&by_key(&uploads, "Mira Vale").payload).unwrap();
        assert!(json["character"].get("realm_id").is_none(), "a server not in the file has no realm ID");
    }

    #[test]
    fn a_new_ruleset_or_realm_id_is_sent_once_even_without_records() {
        let mut db = json!({ "meta": { "client": "forever", "player": { "key": "Nib Sprocket", "level": 1, "server": 4620, "ruleset": "rppvp" } } });
        let context = Context { realm_ids: BTreeMap::from([(4620, 139)]), ..ctx(Client::Forever) };
        let sent = Sent { server: Some(4620), ruleset: Some("rppvp".into()), realm_id: Some(139), ..Sent::default() };
        assert!(build(&db, &context, |_| sent.clone()).unwrap().is_empty(), "nothing new");

        let old = Sent { server: Some(4620), ..Sent::default() };
        let uploads = build(&db, &context, |_| old.clone()).unwrap();
        assert_eq!(uploads.len(), 1, "the first sync with a ruleset and a realm ID sends the character");
        assert_eq!((uploads[0].sent_after.ruleset.as_deref(), uploads[0].sent_after.realm_id), (Some("rppvp"), Some(139)));

        let other_realm = Context { realm_ids: BTreeMap::from([(4620, 136)]), ..context.clone() };
        assert_eq!(build(&db, &other_realm, |_| sent.clone()).unwrap().len(), 1, "another realm ID: sent again");

        db["meta"]["player"]["ruleset"] = json!("pvp");
        assert_eq!(build(&db, &context, |_| sent.clone()).unwrap().len(), 1, "another ruleset: sent again");

        db["meta"]["player"].as_object_mut().unwrap().remove("ruleset");
        let no_ids = Context { realm_ids: BTreeMap::new(), ..context };
        assert!(build(&db, &no_ids, |_| sent.clone()).unwrap().is_empty(), "nothing known any more is nothing new");
    }

    #[test]
    fn never_sends_back_what_the_website_sent() {
        let mut db = era_db();
        db["deaths"].as_array_mut().unwrap().push(json!(
            { "id": "Tessa-Firemaw:500", "t": 500, "origin": "website", "victim": { "key": "Tessa-Firemaw", "level": 42 },
              "killer": { "key": "Brute-Firemaw", "level": 50 }, "confidence": "exact", "classification": "fair" }
        ));
        db["marks"]["events"].as_array_mut().unwrap().push(json!(
            { "t": 510, "delta": 5, "reason": "catch", "outlaw": "Brute", "total": 11, "hunter": "Tessa-Firemaw", "origin": "website" }
        ));
        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        let tessa = by_key(&uploads, "Tessa-Firemaw");
        assert!(tessa.payload.deaths.iter().all(|d| d.t != 500), "a death from the website is not uploaded again");
        assert!(tessa.payload.bounty_events.iter().all(|e| e.t != 510), "a bounty event from the website is not uploaded again");
    }

    #[test]
    fn forever_names_have_no_realm_and_take_the_realm_type() {
        let db = json!({
            "meta": { "player": { "key": "Tess Rider", "race": "Human", "class": "PALADIN", "level": 14 } },
            "duels": { "x": { "winner": "Rot Brute", "loser": "Tess Rider", "t": 50, "winnerLevel": 16, "loserLevel": 14, "origin": "local", "faction": "Alliance" } }
        });
        let context = Context { region: Some("us".into()), ..ctx(Client::Forever) };
        let uploads = build(&db, &context, |_| Sent::default()).unwrap();
        let payload = &uploads[0].payload;
        assert_eq!(payload.character.client, Client::Forever);
        assert_eq!(payload.character.name, "Tess Rider");
        assert_eq!(payload.character.realm, None);
        assert_eq!(payload.character.realm_type.as_deref(), Some("pvp"));
        assert_eq!(payload.character.region, "us", "the setting fills in a missing meta.region");
        assert_eq!(payload.duels[0].winner.name, "Rot Brute");
    }

    /// `HH_SAVED_FILE=<path to HeadHunter.lua> cargo test --lib real_file -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_file() {
        let path = std::env::var("HH_SAVED_FILE").expect("HH_SAVED_FILE");
        let db = crate::lua::read_variable(&std::fs::read_to_string(&path).unwrap(), "HeadHunter_DB").unwrap();
        let context = Context { region: Some("us".into()), ..ctx(Client::Era) };
        let uploads = build(&db, &context, |_| Sent::default()).unwrap();
        println!("characters: {:?}", characters_in(&db));
        for upload in uploads {
            let p = &upload.payload;
            println!(
                "{} -> {} deaths, {} catches, {} duels, {} bounty events, {} zones, {} bytes",
                upload.key, p.deaths.len(), p.catches.len(), p.duels.len(), p.bounty_events.len(), p.zones.len(),
                serde_json::to_string(p).unwrap().len()
            );
        }
    }

    #[test]
    fn sends_the_glasses_raised_to_catches_once_with_the_last_character() {
        let db = json!({
            "meta": { "region": "us", "client": "forever", "player": { "key": "Tess Rider" } },
            "glasses": {
                "Grim Reaper:100:Rowan Ash": { "outlaw": "Grim Reaper", "caughtAt": 100, "t": 150, "by": "Rowan Ash", "origin": "peer" },
                "Grim Reaper:100:Tess Rider": { "outlaw": "Grim Reaper", "caughtAt": 100, "t": 160, "by": "Tess Rider", "origin": "local", "popup": true },
                "Old Gank:50:Tess Rider": { "outlaw": "Old Gank", "caughtAt": 50, "t": 60, "by": "Tess Rider", "origin": "website" }
            }
        });
        let uploads = build(&db, &ctx(Client::Forever), |_| Sent::default()).unwrap();
        let glasses = &uploads[0].payload.glasses;
        assert_eq!(glasses.len(), 2, "ours and a peer's, never one the website sent");
        assert_eq!(glasses[0].outlaw.name, "Grim Reaper");
        assert_eq!(glasses[0].caught_at, 100);
        assert_eq!(glasses[0].by.name, "Rowan Ash");
        assert!(!glasses[0].popup, "from the list");
        assert!(glasses[1].popup, "from the popup");
        assert_eq!(serde_json::to_value(&glasses[1]).unwrap()["popup"], true);
        assert!(serde_json::to_value(&glasses[0]).unwrap().get("popup").is_none(), "only sent when true");
        assert_eq!(uploads[0].sent_after.glasses, 160);

        let later = build(&db, &ctx(Client::Forever), |_| uploads[0].sent_after.clone()).unwrap();
        assert!(later.iter().all(|u| u.payload.glasses.is_empty()), "sent once");
    }

    #[test]
    fn sends_each_characters_own_punishments_once_with_their_kind() {
        let db = json!({
            "meta": { "region": "eu", "client": "era", "player": { "key": "Tessa-Firemaw" } },
            "punishments": {
                "Brute-Firemaw:100:Tessa-Firemaw": { "outlaw": "Brute-Firemaw", "t": 100, "by": "Tessa-Firemaw", "kind": "bully", "map": 1434, "killer": "Tessa-Firemaw" },
                "Sly-Firemaw:200:Tessa-Firemaw": { "outlaw": "Sly-Firemaw", "t": 200, "by": "Tessa-Firemaw", "kind": "deadbeat" },
                "Grim-Firemaw:150:Rowan-Firemaw": { "outlaw": "Grim-Firemaw", "t": 150, "by": "Rowan-Firemaw", "kind": "bully", "origin": "peer" },
                "guid:X:160:Tessa-Firemaw": { "outlaw": "guid:Player-1-X", "t": 160, "by": "Tessa-Firemaw", "kind": "bully" },
                "Odd-Firemaw:170:Tessa-Firemaw": { "outlaw": "Odd-Firemaw", "t": 170, "by": "Tessa-Firemaw", "kind": "coward" },
                "Demo-Firemaw:180:Tessa-Firemaw": { "outlaw": "Demo-Firemaw", "t": 180, "by": "Tessa-Firemaw", "kind": "bully", "demo": true }
            }
        });
        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        assert_eq!(uploads.len(), 1);
        let punishments = &uploads[0].payload.punishments;
        assert_eq!(punishments.len(), 3, "our own and the peer's: no guid outlaw, unknown kind or demo");
        let bully = &punishments[0];
        assert_eq!((bully.t, bully.outlaw.name.as_str(), bully.outlaw.realm.as_deref()), (100, "Brute", Some("Firemaw")));
        assert_eq!((bully.kind.as_str(), bully.map_id, bully.killer_name.as_deref()), ("bully", Some(1434), Some("Tessa")));
        assert_eq!((punishments[1].kind.as_str(), punishments[1].map_id), ("deadbeat", None));
        let json = serde_json::to_value(&uploads[0].payload).unwrap();
        assert_eq!(json["punishments"][1]["kind"], "deadbeat");
        assert_eq!(json["punishments"][1]["map_id"], serde_json::Value::Null);
        assert_eq!((punishments[0].hunter.as_ref(), punishments[2].t), (None, 150));
        assert_eq!(punishments[2].hunter.as_ref().map(|h| h.name.as_str()), Some("Rowan"), "heard: names the punisher");
        assert_eq!(json["punishments"][2]["hunter"]["name"], "Rowan");
        assert!(json["punishments"][0].get("hunter").is_none(), "our own: no hunter");
        assert_eq!(uploads[0].sent_after.punishments, 200);
        assert!(uploads[0].sent_after.heard_punishments.contains("Grim-Firemaw:150:Rowan-Firemaw"), "by the addon's id");

        let later = build(&db, &ctx(Client::Era), |_| uploads[0].sent_after.clone()).unwrap();
        assert!(later.is_empty(), "sent once");

        let none = build(&era_db(), &ctx(Client::Era), |_| Sent::default()).unwrap();
        let json = serde_json::to_value(&by_key(&none, "Tessa-Firemaw").payload).unwrap();
        assert!(json.get("punishments").is_none(), "left out when there are none");
    }

    #[test]
    fn sends_the_confirmed_relayed_punishments_once_with_their_punisher() {
        let mut db = era_db();
        db["punishments"] = json!({
            "Brute-Firemaw:120:Rowan-Firemaw": { "id": "Brute-Firemaw:120:Rowan-Firemaw", "outlaw": "Brute-Firemaw", "t": 120, "by": "Rowan-Firemaw", "kind": "bully", "origin": "relay", "confirmed": true },
            "Sly-Firemaw:130:Rowan-Firemaw": { "id": "Sly-Firemaw:130:Rowan-Firemaw", "outlaw": "Sly-Firemaw", "t": 130, "by": "Rowan-Firemaw", "kind": "bully", "origin": "relay" },
            "Grim-Firemaw:140:Alt-Firemaw": { "id": "Grim-Firemaw:140:Alt-Firemaw", "outlaw": "Grim-Firemaw", "t": 140, "by": "Alt-Firemaw", "kind": "bully", "origin": "peer" }
        });

        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        let main = by_key(&uploads, "Tessa-Firemaw");
        assert_eq!(main.payload.punishments.iter().map(|p| p.t).collect::<Vec<_>>(), vec![120], "confirmed only, and no own character's");
        assert_eq!(main.payload.punishments[0].hunter.as_ref().map(|h| h.name.as_str()), Some("Rowan"));
        assert!(main.sent_after.heard_punishments.contains("Brute-Firemaw:120:Rowan-Firemaw"));
        assert!(by_key(&uploads, "Alt-Firemaw").payload.punishments.is_empty(), "only with the last character");

        let sent: BTreeMap<String, Sent> = uploads.iter().map(|u| (u.key.clone(), u.sent_after.clone())).collect();
        db["punishments"]["Sly-Firemaw:130:Rowan-Firemaw"]["confirmed"] = json!(true);
        let later = build(&db, &ctx(Client::Era), |key| sent.get(key).cloned().unwrap_or_default()).unwrap();
        assert_eq!(by_key(&later, "Tessa-Firemaw").payload.punishments.iter().map(|p| p.t).collect::<Vec<_>>(), vec![130], "each once, the late confirmed one too");
    }

    #[test]
    fn sends_each_forever_characters_own_gang_actions_once() {
        let db = json!({
            "meta": { "client": "forever", "region": "us", "player": { "key": "Tess Rider", "server": 4620 } },
            "gangActions": [
                { "uid": "Tess Rider:100:1", "by": "Tess Rider", "kind": "create", "t": 100, "name": "Night Owls", "chatChannel": "Gang_HHabcdefghijkl", "chatPassword": "pw1" },
                { "uid": "Tess Rider:110:1", "by": "Tess Rider", "kind": "invite", "t": 110, "player": "Mira Vale" },
                { "uid": "Mira Vale:120:1", "by": "Mira Vale", "kind": "accept", "t": 120, "leader": "Tess Rider" },
                { "uid": "Tess Rider:130:1", "by": "Tess Rider", "kind": "promote", "t": 130 },
                { "by": "Tess Rider", "kind": "leave", "t": 140 }
            ]
        });
        let uploads = build(&db, &ctx(Client::Forever), |_| Sent::default()).unwrap();
        let of = |key: &str| uploads.iter().find(|u| u.key == key).unwrap();

        let tess = &of("Tess Rider").payload.gang_actions;
        assert_eq!(tess.len(), 2, "her own, no unknown kind and none without a uid");
        assert_eq!((tess[0].kind.as_str(), tess[0].name.as_deref()), ("create", Some("Night Owls")));
        let json = serde_json::to_value(&of("Tess Rider").payload).unwrap();
        assert_eq!(json["gang_actions"][0]["chat_channel"], "Gang_HHabcdefghijkl");
        assert_eq!(json["gang_actions"][0]["chat_password"], "pw1");
        assert_eq!(json["gang_actions"][1], json!({ "uid": "Tess Rider:110:1", "kind": "invite", "t": 110, "player": { "name": "Mira Vale" } }));
        assert_eq!(of("Tess Rider").sent_after.gang_actions, 140);

        let mira = &of("Mira Vale").payload;
        assert_eq!(mira.gang_actions[0].leader.as_ref().map(|l| l.name.as_str()), Some("Tess Rider"), "a character with only gang actions uploads them");

        let later = build(&db, &ctx(Client::Forever), |key| of(key).sent_after.clone()).unwrap();
        assert!(later.iter().all(|u| u.payload.gang_actions.is_empty()), "sent once");

        let none = build(&forever_db(), &ctx(Client::Forever), |_| Sent::default()).unwrap();
        assert!(serde_json::to_value(&none[0].payload).unwrap().get("gang_actions").is_none(), "left out when there are none");
    }

    #[test]
    fn sends_at_most_a_hundred_gang_actions_and_the_rest_next_time() {
        let actions: Vec<Value> = (1..=120).map(|t| json!({ "uid": format!("Tess Rider:{t}:1"), "by": "Tess Rider", "kind": "leave", "t": t })).collect();
        let db = json!({ "meta": { "client": "forever", "region": "us", "player": { "key": "Tess Rider" } }, "gangActions": actions });
        let first = build(&db, &ctx(Client::Forever), |_| Sent::default()).unwrap();
        assert_eq!(first[0].payload.gang_actions.len(), MAX_GANG_ACTIONS);
        assert_eq!(first[0].payload.gang_actions[0].t, 1, "the oldest first");

        let next = build(&db, &ctx(Client::Forever), |_| first[0].sent_after.clone()).unwrap();
        assert_eq!(next[0].payload.gang_actions.len(), 20);
        assert_eq!(next[0].payload.gang_actions[0].t, 101);
    }

    #[test]
    fn classic_era_characters_send_no_gang_actions() {
        let mut db = era_db();
        db["gangActions"] = json!([{ "uid": "Tessa-Firemaw:500:1", "by": "Tessa-Firemaw", "kind": "create", "t": 500, "name": "Night Owls" }]);
        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        assert!(by_key(&uploads, "Tessa-Firemaw").payload.gang_actions.is_empty());
    }

    #[test]
    fn sends_the_bounty_for_a_bully_or_a_deadbeat_as_a_punish_event() {
        let mut db = era_db();
        db["marks"]["events"] = json!([
            { "t": 600, "delta": 3, "reason": "bully", "outlaw": "Brute-Firemaw", "total": 9, "hunter": "Tessa-Firemaw" },
            { "t": 610, "delta": 3, "reason": "deadbeat", "outlaw": "Sly-Firemaw", "total": 12, "hunter": "Tessa-Firemaw" },
            { "t": 620, "delta": 0, "reason": "skip", "outlaw": "Low", "total": 12, "hunter": "Tessa-Firemaw" }
        ]);
        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        let events = &by_key(&uploads, "Tessa-Firemaw").payload.bounty_events;
        assert_eq!(events.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(), ["punish", "punish"]);
        assert_eq!((events[0].bounty, events[0].total_after), (3, Some(9)));
        assert_eq!(events[1].outlaw.as_ref().unwrap().name, "Sly");
        assert_eq!(serde_json::to_value(&events[0]).unwrap()["type"], "punish");
    }

    #[test]
    fn sends_each_characters_own_honorable_kills_once_also_from_a_character_without_deaths() {
        let db = json!({
            "meta": { "region": "eu", "client": "era", "player": { "key": "Tessa-Firemaw", "faction": "Alliance" } },
            "honorKills": [
                { "t": 100, "seq": 1, "by": "Tessa-Firemaw", "mapID": 1417, "x": 0.42, "y": 0.65, "layer": 3,
                  "victim": "Gank-Stonespine", "honor": 12 },
                { "t": 100, "seq": 2, "by": "Tessa-Firemaw", "mapID": 1417, "x": 1.7 },
                { "t": 90, "seq": 1, "by": "Alt-Firemaw", "mapID": 1436 }
            ]
        });
        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        let of = |key: &str| uploads.iter().find(|u| u.key == key).unwrap();

        let tessa = &of("Tessa-Firemaw").payload.honor_kills;
        assert_eq!(tessa.len(), 2, "only her own");
        assert_eq!(tessa[0].victim.as_ref().map(|v| (v.name.as_str(), v.realm.as_deref())), Some(("Gank", Some("Stonespine"))));
        assert_eq!((tessa[0].map_id, tessa[0].layer, tessa[0].honor), (Some(1417), Some(3), Some(12)));
        assert_eq!(tessa[1].seq, 2);
        assert_eq!(tessa[1].x, None, "off the map");
        assert!(serde_json::to_value(&tessa[1]).unwrap().get("victim").is_none(), "no name, no victim");
        assert_eq!(of("Tessa-Firemaw").sent_after.honor_kills, 100);

        let alt = &of("Alt-Firemaw").payload;
        assert_eq!(alt.honor_kills.len(), 1, "a character with kills uploads them without any death");
        assert_eq!(alt.character.name, "Alt");

        let later = build(&db, &ctx(Client::Era), |key| uploads.iter().find(|u| u.key == key).unwrap().sent_after.clone()).unwrap();
        assert!(later.iter().all(|u| u.payload.honor_kills.is_empty()), "sent once");
    }

    #[test]
    fn each_home_takes_its_own_region_over_the_accounts_last_one() {
        let db = json!({
            "meta": { "client": "forever", "region": "cn", "home": "forever|6746" },
            "homes": {
                "forever|4613": { "region": "us", "player": { "key": "Cz Qs" }, "deaths": [] },
                "forever|6746": { "region": "cn", "player": { "key": "Niu Zhan" }, "deaths": [] },
                "forever|4619": { "player": { "key": "Old Home" }, "deaths": [] }
            }
        });
        let region = |key: &str| {
            let home = homes(&db).into_iter().find(|h| h.key.as_deref() == Some(key)).unwrap();
            text(&home.db["meta"]["region"])
        };

        assert_eq!(region("forever|4613").as_deref(), Some("us"), "a US server's home stays US");
        assert_eq!(region("forever|6746").as_deref(), Some("cn"));
        assert_eq!(region("forever|4619").as_deref(), Some("cn"), "an older addon's home falls back to the account's");
    }

    #[test]
    fn sends_each_characters_own_witness_records_once_never_ones_from_others() {
        let db = json!({
            "meta": { "region": "eu", "client": "era", "player": { "key": "Tessa-Firemaw", "faction": "Alliance" } },
            "witness": {
                "Gank-Stonespine:100:Tessa-Firemaw": { "outlaw": "Gank-Stonespine", "t": 100, "mapID": 1417, "x": 0.4,
                    "y": 0.6, "killer": "Rowan-Firemaw", "by": "Tessa-Firemaw", "origin": "local" },
                "Gank-Stonespine:101:Rowan-Firemaw": { "outlaw": "Gank-Stonespine", "t": 101, "by": "Rowan-Firemaw",
                    "origin": "peer" },
                "guid:Player-1-0A:102:Tessa-Firemaw": { "outlaw": "guid:Player-1-0A", "t": 102, "by": "Tessa-Firemaw",
                    "origin": "local" }
            }
        });
        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        let tessa = &uploads.iter().find(|u| u.key == "Tessa-Firemaw").unwrap();

        assert_eq!(tessa.payload.witnesses.len(), 1, "her own, with a name");
        let w = &tessa.payload.witnesses[0];
        assert_eq!((w.outlaw.name.as_str(), w.outlaw.realm.as_deref()), ("Gank", Some("Stonespine")));
        assert_eq!(w.killer.as_ref().map(|k| k.name.as_str()), Some("Rowan"));
        assert_eq!((w.t, w.map_id), (100, Some(1417)));
        assert!(uploads.iter().all(|u| u.key != "Rowan-Firemaw"), "a peer's record is not ours to send");

        let later = build(&db, &ctx(Client::Era), |key| uploads.iter().find(|u| u.key == key).unwrap().sent_after.clone()).unwrap();
        assert!(later.iter().all(|u| u.payload.witnesses.is_empty()), "sent once");
    }

    #[test]
    fn sends_whether_the_character_was_in_the_wars_zone() {
        let war = |present: Value| json!({ "id": "Tessa-Firemaw:1417:100", "zone": 1417, "started": 100, "ended": 200, "peak": 2,
            "present": present, "fighters": {} });
        assert_eq!(super::war(&war(json!(true)), Client::Era).unwrap().present, Some(true));
        assert_eq!(super::war(&war(json!(false)), Client::Era).unwrap().present, Some(false), "only heard of it");
        let old = super::war(&war(Value::Null), Client::Era).unwrap();
        assert_eq!(old.present, None, "an older addon does not say");
        assert!(serde_json::to_value(&old).unwrap().get("present").is_none());
    }

    #[test]
    fn sends_each_finished_war_once_with_the_players_seen_and_never_one_still_going() {
        let db = json!({
            "meta": { "region": "eu", "client": "era", "player": { "key": "Tessa-Firemaw", "faction": "Alliance" } },
            "wars": [
                { "id": "Tessa-Firemaw:1417:100", "by": "Tessa-Firemaw", "zone": 1417, "started": 100, "ended": 900,
                  "lastHot": 900, "peak": 2, "layers": [7, 3, 3], "kills": 4, "honor": 40, "deaths": 1,
                  "fighters": {
                      "Tessa-Firemaw": { "side": "ally", "faction": "Alliance", "first": 100, "last": 900 },
                      "Gank-Stonespine": { "side": "enemy", "faction": "Horde", "class": "ROGUE", "race": "Scourge",
                                           "level": 60, "guild": "Red Hand", "first": 200, "last": 800, "proven": true },
                      "guid:Player-1-0001": { "side": "enemy", "first": 300, "last": 300 }
                  } },
                { "id": "Tessa-Firemaw:1436:2000", "by": "Tessa-Firemaw", "zone": 1436, "started": 2000,
                  "lastHot": 2100, "peak": 1, "layers": [], "kills": 0, "honor": 0, "deaths": 0, "fighters": {} },
                { "id": "Alt-Firemaw:1417:100", "by": "Alt-Firemaw", "zone": 1417, "started": 100, "ended": 700,
                  "lastHot": 700, "peak": 5, "layers": [], "kills": 1, "honor": 9, "deaths": 0, "fighters": {} }
            ]
        });
        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        let of = |key: &str| uploads.iter().find(|u| u.key == key).unwrap();

        let wars = &of("Tessa-Firemaw").payload.wars;
        assert_eq!(wars.len(), 1, "only the finished one");
        let war = &wars[0];
        assert_eq!((war.map_id, war.started, war.ended, war.peak_fire), (1417, 100, 900, 2));
        assert_eq!(war.layers, vec![3, 7], "each layer once");
        assert_eq!((war.kills, war.honor, war.deaths), (4, 40, 1));
        assert_eq!(war.fighters.len(), 2, "a player known only by GUID is left out");
        let gank = war.fighters.iter().find(|f| f.name == "Gank").unwrap();
        assert_eq!(gank.realm.as_deref(), Some("Stonespine"));
        assert_eq!(gank.side, "enemy");
        assert_eq!(gank.proven, Some(true), "proven passes through");
        let tessa = war.fighters.iter().find(|f| f.name == "Tessa").unwrap();
        assert_eq!(tessa.proven, None, "an older addon's fighter has no mark");
        assert_eq!(gank.faction.as_deref(), Some("horde"));
        assert_eq!(gank.class.as_deref(), Some("rogue"));
        assert_eq!(gank.race.as_deref(), Some("undead"));
        assert_eq!(gank.guild.as_deref(), Some("Red Hand"));
        assert_eq!(of("Tessa-Firemaw").sent_after.wars, 900);
        assert_eq!(of("Alt-Firemaw").payload.wars.len(), 1, "a character's war goes with that character");
        assert_eq!(of("Alt-Firemaw").payload.wars[0].peak_fire, 4, "at most a Great War");

        let later = build(&db, &ctx(Client::Era), |key| uploads.iter().find(|u| u.key == key).unwrap().sent_after.clone()).unwrap();
        assert!(later.iter().all(|u| u.payload.wars.is_empty()), "sent once");
    }

    #[test]
    fn a_cut_of_honorable_kills_never_splits_one_second() {
        let kills = json!([
            { "t": 10, "seq": 1 }, { "t": 20, "seq": 1 }, { "t": 20, "seq": 2 }, { "t": 20, "seq": 3 }, { "t": 30, "seq": 1 }
        ]);
        let cut = whole_seconds_limited(values(&kills), 0, 3);
        assert_eq!(cut.iter().map(|k| int(&k["t"]).unwrap()).collect::<Vec<_>>(), vec![10], "second 20 waits whole");
        let next = whole_seconds_limited(values(&kills), 10, 3);
        assert_eq!(next.len(), 3, "then all of second 20");
        let one_second = json!([{ "t": 20, "seq": 1 }, { "t": 20, "seq": 2 }]);
        let alone = whole_seconds_limited(values(&one_second), 0, 1);
        assert_eq!(alone.len(), 1, "a second over the limit by itself is cut");
    }

    #[test]
    fn the_last_character_without_a_guild_says_so_others_say_nothing() {
        let db = json!({
            "meta": { "region": "eu", "client": "era", "player": { "key": "Tessa-Firemaw", "level": 42 } },
            "deaths": [
                { "id": "Alt-Firemaw:200", "t": 200, "victim": { "key": "Alt-Firemaw", "level": 20 },
                  "killer": { "key": "Brute-Firemaw", "level": 30 }, "confidence": "exact", "classification": "normal" },
                { "id": "Tessa-Firemaw:300", "t": 300, "victim": { "key": "Tessa-Firemaw", "level": 42 },
                  "killer": { "key": "Brute-Firemaw", "level": 30 }, "confidence": "exact", "classification": "normal" }
            ]
        });
        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        let json = |key: &str| serde_json::to_value(&uploads.iter().find(|u| u.key == key).unwrap().payload.character).unwrap();
        assert_eq!(json("Tessa-Firemaw")["guild"], Value::Null, "left the guild: null");
        assert!(json("Tessa-Firemaw").as_object().unwrap().contains_key("guild"));
        assert!(!json("Alt-Firemaw").as_object().unwrap().contains_key("guild"), "unknown: not sent");

        let mut db = db;
        db["meta"]["player"]["guild"] = json!("Night Watch");
        let uploads = build(&db, &ctx(Client::Era), |_| Sent::default()).unwrap();
        let tessa = uploads.iter().find(|u| u.key == "Tessa-Firemaw").unwrap();
        assert_eq!(tessa.payload.character.guild, Some(Some("Night Watch".into())));
    }

    #[test]
    fn the_saved_client_and_region_win_over_the_game() {
        let db = json!({ "meta": { "client": "forever", "region": "cn", "player": { "key": "Tess Rider" } } });
        let context = Context { client: None, region: Some("us".into()), ..ctx(Client::Era) };
        let uploads = build(&db, &context, |_| Sent::default()).unwrap();
        assert!(uploads.iter().all(|u| u.payload.character.client == Client::Forever && u.payload.character.region == "cn"));

        let db = json!({ "meta": { "player": { "key": "Tess Rider" } } });
        let context = Context { region: Some("cn".into()), ..ctx(Client::Forever) };
        let uploads = build(&db, &context, |_| Sent::default()).unwrap();
        assert!(uploads.iter().all(|u| u.payload.character.region == "cn"), "the game's region fills in a missing meta.region");
    }

    #[test]
    fn needs_a_client_and_a_region() {
        let db = json!({ "meta": { "player": { "key": "Tess-Firemaw" } } });
        let context = Context { region: None, ..ctx(Client::Era) };
        assert_eq!(build(&db, &context, |_| Sent::default()), Err(PayloadError::UnknownRegion));
        let context = Context { client: None, ..ctx(Client::Era) };
        assert_eq!(build(&db, &context, |_| Sent::default()), Err(PayloadError::UnknownClient));
    }
}
