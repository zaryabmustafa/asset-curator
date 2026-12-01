//! Same checks as the original test_curator.py: parsing, classification, organize/undo and move-aware scan.
use curator::{core, organize, server};
use std::fs;
use std::io::Write;
use std::path::Path;

fn tar_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for (name, data) in entries {
        let mut h = tar::Header::new_gnu();
        h.set_size(data.len() as u64);
        h.set_cksum();
        tar.append_data(&mut h, name, *data).unwrap();
    }
    tar.into_inner().unwrap()
}

fn fake_unitypackage(path: &Path, meta: serde_json::Value) {
    let raw = tar_of(&[
        ("g1/pathname", b"Assets/Hero/Horse.fbx\n00"),
        ("g1/asset", b"x"),
        ("g1/preview.png", b"PNG"),
        ("g2/pathname", b"Assets/Hero/Horse.mat\n00"),
        ("g2/asset", b"xy"),
        ("g3/pathname", b"Assets/Hero"), // a folder: pathname but no asset
        ("g4/asset", b"zz"),             // data before its pathname, as real packages often have it
        ("g4/pathname", b"Assets/Hero/Late.fbx"),
    ]);
    let mut extra = b"A$".to_vec();
    let j = meta.to_string();
    extra.extend((j.len() as u16).to_le_bytes());
    extra.extend(j.as_bytes());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut gz = flate2::GzBuilder::new()
        .extra(extra)
        .write(fs::File::create(path).unwrap(), flate2::Compression::default());
    gz.write_all(&raw).unwrap();
    gz.finish().unwrap();
}

fn tree(root: &Path) -> Vec<String> {
    let mut v: Vec<String> = core::walk_files(root, root).into_iter().map(|s| s.path).collect();
    v.sort();
    v
}

fn touch(p: &Path) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, b"").unwrap();
}

#[test]
fn readers_and_classify() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    for d in ["3D Models/Animals/Horse Pack", "Unsorted", "Sounds/Music"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    let pkg = root.join("3D Models/Animals/Horse Pack/Horse v1.2.unitypackage");
    fake_unitypackage(
        &pkg,
        serde_json::json!({"link": {"id": "123"}, "version": "1.3", "title": "Horse"}),
    );
    touch(&root.join("3D Models/Animals/Horse Pack/Info.PNG"));
    fake_unitypackage(&root.join("Unsorted/Thing v2.0.unitypackage"), serde_json::json!({}));
    touch(&root.join("Unsorted/Other.zip"));
    touch(&root.join("Sounds/Music/song.mp3"));
    touch(&root.join("_Unsorted/Loose.zip")); // the inbox and _Needs Review are containers, even with only files
    touch(&root.join("_Needs Review/notes.txt"));

    assert_eq!(
        organize::store_id(&core::store_meta(&pkg).unwrap()).as_deref(),
        Some("123")
    );
    let mut files: Vec<(String, u64, bool)> = core::unitypackage_files(&pkg, true)
        .unwrap()
        .into_iter()
        .map(|f| (f.path, f.size, f.preview.is_some()))
        .collect();
    files.sort();
    assert_eq!(
        files,
        vec![
            ("Assets/Hero/Horse.fbx".into(), 1, true),
            ("Assets/Hero/Horse.mat".into(), 2, false),
            ("Assets/Hero/Late.fbx".into(), 2, false)
        ]
    );
    assert_eq!(
        core::extract(&pkg, "Assets/Hero/Horse.mat").unwrap().as_deref(),
        Some(&b"xy"[..])
    );
    assert_eq!(
        core::extract(&pkg, "Assets/Hero/Late.fbx").unwrap().as_deref(),
        Some(&b"zz"[..])
    );
    assert_eq!(core::extract(&pkg, "Assets/Hero/Missing.fbx").unwrap(), None);

    let assets = core::classify(root, None, "_Unsorted");
    let get = |n: &str| {
        assets
            .iter()
            .find(|a| a.name == n)
            .unwrap_or_else(|| panic!("missing {n}"))
    };
    assert_eq!(assets.len(), 5);
    assert_eq!(
        (get("Loose").kind, get("Loose").category.clone()),
        ("package", vec!["_Unsorted".to_string()])
    );
    assert_eq!(get("Horse Pack").category, ["3D Models", "Animals"]);
    assert_eq!(get("Horse Pack").images, ["3D Models/Animals/Horse Pack/Info.PNG"]);
    assert_eq!(
        (get("Thing v2.0").category.clone(), get("Thing v2.0").kind),
        (vec!["Unsorted".to_string()], "package")
    );
    assert_eq!(get("Other").kind, "package");
    assert_eq!(get("Music").category, ["Sounds"]);
    assert_eq!(core::version_from("Emerald AI v3.2.1"), "3.2.1");
    assert_eq!(core::version_from("FSM AI Template v1.1.5a"), "1.1.5");
    assert_eq!(core::version_from("Thing 2019.3.5f1"), "2019.3.5");
    assert_eq!(core::version_from("no version"), "");
}

