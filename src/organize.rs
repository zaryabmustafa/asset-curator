//! Sorting the library into Asset Store categories: store lookups, plan, apply, undo, watch.
//! Packages and files are only moved: exact duplicates go to _Duplicates/, every rename is logged in moves.log.
//! The exceptions (docs/organizing.md, "What Curator changes on disk"): filing deletes an inbox item that is only
//! older versions of store products the library holds newer (superseded); a store cover replaces the older Info
//! images in an asset's folder (when turned on); delete_package and delete_older remove older versions, and
//! delete_duplicates identical copies, an Admin asked to delete. Every deletion is logged in moves.log and can't be undone.
use crate::core::*;
use anyhow::Result;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

const UA: &str = "Mozilla/5.0 (asset-curator)";
/// --offline: never contact the Asset Store; only cached lookups are used.
pub static OFFLINE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// A job started from the web UI is running: the watcher doesn't file the inbox meanwhile.
pub static JOB_RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub const REVIEW: &str = "_Needs Review";
const STORE_TOPS: &[&str] = &[
    "2D",
    "3D",
    "Add-Ons",
    "Audio",
    "Decentralization",
    "Essentials",
    "Templates",
    "Tools",
    "VFX",
    REVIEW,
];
const WEEK_MS: f64 = 7.0 * 86_400_000.0; // versions change, so store pages are re-read weekly
const RESCAN_S: u64 = 86_400; // watch re-indexes at least daily
                              // ponytail: coarse majority vote on file kinds for unknown items; textures count little since every pack has them
                              // (a model wears a dozen maps and materials, so it takes 25 of them to outvote one model)
const KIND_CATS: &[(&str, &str, f64)] = &[
    ("audio", "Audio", 1.0),
    ("shader", "VFX/Shaders", 1.0),
    ("animation", "3D/Animations", 1.0),
    ("model", "3D", 1.0),
    ("prefab", "3D", 1.0),
    ("script", "Tools/Utilities", 1.0),
    ("texture", "2D/Textures & Materials", 0.04),
    ("material", "2D/Textures & Materials", 0.04),
];

/// The store's own 3D subcategories, so models that aren't from the store sit beside store packages of their kind.
/// The first row with a word in the name wins: scenes first ("Zombie Town" is a town), then specific before general.
/// ponytail: keyword match on names; a model nothing matches stays in plain 3D.
const MODEL_CATS: &[(&str, &[&str])] = &[
    (
        "Environments/Urban",
        &[
            "city",
            "town",
            "village",
            "street",
            "building",
            "house",
            "hospital",
            "shop",
            "station",
            "parking",
            "apartment",
            "downtown",
        ],
    ),
    (
        "Environments/Industrial",
        &["factory", "warehouse", "refinery", "industrial"],
    ),
    ("Environments/Dungeons", &["dungeon", "cave", "crypt", "catacomb"]),
    ("Environments/Historic", &["castle", "ruins", "temple"]),
    (
        "Environments/Landscapes",
        &["terrain", "landscape", "island", "desert", "canyon", "environment"],
    ),
    (
        "Vehicles/Space",
        &["spaceship", "spacecraft", "starship", "ufo", "rocket"],
    ),
    (
        "Vehicles/Air",
        &["plane", "airplane", "aircraft", "jet", "helicopter", "drone"],
    ),
    ("Vehicles/Sea", &["boat", "ship", "yacht", "submarine", "sailboat"]),
    (
        "Vehicles/Land",
        &[
            "car",
            "truck",
            "vehicle",
            "bus",
            "tank",
            "bike",
            "motorcycle",
            "motorbike",
            "train",
            "van",
            "jeep",
            "tractor",
            "forklift",
            "lifter",
            "crane",
            "roller",
            "taxi",
        ],
    ),
    ("Characters/Robots", &["robot", "mech", "droid", "android", "cyborg"]),
    (
        "Characters/Creatures",
        &[
            "monster", "creature", "dragon", "zombie", "orc", "goblin", "demon", "skeleton", "alien", "troll", "ogre",
            "dinosaur", "dino", "trex", "spider", "golem", "wyvern", "hydra", "beast", "mummy", "gargoyle", "minotaur",
            "griffon", "worm", "scorpion", "undead", "vampire", "werewolf",
        ],
    ),
    (
        "Characters/Animals",
        &[
            "animal", "dog", "cat", "horse", "wolf", "bird", "fish", "deer", "bear", "cow", "pig", "chicken", "fox",
            "rabbit", "lion", "tiger", "shark", "sheep", "donkey", "zebra", "rat", "goat", "elephant", "monkey",
            "duck", "crab",
        ],
    ),
    (
        "Characters/Humanoids",
        &[
            "character",
            "human",
            "man",
            "woman",
            "girl",
            "boy",
            "soldier",
            "knight",
            "warrior",
            "npc",
            "hero",
            "villager",
            "person",
            "people",
            "ninja",
            "wizard",
            "mage",
            "pirate",
            "police",
            "firefighter",
            "fighter",
            "teen",
            "kid",
            "witch",
            "elf",
            "dwarf",
        ],
    ),
    ("Vegetation/Trees", &["tree", "pine", "oak", "palm", "birch"]),
    (
        "Vegetation/Plants",
        &[
            "plant",
            "bush",
            "grass",
            "fern",
            "shrub",
            "cactus",
            "flower",
            "foliage",
            "vegetation",
        ],
    ),
    (
        "Props/Guns",
        &[
            "gun", "rifle", "pistol", "shotgun", "sniper", "firearm", "smg", "revolver", "arsenal",
        ],
    ),
    (
        "Props/Weapons",
        &[
            "weapon", "sword", "axe", "knife", "bow", "blade", "shield", "spear", "katana", "mace", "dagger",
        ],
    ),
    (
        "Props/Furniture",
        &[
            "chair",
            "table",
            "sofa",
            "bed",
            "desk",
            "cabinet",
            "shelf",
            "furniture",
            "couch",
            "wardrobe",
        ],
    ),
    ("Environments/Sci-Fi", &["scifi"]),
    ("Environments/Landscapes", &["rock", "cliff"]),
];

/// Lowercase words of a name: "MuscleCars3D_sci-fi" -> muscle, cars, 3, d, scifi.
fn words(name: &str) -> Vec<String> {
    let mut spaced = String::new();
    let mut prev = ' ';
    for c in name.chars() {
        let edge = (prev.is_lowercase() && c.is_uppercase()) || (prev.is_alphabetic() != c.is_alphabetic());
        if edge {
            spaced.push(' ');
        }
        spaced.push(c);
        prev = c;
    }
    let mut out: Vec<String> = Vec::new();
    for w in spaced
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        match out.last_mut() {
            Some(l) if l == "sci" && w == "fi" => *l = "scifi".into(), // "Sci-Fi", "SciFi"
            _ => out.push(w.into()),
        }
    }
    out
}

/// The 3D subcategory a name points to, as in MODEL_CATS ("Cars" counts as "car", "Heroes" as "hero").
fn name_category(name: &str) -> Option<&'static str> {
    let ws = words(name);
    let hit = |k: &&str| {
        ws.iter()
            .any(|w| w == k || w.strip_suffix("es") == Some(k) || w.strip_suffix('s') == Some(k))
    };
    MODEL_CATS.iter().find(|(_, ks)| ks.iter().any(hit)).map(|c| c.0)
}

