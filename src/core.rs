//! Package readers, library classification and the incremental index.
use anyhow::Result;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex};
use std::time::UNIX_EPOCH;

pub const PKG_EXT: &[&str] = &["unitypackage", "zip", "rar", "7z"];
pub const IMG_EXT: &[&str] = &["png", "jpg", "jpeg", "gif", "webp"];
/// 3D model formats (kind "model"); the 3D viewer opens the ones in ui/src/lib.js `isModel`.
pub const MODEL_EXT: &[&str] = &[
    "fbx", "obj", "gltf", "glb", "dae", "blend", "max", "ma", "mb", "3ds", "stl", "ply", "usdz", "usd", "c4d", "pmx",
    "pmd",
];
/// Subfolders a downloaded 3D model is split into (`Robot/source/robot.fbx`, `Robot/textures/`): part of one asset.
const MODEL_PARTS: &[&str] = &[
    "source",
    "sources",
    "textures",
    "texture",
    "tex",
    "maps",
    "materials",
    "fbx",
    "obj",
    "gltf",
    "glb",
    "blend",
    "blender",
    "max",
    "3ds max",
    "maya",
    "c4d",
    "dae",
    "collada",
    "stl",
    "usd",
    "usdz",
    "renders",
    "render",
    "previews",
    "preview",
    "images",
    "screenshots",
    "model",
    "models",
    "mesh",
    "meshes",
    "__macosx",
];
/// Model formats the 3D viewer opens (ui/src/lib.js `isModel`): the ones a card image can be rendered from.
const VIEWABLE: &[&str] = &["fbx", "obj", "gltf", "glb", "dae", "stl", "ply", "usdz"];

/// Folders that hold loose models rather than one pack (`3D/FBX/`, `New folder/`): their models are sorted one by one.
pub const DUMP_NAMES: &[&str] = &[
    "fbx",
    "obj",
    "gltf",
    "glb",
    "blend",
    "dae",
    "stl",
    "usdz",
    "models",
    "model",
    "meshes",
    "mesh",
    "new folder",
];
const SKIP_DIRS: &[&str] = &["_Duplicates", "#recycle", "@eaDir", ".Recycle.Bin"];
const MAX_PREVIEWS: usize = 300; // ponytail: per package cap keeps the db small; raise if every thumbnail matters

/// Stable short id (FNV-1a), used for asset ids and URLs.
pub fn id_of(s: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!("{h:016x}")[..12].to_string()
}