#[test]
fn organize_scan_undo() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    fs::create_dir_all(root.join("_Unsorted/Drop Folder")).unwrap();
    fs::create_dir_all(root.join("Old/Horse")).unwrap();
    fake_unitypackage(
        &root.join("_Unsorted/Horse v1.2.unitypackage"),
        serde_json::json!({"link": {"id": "123"}, "title": "Horse: Deluxe", "version_id": "5", "version": "1.3"}),
    );
    fake_unitypackage(&root.join("_Unsorted/Mine.unitypackage"), serde_json::json!({}));
    fs::copy(
        root.join("_Unsorted/Horse v1.2.unitypackage"),
        root.join("Old/Horse/Horse v1.2.unitypackage"),
    )
    .unwrap();
    // identical mtime as well, so the copy is an exact duplicate
    let m = fs::metadata(root.join("_Unsorted/Horse v1.2.unitypackage"))
        .unwrap()
        .modified()
        .unwrap();
    fs::File::options()
        .write(true)
        .open(root.join("Old/Horse/Horse v1.2.unitypackage"))
        .unwrap()
        .set_modified(m)
        .unwrap();
    touch(&root.join("Old/Horse/Info.PNG"));
    let before = tree(&root);

    // seed the store cache instead of hitting the network; map old folders
    let db = core::open_db(&data).unwrap();
    // checked far in the future = always fresh, so the test never touches the network
    db.execute("insert into store_cats(id,cat,image,checked,latest) values('123','[\"Tools\",\"Behavior AI\"]',null,1e15,'{}')", []).unwrap();
    fs::write(
        data.join("folders.json"),
        r#"{"Sounds": "Audio", "Custom Packages": null}"#,
    )
    .unwrap();

    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    assert_eq!(
        db.query_row("select count(*) from files", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        9
    );
    let hits: i64 = db
        .query_row(
            "select count(*) from files_fts where files_fts match '\"orse.fb\"'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(hits, 3, "trigram search finds substrings");

    // covers: off by default; the preview lists the folder and the Info image a replacement would delete
    assert!(!organize::replace_covers(&db));
    let preview = organize::cover_preview(&db).unwrap();
    let horse = preview
        .iter()
        .find(|p| p["path"] == "Old/Horse")
        .expect("store folder needs a cover");
    assert_eq!(horse["replaces"], serde_json::json!(["Info.PNG"]));
    assert!(horse["cover"].is_null(), "no cover URL cached yet");
    assert!(organize::needs_cover("folder", &["A/Info.png".into()]));
    assert!(!organize::needs_cover("folder", &["A/Info.jpg".into()]));

    let dry = organize::organize(&root, &data, "_Unsorted", false, false, 0.0, "test").unwrap();
    assert_eq!((dry.moves.len(), dry.done), (2, 0));
    assert_eq!(tree(&root), before);

    // inbox: store package -> store category + title; own package (has .fbx inside) -> guessed "3D"
    assert_eq!(
        organize::organize(&root, &data, "_Unsorted", false, true, 0.0, "test")
            .unwrap()
            .done,
        2
    );
    assert_eq!(
        tree(&root),
        [
            "3D/Mine/Mine.unitypackage",
            "Old/Horse/Horse v1.2.unitypackage",
            "Old/Horse/Info.PNG",
            "Tools/Behavior AI/Horse Deluxe/Horse v1.3.unitypackage"
        ],
        "renamed to the version inside as it moved"
    );

    // whole library: old folder merges into the same product's folder, its exact copy goes to _Duplicates;
    // old folders map by folders.json; own folders untouched; unknowns -> _Needs Review
    touch(&root.join("Sounds/Rain/rain.wav"));
    fake_unitypackage(&root.join("Custom Packages/Ours.unitypackage"), serde_json::json!({}));
    touch(&root.join("Unsorted/Weird/readme.txt"));
    let run = organize::organize(&root, &data, "_Unsorted", true, true, 0.0, "test").unwrap();
    assert_eq!(run.done, 4, "3 moves + renaming the old copy to its inside version");
    assert_eq!(
        tree(&root),
        [
            "3D/Mine/Mine.unitypackage",
            "Audio/Rain/rain.wav",
            "Custom Packages/Ours.unitypackage",
            "Tools/Behavior AI/Horse Deluxe/Horse v1.3.unitypackage",
            "Tools/Behavior AI/Horse Deluxe/Info.PNG",
            "_Duplicates/Old/Horse/Horse v1.3.unitypackage",
            "_Needs Review/Weird/readme.txt"
        ]
    );
    assert_eq!(
        organize::organize(&root, &data, "_Unsorted", true, true, 0.0, "test")
            .unwrap()
            .done,
        0,
        "stable"
    );

    // scan follows moved packages instead of re-reading them
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    let mut pk: Vec<String> = db
        .prepare("select distinct pkg from files")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .flatten()
        .collect();
    pk.sort();
    assert_eq!(
        pk,
        [
            "3D/Mine/Mine.unitypackage",
            "Custom Packages/Ours.unitypackage",
            "Tools/Behavior AI/Horse Deluxe/Horse v1.3.unitypackage"
        ]
    );

    organize::undo(&root, &data, None, "test").unwrap();
    assert!(!root.join("Audio").exists(), "empty folders pruned");
    organize::undo(&root, &data, None, "test").unwrap();
    let mut expected = before.clone();
    expected.extend([
        "Custom Packages/Ours.unitypackage".into(),
        "Sounds/Rain/rain.wav".into(),
        "Unsorted/Weird/readme.txt".into(),
    ]);
    expected.sort();
    assert_eq!(tree(&root), expected);
    // the watcher ("auto") leaves what an undo put back in the inbox
    assert_eq!(
        organize::organize(&root, &data, "_Unsorted", false, true, 0.0, "auto")
            .unwrap()
            .done,
        0
    );
    assert_eq!(tree(&root), expected);
}

#[test]
fn versions() {
    assert!(core::version_lt("4.2.18", "5.4.7"));
    assert!(core::version_lt("1.2.9", "1.2.10"));
    assert!(!core::version_lt("3.2.1", "3.2.1"));
    assert!(!core::version_lt("", "1.0"));
    assert_eq!(
        organize::fixed_name("Emerald AI v3.2.0.unitypackage", "3.2.1").as_deref(),
        Some("Emerald AI v3.2.1.unitypackage")
    );
    assert_eq!(
        organize::fixed_name("Emerald AI.unitypackage", "3.2.1").as_deref(),
        Some("Emerald AI v3.2.1.unitypackage")
    );
    assert_eq!(organize::fixed_name("Emerald AI v3.2.1.unitypackage", "3.2.1"), None);
    assert_eq!(
        organize::fixed_name("Nav v1.0.e.unitypackage", "1.0.e"),
        None,
        "odd versions already in the name"
    );
    assert_eq!(
        organize::fixed_name("Kit v1.2.3.unitypackage", "1.2").as_deref(),
        Some("Kit v1.2.unitypackage"),
        "1.2 inside 1.2.3 is not a match"
    );
    let html = r#"{"id":"87744","productId":"2749","currentVersion":{"type":"id","id":["ProductVersion","1266074"]},"x":1} ... "1266074":{"id":"1266074","name":"5.4.7","publishedDate":"2026-08-29T17:22:10Z","__typename":"ProductVersion"}"#;
    let v = organize::latest_version(html, "87744").unwrap();
    assert_eq!(
        [
            organize::title("behavior-ai"),
            organize::title("a--b"),
            organize::title("über-éclair")
        ],
        ["Behavior Ai", "A  B", "Über Éclair"]
    );
    assert_eq!((v["id"].as_str(), v["name"].as_str()), (Some("1266074"), Some("5.4.7")));
}

#[test]
fn materials_follow_unity_references() {
    let t = tempfile::tempdir().unwrap();
    let pkg = t.path().join("Bot.unitypackage");
    let tex = "c".repeat(32);
    let mat = "b".repeat(32);
    let raw = tar_of(&[
        ("aaaa/asset", b"fbx"),
        ("aaaa/asset.meta", format!("  externalObjects:\n  - first:\n      type: UnityEngine:Material\n      assembly: UnityEngine.CoreModule\n      name: 01 - Default\n    second: {{fileID: 2100000, guid: {mat}, type: 2}}\n").as_bytes()),
        ("aaaa/pathname", b"Assets/Bot/bot.FBX"),
        (&format!("{mat}/asset"), format!("%YAML 1.1\n  m_Name: Bot Skin\n    m_TexEnvs:\n    - _BumpMap:\n        m_Texture: {{fileID: 0}}\n    - _MainTex:\n        m_Texture: {{fileID: 2800000, guid: {tex}, type: 3}}\n    m_Colors:\n    - _Color: {{r: 0.5, g: 1, b: 0.25, a: 1}}\n").as_bytes()),
        (&format!("{mat}/pathname"), b"Assets/Bot/Materials/Bot Skin.mat"),
        (&format!("{tex}/asset"), b"PNGDATA"),
        (&format!("{tex}/pathname"), b"Assets/Bot/Textures/bot_albedo.tif"),
    ]);
    let mut gz = flate2::write::GzEncoder::new(fs::File::create(&pkg).unwrap(), flate2::Compression::default());
    gz.write_all(&raw).unwrap();
    gz.finish().unwrap();

    let m = core::package_materials(&pkg, "Assets/Bot/bot.FBX").unwrap();
    let body = &m["materials"]["01 - default"];
    assert_eq!(
        body["map"], "Assets/Bot/Textures/bot_albedo.tif",
        "FBX material -> .mat -> texture"
    );
    assert_eq!(body["color"], serde_json::json!([0.5, 1.0, 0.25, 1.0]));
    assert!(body["normal"].is_null());
    assert_eq!(
        m["materials"]["bot skin"]["map"], "Assets/Bot/Textures/bot_albedo.tif",
        "also offered by its own name"
    );
}

#[test]
fn client_paths_stay_in_the_library() {
    let t = tempfile::tempdir().unwrap();
    let root = &t.path().join("lib");
    fs::create_dir_all(root.join("Tools")).unwrap();
    for bad in ["/etc/passwd", "../x", "a/../b", "", "./x", "a/.../b", "a/.. /b"] {
        assert_eq!(server::under(root, bad), None, "{bad}");
    }
    if cfg!(windows) {
        for bad in ["C:/x", "C:x", r"\\host\share\x", r"a\..\b"] {
            assert_eq!(server::under(root, bad), None, "{bad}");
        }
    }
    assert_eq!(
        server::under(root, "Tools/A B/c.unitypackage"),
        Some(root.join("Tools/A B/c.unitypackage"))
    );

    // a symlink inside the library can't lead out of it
    fs::create_dir_all(t.path().join("outside")).unwrap();
    fs::write(t.path().join("outside/secret.txt"), b"x").unwrap();
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(t.path().join("outside"), root.join("link"));
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_dir(t.path().join("outside"), root.join("link"));
    match linked {
        Ok(()) => {
            assert_eq!(server::under(root, "link/secret.txt"), None);
            assert_eq!(
                server::under(root, "link/new/folder"),
                None,
                "not yet existing paths through it too"
            );
        }
        Err(e) => eprintln!("symlink test skipped: {e}"), // Windows without symlink privilege
    }
}

#[test]
fn data_dir_outside_the_library() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("lib");
    fs::create_dir_all(&root).unwrap();
    assert!(core::check_data_dir(&root, &root.join("curator-data")).is_err());
    assert!(core::check_data_dir(&root, &root).is_err());
    assert!(core::check_data_dir(&root, &t.path().join("data")).is_ok());
    assert!(t.path().join("data").is_dir(), "created when missing");
}