/// Where in 3D an item goes, from its own name, then its folders (nearest first), then what most of its model
/// files are called. None: nothing says.
pub fn model_category(a: &Found) -> Option<Vec<String>> {
    let mut parts: Vec<&str> = a.path.split('/').collect();
    let own = if a.kind == "folder" {
        parts.pop()
    } else {
        parts.pop().map(|_| a.name.as_str())
    };
    let by_name = own.into_iter().chain(parts.into_iter().rev()).find_map(name_category);
    let by_files = || {
        let models: Vec<&String> = a
            .loose
            .iter()
            .map(|l| &l.path)
            .filter(|p| kind_of(p) == "model")
            .collect();
        let mut votes: BTreeMap<&str, usize> = BTreeMap::new();
        let stem = |p: &String| {
            Path::new(p)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        for c in models.iter().filter_map(|m| name_category(&stem(m))) {
            *votes.entry(c).or_default() += 1;
        }
        votes
            .into_iter()
            .max_by_key(|v| v.1)
            .filter(|v| v.1 * 2 > models.len())
            .map(|v| v.0)
    };
    let sub = by_name.or_else(by_files)?;
    Some(std::iter::once("3D").chain(sub.split('/')).map(String::from).collect())
}

/// Folder-name safe on Windows/SMB.
pub fn safe(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim_end_matches(['.', ' ']);
    if s.is_empty() {
        "_".into()
    } else {
        s.into()
    }
}

/// Store slug as a display name: "behavior-ai" -> "Behavior Ai".
pub fn title(slug: &str) -> String {
    slug.split('-')
        .map(|w| {
            let mut c = w.chars();
            c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The store's current category for a product, e.g. ["Tools", "Behavior AI"], plus its cover image URL.
/// /packages/slug/<id> redirects to /packages/<category path>/<name>-<id>; the page embeds a categoryMap
/// of slug -> display name. Cached; one polite request per product. `online` false: the cache only, however old.
fn store_category(db: &Connection, id: &str, online: bool) -> (Option<Vec<String>>, Option<String>) {
    let cached = db
        .query_row(
            "select cat,image,case when latest is null then 0 else checked end from store_cats where id=?",
            [id],
            |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, f64>(2)?,
                ))
            },
        )
        .ok()
        .map(|(c, i, t)| ((c.and_then(|c| serde_json::from_str(&c).ok()), i), t));
    let offline = !online || OFFLINE.load(std::sync::atomic::Ordering::Relaxed);
    if let Some((v, t)) = &cached {
        if offline || now_ms() as f64 - t < WEEK_MS {
            return v.clone();
        }
    }
    if offline {
        return (None, None);
    }
    let (cat, image, latest) = match ureq::get(&format!("https://assetstore.unity.com/packages/slug/{id}"))
        .header("User-Agent", UA)
        .call()
    {
        Ok(mut r) => {
            use ureq::ResponseExt;
            let url = r.get_uri().to_string(); // after redirects: the path carries the category
            let html = r.body_mut().read_to_string().unwrap_or_default();
            (
                parse_category(&url, &html, id),
                cover_url(&html),
                latest_version(&html, id),
            )
        }
        Err(ureq::Error::StatusCode(404)) => (None, None, None),
        Err(e) => {
            eprintln!("  store lookup {id}: {e}");
            return cached.map(|(v, _)| v).unwrap_or((None, None)); // transient: keep what we had, retry next run
        }
    };
    let _ = db.execute(
        "insert or replace into store_cats(id,cat,image,checked,latest) values(?,?,?,?,?)",
        params![
            id,
            cat.as_ref().map(|c| json!(c).to_string()),
            image,
            now_ms() as f64,
            latest.unwrap_or(json!({})).to_string()
        ],
    );
    std::thread::sleep(std::time::Duration::from_secs(1));
    (cat, image)
}

/// The product's current version: its entry points at a ProductVersion id, whose record holds name and date.
pub fn latest_version(html: &str, id: &str) -> Option<Value> {
    let p = html.find(&format!("\"id\":\"{id}\",\"productId\""))?;
    let key = "\"currentVersion\":{\"type\":\"id\",\"id\":[\"ProductVersion\",\"";
    let k = html[p..].find(key)? + p + key.len();
    if k - p > 50_000 {
        return None; // belongs to some other product further down the page
    }
    let vid = &html[k..k + html[k..].find('"')?];
    let r = html.find(&format!("\"{vid}\":{{\"id\":\"{vid}\""))? + vid.len() + 3;
    let v: Value = serde_json::Deserializer::from_str(&html[r..])
        .into_iter()
        .next()?
        .ok()?;
    Some(json!({"id": vid, "name": v["name"], "date": v["publishedDate"]}))
}

/// Every Asset Store product id in the index.
pub fn store_ids(db: &Connection) -> Result<Vec<String>> {
    let metas: Vec<String> = db
        .prepare("select meta from packages where meta is not null")?
        .query_map([], |r| r.get(0))?
        .flatten()
        .collect();
    let mut ids: Vec<String> = metas
        .iter()
        .filter_map(|m| store_id(&serde_json::from_str(m).ok()?))
        .collect();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

/// Look these products up again now, ignoring the weekly cache, then refresh "newer version" flags.
pub fn recheck_store(db: &Connection, ids: &[String]) -> Result<()> {
    if OFFLINE.load(std::sync::atomic::Ordering::Relaxed) {
        anyhow::bail!("Curator is running with --offline, so it can't reach the Asset Store");
    }
    let checked = |id: &String| -> f64 {
        db.query_row("select checked from store_cats where id=?", [id], |r| r.get(0))
            .unwrap_or(0.0)
    };
    let mut failed = false;
    for id in ids {
        let before = checked(id);
        db.execute("update store_cats set checked=0 where id=?", [id])?;
        store_category(db, id, true);
        if checked(id) == 0.0 {
            // no answer: keep the old check time, so the page still says how fresh the cached version is
            db.execute("update store_cats set checked=? where id=?", params![before, id])?;
            failed = true;
        }
    }
    refresh_latest(db)?;
    if failed {
        anyhow::bail!("the Asset Store didn't answer; try again later");
    }
    Ok(())
}

/// Re-read store pages older than a week for every Asset Store package (categories, cover URLs, latest versions);
/// store_category skips the fresh ones and retries the ones that never answered.
pub fn refresh_store(db: &Connection) -> Result<()> {
    if OFFLINE.load(std::sync::atomic::Ordering::Relaxed) {
        return Ok(());
    }
    let ids = store_ids(db)?;
    if ids.is_empty() {
        return Ok(());
    }
    set_state(db, "scan_phase", "store")?;
    set_state(db, "scan_total", ids.len())?;
    for (n, id) in ids.iter().enumerate() {
        store_category(db, id, true);
        set_state(db, "scan_done", n + 1)?;
    }
    Ok(())
}

fn parse_category(url: &str, html: &str, id: &str) -> Option<Vec<String>> {
    let path = url.split("://").nth(1)?.split_once('/')?.1.split(['?', '#']).next()?;
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    if parts.len() < 3 || parts[0] != "packages" || !parts.last()?.ends_with(&format!("-{id}")) {
        return None;
    }
    let slugs = &parts[1..parts.len() - 1];
    let names: HashMap<String, String> = html
        .find("\"categoryMap\":")
        .and_then(|i| {
            serde_json::Deserializer::from_str(&html[i + 14..])
                .into_iter()
                .next()?
                .ok()
        })
        .unwrap_or_default();
    Some(
        (0..slugs.len())
            .map(|n| {
                names
                    .get(&slugs[..=n].join("/"))
                    .cloned()
                    .unwrap_or_else(|| title(slugs[n]))
            })
            .collect(),
    )
}

/// The product's 420x280 "small" key image (~20 KB): its mainImage entry is the one holding the og:image file.
/// Falls back to og:image (a ~1 MB PNG) when the page layout changes.
fn cover_url(html: &str) -> Option<String> {
    let og = og_image(html)?;
    let key = og.rsplit('/').next()?.split(['.', '?']).next()?.to_string();
    let mut rest = html;
    while let Some(i) = rest.find("\"mainImage\":{") {
        let obj = &rest[i + 12..];
        let end = obj.find('}').map_or(obj.len(), |e| e + 1);
        if obj[..end].contains(&key) {
            if let Some(small) = serde_json::from_str::<Value>(&obj[..end])
                .ok()
                .and_then(|v| v["small"].as_str().map(String::from))
            {
                return Some(if small.starts_with("//") {
                    format!("https:{small}")
                } else {
                    small
                });
            }
        }
        rest = &obj[end..];
    }
    Some(og)
}

fn og_image(html: &str) -> Option<String> {
    let k = "<meta property=\"og:image\" content=\"";
    let s = &html[html.find(k)? + k.len()..];
    Some(s[..s.find('"')?].to_string())
}

/// The product id in a package's store header; only digits (it goes into store URLs).
pub fn store_id(m: &Value) -> Option<String> {
    let v = if m["link"]["id"].is_null() {
        &m["id"]
    } else {
        &m["link"]["id"]
    };
    let s = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then_some(s)
}

/// Covers only come from Unity's own sites over HTTPS (the URL is read from a store page).
pub fn cover_url_ok(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").to_ascii_lowercase();
    let plain = !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
    plain
        && ["unity.com", "unity3d.com"]
            .iter()
            .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// {store id: header meta} for the Asset Store packages among these paths.
fn package_ids(root: &Path, rels: &[String]) -> BTreeMap<String, Value> {
    rels.iter()
        .filter(|r| ext(r) == "unitypackage")
        .filter_map(|r| store_meta(&root.join(r)))
        .filter_map(|m| Some((store_id(&m)?, m)))
        .collect()
}

/// Optional map from existing folders to store categories ($data/folders.json); null = leave alone.
fn folder_map(data: &Path) -> HashMap<String, Option<String>> {
    fs::read_to_string(data.join("folders.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Longest matching prefix: None unmapped, Some(None) leave alone, Some(Some(category)).
fn folder_category(map: &HashMap<String, Option<String>>, parts: &[&str]) -> Option<Option<Vec<String>>> {
    (1..=parts.len())
        .rev()
        .find_map(|n| map.get(&parts[..n].join("/")))
        .map(|v| v.as_ref().map(|c| c.split('/').map(String::from).collect()))
}

/// Guess from the file types inside: index first, else read the package/zip listing.
/// `read`: also read packages the index doesn't have yet (slow: decompresses them). Previews pass false.
pub fn content_category(
    root: &Path,
    db: &Connection,
    packages: &[String],
    loose: &[String],
    read: bool,
) -> Option<Vec<String>> {
    let mut paths: Vec<String> = loose.to_vec();
    for p in packages {
        let rows: Vec<String> = db
            .prepare("select path from files where pkg=?")
            .and_then(|mut s| s.query_map([p], |r| r.get(0))?.collect())
            .unwrap_or_default();
        if rows.is_empty() && read {
            paths.extend(
                package_files(&root.join(p), false)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|i| i.path),
            );
        } else {
            paths.extend(rows);
        }
    }
    let mut score: BTreeMap<&str, f64> = BTreeMap::new();
    for p in &paths {
        if let Some((_, cat, w)) = KIND_CATS.iter().find(|(k, _, _)| *k == kind_of(p)) {
            *score.entry(cat).or_default() += w;
        }
    }
    let best = score.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0;
    Some(best.split('/').map(String::from).collect())
}

/// kind: "folder" / "package" / "model" move an asset into dst (a folder); "file" renames src to dst in place.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Move {
    pub src: String,
    pub dst: String,
    pub kind: String,
    pub ids: Vec<String>,
    pub publisher: String,
    /// package kind: new filename (its version corrected) when it lands in dst
    pub rename: Option<String>,
    /// model kind: the model and its sidecars, moved together
    #[serde(default)]
    pub files: Vec<String>,
}

/// Does `v` appear in `stem` as a whole version (not part of a longer number like 1.2 inside 1.2.3)?
fn has_version(stem: &str, v: &str) -> bool {
    let b = stem.as_bytes();
    let edge = |i: Option<&u8>| i.is_none_or(|c| !(c.is_ascii_digit() || *c == b'.'));
    stem.match_indices(v)
        .any(|(i, _)| edge(i.checked_sub(1).and_then(|j| b.get(j))) && edge(b.get(i + v.len())))
}

/// Filename carrying the version recorded inside the package: its version in the name is replaced, or
/// " v<version>" is appended when the name has none. None when the name is already right.
pub fn fixed_name(file: &str, version: &str) -> Option<String> {
    let (stem, ext) = file.rsplit_once('.')?;
    let version = safe(version);
    if version == "_" || has_version(stem, &version) {
        return None;
    }
    let cur = version_from(stem);
    let stem = match stem.rfind(cur.as_str()).filter(|_| !cur.is_empty()) {
        Some(i) => format!("{}{}{}", &stem[..i], version, &stem[i + cur.len()..]),
        None => format!("{stem} v{version}"),
    };
    Some(format!("{stem}.{ext}"))
}

/// What a package file should be called, from its header: a .unitypackage with a store title and version is
/// "<title> v<version>.unitypackage"; anything else keeps its name with only its version corrected (fixed_name).
/// None when the name is already right; a " (2)" that keeps two copies apart counts as right, and so does a
/// difference in case only (on Windows and SMB that rename would collide with the file itself).
pub fn package_name(file: &str, meta: &Value) -> Option<String> {
    let version = meta["version"].as_str()?;
    let (stem, ext) = file.rsplit_once('.')?;
    let title = safe(meta["title"].as_str().unwrap_or(""));
    if !ext.eq_ignore_ascii_case("unitypackage") || title == "_" || safe(version) == "_" {
        return fixed_name(file, version);
    }
    let want = format!("{title} v{}", safe(version));
    let numbered = stem.rsplit_once(" (").filter(|(_, n)| {
        n.strip_suffix(')')
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
    });
    let base = numbered.map_or(stem, |(b, _)| b);
    (!base.eq_ignore_ascii_case(&want)).then(|| format!("{want}.unitypackage"))
}

#[derive(Clone, Debug, Serialize)]
pub struct Note {
    pub path: String,
    pub why: String,
}

/// Where each asset under `start` belongs. Asset Store packages -> <store category>/<store title>; others ->
/// mapped old folder or a guess from their contents, keeping their name; anything unclear -> _Needs Review.
/// `online` false: store categories from the cache only (a preview mustn't wait on the network).
pub fn plan(
    root: &Path,
    data: &Path,
    db: &Connection,
    start: &Path,
    inbox: &str,
    settle: f64,
    online: bool,
) -> (Vec<Move>, Vec<Note>) {
    let fmap = folder_map(data);
    let homes = homes(db, inbox);
    let have = newest_versions(db, inbox);
    let now = now_secs();
    let (mut moves, mut notes) = (Vec::new(), Vec::new());
    for a in classify(root, Some(start), inbox) {
        let newest = a.packages.iter().chain(&a.loose).map(|s| s.mtime).fold(0.0, f64::max);
        if now - newest < settle {
            notes.push(Note {
                path: a.path,
                why: "changed in the last few minutes, maybe still copying".into(),
            });
            continue;
        }
        // only older versions of what the library has newer: deleted when filed (docs/organizing.md)
        if in_dir(&a.path, inbox) {
            if let Some(why) = superseded(root, &have, &a.path) {
                notes.push(Note {
                    path: a.path.clone(),
                    why,
                });
                moves.push(Move {
                    src: a.path.clone(),
                    kind: "delete".into(),
                    ..Default::default()
                });
                continue;
            }
        }
        let pkgs: Vec<String> = a.packages.iter().map(|p| p.path.clone()).collect();
        let ids = package_ids(root, &pkgs);
        let looked: BTreeMap<&String, _> = ids.keys().map(|i| (i, store_category(db, i, online))).collect();
        let version_id = |m: &Value| {
            m["version_id"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .or(m["version_id"].as_i64())
                .unwrap_or(0)
        };
        let main = ids.iter().max_by_key(|(_, m)| version_id(m)).map(|(i, _)| i);
        // another version of a product the library already holds joins that folder, wherever it is
        let home = main
            .filter(|_| in_dir(&a.path, inbox))
            .and_then(|m| homes.get(m.as_str()));
        let store_cat = main
            .and_then(|m| looked[m].0.clone())
            .or_else(|| looked.values().find_map(|l| l.0.clone()));
        let dst = if let Some(h) = home {
            notes.push(Note {
                path: a.path.clone(),
                why: format!("another version of what's in {h}, so it goes there"),
            });
            h.clone()
        } else {
            let (cat, name) = match store_cat {
                Some(c) => (
                    c,
                    main.and_then(|m| ids[m]["title"].as_str())
                        .map_or(a.name.clone(), String::from),
                ),
                None if a.category.first().is_some_and(|c| STORE_TOPS.contains(&c.as_str())) => {
                    // already sorted earlier; only models move on: one left loose in 3D itself or in a dump like
                    // 3D/FBX goes to its 3D subcategory, and one filed as textures (textures used to outvote
                    // models) goes to 3D
                    let loose_in_3d = a.category[0] == "3D"
                        && a.category[1..]
                            .iter()
                            .all(|c| DUMP_NAMES.contains(&c.to_lowercase().as_str()))
                        && ids.is_empty();
                    let in_textures = a.category == ["2D", "Textures & Materials"] && ids.is_empty();
                    let looks_3d = || {
                        let loose: Vec<String> = a.loose.iter().map(|l| l.path.clone()).collect();
                        content_category(root, db, &pkgs, &loose, false).is_some_and(|c| c == ["3D"])
                    };
                    let to = if (loose_in_3d || in_textures) && looks_3d() {
                        model_category(&a).or_else(|| in_textures.then(|| vec!["3D".into()]))
                    } else {
                        None
                    };
                    match to {
                        Some(c) => {
                            let why = if in_textures {
                                "models filed as textures, so it goes to 3D"
                            } else {
                                "a model left loose in 3D, sorted by its name"
                            };
                            notes.push(Note {
                                path: a.path.clone(),
                                why: why.into(),
                            });
                            (c, a.name.clone())
                        }
                        None => continue,
                    }
                }
                None => {
                    let parts: Vec<&str> = a.path.split('/').collect(); // own name counts: a whole old folder can be one asset
                    let mapped = folder_category(&fmap, &parts);
                    if mapped == Some(None) {
                        continue;
                    }
                    // a preview doesn't go online or decompress packages: it says what it's waiting for instead
                    let asked = |i: &String| {
                        db.query_row("select 1 from store_cats where id=?", [i], |_| Ok(()))
                            .is_ok()
                    };
                    if !online && !ids.is_empty() && !ids.keys().any(asked) {
                        notes.push(Note {
                            path: a.path.clone(),
                            why: "Asset Store not looked up yet; the scan does it".into(),
                        });
                        continue;
                    }
                    let indexed = |p: &String| {
                        db.query_row("select 1 from packages where path=?", [p], |_| Ok(()))
                            .is_ok()
                    };
                    if !online && !pkgs.iter().all(indexed) {
                        notes.push(Note {
                            path: a.path.clone(),
                            why: "not read yet; the scan is getting to it".into(),
                        });
                        continue;
                    }
                    let why = if ids.is_empty() {
                        "not on the Asset Store"
                    } else {
                        "store category unknown"
                    };
                    let cat = match mapped.flatten() {
                        Some(c) => {
                            notes.push(Note {
                                path: a.path.clone(),
                                why: format!("{why}, sorted by its old folder"),
                            });
                            c
                        }
                        None => match content_category(
                            root,
                            db,
                            &pkgs,
                            &a.loose.iter().map(|l| l.path.clone()).collect::<Vec<_>>(),
                            online,
                        ) {
                            Some(c) => {
                                // a 3D item goes on to the subcategory its name points to
                                let (c, how) = match model_category(&a).filter(|_| c == ["3D"]) {
                                    Some(m) => (m, "sorted by its name"),
                                    None => (c, "sorted by contents"),
                                };
                                notes.push(Note {
                                    path: a.path.clone(),
                                    why: format!("{why}, {how}"),
                                });
                                c
                            }
                            None => {
                                notes.push(Note {
                                    path: a.path.clone(),
                                    why: format!("{why}, can't tell what it is"),
                                });
                                vec![REVIEW.into()]
                            }
                        },
                    };
                    (cat, a.name.clone())
                }
            };
            cat.iter()
                .map(|c| safe(c))
                .chain([safe(&name)])
                .collect::<Vec<_>>()
                .join("/")
        };
        let here = if a.kind == "folder" {
            a.path.as_str()
        } else {
            a.path.rsplit_once('/').map_or("", |p| p.0)
        };
        // store packages get "<title> v<version>"; others a corrected version, from what's recorded inside
        let mut fixes: Vec<(String, String)> = Vec::new();
        for p in &pkgs {
            if let Some(new) = store_meta(&root.join(p)).and_then(|m| package_name(&fname(Path::new(p)), &m)) {
                notes.push(Note {
                    path: p.clone(),
                    why: format!("renamed to {new}, from the title and version inside"),
                });
                fixes.push((p.clone(), new));
            }
        }
        let mut rename = None;
        for (p, new) in fixes {
            if a.kind == "package" && here != dst {
                rename = Some(new); // renamed as it moves
            } else {
                let dir = p.rsplit_once('/').map_or(String::new(), |x| x.0.to_string());
                moves.push(Move {
                    src: p,
                    dst: if dir.is_empty() { new } else { format!("{dir}/{new}") },
                    kind: "file".into(),
                    ..Default::default()
                });
            }
        }
        if here == dst {
            continue;
        }
        moves.push(Move {
            src: a.path.clone(),
            dst,
            kind: a.kind.into(),
            ids: ids.keys().cloned().collect(),
            publisher: main
                .and_then(|m| ids[m]["publisher"]["label"].as_str())
                .unwrap_or("")
                .into(),
            rename,
            files: if a.kind == "model" {
                a.loose.iter().map(|l| l.path.clone()).collect()
            } else {
                vec![]
            },
        });
    }
    (moves, notes)
}

/// Where each store product already lives: the asset folder with its newest version (same order as an asset's
/// packages), outside the inbox, Needs review and _Duplicates. From the index, so a folder the scan hasn't seen
/// yet doesn't count.
fn homes(db: &Connection, inbox: &str) -> HashMap<String, String> {
    let mut best: HashMap<String, (&Package, String)> = HashMap::new();
    let assets = load_assets(db).unwrap_or_default();
    for a in &assets {
        if a.kind != "folder" || [inbox, REVIEW, "_Duplicates"].iter().any(|t| in_dir(&a.path, t)) {
            continue;
        }
        for p in &a.packages {
            if let Some(id) = p.store.as_ref().and_then(store_id) {
                if best.get(&id).is_none_or(|(b, _)| newer(p, b)) {
                    best.insert(id, (p, a.path.clone()));
                }
            }
        }
    }
    best.into_iter().map(|(id, (_, path))| (id, path)).collect()
}

/// A package's Asset Store version ID, which grows with every upload; None without one.
pub fn version_id(m: &Value) -> Option<u64> {
    let v = &m["version_id"];
    v.as_str()
        .and_then(|s| s.parse().ok())
        .or(v.as_u64())
        .filter(|v| *v > 0)
}

/// Store product and version ID read from a package's header on disk (not the index).
fn product_version(root: &Path, rel: &str) -> Option<(String, u64)> {
    let m = store_meta(&crate::server::under(root, rel)?)?;
    Some((store_id(&m)?, version_id(&m)?))
}

/// The newest version the library has of each store product, from the index: (version ID, version name, package
/// path). What's still in the inbox or Needs review doesn't count yet.
fn newest_versions(db: &Connection, inbox: &str) -> HashMap<String, (u64, String, String)> {
    let mut best: HashMap<String, (u64, String, String)> = HashMap::new();
    for a in load_assets(db).unwrap_or_default() {
        if [inbox, REVIEW, "_Duplicates"].iter().any(|t| in_dir(&a.path, t)) {
            continue;
        }
        for p in &a.packages {
            let Some(m) = &p.store else { continue };
            let (Some(id), Some(v)) = (store_id(m), version_id(m)) else {
                continue;
            };
            if best.get(&id).is_none_or(|b| v > b.0) {
                best.insert(id, (v, p.version.clone(), p.path.clone()));
            }
        }
    }
    best
}

/// Whether `rel` is an older version of a product whose newer version `newest` lists, read from both headers on
/// disk: the index can be behind (a newer copy deleted by hand since must not take the older one with it).
fn older_than_newest(root: &Path, newest: &HashMap<String, (u64, String, String)>, rel: &str) -> Option<String> {
    let (id, v) = product_version(root, rel)?;
    let (have, name, at) = newest.get(&id)?;
    (v < *have && product_version(root, at) == Some((id, *have)))
        .then(|| format!("v{name} is in {}", at.rsplit_once('/').map_or(at.as_str(), |p| p.0)))
}

/// Pictures and OS junk only (what's left of an asset folder once its packages are gone).
fn only_pictures(root: &Path, dir: &Path) -> bool {
    walk_files(dir, root)
        .iter()
        .all(|f| IMG_EXT.contains(&ext(&f.path).as_str()) || is_junk(&fname(Path::new(&f.path))))
}

/// Why inbox item `rel` is only older versions of products the library holds newer, so filing deletes it: every
/// package in it is an Asset Store package with a lower version ID than the newest one here, and anything else
/// in it is pictures or OS junk. None otherwise; the same version again is filed as usual (_Duplicates).
fn superseded(root: &Path, newest: &HashMap<String, (u64, String, String)>, rel: &str) -> Option<String> {
    let full = crate::server::under(root, rel)?;
    let pkgs: Vec<String> = if full.is_dir() {
        if !walk_files(&full, root).iter().all(|f| {
            PKG_EXT.contains(&ext(&f.path).as_str())
                || IMG_EXT.contains(&ext(&f.path).as_str())
                || is_junk(&fname(Path::new(&f.path)))
        }) {
            return None;
        }
        walk_files(&full, root)
            .into_iter()
            .map(|f| f.path)
            .filter(|p| PKG_EXT.contains(&ext(p).as_str()))
            .collect()
    } else {
        vec![rel.to_string()]
    };
    let mut why = None;
    for p in &pkgs {
        why = Some(older_than_newest(root, newest, p)?);
    }
    why.map(|w| format!("deleted when filed: an older version ({w})"))
}

/// An older version in the library of a product it also holds newer (Settings, "Older versions").
#[derive(Clone, Debug, Serialize)]
pub struct Older {
    pub path: String,
    pub size: u64,
    pub version: String,
    /// where the newer version is, and which it is: "v1.6.2 is in Systems/FPS Engine"
    pub newer: String,
}

/// Every store package outside the inbox with a lower version ID than the newest one the index has of the same
/// product. From the index only; delete_older reads the headers again before deleting anything.
pub fn older_versions(db: &Connection, inbox: &str) -> Vec<Older> {
    let newest = newest_versions(db, inbox);
    let mut out = Vec::new();
    for a in load_assets(db).unwrap_or_default() {
        if [inbox, REVIEW, "_Duplicates"].iter().any(|t| in_dir(&a.path, t)) {
            continue;
        }
        for p in &a.packages {
            let Some(m) = &p.store else { continue };
            let (Some(id), Some(v)) = (store_id(m), version_id(m)) else {
                continue;
            };
            if let Some((_, name, at)) = newest.get(&id).filter(|b| v < b.0) {
                out.push(Older {
                    path: p.path.clone(),
                    size: p.size,
                    version: p.version.clone(),
                    newer: format!("v{name} is in {}", at.rsplit_once('/').map_or(at.as_str(), |x| x.0)),
                });
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// Delete, for good, the older versions among `paths` (the ones the Settings preview showed), each still older
/// on disk than a newer version that is still there. An asset folder left with only pictures goes too. Each
/// deletion is recorded in moves.log ("deleted", no run: undo passes it by). Returns how many were deleted.
pub fn delete_older(root: &Path, data: &Path, inbox: &str, paths: &[String], by: &str) -> Result<usize> {
    let db = connect(data)?;
    let newest = newest_versions(&db, inbox);
    let assets = load_assets(&db)?;
    let mut log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data.join("moves.log"))?;
    let mut n = 0;
    for o in older_versions(&db, inbox).iter().filter(|o| paths.contains(&o.path)) {
        let (Some(full), Some(why)) = (
            crate::server::under(root, &o.path),
            older_than_newest(root, &newest, &o.path),
        ) else {
            println!("  kept {}: no longer an older version of something here", o.path);
            continue;
        };
        fs::remove_file(&full)?;
        writeln!(
            log,
            "{}",
            json!({"deleted": o.path, "at": now_ms(), "by": by, "why": format!("an older version ({why})")})
        )?;
        n += 1;
        let folder = assets
            .iter()
            .find(|a| a.kind == "folder" && a.packages.iter().any(|p| p.path == o.path));
        if let Some(dir) = folder.and_then(|a| crate::server::under(root, &a.path)) {
            if dir.is_dir()
                && only_pictures(root, &dir)
                && !walk_files(&dir, root)
                    .iter()
                    .any(|f| PKG_EXT.contains(&ext(&f.path).as_str()))
            {
                fs::remove_dir_all(&dir)?;
                writeln!(
                    log,
                    "{}",
                    json!({"deleted": rel(&dir, root), "at": now_ms(), "by": by, "why": "only its pictures were left"})
                )?;
                prune_empty(
                    root,
                    dir.parent().map(Path::to_path_buf).unwrap_or_default(),
                    &[root.join(inbox)],
                );
            }
        }
    }
    Ok(n)
}

/// Whether two files have the same bytes (same length first, then read side by side).
fn same_bytes(a: &Path, b: &Path) -> io::Result<bool> {
    use std::io::Read;
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let (mut fa, mut fb) = (
        io::BufReader::new(fs::File::open(a)?),
        io::BufReader::new(fs::File::open(b)?),
    );
    let (mut ba, mut bb) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let n = fa.read(&mut ba)?;
        if n == 0 {
            return Ok(true);
        }
        fb.read_exact(&mut bb[..n])?;
        if ba[..n] != bb[..n] {
            return Ok(false);
        }
    }
}

/// Delete, for good, the files among `paths` in _Duplicates/ that have a byte-for-byte copy in the library: a file
/// the index knows with the same name and size, outside the inbox and _Duplicates. One without such a copy is
/// kept. Each deletion is recorded in moves.log ("deleted", no run). Returns how many were deleted.
pub fn delete_duplicates(root: &Path, data: &Path, inbox: &str, paths: &[String], by: &str) -> Result<usize> {
    let dups: Vec<String> = paths.iter().filter(|p| in_dir(p, "_Duplicates")).cloned().collect();
    let key = |p: &str, size: u64| (p.rsplit('/').next().unwrap_or(p).to_string(), size);
    let mut want = HashMap::new();
    for d in &dups {
        if let Some(full) = crate::server::under(root, d).filter(|f| f.is_file()) {
            want.insert(key(d, full.metadata()?.len()), Vec::<String>::new());
        }
    }
    // ponytail: reads every indexed path once; fine for a library of a few hundred thousand files
    let db = connect(data)?;
    let mut st = db.prepare("select path,size from loose union all select path,size from packages")?;
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (p, size) = row?;
        if let Some(v) = want.get_mut(&key(&p, size as u64)) {
            if !in_dir(&p, inbox) && !in_dir(&p, "_Duplicates") {
                v.push(p);
            }
        }
    }
    let mut log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data.join("moves.log"))?;
    let mut n = 0;
    for d in &dups {
        let Some(full) = crate::server::under(root, d).filter(|f| f.is_file()) else {
            continue;
        };
        let copy = want
            .get(&key(d, full.metadata()?.len()))
            .into_iter()
            .flatten()
            .find(|c| {
                crate::server::under(root, c).is_some_and(|c| c.is_file() && same_bytes(&full, &c).unwrap_or(false))
            });
        let Some(copy) = copy else {
            println!("  kept {d}: no identical copy in the library");
            continue;
        };
        fs::remove_file(&full)?;
        writeln!(
            log,
            "{}",
            json!({"deleted": d, "at": now_ms(), "by": by, "why": format!("an exact copy of {copy}")})
        )?;
        n += 1;
        prune_empty(root, full.parent().map(Path::to_path_buf).unwrap_or_default(), &[]);
    }
    Ok(n)
}

/// Whether library path `path` is inside folder `dir`.
pub fn in_dir(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
}

/// Re-check: give the packages in an asset folder the names package_name wants, in place, as one logged and
/// undoable run (trigger "recheck"). Reads the folder and the package headers, not the index, so a package
/// swapped by hand is named too. Loose packages are named when they're filed; nothing happens while a job runs.
pub fn rename_packages(root: &Path, data: &Path, inbox: &str, asset: &Asset, by: &str) -> Result<()> {
    if asset.kind != "folder" || JOB_RUNNING.load(std::sync::atomic::Ordering::Relaxed) {
        return Ok(());
    }
    let Some(f) = classify(root, root.join(&asset.path).parent(), inbox)
        .into_iter()
        .find(|f| f.path == asset.path)
    else {
        return Ok(()); // the re-read that follows says what happened
    };
    let moves: Vec<Move> = f
        .packages
        .iter()
        .filter_map(|p| {
            let new = package_name(&fname(Path::new(&p.path)), &store_meta(&root.join(&p.path))?)?;
            let dir = p.path.rsplit_once('/').map_or("", |x| x.0);
            Some(Move {
                src: p.path.clone(),
                dst: if dir.is_empty() { new } else { format!("{dir}/{new}") },
                kind: "file".into(),
                ..Default::default()
            })
        })
        .collect();
    if !moves.is_empty() {
        apply(root, data, &moves, &[], "recheck", by)?;
    }
    Ok(())
}

/// Delete one package of an asset for good: an older version someone no longer wants, asked for in the
/// inspector. Only a package the index lists for that asset, never its last one, and not while a scan or a job
/// runs. Recorded in moves.log without a run, so undo and the Log view pass it by. `full` went through under().
pub fn delete_package(
    root: &Path,
    data: &Path,
    inbox: &str,
    asset: &Asset,
    path: &str,
    full: &Path,
    by: &str,
) -> Result<()> {
    if !asset.packages.iter().any(|p| p.path == path) {
        anyhow::bail!("that package isn't part of this asset");
    }
    if asset.packages.len() < 2 {
        anyhow::bail!("this is the asset's only package");
    }
    if JOB_RUNNING.load(std::sync::atomic::Ordering::Relaxed) {
        anyhow::bail!("another job is running; try again when it finishes");
    }
    // under the scan lock: refused while a scan runs, and none starts before the index has caught up
    rescan_asset(root, data, inbox, &asset.path, || {
        fs::remove_file(full)?;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(data.join("moves.log"))?;
        writeln!(f, "{}", json!({"deleted": path, "at": now_ms(), "by": by}))?;
        Ok(())
    })
}

/// `p`, or the first free "name (2)", "name (3)", ... beside it. Files keep their extension ("a (2).png"); folders
/// get the number after their whole name ("Pack v1.2 (2)").
pub fn unique(p: PathBuf, dir: bool) -> PathBuf {
    let (stem, ext) = if dir {
        (fname(&p), String::new())
    } else {
        (
            p.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            p.extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default(),
        )
    };
    let mut out = p.clone();
    let mut n = 2;
    while out.exists() {
        out = p.with_file_name(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    out
}

/// Files the OS leaves behind in folders: a folder holding only these counts as empty, and drop folders skip them.
const JUNK: [&str; 3] = ["thumbs.db", "desktop.ini", ".ds_store"];

fn is_junk(name: &str) -> bool {
    JUNK.contains(&name.to_lowercase().as_str())
}

/// A folder holding nothing, or only OS junk files.
fn only_junk(d: &Path) -> bool {
    fs::read_dir(d).is_ok_and(|r| {
        r.flatten()
            .all(|e| e.file_type().is_ok_and(|t| t.is_file()) && is_junk(&e.file_name().to_string_lossy()))
    })
}

/// Delete the OS junk files in a folder and nothing else (something that arrived since only_junk looked stays).
pub fn remove_junk(d: &Path) {
    for e in fs::read_dir(d).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_file()) && is_junk(&e.file_name().to_string_lossy()) {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// Remove now-empty folders upward (deleting OS junk files in them first), never the root or a kept folder.
pub fn prune_empty(root: &Path, mut d: PathBuf, keep: &[PathBuf]) {
    while d != root && d.starts_with(root) && !keep.contains(&d) {
        if !only_junk(&d) {
            return;
        }
        remove_junk(&d);
        if fs::remove_dir(&d).is_err() {
            return;
        }
        d = d.parent().map(Path::to_path_buf).unwrap_or_default();
    }
}

/// Move a file or folder: a rename, or across mounts (a separate drop folder, another share) copy_then_remove.
/// Ok(false): it arrived complete, but some source files couldn't be deleted and are still there.
pub fn move_path(src: &Path, dst: &Path) -> io::Result<bool> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => copy_then_remove(src, dst),
        Err(e) => Err(e),
    }
}

/// An item's files (path inside it, size, modification time) and folders, sorted; "" is the item itself.
type Manifest = (Vec<(PathBuf, u64, SystemTime)>, Vec<PathBuf>);

fn at(item: &Path, r: &Path) -> PathBuf {
    if r.as_os_str().is_empty() {
        item.to_path_buf() // join("") would add a trailing separator
    } else {
        item.join(r)
    }
}

fn manifest(src: &Path) -> io::Result<Manifest> {
    let (mut files, mut dirs, mut stack) = (Vec::new(), Vec::new(), vec![PathBuf::new()]);
    while let Some(r) = stack.pop() {
        let p = at(src, &r);
        let m = fs::symlink_metadata(&p)?;
        if m.is_dir() {
            for e in fs::read_dir(&p)? {
                stack.push(r.join(e?.file_name()));
            }
            dirs.push(r);
        } else if m.is_file() {
            files.push((r, m.len(), m.modified()?));
        } else {
            return Err(io::Error::other(format!(
                "won't move a symlink or special file: {}",
                p.display()
            )));
        }
    }
    files.sort();
    dirs.sort(); // parents before their subfolders
    Ok((files, dirs))
}

fn new_file(p: &Path) -> io::Result<fs::File> {
    // never overwrites (a.png and A.png on SMB/NTFS fail here instead of losing one); default permissions,
    // so a read-only source doesn't give a read-only copy
    fs::OpenOptions::new().write(true).create_new(true).open(p)
}

fn copy_file(from: &Path, mut to: fs::File, len: u64, t: SystemTime) -> io::Result<()> {
    let n = io::copy(&mut fs::File::open(from)?, &mut to)?;
    if n != len {
        return Err(io::Error::other(format!(
            "incomplete copy of {} ({n} of {len} bytes)",
            from.display()
        )));
    }
    to.set_modified(t)?; // settle checks and move detection rely on it
    to.sync_all()
}

/// remove_file; on Windows a read-only file gets its flag cleared and one more try.
fn remove_source_file(p: &Path) -> io::Result<()> {
    match fs::remove_file(p) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()), // already gone: the copy has it
        #[cfg(windows)]
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            let mut perm = fs::metadata(p)?.permissions();
            if !perm.readonly() {
                return Err(e);
            }
            #[allow(clippy::permissions_set_readonly_false)] // Windows: only clears the read-only attribute
            perm.set_readonly(false);
            fs::set_permissions(p, perm)?;
            fs::remove_file(p)
        }
        r => r,
    }
}

/// A move across mounts, in steps that can't lose data:
/// 1. copy into a hidden `.curator-incoming-<name>` beside dst (on dst's mount; scans skip it), never overwriting
///    anything, checking every file's length and keeping modification times;
/// 2. read the source again: if any file was added, changed or removed meanwhile, drop the copy, keep the source
///    and fail ("changed while copying; will retry");
/// 3. delete exactly the files that were copied, then their folders deepest first (only while empty);
/// 4. rename the copy to dst.
///
/// On a copy error only the temporary copy this call made is removed. If the first source file can't be deleted,
/// the copy is dropped and the source kept (an error). If a later one can't, the complete copy still goes to dst,
/// the rest stays in the source, and the result is Ok(false).
pub fn copy_then_remove(src: &Path, dst: &Path) -> io::Result<bool> {
    copy_then_remove_hooked(src, dst, || {})
}

#[doc(hidden)] // `before_check` runs between copying and re-reading the source: tests change the source there
pub fn copy_then_remove_hooked(src: &Path, dst: &Path, before_check: impl FnOnce()) -> io::Result<bool> {
    let exists = |p: &Path| fs::symlink_metadata(p).is_ok();
    if exists(dst) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} already exists", dst.display()),
        ));
    }
    let (files, dirs) = manifest(src)?;
    let is_dir = !dirs.is_empty();
    let tmp = dst.with_file_name(format!(".curator-incoming-{}", fname(dst)));
    // fails when tmp exists: a leftover is never reused or deleted (after a crash it may hold the only copy)
    let first = if is_dir {
        fs::create_dir(&tmp).map(|_| None)
    } else {
        new_file(&tmp).map(Some)
    }
    .map_err(|e| {
        io::Error::new(
            e.kind(),
            format!(
                "can't create {}: {e} (if it's left from an interrupted move, check what's in it and remove it)",
                tmp.display()
            ),
        )
    })?;
    let drop_tmp = || {
        let _ = if is_dir {
            fs::remove_dir_all(&tmp) // ours: created above
        } else {
            fs::remove_file(&tmp)
        };
    };
    let copied = (|| -> io::Result<()> {
        if let Some(f) = first {
            let (_, len, t) = &files[0];
            return copy_file(src, f, *len, *t);
        }
        for d in dirs.iter().filter(|d| !d.as_os_str().is_empty()) {
            fs::create_dir(tmp.join(d))?;
        }
        for (r, len, t) in &files {
            copy_file(&src.join(r), new_file(&tmp.join(r))?, *len, *t)?;
        }
        Ok(())
    })();
    if let Err(e) = copied {
        drop_tmp();
        return Err(e);
    }
    before_check();
    if !manifest(src).is_ok_and(|(f, d)| f == files && d == dirs) {
        drop_tmp();
        return Err(io::Error::other(format!(
            "{} changed while copying; will retry",
            src.display()
        )));
    }
    if exists(dst) {
        drop_tmp();
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} appeared while copying", dst.display()),
        ));
    }
    let mut left = Vec::new();
    for (i, (r, _, _)) in files.iter().enumerate() {
        let p = at(src, r);
        if let Err(e) = remove_source_file(&p) {
            if i == 0 {
                drop_tmp();
                return Err(io::Error::new(
                    e.kind(),
                    format!(
                        "can't delete {}: {e}; the source is kept and the copy removed",
                        p.display()
                    ),
                ));
            }
            left.push(format!("{}: {e}", p.display()));
        }
    }
    for d in dirs.iter().rev() {
        let _ = fs::remove_dir(at(src, d)); // deepest first; fails (safely) on anything not copied
    }
    fs::rename(&tmp, dst).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!(
                "{e}: the complete copy is at {}; rename it to {} by hand",
                tmp.display(),
                dst.display()
            ),
        )
    })?;
    if !left.is_empty() {
        eprintln!(
            "WARNING: {} was copied completely to {}, but {} source file(s) couldn't be deleted and are still there:\n  {}",
            src.display(),
            dst.display(),
            left.len(),
            left.join("\n  ")
        );
    }
    Ok(left.is_empty())
}