/// Blake2s-256 hex: stored session tokens and extract cache keys (unguessable, no collisions).
pub fn digest(s: &str) -> String {
    use blake2::Digest;
    blake2::Blake2s256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The data folder can't live inside the library: /lib would serve the index, sessions and moves.log.
pub fn check_data_dir(root: &Path, data: &Path) -> Result<()> {
    fs::create_dir_all(data)?;
    if fs::canonicalize(data)?.starts_with(fs::canonicalize(root)?) {
        anyhow::bail!(
            "the data folder ({}) is inside the library ({}); put --data / CURATOR_DATA somewhere else",
            data.display(),
            root.display().to_string().trim_start_matches(r"\\?\")
        );
    }
    Ok(())
}

/// The drop folder must exist outside both the library and the data folder, neither inside the other (it is
/// created if missing), and Curator must be able to create and delete files in it.
pub fn check_drop_dir(root: &Path, data: &Path, drop: &Path) -> Result<PathBuf> {
    fs::create_dir_all(drop)?;
    let d = fs::canonicalize(drop)?;
    let data = fs::canonicalize(data)?;
    let shown = d.display().to_string().trim_start_matches(r"\\?\").to_string();
    if d.starts_with(root) || root.starts_with(&d) || d.starts_with(&data) || data.starts_with(&d) {
        anyhow::bail!("the drop folder ({shown}) must be outside the library and the data folder (and not hold either); for a folder inside the library use CURATOR_INBOX instead");
    }
    let probe = d.join(".curator-probe");
    if let Err(e) = fs::write(&probe, b"").and_then(|_| fs::remove_file(&probe)) {
        anyhow::bail!("Curator can't create and delete files in the drop folder ({shown}): {e}. Is it mounted read-only, or owned by another user (on unRAID it must be writable for 99:100)?");
    }
    Ok(d)
}

/// CURATOR_INBOX as one folder name at the library root ("/Unsorted/" -> "Unsorted"). When a folder there has the
/// same name in another case ("unsorted" vs "Unsorted"), its on-disk name is used.
pub fn inbox_name(root: &Path, raw: &str) -> Result<String> {
    let name = raw.trim_matches(['/', '\\']);
    let one = matches!(
        Path::new(name).components().collect::<Vec<_>>()[..],
        [std::path::Component::Normal(_)]
    );
    // trimmed: ".", "..", "..." and names Windows trims to nothing
    if !one || name.contains(['/', '\\']) || name.trim_end_matches(['.', ' ']).is_empty() {
        anyhow::bail!("CURATOR_INBOX (--inbox) must be one folder name at the library root, like _Unsorted or Unsorted (got {raw:?})");
    }
    let on_disk: Vec<String> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.to_lowercase() == name.to_lowercase())
        .collect();
    Ok(if on_disk.iter().any(|n| n == name) {
        name.to_string()
    } else {
        on_disk.into_iter().next().unwrap_or_else(|| name.to_string())
    })
}

pub fn ext(p: &str) -> String {
    Path::new(p)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

pub fn fname(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Path relative to root with "/" separators, so the index is portable between Windows and Linux.
pub fn rel(p: &Path, root: &Path) -> String {
    // trim: a network-share root (\\?\UNC\host\share) keeps its separator when stripped
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
        .trim_start_matches('/')
        .to_string()
}

/// Last dotted number run in a name: "Emerald AI v3.2.1" -> "3.2.1".
pub fn version_from(name: &str) -> String {
    let runs = name
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .flat_map(|s| s.split(".."));
    runs.map(|s| s.trim_matches('.'))
        .filter(|s| s.contains('.'))
        .last()
        .unwrap_or("")
        .into()
}

/// What a file is, by extension (file lists, search filters, guessing a category from contents).
pub fn kind_of(path: &str) -> &'static str {
    match ext(path).as_str() {
        "prefab" => "prefab",
        e if MODEL_EXT.contains(&e) => "model",
        "png" | "jpg" | "jpeg" | "tga" | "psd" | "exr" | "tif" | "tiff" | "bmp" | "hdr" | "gif" => "texture",
        "mat" => "material",
        "wav" | "mp3" | "ogg" | "aif" | "aiff" | "flac" => "audio",
        "cs" | "js" | "dll" => "script",
        "shader" | "shadergraph" | "cginc" | "hlsl" | "compute" => "shader",
        "unity" => "scene",
        "anim" | "controller" | "overridecontroller" => "animation",
        _ => "other",
    }
}

pub fn mtime(m: &fs::Metadata) -> f64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |d| d.as_secs_f64())
}

// ------------------------------------------------------------------ package readers

/// Asset Store packages carry JSON metadata in the gzip header's FEXTRA field, subfield "A$".
pub fn store_meta(path: &Path) -> Option<Value> {
    let gz = flate2::read::GzDecoder::new(File::open(path).ok()?); // parses the header right away
    let ex = gz.header()?.extra()?;
    let mut i = 0;
    while i + 4 <= ex.len() {
        let len = u16::from_le_bytes([ex[i + 2], ex[i + 3]]) as usize;
        if &ex[i..i + 2] == b"A$" {
            return serde_json::from_slice(ex.get(i + 4..i + 4 + len)?).ok();
        }
        i += 4 + len;
    }
    None
}

/// A file inside a package: its path, size and (for .unitypackage) the baked preview PNG.
pub struct Inner {
    pub path: String,
    pub size: u64,
    pub preview: Option<Vec<u8>>,
}

type Entry<'a> = tar::Entry<'a, Box<dyn Read>>;

/// Stream a .unitypackage (tar.gz of <guid>/<leaf> entries, or a plain tar, which Unity imports too):
/// f(guid, leaf, entry) for each, until f returns true.
fn each_entry(path: &Path, mut f: impl FnMut(String, &str, &mut Entry) -> Result<bool>) -> Result<()> {
    use std::io::BufRead;
    let mut r = BufReader::with_capacity(1 << 20, File::open(path)?);
    let gz = r.fill_buf()?.starts_with(&[0x1f, 0x8b]);
    let r: Box<dyn Read> = if gz {
        Box::new(flate2::read::GzDecoder::new(r))
    } else {
        Box::new(r)
    };
    let not_tar = |e: std::io::Error| anyhow::anyhow!("not a gzip or tar file ({e})");
    let mut ar = tar::Archive::new(r);
    let mut any = false;
    for e in ar.entries()? {
        let mut e = if gz { e? } else { e.map_err(not_tar)? };
        any = true;
        let name = e.path()?.to_string_lossy().trim_start_matches("./").to_string();
        let Some((guid, leaf)) = name.split_once('/') else {
            continue;
        };
        if f(guid.to_string(), leaf, &mut e)? {
            break;
        }
    }
    // zeros (an unfinished copy) read as an empty tar
    anyhow::ensure!(gz || any, "not a gzip or tar file");
    Ok(())
}

/// A <guid>/pathname entry: the file's path inside the package on its first line (only its first 4 KB are read).
fn pathname(e: &mut Entry) -> Result<String> {
    let mut b = Vec::new();
    e.take(4096).read_to_end(&mut b)?;
    Ok(String::from_utf8_lossy(&b)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string())
}

const PREVIEW_MAX: u64 = 8 << 20;
const ENTRY_MAX: u64 = 512 << 20; // one extracted file, and all data held back while extracting

/// All of an archive entry, or an error past `max` bytes (zip bombs, hostile headers).
fn read_capped(r: impl Read, max: u64) -> Result<Vec<u8>> {
    let mut b = Vec::new();
    r.take(max + 1).read_to_end(&mut b)?;
    anyhow::ensure!(
        b.len() as u64 <= max,
        "a file inside the package is over {} MB",
        max >> 20
    );
    Ok(b)
}

/// Stream the tar.gz once: <guid>/pathname holds the path, <guid>/asset the data, <guid>/preview.png a thumbnail.
/// Folders have a pathname but no asset entry and are skipped.
pub fn unitypackage_files(path: &Path, previews: bool) -> Result<Vec<Inner>> {
    let (mut paths, mut sizes, mut prevs) = (HashMap::new(), HashMap::new(), HashMap::new());
    each_entry(path, |guid, leaf, e| {
        match leaf {
            "asset" => {
                sizes.insert(guid, e.size());
            }
            "pathname" => {
                paths.insert(guid, pathname(e)?);
            }
            "preview.png" if previews && prevs.len() < MAX_PREVIEWS => {
                if let Ok(v) = read_capped(e, PREVIEW_MAX) {
                    prevs.insert(guid, v); // a bigger one is no thumbnail: skipped
                }
            }
            _ => {}
        }
        Ok(false)
    })?;
    Ok(paths
        .into_iter()
        .filter_map(|(g, p)| {
            Some(Inner {
                path: p,
                size: *sizes.get(&g)?,
                preview: prevs.remove(&g),
            })
        })
        .collect())
}

/// One file out of a package by its inner path (for the 3D viewer). A .unitypackage is read from the start
/// until that file; its data entry often comes before its path entry, so one entry at a time is held back.
pub fn extract(pkg: &Path, inner: &str) -> Result<Option<Vec<u8>>> {
    match ext(&pkg.to_string_lossy()).as_str() {
        "unitypackage" => {
            let (mut names, mut pending, mut found): (HashMap<String, String>, HashMap<String, Vec<u8>>, _) =
                Default::default();
            let mut held_bytes = 0;
            each_entry(pkg, |guid, leaf, e| {
                match leaf {
                    "pathname" => {
                        let p = pathname(e)?;
                        let held = pending.remove(&guid);
                        if p == inner && held.is_some() {
                            found = held;
                            return Ok(true);
                        }
                        held_bytes -= held.map_or(0, |h| h.len());
                        names.insert(guid, p);
                    }
                    "asset" => {
                        let known = names.get(&guid).map(|p| p == inner);
                        if known == Some(false) {
                            return Ok(false);
                        }
                        let b = read_capped(e, ENTRY_MAX)?;
                        if known == Some(true) {
                            found = Some(b);
                            return Ok(true);
                        }
                        held_bytes += b.len();
                        anyhow::ensure!(
                            held_bytes as u64 <= ENTRY_MAX,
                            "package holds over {} MB of files before their names",
                            ENTRY_MAX >> 20
                        );
                        pending.insert(guid, b);
                    }
                    _ => {}
                }
                Ok(false)
            })?;
            Ok(found)
        }
        "zip" => {
            let mut z = zip::ZipArchive::new(BufReader::new(File::open(pkg)?))?;
            let Ok(f) = z.by_name(inner) else { return Ok(None) };
            Ok(Some(read_capped(f, ENTRY_MAX)?))
        }
        "7z" => {
            // streamed to the entry, not read_file: that holds a whole entry in memory, whatever size it claims.
            // ponytail: a solid archive decodes everything before the file; fine for one model at a time
            use sevenz_rust2::{ArchiveReader, EntryDecision, Password};
            let mut z = ArchiveReader::open(pkg, Password::empty())?;
            let mut found = None;
            z.for_each_entries_with_decision(|e, r| {
                if e.name() != inner {
                    return Ok(EntryDecision::Continue);
                }
                found = Some(read_capped(r, ENTRY_MAX)); // its error is ours: returned below
                Ok(EntryDecision::Stop)
            })?;
            found.transpose()
        }
        _ => Ok(None),
    }
}

/// Unity guids are hex text; in binary files each byte stores its two hex digits low nibble first.
fn guid_bytes(hex: &str) -> Vec<u8> {
    let d: Vec<u8> = hex
        .bytes()
        .filter_map(|c| (c as char).to_digit(16).map(|v| v as u8))
        .collect();
    d.chunks(2)
        .filter(|c| c.len() == 2)
        .map(|c| (c[1] << 4) | c[0])
        .collect()
}

/// Grid thumbnails are at most this wide: tiles are 150-250 px, so this stays sharp on 2x screens.
const THUMB_W: u32 = 480;

/// A small copy of a library image for the grid (covers are often 1-2 MB): JPEG, or PNG when it has transparency.
pub fn thumb(bytes: &[u8]) -> Result<Vec<u8>> {
    let img = image::load_from_memory(bytes)?;
    let img = if img.width() > THUMB_W || img.height() > THUMB_W * 3 {
        img.thumbnail(THUMB_W, THUMB_W * 3)
    } else {
        img
    };
    let mut out = std::io::Cursor::new(Vec::new());
    if img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p[3] < 255) {
        img.write_to(&mut out, image::ImageFormat::Png)?;
    } else {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80).encode_image(&img.to_rgb8())?;
    }
    Ok(out.into_inner())
}