#[test]
fn store_ids_and_cover_hosts() {
    let id = |v| organize::store_id(&v);
    assert_eq!(id(serde_json::json!({"link": {"id": "123"}})).as_deref(), Some("123"));
    assert_eq!(id(serde_json::json!({"id": 456})).as_deref(), Some("456"));
    for bad in ["../../x", "12a", "", "1 2", "١٢"] {
        assert_eq!(id(serde_json::json!({"link": {"id": bad}})), None, "{bad}");
    }
    assert!(organize::cover_url_ok(
        "https://assetstorev1-prd-cdn.unity3d.com/key-image/a.jpg"
    ));
    assert!(organize::cover_url_ok("https://unity.com/x.png"));
    for bad in [
        "http://unity3d.com/a.jpg",
        "https://evil.com/a.jpg",
        "https://unity3d.com.evil.com/a",
        "https://evilunity.com/a",
        "https://unity.com@evil.com/a",
        r"https://evil.com\@x.unity3d.com/a",
        "https://unity3d.com:8443/a",
        "file:///etc/passwd",
    ] {
        assert!(!organize::cover_url_ok(bad), "{bad}");
    }
}

#[test]
fn psd_bombs_are_refused() {
    let mut h = b"8BPS\0\x01\0\0\0\0\0\0\0\x03".to_vec();
    h.extend(100_000u32.to_be_bytes()); // height
    h.extend(100_000u32.to_be_bytes()); // width
    h.extend([0, 8, 0, 3]);
    let e = core::browser_image(h, "huge.psd").unwrap_err().to_string();
    assert!(e.contains("8192"), "{e}");
}