/// A drop folder item's (files, total size, newest modification time of any file or folder in it, itself included).
type Sig = (usize, u64, u64);

fn signature(p: &Path) -> Sig {
    let (mut n, mut size, mut newest, mut stack) = (0, 0, 0f64, vec![p.to_path_buf()]);
    while let Some(q) = stack.pop() {
        let Ok(m) = fs::symlink_metadata(&q) else { continue };
        newest = newest.max(mtime(&m));
        if m.is_dir() {
            stack.extend(fs::read_dir(&q).into_iter().flatten().flatten().map(|e| e.path()));
        } else {
            n += 1;
            size += m.len();
        }
    }
    (n, size, newest.to_bits())
}

/// Drop folder items' signatures on the previous pass, and items that failed (skipped until they change).
/// Holding it also keeps the watcher and "File inbox" from taking items in at the same time.
type IntakeState = (BTreeMap<PathBuf, Sig>, BTreeSet<(PathBuf, Sig)>);
static INTAKE: Mutex<IntakeState> = Mutex::new((BTreeMap::new(), BTreeSet::new()));

/// Bring settled items from the drop folder (CURATOR_DROP, usually its own mount) into the library's inbox, where
/// they are previewed and filed like anything else. Like copying a file into the inbox by hand, this isn't a
/// logged move. Settled: unchanged since the previous pass (copy tools may keep old file times) and nothing in it
/// changed in the last `settle` seconds. Returns how many items came in.
pub fn intake(drop: &Path, inbox_dir: &Path, settle: f64) -> usize {
    let mut state = INTAKE.lock().unwrap_or_else(|e| e.into_inner());
    let (prev, failed) = &mut *state;
    let now = now_secs();
    let (mut n, mut seen) = (0, BTreeMap::new());
    for e in fs::read_dir(drop).into_iter().flatten().flatten() {
        let (p, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if name.starts_with('.') || is_junk(&name) || m.file_type().is_symlink() {
            continue;
        }
        let sig = signature(&p);
        if failed.contains(&(p.clone(), sig)) {
            continue;
        }
        if prev.get(&p) != Some(&sig) || now - f64::from_bits(sig.2) < settle {
            seen.insert(p, sig); // new, still being copied, or changed since the last pass
            continue;
        }
        let dst = unique(inbox_dir.join(&name), m.is_dir());
        match mkdirs(inbox_dir).and_then(|_| move_path(&p, &dst)) {
            Ok(true) => n += 1,
            Ok(false) => {
                n += 1;
                eprintln!("drop folder: {name}: came in, but leftovers stay in the drop folder until they change");
                failed.insert((p.clone(), signature(&p)));
            }
            Err(e) if signature(&p) == sig => {
                eprintln!("drop folder: {name}: {e}; skipped until it changes");
                failed.insert((p, sig));
            }
            Err(e) => eprintln!("drop folder: {name}: {e}"), // it changed: settles again, then retried
        }
    }
    prev.retain(|k, _| !k.starts_with(drop));
    prev.extend(seen);
    n
}

fn mkdirs(d: &Path) -> std::io::Result<()> {
    fs::create_dir_all(d)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt; // new folders stay writable for the share's group (NAS/SMB)
        let _ = fs::set_permissions(d, fs::Permissions::from_mode(0o775));
    }
    Ok(())
}