/// A texture in a format browsers can show: PNG/JPEG pass through, TGA/TIFF/BMP/PSD become PNG (max 2048 px).
pub fn browser_image(bytes: Vec<u8>, name: &str) -> Result<Vec<u8>> {
    let e = ext(name);
    if matches!(e.as_str(), "png" | "jpg" | "jpeg") {
        return Ok(bytes);
    }
    let img = if e == "psd" {
        // the psd crate allocates width x height up front: check the header first (height at 14, width at 18)
        let dim = |at: usize| {
            bytes
                .get(at..at + 4)
                .map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        };
        anyhow::ensure!(dim(14) <= 8192 && dim(18) <= 8192, "psd larger than 8192 px");
        let p = psd::Psd::from_bytes(&bytes).map_err(|e| anyhow::anyhow!("psd: {e}"))?;
        image::RgbaImage::from_raw(p.width(), p.height(), p.rgba())
            .map(image::DynamicImage::ImageRgba8)
            .ok_or_else(|| anyhow::anyhow!("psd size"))?
    } else {
        image::load_from_memory(&bytes)?
    };
    let img = if img.width().max(img.height()) > 2048 {
        img.thumbnail(2048, 2048)
    } else {
        img
    };
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// How Unity would dress a model from this package: its import settings (.meta) map each FBX material name to a
/// Unity material (.mat), whose base color, main texture and normal map we read. Materials are also offered by
/// their own name (Unity's "search by name" convention), plus a fallback named after the model file.
/// Texture values are paths inside the package.
pub fn package_materials(pkg: &Path, model: &str) -> Result<Value> {
    let mut paths: HashMap<String, String> = HashMap::new();
    let mut metas: HashMap<String, String> = HashMap::new();
    let mut assets: HashMap<String, Vec<u8>> = HashMap::new();
    each_entry(pkg, |guid, leaf, e| {
        let small = e.size() < 512 * 1024;
        match leaf {
            "pathname" => {
                let p = pathname(e)?;
                if !p.to_lowercase().ends_with(".mat") {
                    assets.remove(&guid); // only material text is kept
                }
                paths.insert(guid, p);
            }
            "asset.meta" if small => {
                let mut s = String::new();
                let _ = e.read_to_string(&mut s); // not text: kept empty
                metas.insert(guid, s);
            }
            "asset" if small && paths.get(&guid).is_none_or(|p| p.to_lowercase().ends_with(".mat")) => {
                let mut b = Vec::new();
                e.read_to_end(&mut b)?;
                assets.insert(guid, b);
            }
            _ => {}
        }
        Ok(false)
    })?;
    let textures: Vec<(&String, &String)> = paths
        .iter()
        .filter(|(_, p)| {
            matches!(
                ext(p).as_str(),
                "png" | "jpg" | "jpeg" | "tga" | "tif" | "tiff" | "psd" | "bmp"
            )
        })
        .collect();
    let mat = |guid: &str| -> Option<Value> {
        let raw = assets.get(guid)?;
        let Some(y) = std::str::from_utf8(raw).ok().filter(|y| y.starts_with("%YAML")) else {
            // binary .mat (older Unity): it lists the files it references by their 16-byte guid, so find which
            // textures appear in it; names tell normal maps from the main texture.
            // ponytail: no property names here, so a material with several color textures gets the first one
            let refs = |g: &str| {
                let gb = guid_bytes(g);
                gb.len() == 16 && raw.windows(16).any(|w| w == gb)
            };
            let hits: Vec<&String> = textures.iter().filter(|(g, _)| refs(g)).map(|(_, p)| *p).collect();
            let normal = |p: &str| {
                let n = fname(Path::new(p)).to_lowercase();
                ["normal", "_nrm", "_n.", "bump", "_nm."].iter().any(|k| n.contains(k))
            };
            return Some(
                json!({"color": null, "map": hits.iter().find(|p| !normal(p)), "normal": hits.iter().find(|p| normal(p))}),
            );
        };
        let (mut tex, mut key, mut color) = (HashMap::new(), String::new(), None);
        for l in y.lines().map(str::trim) {
            if let Some(k) = l.strip_prefix("- ").and_then(|k| k.strip_suffix(':')) {
                key = k.to_string();
            } else if l.starts_with("m_Texture:") && !l.contains("fileID: 0") {
                if let Some(g) = l
                    .split("guid: ")
                    .nth(1)
                    .map(|g| g.trim_end_matches(|c: char| !c.is_ascii_hexdigit()))
                {
                    tex.insert(key.clone(), g.chars().take(32).collect::<String>());
                }
            } else if let Some((k, rgba)) = l.strip_prefix("- ").and_then(|x| x.split_once(": {r: ")) {
                if color.is_none() && matches!(k, "_BaseColor" | "_Color" | "_Tint" | "_MainColor") {
                    let n: Vec<f64> = rgba
                        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e'))
                        .filter_map(|x| x.parse().ok())
                        .collect();
                    color = Some(n);
                }
            }
        }
        let pick = |keys: &[&str]| keys.iter().find_map(|k| paths.get(tex.get(*k)?).cloned());
        Some(json!({
            "color": color,
            "map": pick(&["_BaseMap", "_BaseColorMap", "_MainTex", "_Albedo", "_AlbedoMap", "_Diffuse", "_MainTexture", "_BaseColorTexture"]),
            "normal": pick(&["_BumpMap", "_NormalMap", "_Normal"]),
        }))
    };
    let stem = |p: &str| {
        Path::new(p)
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    let mut out = serde_json::Map::new();
    for (g, p) in paths.iter().filter(|(_, p)| p.to_lowercase().ends_with(".mat")) {
        if let Some(m) = mat(g) {
            out.insert(stem(p), m);
        }
    }
    // the model's own remapping wins over name matches
    let model_guid = paths.iter().find(|(_, p)| p.as_str() == model).map(|(g, _)| g.clone());
    if let Some(meta) = model_guid.and_then(|g| metas.get(&g)) {
        let (mut is_mat, mut name) = (false, None);
        for l in meta.lines().map(str::trim) {
            if l.starts_with("type: ") {
                is_mat = l.ends_with("UnityEngine:Material");
            } else if let Some(n) = l.strip_prefix("name: ").filter(|_| is_mat) {
                name = Some(n.to_lowercase());
            } else if let (Some(n), Some(g)) = (name.as_ref(), l.strip_prefix("second: {fileID: 2100000, guid: ")) {
                if let Some(m) = mat(&g.chars().take(32).collect::<String>()) {
                    out.insert(n.clone(), m);
                }
                name = None;
            }
        }
    }
    // otherwise: a material named after the model ("mine_bot@walk" shares mine_bot's look), or one in the Materials
    // folder beside it, where older Unity versions created a model's materials on import
    let ms = stem(model).split('@').next().unwrap_or("").to_string();
    let beside = format!("{}/materials/", model.rsplit_once('/').map_or("", |x| x.0)).to_lowercase();
    let is_mat = |p: &&String| p.to_lowercase().ends_with(".mat");
    let fallback = [
        paths
            .iter()
            .filter(|(_, p)| is_mat(p) && !ms.is_empty() && stem(p).contains(&ms))
            .find_map(|(g, _)| mat(g).filter(|m| !m["map"].is_null())),
        paths
            .iter()
            .filter(|(_, p)| is_mat(p) && p.to_lowercase().starts_with(&beside))
            .find_map(|(g, _)| mat(g).filter(|m| !m["map"].is_null())),
    ]
    .into_iter()
    .flatten()
    .next();
    Ok(json!({"materials": out, "fallback": fallback}))
}

/// File list of any package; .rar has no reader and lists as empty.
pub fn package_files(path: &Path, previews: bool) -> Result<Vec<Inner>> {
    match ext(&path.to_string_lossy()).as_str() {
        "unitypackage" => unitypackage_files(path, previews),
        "zip" => {
            let mut z = zip::ZipArchive::new(BufReader::new(File::open(path)?))?;
            let mut out = Vec::new();
            for i in 0..z.len() {
                let f = z.by_index_raw(i)?;
                if !f.is_dir() {
                    out.push(Inner {
                        path: f.name()?.into_owned(),
                        size: f.size(),
                        preview: None,
                    });
                }
            }
            Ok(out)
        }
        // the headers list every file; nothing is decompressed (an encrypted list fails: "can't read")
        "7z" => Ok(
            sevenz_rust2::ArchiveReader::open(path, sevenz_rust2::Password::empty())?
                .archive()
                .files
                .iter()
                .filter(|f| !f.is_directory())
                .map(|f| Inner {
                    path: f.name().replace('\\', "/"),
                    size: f.size(),
                    preview: None,
                })
                .collect(),
        ),
        _ => Ok(vec![]),
    }
}

// ------------------------------------------------------------------ library walk

#[derive(Clone, Debug, Serialize)]
pub struct Stat {
    pub path: String,
    pub size: u64,
    pub mtime: f64,
}

/// One asset as found on disk: a folder (with Info image, project files, or a leaf) or a loose package file.
#[derive(Debug)]
pub struct Found {
    pub id: String,
    pub kind: &'static str,
    pub name: String,
    pub path: String,
    pub category: Vec<String>,
    pub images: Vec<String>,
    pub packages: Vec<Stat>,
    pub loose: Vec<Stat>,
}

/// Curator's work in progress (a move's `.curator-incoming-*` copy, a cover download): never part of the library.
pub fn curator_temp(name: &str) -> bool {
    name.starts_with(".curator-")
}

pub fn walk_files(d: &Path, root: &Path) -> Vec<Stat> {
    let (mut out, mut stack) = (Vec::new(), vec![d.to_path_buf()]);
    while let Some(dir) = stack.pop() {
        for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
            if curator_temp(&e.file_name().to_string_lossy()) {
                continue;
            }
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                stack.push(e.path());
            } else if m.is_file() {
                out.push(Stat {
                    path: rel(&e.path(), root),
                    size: m.len(),
                    mtime: mtime(&m),
                });
            }
        }
    }
    out
}