#[test]
fn lib_files_never_run_as_curator() {
    for ok in [
        "image/png",
        "image/jpeg",
        "IMAGE/WEBP",
        "image/x-tga",
        "image/tiff",
        "audio/mpeg",
        "audio/wav; x=1",
    ] {
        assert!(server::lib_inline(ok), "{ok}");
    }
    for bad in [
        "image/svg+xml",
        "text/html; charset=utf-8",
        "application/pdf",
        "application/octet-stream",
        "text/xml",
        "",
    ] {
        assert!(!server::lib_inline(bad), "{bad}");
    }
}

#[test]
fn other_sites_cant_drive_curator() {
    let ok = server::request_ok;
    // without sign-in: only requests addressed to this machine (DNS rebinding)
    assert!(ok(true, None, &["127.0.0.1:8777"], true));
    assert!(ok(true, None, &["localhost:8777"], true));
    assert!(ok(true, None, &["[::1]:8777"], true));
    assert!(!ok(true, None, &["evil.example:8777"], true));
    assert!(!ok(true, None, &[], true));
    // writes: the Origin must be this server (CSRF)
    assert!(!ok(false, Some("http://evil.example"), &["127.0.0.1:8777"], true));
    assert!(!ok(false, Some("null"), &["nas:8777"], false));
    assert!(ok(false, Some("http://127.0.0.1:8777"), &["127.0.0.1:8777"], true));
    assert!(ok(false, None, &["nas:8777"], false), "no Origin: not a browser form");
    assert!(
        ok(true, Some("http://evil.example"), &["nas:8777"], false),
        "reads are fine"
    );
    assert!(
        ok(
            false,
            Some("https://assets.example.com"),
            &["curator:8777", "assets.example.com"],
            false
        ),
        "proxy rewrote Host"
    );
}