/// Execute a plan. Returns (run id, assets moved). Every rename is appended to moves.log.
/// `by`: who asked (a user name, "cli", or "auto" for the inbox watcher), recorded with every move.
pub fn apply(
    root: &Path,
    data: &Path,
    moves: &[Move],
    keep: &[PathBuf],
    trigger: &str,
    by: &str,
) -> Result<(String, usize)> {
    // runs are named by the time, but never twice: two applies in one millisecond would undo as one
    static LAST_RUN: Mutex<u64> = Mutex::new(0);
    let run = {
        let mut last = LAST_RUN.lock().unwrap_or_else(|e| e.into_inner());
        *last = now_ms().max(*last + 1);
        last.to_string()
    };
    fs::create_dir_all(data)?;
    let mut log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data.join("moves.log"))?;
    let mut done = 0;
    // deletes only come from filing the inbox (one folder at the root, so the first part of their path); read
    // everything again now: a plan can be minutes old
    let newest = match moves.iter().find(|m| m.kind == "delete") {
        Some(m) => newest_versions(&connect(data)?, m.src.split('/').next().unwrap_or_default()),
        None => HashMap::new(),
    };
    for m in moves {
        if m.kind == "delete" {
            match superseded(root, &newest, &m.src) {
                Some(why) => {
                    let full = root.join(&m.src);
                    let r = if full.is_dir() {
                        fs::remove_dir_all(&full)
                    } else {
                        fs::remove_file(&full)
                    };
                    match r {
                        Ok(()) => {
                            writeln!(
                                log,
                                "{}",
                                json!({"deleted": m.src, "at": now_ms(), "by": by, "why": why.trim_start_matches("deleted when filed: ")})
                            )?;
                            done += 1;
                            println!("  {}  deleted: {why}", m.src);
                        }
                        Err(e) => println!("  FAILED to delete {}: {e}", m.src),
                    }
                }
                None => println!("  kept {}: no longer only an older version of something here", m.src),
            }
            prune_empty(
                root,
                root.join(&m.src).parent().map(Path::to_path_buf).unwrap_or_default(),
                keep,
            );
            continue;
        }
        let (src, mut dst) = (root.join(&m.src), root.join(&m.dst));
        let r: std::io::Result<()> = (|| {
            // same folder name but a different product there already: disambiguate by publisher
            if dst.is_dir() {
                let have = package_ids(
                    root,
                    &walk_files(&dst, root).into_iter().map(|s| s.path).collect::<Vec<_>>(),
                );
                if !have.is_empty() && !m.ids.iter().any(|i| have.contains_key(i)) {
                    let name = if m.publisher.is_empty() {
                        fname(&dst)
                    } else {
                        format!("{} - {}", fname(&dst), safe(&m.publisher))
                    };
                    dst = unique(dst.with_file_name(name), true);
                }
            }
            if m.kind == "file" {
                return mv(&mut log, &run, trigger, by, root, &src, &unique(dst.clone(), false));
            }
            if m.kind == "folder" && !dst.exists() {
                return mv(&mut log, &run, trigger, by, root, &src, &dst);
            }
            // merge into the existing folder (another version of the same product)
            let items: Vec<PathBuf> = match m.kind.as_str() {
                "package" => vec![src.clone()],
                // plan.json is read back from disk: keep its paths inside the library
                "model" => m
                    .files
                    .iter()
                    .filter_map(|f| crate::server::under(root, f))
                    .filter(|p| p.is_file())
                    .collect(),
                _ => fs::read_dir(&src)?.flatten().map(|e| e.path()).collect(),
            };
            for it in items {
                let mut target = dst.join(m.rename.clone().unwrap_or_else(|| fname(&it)));
                if target.exists() {
                    let same = it.is_file() && target.is_file() && it.metadata()?.len() == target.metadata()?.len();
                    target = unique(
                        if same {
                            root.join("_Duplicates").join(rel(&it, root))
                        } else {
                            target
                        },
                        it.is_dir(),
                    );
                }
                mv(&mut log, &run, trigger, by, root, &it, &target)?;
            }
            if m.kind == "folder" {
                let _ = fs::remove_dir(&src); // only succeeds when empty
            }
            Ok(())
        })();
        match r {
            Ok(()) => {
                done += 1;
                println!("  {}  ->  {}", m.src, rel(&dst, root));
            }
            Err(e) => println!("  FAILED {}: {e}", m.src),
        }
        prune_empty(root, src.parent().map(Path::to_path_buf).unwrap_or_default(), keep);
    }
    if done > 0 {
        println!("run {run}: {done} assets moved (undo: curator undo --run {run})");
    }
    Ok((run, done))
}