/// Package file names that differ only in their version ("fps v1.3.2", "fps v1.6.2 (04 nov 2026)"): versions
/// of one product side by side, not a dump of several.
fn one_product(names: &[String]) -> bool {
    let mut bare = names.iter().filter(|n| PKG_EXT.contains(&ext(n).as_str())).map(|n| {
        let stem = n.rsplit_once('.').map_or(n.as_str(), |s| s.0);
        let v = version_from(stem);
        let cut = stem.rfind(v.as_str()).filter(|_| !v.is_empty()).unwrap_or(stem.len());
        stem[..cut].trim_end_matches([' ', '_', '-', 'v', '(']).to_string()
    });
    let first = bare.next().unwrap_or_default();
    !first.is_empty() && bare.all(|b| b == first)
}

/// Single models among one folder's files, sorted: each model with its sidecars, the files named after it
/// (`car.fbx` + `car.mtl`, `car_albedo.png`; `car.obj` joins `car.fbx`). A file matching several models goes with
/// the longest name; archives and files matching none are left out.
pub fn model_groups(files: &[PathBuf]) -> Vec<Vec<PathBuf>> {
    let mut files = files.to_vec();
    files.sort();
    let stem = |p: &Path| {
        p.file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    let model = |p: &Path| kind_of(&fname(p)) == "model";
    let mut groups: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for f in files.iter().filter(|f| model(f) && !stem(f).is_empty()) {
        groups.entry(stem(f)).or_default().push(f.clone());
    }
    for f in files
        .iter()
        .filter(|f| !model(f) && !PKG_EXT.contains(&ext(&fname(f)).as_str()))
    {
        let s = stem(f);
        let owner = groups
            .keys()
            .filter(|m| {
                s == **m
                    || s.strip_prefix(m.as_str())
                        .is_some_and(|r| r.starts_with(['_', '-', '.', ' ']))
            })
            .max_by_key(|m| m.len())
            .cloned();
        if let Some(m) = owner {
            groups.entry(m).or_default().push(f.clone());
        }
    }
    groups.into_values().collect()
}

/// A 3D model download: every subfolder is a model part (source, textures, fbx, ...) and there is a model file,
/// either in the folder itself or, with two or more parts, inside them. One lone part folder (`3D/FBX/`) stays a
/// category. ponytail: a category holding only folders named like parts (`Models/FBX`, `Models/OBJ`) becomes one
/// asset; the re-sort preview shows it before anything moves.
fn model_folder(d: &Path, dirs: &[PathBuf], names: &[String]) -> bool {
    let dirs: Vec<&PathBuf> = dirs.iter().filter(|p| !fname(p).starts_with('.')).collect();
    let model = |n: &str| kind_of(n) == "model";
    if dirs.is_empty()
        || !dirs
            .iter()
            .all(|p| MODEL_PARTS.contains(&fname(p).to_lowercase().as_str()))
    {
        return false;
    }
    names.iter().any(|n| model(n))
        || (dirs.len() >= 2 && dirs.iter().any(|p| walk_files(p, d).iter().any(|f| model(&f.path))))
}

/// A folder is one asset if it has an Info image, Unity project files, is a 3D model download (`model_folder`) or
/// has no subfolders (unless it is a flat
/// dump of several packages without images, like Unsorted/; versions of one product still count as one asset). Otherwise it is a category: each loose package
/// file in it is an asset, and its subfolders are searched. The inbox and _Needs Review at the root are always
/// containers (_Duplicates is skipped).
pub fn classify(root: &Path, start: Option<&Path>, inbox: &str) -> Vec<Found> {
    let start = start.unwrap_or(root).to_path_buf();
    let cats0: Vec<String> = if start == root {
        vec![]
    } else {
        rel(&start, root).split('/').map(String::from).collect()
    };
    let (mut out, mut stack) = (Vec::new(), vec![(start.clone(), cats0)]);
    while let Some((d, cats)) = stack.pop() {
        // hidden folders (.stfolder, .stversions, .alg_meta) are tool data, not assets: never listed or moved
        if d != root && (SKIP_DIRS.contains(&fname(&d).as_str()) || fname(&d).starts_with('.')) {
            continue;
        }
        let (mut dirs, mut files) = (Vec::new(), Vec::new());
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            if curator_temp(&e.file_name().to_string_lossy()) {
                continue;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => dirs.push(e.path()),
                Ok(t) if t.is_file() => files.push(e.path()),
                _ => {}
            }
        }
        let names: Vec<String> = files.iter().map(|p| fname(p).to_lowercase()).collect();
        let is = |n: &String, list: &[&str]| list.contains(&ext(n).as_str());
        let n_pkg = names.iter().filter(|n| is(n, PKG_EXT)).count();
        let has_img = names.iter().any(|n| is(n, IMG_EXT));
        let container = d.parent() == Some(root) && [inbox, crate::organize::REVIEW].contains(&fname(&d).as_str());
        let groups = model_groups(&files);
        // a folder of loose models (3D/FBX/) is no pack: only models and their sidecars, under a generic name
        let dump = dirs.is_empty()
            && DUMP_NAMES.contains(&fname(&d).to_lowercase().as_str())
            && groups.iter().map(Vec::len).sum::<usize>() == files.len();
        let is_asset = d != root
            && d != start
            && !container
            && !dump
            && (names.iter().any(|n| n.starts_with("info") && is(n, IMG_EXT))
                || dirs.iter().any(|p| fname(p).eq_ignore_ascii_case("assets"))
                || names.iter().any(|n| n.ends_with(".meta"))
                || (dirs.is_empty() && !files.is_empty() && !(n_pkg >= 2 && !has_img && !one_product(&names)))
                || (n_pkg == 0 && model_folder(&d, &dirs, &names)));
        if !is_asset {
            for f in files.iter().filter(|f| is(&fname(f).to_lowercase(), PKG_EXT)) {
                let Ok(m) = f.metadata() else { continue };
                let r = rel(f, root);
                let name = Path::new(&r)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                out.push(Found {
                    id: id_of(&r),
                    kind: "package",
                    name,
                    category: cats.clone(),
                    images: vec![],
                    packages: vec![Stat {
                        path: r.clone(),
                        size: m.len(),
                        mtime: mtime(&m),
                    }],
                    loose: vec![],
                    path: r,
                });
            }
            // each loose model is an asset of its own, with the files named after it
            for g in groups {
                let r = rel(&g[0], root);
                let loose: Vec<Stat> = g
                    .iter()
                    .filter_map(|f| {
                        let m = f.metadata().ok()?;
                        Some(Stat {
                            path: rel(f, root),
                            size: m.len(),
                            mtime: mtime(&m),
                        })
                    })
                    .collect();
                out.push(Found {
                    id: id_of(&r),
                    kind: "model",
                    name: g[0]
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    category: cats.clone(),
                    images: loose
                        .iter()
                        .map(|l| l.path.clone())
                        .filter(|p| is(&p.to_lowercase(), IMG_EXT))
                        .collect(),
                    packages: vec![],
                    loose,
                    path: r,
                });
            }
            for sub in dirs {
                let mut c = cats.clone();
                c.push(fname(&sub));
                stack.push((sub, c));
            }
            continue;
        }
        let r = rel(&d, root);
        let (packages, loose): (Vec<Stat>, Vec<Stat>) =
            walk_files(&d, root).into_iter().partition(|f| is(&f.path, PKG_EXT));
        let mut images: Vec<String> = loose
            .iter()
            .filter(|f| is(&f.path.to_lowercase(), IMG_EXT) && Path::new(&f.path).parent() == Some(Path::new(&r)))
            .map(|f| f.path.clone())
            .collect();
        images.sort_by_key(|p| (!fname(Path::new(p)).to_lowercase().starts_with("info"), p.clone()));
        images.truncate(20);
        out.push(Found {
            id: id_of(&r),
            kind: "folder",
            name: fname(&d),
            category: cats[..cats.len().saturating_sub(1)].to_vec(),
            images,
            packages,
            loose,
            path: r,
        });
    }
    out
}