#[test]
fn sign_in_lockout() {
    let (mut f, t0) = (None, 1_000_000u64);
    for i in 0..9 {
        f = Some(server::one_more_failure(f, t0 + i));
    }
    assert_eq!(server::locked_minutes(f, t0 + 10), None, "9 failures");
    f = Some(server::one_more_failure(f, t0 + 10));
    assert_eq!(server::locked_minutes(f, t0 + 10), Some(15));
    assert_eq!(server::locked_minutes(f, t0 + 14 * 60_000 + 1), Some(1));
    assert_eq!(
        server::locked_minutes(f, t0 + 15 * 60_000),
        None,
        "until the window passes"
    );
    assert_eq!(
        server::one_more_failure(f, t0 + 15 * 60_000),
        (1, t0 + 15 * 60_000),
        "then counting starts over"
    );
}

#[test]
fn drop_folder_moves_and_junk_cleanup() {
    let t = tempfile::tempdir().unwrap();
    let (root, drop) = (t.path().join("lib"), t.path().join("drop"));
    let inbox = root.join("Unsorted");
    fs::create_dir_all(drop.join("Pack Folder/Sub")).unwrap();
    fs::write(drop.join("Pack Folder/Sub/a.txt"), b"hello").unwrap();
    fs::write(drop.join("Loose.unitypackage"), b"pkg").unwrap();
    fs::write(drop.join("Thumbs.db"), b"junk").unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    for p in ["Pack Folder/Sub/a.txt", "Loose.unitypackage"] {
        fs::File::options()
            .write(true)
            .open(drop.join(p))
            .unwrap()
            .set_modified(old)
            .unwrap();
    }
    fs::create_dir_all(&root).unwrap();

    // items come in (settle 0: the folders were just created), keeping contents; junk stays behind
    assert_eq!(organize::intake(&drop, &inbox, 0.0), 2);
    assert_eq!(fs::read(inbox.join("Pack Folder/Sub/a.txt")).unwrap(), b"hello");
    assert!(inbox.join("Loose.unitypackage").exists());
    assert!(!drop.join("Pack Folder").exists() && drop.join("Thumbs.db").exists());
    // a fresh item (still being copied) waits
    fs::write(drop.join("New.unitypackage"), b"x").unwrap();
    assert_eq!(organize::intake(&drop, &inbox, 600.0), 0);

    // the cross-mount path: copy, verify, delete the source; times kept
    let (src, dst) = (t.path().join("src"), t.path().join("dst"));
    fs::create_dir_all(src.join("deep")).unwrap();
    fs::write(src.join("deep/f.bin"), vec![7u8; 4096]).unwrap();
    fs::File::options()
        .write(true)
        .open(src.join("deep/f.bin"))
        .unwrap()
        .set_modified(old)
        .unwrap();
    organize::copy_then_remove(&src, &dst).unwrap();
    assert!(!src.exists());
    assert_eq!(fs::read(dst.join("deep/f.bin")).unwrap().len(), 4096);
    let m = fs::metadata(dst.join("deep/f.bin")).unwrap().modified().unwrap();
    assert!(m.duration_since(old).unwrap_or_default().as_secs() < 2);

    // a folder left with only OS junk counts as empty and goes, upward until something real is found
    fs::create_dir_all(root.join("Old/Renders")).unwrap();
    fs::write(root.join("Old/keep.txt"), b"x").unwrap();
    fs::write(root.join("Old/Renders/desktop.ini"), b"x").unwrap();
    fs::write(root.join("Old/Renders/.DS_Store"), b"x").unwrap();
    organize::prune_empty(&root, root.join("Old/Renders"), &[]);
    assert!(!root.join("Old/Renders").exists() && root.join("Old/keep.txt").exists());
}