fn mv(
    log: &mut fs::File,
    run: &str,
    trigger: &str,
    by: &str,
    root: &Path,
    src: &Path,
    dst: &Path,
) -> std::io::Result<()> {
    mkdirs(dst.parent().unwrap())?;
    move_path(src, dst)?;
    writeln!(
        log,
        "{}",
        json!({"run": run, "trigger": trigger, "by": by, "src": rel(src, root), "dst": rel(dst, root)})
    )
}

/// A cover image (max 20 MB), only from Unity's sites and without following redirects elsewhere.
fn fetch_cover(url: &str) -> Option<Vec<u8>> {
    if !cover_url_ok(url) {
        return None;
    }
    let agent: ureq::Agent = ureq::Agent::config_builder().max_redirects(0).build().into();
    let mut r = agent.get(url).header("User-Agent", UA).call().ok()?;
    if r.status() != 200 {
        return None;
    }
    r.body_mut().with_config().limit(20 << 20).read_to_vec().ok()
}

/// Every Asset Store asset folder gets the store's cover beside the package as Info.jpg, replacing (deleting) any
/// other Info image there. A folder is done once Info.jpg is its only Info image, so each cover is fetched once.
/// Loose package files in flat folders get theirs when they're filed into their own folder.
/// Whether scans replace Info images with the store cover. Off until an admin turns it on in Settings,
/// because it deletes the folder's older Info images and can't be undone.
pub fn replace_covers(db: &Connection) -> bool {
    get_state(db, "replace_covers").is_some_and(|v| v == "1")
}