// ------------------------------------------------------------------ index

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Package {
    pub path: String,
    pub size: u64,
    pub mtime: f64,
    pub store: Option<Value>,
    pub error: Option<String>,
    pub nfiles: usize,
    pub version: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Asset {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub path: String,
    pub category: Vec<String>,
    pub images: Vec<String>,
    pub packages: Vec<Package>,
    pub size: u64,
    pub mtime: f64,
    /// When it arrived (seconds): its newest package's first appearance in the index, kept when files move.
    #[serde(default)]
    pub added: f64,
    pub version: String,
    /// URL of the card image: an Info image from the folder or a preview baked into a package.
    pub thumb: Option<String>,
    /// Newest version on the Asset Store: {id, name, date, newer} where newer = it's newer than the package here.
    pub latest: Option<Value>,
    /// 3D model files in it, loose or inside its packages.
    #[serde(default)]
    pub models: usize,
    /// Its biggest model the viewer opens, as `render_key`: a card image rendered from it is kept under this key.
    #[serde(default)]
    pub render: Option<String>,
}

/// A connection to an index whose schema already exists (open_db made it at startup); cheap enough per request.
pub fn connect(data: &Path) -> Result<Connection> {
    let db = Connection::open(data.join("curator.db"))?;
    db.busy_timeout(std::time::Duration::from_secs(10))?;
    Ok(db)
}

/// connect, creating the data folder and schema first.
pub fn open_db(data: &Path) -> Result<Connection> {
    fs::create_dir_all(data)?;
    let db = connect(data)?;
    db.execute_batch(
        "pragma journal_mode=wal;
        create table if not exists packages(path text primary key, size int, mtime real, meta text, error text, nfiles int);
        create table if not exists files(id integer primary key, pkg text, path text, size int, preview blob);
        create index if not exists files_pkg on files(pkg);
        create virtual table if not exists files_fts using fts5(path, tokenize='trigram');
        create table if not exists assets(id text primary key, json text);
        create table if not exists loose(asset text, path text, size int);
        create index if not exists loose_asset on loose(asset);
        create table if not exists store_cats(id text primary key, cat text, image text, checked real);
        create table if not exists state(key text primary key, value text);
        create table if not exists renders(key text primary key, img blob, at real);",
    )?;
    let _ = db.execute("alter table store_cats add column latest text", []); // added later; fails once it exists

    // when each package first showed up (Recently added); kept across renames and re-reads. An index from before
    // this column starts from file times.
    if db.execute("alter table packages add column added real", []).is_ok() {
        db.execute("update packages set added=mtime where mtime>=0", [])?;
    }

    // packages indexed before plain-tar .unitypackages were readable: read again on the next scan
    db.execute("update packages set mtime=-1 where error='invalid gzip header'", [])?;
    // .7z indexed before it was readable listed no files: read again on the next scan
    db.execute(
        "update packages set mtime=-1 where lower(path) like '%.7z' and nfiles=0 and error is null and mtime>=0",
        [],
    )?;
    Ok(db)
}

pub fn set_state(db: &Connection, k: &str, v: impl ToString) -> Result<()> {
    db.execute("insert or replace into state values(?,?)", params![k, v.to_string()])?;
    Ok(())
}

pub fn get_state(db: &Connection, k: &str) -> Option<String> {
    db.query_row("select value from state where key=?", [k], |r| r.get(0))
        .ok()
}

fn drop_files(db: &Connection, pkg: &str) -> Result<()> {
    db.execute(
        "delete from files_fts where rowid in (select id from files where pkg=?)",
        [pkg],
    )?;
    db.execute("delete from files where pkg=?", [pkg])?;
    Ok(())
}

struct Indexed {
    stat: Stat,
    meta: Option<Value>,
    files: Vec<Inner>,
    error: Option<String>,
}

fn index_one(root: &Path, s: &Stat) -> Indexed {
    let full = root.join(&s.path);
    let meta = if ext(&s.path) == "unitypackage" {
        store_meta(&full)
    } else {
        None
    };
    match package_files(&full, true) {
        Ok(files) => Indexed {
            stat: s.clone(),
            meta,
            files,
            error: None,
        },
        Err(e) => Indexed {
            stat: s.clone(),
            meta,
            files: vec![],
            error: Some(e.to_string()),
        },
    }
}

/// Percent-encode a library path for use in a /lib/ URL.
pub fn url_path(p: &str) -> String {
    p.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

static SCANNING: Mutex<()> = Mutex::new(());

/// Clears the "scan running" flag however the scan ends (error or panic included).
struct ScanDone<'a>(&'a Path);
impl Drop for ScanDone<'_> {
    fn drop(&mut self) {
        if let Ok(db) = connect(self.0) {
            let _ = set_state(&db, "scan_running", 0);
            let _ = set_state(&db, "scan_phase", "");
        }
    }
}