/// A folder's Info images, by file name.
pub fn info_images(images: &[String]) -> Vec<String> {
    images
        .iter()
        .map(|p| fname(Path::new(p)))
        .filter(|n| n.to_lowercase().starts_with("info"))
        .collect()
}

/// An asset folder still needs the store cover unless its only Info image is already Info.jpg.
pub fn needs_cover(kind: &str, images: &[String]) -> bool {
    kind == "folder" && info_images(images) != ["Info.jpg"]
}

/// What the next scan would do with covers if replacing were on: each asset folder that would get Info.jpg,
/// the Info images that would be deleted, and the cover URL when the store has already been looked up.
pub fn cover_preview(db: &Connection) -> Result<Vec<Value>> {
    Ok(load_assets(db)?
        .into_iter()
        .filter_map(|a| {
            // the index holds /lib/ URLs; the preview shows real file names
            let images: Vec<String> = a
                .images
                .iter()
                .map(|u| percent_encoding::percent_decode_str(u).decode_utf8_lossy().into_owned())
                .collect();
            if !needs_cover(&a.kind, &images) {
                return None;
            }
            let id = a.packages.iter().find_map(|p| store_id(p.store.as_ref()?))?;
            // cache only: a preview never goes online
            let cover = store_category(db, &id, false).1.filter(|u| cover_url_ok(u));
            Some(
                json!({"id": a.id, "name": a.name, "path": a.path, "thumb": a.thumb, "cover": cover,
                        "replaces": info_images(&images)}),
            )
        })
        .collect())
}

pub fn fetch_covers(root: &Path, db: &Connection, found: &mut [Found]) -> Result<()> {
    if OFFLINE.load(std::sync::atomic::Ordering::Relaxed) || !replace_covers(db) {
        return Ok(());
    }
    let id_of_pkg = |p: &str| -> Option<String> {
        let m: String = db
            .query_row(
                "select meta from packages where path=? and meta is not null",
                [p],
                |r| r.get(0),
            )
            .ok()?;
        store_id(&serde_json::from_str(&m).ok()?)
    };
    let todo: Vec<(usize, String)> = found
        .iter()
        .enumerate()
        .filter(|(_, f)| needs_cover(f.kind, &f.images))
        .filter_map(|(i, f)| Some((i, f.packages.iter().find_map(|p| id_of_pkg(&p.path))?)))
        .collect();
    if todo.is_empty() {
        return Ok(());
    }
    set_state(db, "scan_phase", "covers")?;
    set_state(db, "scan_total", todo.len())?;
    let mut saved = 0;
    for (n, (i, id)) in todo.iter().enumerate() {
        if !replace_covers(db) {
            println!("covers: turned off, stopping");
            break; // an admin turned it off mid-scan
        }
        if let Some(p) = store_category(db, id, true)
            .1
            .and_then(|url| replace_cover(&url, &root.join(&found[*i].path)))
        {
            cover_saved(db, root, &mut found[*i], &p)?;
            saved += 1;
        }
        set_state(db, "scan_done", n + 1)?;
    }
    println!("covers: saved {saved} of {}", todo.len());
    Ok(())
}