/// Index the library. Incremental: unchanged packages are skipped, moved/renamed ones (same name, size, mtime)
/// keep their index. Only one scan runs at a time; a second caller waits for the first.
/// `by` is shown in the UI: a user name, "automatic" or "command line".
pub fn scan(root: &Path, data: &Path, workers: usize, inbox: &str, by: &str) -> Result<()> {
    let _one = SCANNING.lock().unwrap_or_else(|e| e.into_inner());
    let db = open_db(data)?;
    set_state(&db, "scan_by", by)?;
    set_state(&db, "scan_running", 1)?;
    let _done = ScanDone(data);
    set_state(&db, "scan_started", now_ms())?;
    set_state(&db, "scan_phase", "folders")?;
    set_state(&db, "scan_total", 0)?;
    set_state(&db, "scan_done", 0)?;
    let mut found = classify(root, None, inbox);
    let pkgs: HashMap<String, Stat> = found
        .iter()
        .flat_map(|a| a.packages.iter().cloned())
        .map(|p| (p.path.clone(), p))
        .collect();
    let mut known: HashMap<String, (u64, f64)> = db
        .prepare("select path,size,mtime from packages")?
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
        .collect::<Result<_, _>>()?;
    // the first index has no arrival times to go by: packages count as added when their files were written
    let first = get_state(&db, "last_scan").is_none();

    let gone: Vec<String> = known.keys().filter(|k| !pkgs.contains_key(*k)).cloned().collect();
    let sig = |(s, m): (u64, f64)| (s, m.to_bits()); // moved or renamed: same size and mtime
    let mut by_sig: HashMap<_, Vec<String>> = HashMap::new();
    for g in &gone {
        by_sig.entry(sig(known[g])).or_default().push(g.clone());
    }
    let (mut moved, mut removed) = (0, 0);
    let fresh: Vec<&Stat> = pkgs.values().filter(|p| !known.contains_key(&p.path)).collect();
    for p in fresh {
        if let Some(old) = by_sig.get_mut(&sig((p.size, p.mtime))).and_then(Vec::pop) {
            db.execute("update packages set path=? where path=?", params![p.path, old])?;
            db.execute("update files set pkg=? where pkg=?", params![p.path, old])?;
            let v = known.remove(&old).unwrap();
            known.insert(p.path.clone(), v);
            moved += 1;
        }
    }
    for olds in by_sig.into_values() {
        for g in olds {
            drop_files(&db, &g)?;
            db.execute("delete from packages where path=?", [&g])?;
            removed += 1;
        }
    }

    rebuild_assets(&db, &found)?; // browsable right away; package details fill in as indexing proceeds
    set_state(&db, "scan_phase", "packages")?;
    let todo: Vec<Stat> = pkgs
        .values()
        .filter(|p| known.get(&p.path) != Some(&(p.size, p.mtime)))
        .cloned()
        .collect();
    println!(
        "{} assets, {} packages: {} to index, {moved} moved, {removed} removed",
        found.len(),
        pkgs.len(),
        todo.len()
    );
    set_state(&db, "scan_total", todo.len())?;

    let queue = Mutex::new(todo.iter());
    let (tx, rx) = mpsc::channel();
    std::thread::scope(|s| -> Result<()> {
        for _ in 0..workers.max(1) {
            let tx = tx.clone();
            let queue = &queue;
            s.spawn(move || {
                while let Some(p) = {
                    let n = queue.lock().unwrap().next();
                    n
                } {
                    if tx.send(index_one(root, p)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        for (i, ix) in rx.into_iter().enumerate() {
            let t = db.unchecked_transaction()?;
            save_indexed(&t, &ix, if first { ix.stat.mtime } else { now_secs() })?;
            set_state(&t, "scan_done", i + 1)?;
            t.commit()?;
            println!(
                "[{}/{}] {}{}",
                i + 1,
                todo.len(),
                ix.stat.path,
                ix.error.map(|e| format!("  ERROR {e}")).unwrap_or_default()
            );
        }
        Ok(())
    })?;

    crate::organize::refresh_store(&db)?;
    crate::organize::fetch_covers(root, &db, &mut found)?;
    rebuild_assets(&db, &found)?;
    set_state(&db, "last_scan", now_ms())?;
    Ok(())
}

/// A package's contents and header, replacing what the index had for it. `added`: when it arrived, kept from
/// before if the package was indexed already.
fn save_indexed(t: &Connection, ix: &Indexed, added: f64) -> Result<()> {
    drop_files(t, &ix.stat.path)?;
    let mut ins = t.prepare_cached("insert into files(pkg,path,size,preview) values(?,?,?,?)")?;
    let mut fts = t.prepare_cached("insert into files_fts(rowid,path) values(?,?)")?;
    for f in &ix.files {
        ins.execute(params![ix.stat.path, f.path, f.size, f.preview])?;
        fts.execute(params![t.last_insert_rowid(), f.path])?;
    }
    t.execute(
        "insert into packages(path,size,mtime,meta,error,nfiles,added) values(?,?,?,?,?,?,?)
        on conflict(path) do update set size=excluded.size, mtime=excluded.mtime, meta=excluded.meta,
            error=excluded.error, nfiles=excluded.nfiles,
            added=coalesce(packages.added, iif(packages.mtime<0, excluded.mtime, excluded.added))",
        // mtime<0: an old package queued for a re-read, not a new arrival
        params![
            ix.stat.path,
            ix.stat.size,
            ix.stat.mtime,
            ix.meta.as_ref().map(Value::to_string),
            ix.error,
            ix.files.len(),
            added
        ],
    )?;
    Ok(())
}

/// Re-read one asset now, so a package swapped by hand outside the inbox shows without waiting for the daily
/// scan: index its new and changed packages, forget the ones that are gone, and rewrite its row. The rest of the
/// index is left alone. Fails while a scan runs (that scan would overwrite the row from its earlier walk).
/// `first` runs under the same lock before the folder is read, so no scan starts in between (a deletion).
pub fn rescan_asset(
    root: &Path,
    data: &Path,
    inbox: &str,
    path: &str,
    first: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let Ok(_one) = SCANNING.try_lock() else {
        anyhow::bail!("a scan is running; try again when it finishes")
    };
    first()?;
    let db = connect(data)?;
    // classify never counts its starting folder as an asset, so start one level up
    let parent = root
        .join(path)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or(root.to_path_buf());
    let Some(f) = classify(root, Some(&parent), inbox)
        .into_iter()
        .find(|f| f.path == path)
    else {
        // gone, or now part of another asset (a second version beside a loose package makes its folder one)
        anyhow::bail!("{path} moved or now belongs to another asset; the next scan sorts that out")
    };
    let old: Vec<String> = db
        .query_row("select json from assets where id=?", [&f.id], |r| r.get::<_, String>(0))
        .ok()
        .and_then(|j| serde_json::from_str::<Asset>(&j).ok())
        .map_or(vec![], |a| a.packages.into_iter().map(|p| p.path).collect());
    let sig = |path: &str| -> Option<(u64, f64)> {
        db.query_row("select size,mtime from packages where path=?", [path], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .ok()
    };
    // gone from the folder; one with the same size and time as a new name was renamed: it keeps its index
    let mut gone: Vec<(String, Option<(u64, f64)>)> = old
        .iter()
        .filter(|p| !f.packages.iter().any(|n| &n.path == *p))
        .map(|p| (p.clone(), sig(p)))
        .collect();
    // read new and changed packages before taking the write lock: a big one takes minutes
    let (mut fresh, mut renamed) = (Vec::new(), Vec::new());
    for p in &f.packages {
        if sig(&p.path) == Some((p.size, p.mtime)) {
            continue;
        }
        match gone.iter().position(|(_, s)| *s == Some((p.size, p.mtime))) {
            Some(i) => renamed.push((gone.remove(i).0, p.path.clone())),
            None => fresh.push(index_one(root, p)),
        }
    }
    let t = db.unchecked_transaction()?;
    for (p, _) in &gone {
        drop_files(&t, p)?; // ponytail: a package moved elsewhere is re-read by the next full scan
        t.execute("delete from packages where path=?", [p])?;
    }
    for (from, to) in &renamed {
        t.execute("update packages set path=? where path=?", params![to, from])?;
        t.execute("update files set pkg=? where pkg=?", params![to, from])?;
    }
    for ix in &fresh {
        save_indexed(&t, ix, now_secs())?;
    }
    t.execute("delete from assets where id=?", [&f.id])?;
    t.execute("delete from loose where asset=?", [&f.id])?;
    put_asset(&t, &f, Some(now_secs()))?;
    t.commit()?;
    Ok(())
}

/// Seconds since 1970 at full clock precision, comparable with file times (now_ms rounds down, so a file
/// written this millisecond would look newer than "now").
pub fn now_secs() -> f64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// A folder's image URLs, and its card image: a grid-sized copy of the first one, where v changes with the file
/// so browsers can keep each version for good.
pub fn image_urls(f: &Found) -> (Vec<String>, Option<String>) {
    let thumb = f.images.first().map(|img| {
        let v = f
            .loose
            .iter()
            .find(|l| &l.path == img)
            .map_or(0, |l| (l.mtime * 1000.0) as u64);
        format!("/thumb/{}?v={v}", url_path(img))
    });
    (
        f.images.iter().map(|p| format!("/lib/{}", url_path(p))).collect(),
        thumb,
    )
}

/// Assets are cheap to rebuild from the walk + package table, so every scan rewrites them.
fn rebuild_assets(db: &Connection, found: &[Found]) -> Result<()> {
    let t = db.unchecked_transaction()?;
    let new = get_state(&t, "last_scan").is_some().then(now_secs);
    t.execute_batch("delete from assets; delete from loose;")?;
    for f in found {
        put_asset(&t, f, new)?;
    }
    t.commit()?;
    Ok(())
}

/// Write one asset's row (and its loose files) from the walk and the package table. `new`: when a package the
/// index hasn't read yet arrived (now, or None on the first index, which goes by file times).
fn put_asset(t: &Connection, f: &Found, new: Option<f64>) -> Result<()> {
    let mut meta = t.prepare_cached("select meta,error,nfiles from packages where path=?")?;
    let mut arrived = t.prepare_cached("select added from packages where path=?")?;
    let added = f
        .packages
        .iter()
        .filter_map(|s| {
            arrived
                .query_row([&s.path], |r| r.get::<_, Option<f64>>(0))
                .unwrap_or(new)
        })
        .fold(None, |m: Option<f64>, a| Some(m.map_or(a, |m| m.max(a))));
    let mut packages: Vec<Package> = f
        .packages
        .iter()
        .map(|s| {
            let (store, error, nfiles): (Option<Value>, Option<String>, usize) = meta
                .query_row([&s.path], |r| {
                    let m: Option<String> = r.get(0)?;
                    Ok((m.and_then(|m| serde_json::from_str(&m).ok()), r.get(1)?, r.get(2)?))
                })
                .unwrap_or((None, None, 0));
            let version = store
                .as_ref()
                .and_then(|m| m["version"].as_str().map(String::from))
                .unwrap_or_else(|| version_from(&fname(Path::new(&s.path))));
            Package {
                path: s.path.clone(),
                size: s.size,
                mtime: s.mtime,
                store,
                error,
                nfiles,
                version,
            }
        })
        .collect();
    newest_first(&mut packages);
    let (images, thumb) = image_urls(f);
    let thumb = match thumb {
        Some(t) => Some(t),
        None => packages.iter().find_map(|p| {
            t.query_row(
                "select id from files where pkg=? and preview is not null order by (path like '%.prefab') desc limit 1",
                [&p.path],
                |r| r.get::<_, i64>(0),
            )
            .ok()
            .map(|id| format!("/prev/{id}"))
        }),
    };
    let latest = latest_for(t, &packages);
    let like = |exts: &[&str]| {
        exts.iter()
            .map(|e| format!("lower(path) like '%.{e}'"))
            .collect::<Vec<_>>()
            .join(" or ")
    };
    let mut count = t.prepare_cached(&format!(
        "select count(*) from files where pkg=? and ({})",
        like(MODEL_EXT)
    ))?;
    let models = f.loose.iter().filter(|l| kind_of(&l.path) == "model").count()
        + packages
            .iter()
            .map(|p| count.query_row([&p.path], |r| r.get::<_, usize>(0)).unwrap_or(0))
            .sum::<usize>();
    // its biggest model the viewer opens: a card image rendered from it in the browser is kept under its key
    let mut biggest = t.prepare_cached(&format!(
        "select path,size from files where pkg=? and ({}) order by size desc limit 1",
        like(VIEWABLE)
    ))?;
    let render = f
        .loose
        .iter()
        .filter(|l| VIEWABLE.contains(&ext(&l.path).as_str()))
        .map(|l| (l.path.clone(), l.size))
        .chain(packages.iter().filter_map(|p| {
            biggest
                .query_row([&p.path], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u64>(1)?)))
                .ok()
        }))
        .max_by_key(|m| m.1)
        .map(|(p, size)| render_key(&fname(Path::new(&p)), size));
    // no picture of its own: that render, else the preview Blender keeps in a loose .blend
    let thumb = thumb
        .or_else(|| {
            let key = render.as_ref()?;
            let at: f64 = t
                .query_row("select at from renders where key=?", [key], |r| r.get(0))
                .ok()?;
            Some(format!("/render/{key}?v={}", at as u64))
        })
        .or_else(|| {
            f.loose
                .iter()
                .filter(|l| ext(&l.path) == "blend")
                .max_by_key(|l| l.size)
                .map(|l| format!("/blendthumb/{}?v={}", url_path(&l.path), (l.mtime * 1000.0) as u64))
        });
    let mtime = packages
        .iter()
        .map(|p| p.mtime)
        .chain(f.loose.iter().map(|l| l.mtime))
        .fold(0.0, f64::max);
    let a = Asset {
        id: f.id.clone(),
        kind: f.kind.into(),
        name: f.name.clone(),
        path: f.path.clone(),
        category: f.category.clone(),
        images,
        size: packages.iter().map(|p| p.size).sum::<u64>() + f.loose.iter().map(|l| l.size).sum::<u64>(),
        mtime,
        // ponytail: loose files have no arrival record, so their newest file time stands in (a copy that kept old
        // dates looks old); a per-file table would fix it if loose-only assets matter
        added: added.unwrap_or(mtime),
        version: packages
            .first()
            .map(|p| p.version.clone())
            .unwrap_or_else(|| version_from(&f.name)),
        thumb,
        latest,
        models,
        render,
        packages,
    };
    t.execute(
        "insert into assets values(?,?)",
        params![a.id, serde_json::to_string(&a)?],
    )?;
    let mut ins = t.prepare_cached("insert into loose values(?,?,?)")?;
    for l in &f.loose {
        ins.execute(params![a.id, l.path, l.size])?;
    }
    Ok(())
}

/// Where a card image rendered from a model is kept: by the model's file name and size, so it follows the model
/// when it moves. ponytail: renders of models since deleted stay in the table; prune if it ever grows large
pub fn render_key(name: &str, size: u64) -> String {
    digest(&format!("{}|{size}", name.to_lowercase()))
}

/// Keep a card image the browser rendered from an asset's main model (`name`, `size`), and put it on the asset's
/// card if it has no picture of its own. Returns the card image URL.
pub fn save_render(db: &Connection, id: &str, name: &str, size: u64, image: &[u8]) -> Result<Option<String>> {
    let j: String = db.query_row("select json from assets where id=?", [id], |r| r.get(0))?;
    let mut a: Asset = serde_json::from_str(&j)?;
    let key = render_key(name, size);
    anyhow::ensure!(
        a.render.as_deref() == Some(key.as_str()),
        "{name} isn't the model this asset's card image comes from"
    );
    let img = thumb(image)?; // decoded first, so only an image is kept, and at grid size
    let at = now_ms();
    db.execute(
        "insert or replace into renders values(?,?,?)",
        params![key, img, at as f64],
    )?;
    if a.thumb
        .as_deref()
        .is_none_or(|t| t.starts_with("/render/") || t.starts_with("/blendthumb/"))
    {
        a.thumb = Some(format!("/render/{key}?v={at}"));
        db.execute(
            "update assets set json=? where id=?",
            params![serde_json::to_string(&a)?, id],
        )?;
    }
    Ok(a.thumb)
}

/// The preview Blender keeps in a .blend (its TEST block) as PNG, from plain or gzip-compressed files. None: no
/// preview. ponytail: zstd-compressed files and Blender 5's longer header aren't read (None)
pub fn blend_thumb(path: &Path) -> Result<Option<Vec<u8>>> {
    use std::io::BufRead;
    let mut f = BufReader::new(File::open(path)?);
    let gz = f.fill_buf()?.starts_with(&[0x1f, 0x8b]);
    let mut r: Box<dyn Read> = if gz {
        Box::new(flate2::bufread::GzDecoder::new(f))
    } else {
        Box::new(f)
    };
    let mut head = [0u8; 12];
    r.read_exact(&mut head)?;
    let ptr = match (&head[..7], head[7]) {
        (b"BLENDER", b'_') => 4,
        (b"BLENDER", b'-') => 8,
        _ => return Ok(None),
    };
    let little = head[8] == b'v';
    let int = |b: &[u8]| {
        let a = [b[0], b[1], b[2], b[3]];
        if little {
            i32::from_le_bytes(a)
        } else {
            i32::from_be_bytes(a)
        }
    };
    let mut block = vec![0u8; 16 + ptr]; // code, length, old pointer, SDNA index, count
    for _ in 0..64 {
        r.read_exact(&mut block)?;
        let len = int(&block[4..8]);
        match &block[..4] {
            b"TEST" => {
                let mut wh = [0u8; 8];
                r.read_exact(&mut wh)?;
                let (w, h) = (int(&wh[..4]), int(&wh[4..]));
                anyhow::ensure!(
                    (1..=1024).contains(&w) && (1..=1024).contains(&h),
                    "odd preview size {w}x{h}"
                );
                let mut px = vec![0u8; (w * h * 4) as usize];
                r.read_exact(&mut px)?;
                let img = image::RgbaImage::from_raw(w as u32, h as u32, px).expect("sized above");
                let img = image::imageops::flip_vertical(&img); // stored bottom row first
                let mut out = std::io::Cursor::new(Vec::new());
                img.write_to(&mut out, image::ImageFormat::Png)?;
                return Ok(Some(out.into_inner()));
            }
            b"ENDB" => return Ok(None),
            _ => {
                anyhow::ensure!(len >= 0, "not a .blend block");
                std::io::copy(&mut r.by_ref().take(len as u64), &mut std::io::sink())?;
            }
        }
    }
    Ok(None)
}

/// The store's newest version vs. the newest package here, compared by the store's version ids (they only grow),
/// falling back to version names when a package has no id.
fn latest_for(db: &Connection, packages: &[Package]) -> Option<Value> {
    let (id, meta) = packages
        .iter()
        .find_map(|p| Some((crate::organize::store_id(p.store.as_ref()?)?, p.store.as_ref()?)))?;
    let (latest, checked): (String, f64) = db
        .query_row(
            "select latest,checked from store_cats where id=? and latest is not null",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok()?;
    let mut latest: Value = serde_json::from_str(&latest).ok()?;
    latest["name"].as_str()?; // "{}": the store page had no version (removed product or layout change)
    latest["checked"] = json!(checked as u64); // ms; when Curator last read the store page
    let num = |v: &Value| v.as_str().and_then(|s| s.parse::<u64>().ok()).or(v.as_u64());
    let ours = packages
        .iter()
        .filter_map(|p| num(&p.store.as_ref()?["version_id"]))
        .max();
    let newer = match (num(&latest["id"]), ours) {
        (Some(l), Some(o)) => l > o,
        _ => version_lt(
            meta["version"].as_str().unwrap_or(""),
            latest["name"].as_str().unwrap_or(""),
        ),
    };
    latest["newer"] = Value::Bool(newer);
    Some(latest)
}

/// "1.2.10" < "1.10": compares the numbers in each version name in order.
pub fn version_lt(a: &str, b: &str) -> bool {
    !a.is_empty() && !b.is_empty() && version_nums(a) < version_nums(b)
}

fn version_nums(s: &str) -> Vec<u64> {
    s.split(|c: char| !c.is_ascii_digit())
        .filter(|x| !x.is_empty())
        .map(|x| x.parse::<u64>().unwrap_or(0))
        .collect()
}

/// Newest version first: by the store's version id, then the version name, then the file's time (a copy of an
/// old version downloaded later is still the old version).
fn newest_first(packages: &mut [Package]) {
    packages.sort_by(|a, b| version_order(b, a));
}

fn version_order(a: &Package, b: &Package) -> std::cmp::Ordering {
    let key = |p: &Package| {
        let id = p.store.as_ref().map(|m| &m["version_id"]);
        let id = id.and_then(|v| v.as_str().and_then(|s| s.parse::<u64>().ok()).or(v.as_u64()));
        (id.unwrap_or(0), version_nums(&p.version))
    };
    key(a).cmp(&key(b)).then(a.mtime.total_cmp(&b.mtime))
}

/// Whether package `a` is a newer version than `b`, in the order newest_first uses.
pub fn newer(a: &Package, b: &Package) -> bool {
    version_order(a, b).is_gt()
}

/// Re-derive every asset's "latest store version" from the store cache (after a store re-check; no disk walk).
pub fn refresh_latest(db: &Connection) -> Result<()> {
    // immediate: take the write lock before reading, so a scan can't rewrite assets in between
    let t = rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)?;
    for mut a in load_assets(&t)? {
        a.latest = latest_for(&t, &a.packages);
        t.execute(
            "update assets set json=? where id=?",
            params![serde_json::to_string(&a)?, a.id],
        )?;
    }
    t.commit()?;
    Ok(())
}

pub fn load_assets(db: &Connection) -> Result<Vec<Asset>> {
    let mut st = db.prepare("select json from assets")?;
    let rows = st.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.filter_map(|j| serde_json::from_str(&j.ok()?).ok()).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn archive_reads_are_capped() {
        assert_eq!(super::read_capped(&b"abc"[..], 3).unwrap(), b"abc");
        assert!(super::read_capped(&b"abcd"[..], 3).is_err());
    }
}