/// A new cover replaced the folder's Info images: point the walk and the index at it now, not when the whole cover
/// pass ends (the old images are already gone, so the grid would show broken images until then).
pub fn cover_saved(db: &Connection, root: &Path, f: &mut Found, cover: &Path) -> Result<()> {
    let info = |x: &str| fname(Path::new(x)).to_lowercase().starts_with("info") && IMG_EXT.contains(&ext(x).as_str());
    let here = |x: &str| Path::new(x).parent() == Some(Path::new(&f.path));
    let img = rel(cover, root);
    f.images.retain(|x| !info(x));
    f.images.insert(0, img.clone());
    f.loose.retain(|l| !(here(&l.path) && info(&l.path)));
    let m = fs::metadata(cover)?;
    f.loose.push(Stat {
        path: img,
        size: m.len(),
        mtime: mtime(&m),
    });
    let (images, thumb) = image_urls(f);
    let j: Option<String> = db
        .query_row("select json from assets where id=?", [&f.id], |r| r.get(0))
        .ok();
    if let Some(mut a) = j.and_then(|j| serde_json::from_str::<Asset>(&j).ok()) {
        (a.images, a.thumb) = (images, thumb);
        db.execute(
            "update assets set json=? where id=?",
            params![serde_json::to_string(&a)?, a.id],
        )?;
    }
    Ok(())
}

/// Save the store cover as Info.jpg and delete the folder's other Info images, only once the download succeeded.
fn replace_cover(url: &str, dst: &Path) -> Option<PathBuf> {
    let buf = fetch_cover(url)?;
    let name = if buf.starts_with(&[0xff, 0xd8]) {
        "Info.jpg"
    } else {
        "Info.png"
    }; // png only when the store page changed
    let tmp = dst.join(".curator-cover.tmp");
    let _ = fs::remove_file(&tmp); // a leftover (or a planted symlink) is replaced, never written through
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .ok()?
        .write_all(&buf)
        .ok()?;
    for e in fs::read_dir(dst).ok()?.flatten() {
        let n = fname(&e.path()).to_lowercase();
        if n.starts_with("info") && IMG_EXT.contains(&ext(&n).as_str()) && e.path().is_file() {
            let _ = fs::remove_file(e.path());
        }
    }
    let p = dst.join(name);
    fs::rename(&tmp, &p).ok()?;
    Some(p)
}

pub struct Outcome {
    pub moves: Vec<Move>,
    pub notes: Vec<Note>,
    pub done: usize,
}

pub fn organize(
    root: &Path,
    data: &Path,
    inbox: &str,
    everything: bool,
    do_apply: bool,
    settle: f64,
    by: &str,
) -> Result<Outcome> {
    let inbox_dir = root.join(inbox);
    if do_apply {
        mkdirs(&inbox_dir)?;
    }
    let db = open_db(data)?;
    let start = if everything {
        root.to_path_buf()
    } else {
        inbox_dir.clone()
    };
    if !start.exists() {
        return Ok(Outcome {
            moves: vec![],
            notes: vec![],
            done: 0,
        });
    }
    let (mut moves, notes) = plan(root, data, &db, &start, inbox, settle, true);
    if by == "auto" {
        // "auto" is the watcher: it leaves alone what an undo put back in the inbox; a person files those
        // ponytail: matched by path, so a later drop with the same name waits for a person too
        let log = read_log(data);
        let undone: Vec<&str> = log.iter().filter_map(|e| e["undo"].as_str()).collect();
        let back: Vec<&str> = log
            .iter()
            .filter(|e| e["run"].as_str().is_some_and(|r| undone.contains(&r)))
            .filter_map(|e| e["src"].as_str())
            .collect();
        moves.retain(|m| {
            !back
                .iter()
                .any(|s| *s == m.src || s.strip_prefix(m.src.as_str()).is_some_and(|r| r.starts_with('/')))
        });
    }
    if !do_apply {
        return Ok(Outcome { moves, notes, done: 0 });
    }
    let (_, done) = apply(
        root,
        data,
        &moves,
        &[inbox_dir],
        if everything { "all" } else { "inbox" },
        by,
    )?;
    Ok(Outcome { moves, notes, done })
}

/// Whether the inbox is filed automatically: the saved Settings value, else `default` (--watch).
pub fn auto_file(db: &Connection, default: bool) -> bool {
    get_state(db, "auto_file").map_or(default, |v| v == "1")
}

pub fn read_log(data: &Path) -> Vec<Value> {
    fs::read_to_string(data.join("moves.log"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// Reverse a run (default: the last one not yet undone).
pub fn undo(root: &Path, data: &Path, run: Option<&str>, by: &str) -> Result<()> {
    let log = read_log(data);
    let undone: Vec<&str> = log.iter().filter_map(|e| e["undo"].as_str()).collect();
    let run = match run {
        Some(r) => r.to_string(),
        None => log
            .iter()
            .rev()
            .filter_map(|e| e["run"].as_str())
            .find(|r| !undone.contains(r))
            .map(String::from)
            .ok_or_else(|| anyhow::anyhow!("nothing to undo"))?,
    };
    let mut n = 0;
    for e in log.iter().rev().filter(|e| e["run"].as_str() == Some(&run)) {
        let (src, dst) = (
            root.join(e["src"].as_str().unwrap_or("")),
            root.join(e["dst"].as_str().unwrap_or("")),
        );
        if dst.exists() && !src.exists() {
            mkdirs(src.parent().unwrap())?;
            move_path(&dst, &src)?;
            prune_empty(root, dst.parent().map(Path::to_path_buf).unwrap_or_default(), &[]);
            n += 1;
        } else {
            println!(
                "  can't undo {} -> {} (moved again or target exists)",
                e["dst"], e["src"]
            );
        }
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data.join("moves.log"))?;
    writeln!(f, "{}", json!({"undo": run, "at": now_ms(), "by": by}))?;
    println!("undid run {run}: {n} moves");
    Ok(())
}

/// Every `every` seconds: file the inbox (when the saved "auto_file" setting says so, else `file`), and re-index on the first pass, when the inbox's
/// contents change, after moves, and at least daily. So new inbox items show up within a minute either way.
#[allow(clippy::too_many_arguments)] // the CLI's settings, passed straight through
pub fn watch(
    root: &Path,
    data: &Path,
    workers: usize,
    inbox: &str,
    drop: Option<&Path>,
    every: u64,
    settle: f64,
    file: bool,
) -> ! {
    // ponytail: walks the inbox each pass; fine for a drop folder, not for a huge one
    let inbox_now = || {
        walk_files(&root.join(inbox), root)
            .into_iter()
            .map(|s| (s.path, s.size, s.mtime.to_bits()))
            .collect::<Vec<_>>()
    };
    let (mut last_scan, mut seen) = (0u64, None);
    loop {
        // not while a job from the web UI (filing, re-sort, undo) is moving things
        let busy = JOB_RUNNING.load(std::sync::atomic::Ordering::Relaxed);
        if let Some(d) = drop.filter(|_| !busy) {
            intake(d, &root.join(inbox), settle); // the inbox changes, so the scan below picks them up
        }
        let file = !busy && connect(data).ok().map_or(file, |db| auto_file(&db, file));
        let moved = if !file {
            0
        } else {
            organize(root, data, inbox, false, true, settle, "auto")
                .map(|o| o.done)
                .unwrap_or_else(|e| {
                    eprintln!("watch: {e}");
                    0
                })
        };
        let now_in = inbox_now();
        if moved > 0 || seen.as_ref() != Some(&now_in) || now_ms() - last_scan > RESCAN_S * 1000 {
            if let Err(e) = scan(root, data, workers, inbox, "automatic") {
                eprintln!("scan: {e}");
            }
            (last_scan, seen) = (now_ms(), Some(now_in)); // what this scan saw: later arrivals trigger the next one
        }
        std::thread::sleep(std::time::Duration::from_secs(every));
    }
}
