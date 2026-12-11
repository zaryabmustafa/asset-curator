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

/// Other tests' scans share the one-scan-at-a-time lock, and one-asset re-reads refuse to wait for it: retry.
fn when_no_scan<T>(f: impl Fn() -> anyhow::Result<T>) -> anyhow::Result<T> {
    loop {
        match f() {
            Err(e) if e.to_string().contains("running") => std::thread::sleep(std::time::Duration::from_millis(50)),
            r => return r,
        }
    }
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
    fake_unitypackage(
        &root.join("_Unsorted/Horse v1.2.unitypackage"),
        serde_json::json!({"link": {"id": "123"}, "title": "Horse: Deluxe", "version_id": "5", "version": "1.3"}),
    );
    fake_unitypackage(&root.join("_Unsorted/Mine.unitypackage"), serde_json::json!({}));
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
        6
    );
    let hits: i64 = db
        .query_row(
            "select count(*) from files_fts where files_fts match '\"orse.fb\"'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(hits, 2, "trigram search finds substrings");
    let mine = core::load_assets(&db)
        .unwrap()
        .into_iter()
        .find(|a| a.name == "Mine")
        .unwrap();
    assert_eq!(mine.models, 2, "models inside a package count: Horse.fbx, Late.fbx");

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
            "Tools/Behavior AI/Horse Deluxe/Horse Deluxe v1.3.unitypackage"
        ],
        "renamed to the store title and version as it moved"
    );

    // an old folder holding an exact copy under an outdated name (same mtime too)
    let old = root.join("Old/Horse/Horse v1.2.unitypackage");
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    let src = root.join("Tools/Behavior AI/Horse Deluxe/Horse Deluxe v1.3.unitypackage");
    fs::copy(&src, &old).unwrap();
    let m = fs::metadata(&src).unwrap().modified().unwrap();
    fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(m)
        .unwrap();
    touch(&root.join("Old/Horse/Info.PNG"));
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();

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
            "Tools/Behavior AI/Horse Deluxe/Horse Deluxe v1.3.unitypackage",
            "Tools/Behavior AI/Horse Deluxe/Info.PNG",
            "_Duplicates/Old/Horse/Horse Deluxe v1.3.unitypackage",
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
            "Tools/Behavior AI/Horse Deluxe/Horse Deluxe v1.3.unitypackage"
        ]
    );

    organize::undo(&root, &data, None, "test").unwrap();
    assert!(!root.join("Audio").exists(), "empty folders pruned");
    organize::undo(&root, &data, None, "test").unwrap();
    let mut expected = before.clone();
    expected.extend([
        "Old/Horse/Horse v1.2.unitypackage".into(),
        "Old/Horse/Info.PNG".into(),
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
    // store packages: "<title> v<version>.unitypackage", whatever they were called
    let fps = serde_json::json!({"title": "FPS Engine", "version": "1.6.2"});
    let name = |f: &str, m: &serde_json::Value| organize::package_name(f, m);
    assert_eq!(
        name("FPS Engine v1.6.2 (04 Nov 2026).unitypackage", &fps).as_deref(),
        Some("FPS Engine v1.6.2.unitypackage")
    );
    assert_eq!(
        name("fps_engine.UnityPackage", &fps).as_deref(),
        Some("FPS Engine v1.6.2.unitypackage")
    );
    assert_eq!(name("FPS Engine v1.6.2.unitypackage", &fps), None);
    assert_eq!(
        name("FPS Engine v1.6.2 (2).unitypackage", &fps),
        None,
        "kept apart from a copy"
    );
    assert_eq!(
        name("fps engine V1.6.2.unitypackage", &fps),
        None,
        "case only: would collide with itself"
    );
    assert_eq!(
        name(
            "Horse.unitypackage",
            &serde_json::json!({"title": "Horse: Deluxe", "version": "1.3"})
        )
        .as_deref(),
        Some("Horse Deluxe v1.3.unitypackage"),
        "made safe for Windows"
    );
    assert_eq!(
        name("Pack 1.0.zip", &fps).as_deref(),
        Some("Pack 1.6.2.zip"),
        "not a unitypackage: only its version is corrected"
    );
    assert_eq!(
        name("Kit v1.0.unitypackage", &serde_json::json!({"version": "1.2"})).as_deref(),
        Some("Kit v1.2.unitypackage"),
        "no title: only its version is corrected"
    );
    assert_eq!(
        name("Kit.unitypackage", &serde_json::json!({"title": "Kit"})),
        None,
        "no version"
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

    // items come in once unchanged since the previous pass (settle 0: the folders were just created), keeping
    // contents; junk stays behind
    assert_eq!(
        organize::intake(&drop, &inbox, 0.0),
        0,
        "the first pass only records them"
    );
    assert_eq!(organize::intake(&drop, &inbox, 0.0), 2);
    assert_eq!(fs::read(inbox.join("Pack Folder/Sub/a.txt")).unwrap(), b"hello");
    assert!(inbox.join("Loose.unitypackage").exists());
    assert!(!drop.join("Pack Folder").exists() && drop.join("Thumbs.db").exists());
    // a fresh item (still being copied) waits
    fs::write(drop.join("New.unitypackage"), b"x").unwrap();
    assert_eq!(organize::intake(&drop, &inbox, 600.0), 0);
    assert_eq!(organize::intake(&drop, &inbox, 600.0), 0, "unchanged, but too recent");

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

fn incoming_left(dir: &Path) -> bool {
    fs::read_dir(dir)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with(".curator-incoming-"))
}

#[test]
fn cross_mount_move_never_loses_data() {
    let t = tempfile::tempdir().unwrap();
    let (src, inbox) = (t.path().join("src"), t.path().join("inbox"));
    fs::create_dir_all(src.join("deep")).unwrap();
    fs::create_dir_all(&inbox).unwrap();
    fs::write(src.join("deep/f.bin"), b"v1").unwrap();
    let dst = inbox.join("src");

    // a source file changes between copy and delete: source kept, temporary copy removed, nothing in the inbox
    let e = organize::copy_then_remove_hooked(&src, &dst, || fs::write(src.join("deep/f.bin"), b"v2!").unwrap())
        .unwrap_err();
    assert!(e.to_string().contains("changed while copying"), "{e}");
    assert_eq!(fs::read(src.join("deep/f.bin")).unwrap(), b"v2!");
    assert_eq!(fs::read_dir(&inbox).unwrap().count(), 0);

    // the temporary name is taken (create_new): an error, the source kept, and what was there left alone
    fs::write(inbox.join(".curator-incoming-src"), b"not ours").unwrap();
    let e = organize::copy_then_remove(&src, &dst).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists, "{e}");
    assert!(src.join("deep/f.bin").exists() && !dst.exists());
    assert_eq!(fs::read(inbox.join(".curator-incoming-src")).unwrap(), b"not ours");
    fs::remove_file(inbox.join(".curator-incoming-src")).unwrap();

    // the destination exists: never overwritten
    fs::write(inbox.join("taken"), b"keep").unwrap();
    assert!(organize::copy_then_remove(&src, &inbox.join("taken")).is_err());
    assert_eq!(fs::read(inbox.join("taken")).unwrap(), b"keep");
    assert!(src.join("deep/f.bin").exists());

    // a read-only source file is copied (the copy writable) and deleted
    let ro = src.join("deep/ro.txt");
    fs::write(&ro, b"ro").unwrap();
    let mut perm = fs::metadata(&ro).unwrap().permissions();
    perm.set_readonly(true);
    fs::set_permissions(&ro, perm).unwrap();
    assert!(organize::copy_then_remove(&src, &dst).unwrap());
    assert!(!src.exists() && !incoming_left(&inbox));
    assert_eq!(fs::read(dst.join("deep/ro.txt")).unwrap(), b"ro");
    assert!(!fs::metadata(dst.join("deep/ro.txt")).unwrap().permissions().readonly());
    assert_eq!(fs::read(dst.join("deep/f.bin")).unwrap(), b"v2!");

    // Curator's temporary copies are never part of the library
    fs::create_dir_all(inbox.join(".curator-incoming-x")).unwrap();
    fs::write(inbox.join(".curator-incoming-x/a.unitypackage"), b"x").unwrap();
    assert!(core::walk_files(&inbox, &inbox)
        .iter()
        .all(|s| !s.path.contains(".curator-")));
    assert!(core::classify(t.path(), Some(&inbox), "inbox")
        .iter()
        .all(|a| !a.path.contains(".curator-")));
}

/// Windows: a file another program holds open without sharing delete can't be deleted, so both kinds of delete
/// failure can be tested.
#[cfg(windows)]
#[test]
fn cross_mount_move_when_the_source_cant_be_deleted() {
    use std::os::windows::fs::OpenOptionsExt;
    let t = tempfile::tempdir().unwrap();
    let (src, dst) = (t.path().join("src"), t.path().join("dst"));
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.bin"), b"a").unwrap();
    fs::write(src.join("b.bin"), b"b").unwrap();
    // FILE_SHARE_READ only: others may read it, not delete it
    let hold = |n: &str| {
        fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(src.join(n))
            .unwrap()
    };

    // the first file can't go: nothing deleted, the copy dropped
    let h = hold("a.bin");
    assert!(organize::copy_then_remove(&src, &dst).is_err());
    drop(h);
    assert!(src.join("a.bin").exists() && src.join("b.bin").exists());
    assert!(!dst.exists() && !incoming_left(t.path()));

    // a later one can't go: the complete copy is kept, the leftover stays, and the result says so
    let h = hold("b.bin");
    assert!(!organize::copy_then_remove(&src, &dst).unwrap());
    drop(h);
    assert_eq!(fs::read(dst.join("a.bin")).unwrap(), b"a");
    assert_eq!(fs::read(dst.join("b.bin")).unwrap(), b"b");
    assert!(!src.join("a.bin").exists() && src.join("b.bin").exists());
}

#[test]
fn junk_names_and_drop_checks() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("lib");

    // only OS junk files are deleted, never something else in the folder
    let d = root.join("Mixed");
    fs::create_dir_all(&d).unwrap();
    for n in ["Thumbs.db", "desktop.ini", "real.txt"] {
        fs::write(d.join(n), b"x").unwrap();
    }
    organize::prune_empty(&root, d.clone(), &[]);
    assert!(
        d.join("Thumbs.db").exists() && d.join("real.txt").exists(),
        "not empty: left alone"
    );
    organize::remove_junk(&d);
    assert!(!d.join("Thumbs.db").exists() && !d.join("desktop.ini").exists() && d.join("real.txt").exists());

    // folders are numbered after their whole name, files before their extension
    fs::create_dir_all(root.join("Pack v1.2")).unwrap();
    assert_eq!(
        organize::unique(root.join("Pack v1.2"), true),
        root.join("Pack v1.2 (2)")
    );
    fs::write(root.join("a.png"), b"x").unwrap();
    assert_eq!(organize::unique(root.join("a.png"), false), root.join("a (2).png"));
    assert_eq!(organize::unique(root.join("free"), true), root.join("free"));

    // the drop folder can't hold the data folder (nor sit in it or the library), and must be writable
    let drop = t.path().join("drop");
    let root = fs::canonicalize(&root).unwrap(); // as main passes it
    for d in [t.path().join("data"), drop.join("data")] {
        fs::create_dir_all(d).unwrap(); // check_data_dir makes it first
    }
    let e = core::check_drop_dir(&root, &drop.join("data"), &drop).unwrap_err();
    assert!(e.to_string().contains("must be outside"), "{e}");
    let e = core::check_drop_dir(&root, &t.path().join("data"), &root.join("in")).unwrap_err();
    assert!(e.to_string().contains("must be outside"), "{e}");
    core::check_drop_dir(&root, &t.path().join("data"), &drop).unwrap();
    assert!(!drop.join(".curator-probe").exists(), "probe removed");

    // the inbox is one folder name at the library root; an existing folder's spelling wins
    fs::create_dir_all(root.join("Unsorted")).unwrap();
    let name = |s| core::inbox_name(&root, s).ok();
    assert_eq!(name("/Unsorted/").as_deref(), Some("Unsorted"));
    assert_eq!(name("unsorted").as_deref(), Some("Unsorted"));
    assert_eq!(name(r"\_Inbox\").as_deref(), Some("_Inbox"), "not there yet: as given");
    for bad in ["a/b", r"a\b", ".", "..", "", "/", "..."] {
        assert_eq!(name(bad), None, "{bad}");
    }
    if cfg!(windows) {
        assert_eq!(name("C:"), None);
    }
}

#[test]
fn cover_preview_shows_file_names() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    fake_unitypackage(
        &root.join("Tools/Kit/Kit.unitypackage"),
        serde_json::json!({"link": {"id": "777"}}),
    );
    touch(&root.join("Tools/Kit/Info Big.png"));
    let db = core::open_db(&data).unwrap();
    // a cached cover from anywhere but Unity's sites is never offered
    db.execute(
        "insert into store_cats(id,cat,image,checked,latest) values('777','[\"Tools\"]','https://evil.example/a.jpg',1e15,'{}')",
        [],
    )
    .unwrap();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    let p = organize::cover_preview(&db).unwrap();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0]["replaces"], serde_json::json!(["Info Big.png"]));
    assert!(p[0]["cover"].is_null());
}

// Not tested: fetch_covers stopping when the setting is turned off mid-run. It needs the Asset Store (network)
// and a second thread turning the setting off between two downloads.

#[test]
fn inbox_preview_waits_for_the_scan_instead_of_reading_packages() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    fs::create_dir_all(root.join("_Unsorted")).unwrap();
    fake_unitypackage(
        &root.join("_Unsorted/Store Pack.unitypackage"),
        serde_json::json!({"link": {"id": "777"}, "title": "Store Pack", "version": "1.0"}),
    );
    fake_unitypackage(&root.join("_Unsorted/Mine.unitypackage"), serde_json::json!({}));
    let db = core::open_db(&data).unwrap();
    // not scanned, store never asked: the preview neither goes online nor decompresses packages
    let (moves, notes) = organize::plan(&root, &data, &db, &root.join("_Unsorted"), "_Unsorted", 0.0, false);
    assert!(moves.is_empty());
    let why = |p: &str| {
        notes
            .iter()
            .find(|n| n.path.ends_with(p))
            .map(|n| n.why.clone())
            .unwrap_or_default()
    };
    assert!(why("Store Pack.unitypackage").contains("not looked up yet"));
    assert!(why("Mine.unitypackage").contains("not read yet"));
    // once scanned, the non-store package is placed by its contents
    db.execute(
        "insert into store_cats(id,cat,image,checked,latest) values('777',null,null,1e15,'{}')",
        [],
    )
    .unwrap();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    let (moves, _) = organize::plan(&root, &data, &db, &root.join("_Unsorted"), "_Unsorted", 0.0, false);
    assert!(moves
        .iter()
        .any(|m| m.src.ends_with("Mine.unitypackage") && !m.dst.starts_with("_Needs Review")));
}

#[test]
fn grid_thumbnails_are_small_copies() {
    let png = |w, h, alpha: u8| {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(w, h, image::Rgba([200, 90, 40, alpha]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    };
    let size = |b: &[u8]| {
        let i = image::load_from_memory(b).unwrap();
        (i.width(), i.height())
    };
    // a big opaque cover becomes a 480 px wide JPEG
    let t = core::thumb(&png(1200, 600, 255)).unwrap();
    assert!(t.starts_with(&[0xFF, 0xD8]), "jpeg");
    assert_eq!(size(&t), (480, 240));
    // transparency stays: PNG
    assert!(core::thumb(&png(1200, 600, 0)).unwrap().starts_with(b"\x89PNG"));
    // small images keep their size; a tall one is capped at three times the width
    assert_eq!(size(&core::thumb(&png(300, 200, 255)).unwrap()), (300, 200));
    assert_eq!(size(&core::thumb(&png(500, 3000, 255)).unwrap()), (240, 1440));
    assert!(core::thumb(b"not an image").is_err());

    // the grid asks for the thumbnail, versioned by the image's time; the inspector keeps the full image
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    fs::create_dir_all(root.join("GUI/Some HUD")).unwrap();
    fs::write(root.join("GUI/Some HUD/Info 1.png"), png(1200, 600, 255)).unwrap();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    let a = &core::load_assets(&core::open_db(&data).unwrap()).unwrap()[0];
    let thumb = a.thumb.as_deref().unwrap();
    assert!(thumb.starts_with("/thumb/GUI/Some%20HUD/Info%201.png?v="), "{thumb}");
    assert!(thumb.split("?v=").nth(1).unwrap().parse::<u64>().unwrap() > 0);
    assert_eq!(a.images, ["/lib/GUI/Some%20HUD/Info%201.png"]);
}

#[test]
fn plain_tar_and_broken_packages() {
    let t = tempfile::tempdir().unwrap();
    // Unity also imports an uncompressed .unitypackage
    let plain = t.path().join("Plain.unitypackage");
    fs::write(
        &plain,
        tar_of(&[("g1/pathname", b"Assets/A.fbx"), ("g1/asset", b"abc")]),
    )
    .unwrap();
    let files: Vec<(String, u64)> = core::unitypackage_files(&plain, true)
        .unwrap()
        .into_iter()
        .map(|f| (f.path, f.size))
        .collect();
    assert_eq!(files, [("Assets/A.fbx".to_string(), 3)]);
    assert_eq!(
        core::extract(&plain, "Assets/A.fbx").unwrap().as_deref(),
        Some(&b"abc"[..])
    );
    assert!(core::store_meta(&plain).is_none());
    // an unfinished copy (zeros) and a web page saved as a package are errors, not empty packages
    for (name, bytes) in [
        ("Zeros", vec![0u8; 4096]),
        ("Page", b"<!DOCTYPE html><html></html>".repeat(40)),
    ] {
        let p = t.path().join(format!("{name}.unitypackage"));
        fs::write(&p, bytes).unwrap();
        let e = core::unitypackage_files(&p, false).err().unwrap().to_string();
        assert!(e.contains("not a gzip or tar file"), "{name}: {e}");
    }
    // indexed before plain tars were readable: read again on the next scan
    let data = t.path().join("data");
    let db = core::open_db(&data).unwrap();
    db.execute(
        "insert into packages(path,size,mtime,meta,error,nfiles) values('X.unitypackage',1,2.0,null,'invalid gzip header',0)",
        [],
    )
    .unwrap();
    core::open_db(&data).unwrap();
    let m: f64 = db.query_row("select mtime from packages", [], |r| r.get(0)).unwrap();
    assert_eq!(m, -1.0);
}

#[test]
fn rescan_one_asset_after_a_package_is_swapped_by_hand() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    let pkg = |n: &str, v: &str| {
        fake_unitypackage(
            &root.join(format!("Systems/{n}/{n} v{v}.unitypackage")),
            serde_json::json!({"version": v}),
        )
    };
    pkg("FPS", "1.3.2");
    touch(&root.join("Systems/FPS/Info.png"));
    pkg("Other", "2.0");
    touch(&root.join("Systems/Other/Info.png"));
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    let db = core::connect(&data).unwrap();
    let asset = |name: &str| {
        core::load_assets(&db)
            .unwrap()
            .into_iter()
            .find(|a| a.name == name)
            .unwrap()
    };
    let other = serde_json::to_string(&asset("Other")).unwrap();

    fs::remove_file(root.join("Systems/FPS/FPS v1.3.2.unitypackage")).unwrap();
    pkg("FPS", "1.6.2");
    let rescan = |p: &str| when_no_scan(|| core::rescan_asset(&root, &data, "_Unsorted", p, || Ok(())));
    rescan("Systems/FPS").unwrap();

    let a = asset("FPS");
    assert_eq!(a.version, "1.6.2");
    assert_eq!(a.packages.len(), 1);
    assert_eq!(a.category, ["Systems"]);
    assert_eq!(a.images, ["/lib/Systems/FPS/Info.png"]);
    let n = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(n("select count(*) from packages where path like '%1.3.2%'"), 0);
    assert_eq!(n("select count(*) from files where pkg like '%1.3.2%'"), 0);
    assert_eq!(n("select count(*) from files where pkg like '%1.6.2%'"), 3);
    assert_eq!(serde_json::to_string(&asset("Other")).unwrap(), other); // the rest is left alone
    assert!(rescan("Systems/Gone")
        .unwrap_err()
        .to_string()
        .contains("moved or now belongs to another asset"));
}

#[test]
fn a_new_version_joins_the_folder_that_holds_the_product() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    let meta =
        |vid: &str, v: &str| serde_json::json!({"id": "77", "title": "FPS Engine", "version_id": vid, "version": v});
    // the old copy sits in an old-style folder, not where the store category says now (Templates/Systems)
    fake_unitypackage(
        &root.join("Systems/FPS Engine/FPS Engine v1.3.2.unitypackage"),
        meta("1", "1.3.2"),
    );
    // an even older version elsewhere, copied in later (newer file time): the newest version picks the folder
    fake_unitypackage(
        &root.join("Old Stuff/FPS Engine/FPS Engine v1.0.unitypackage"),
        meta("0", "1.0"),
    );
    let two_hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
    fs::File::options()
        .write(true)
        .open(root.join("Systems/FPS Engine/FPS Engine v1.3.2.unitypackage"))
        .unwrap()
        .set_modified(two_hours_ago)
        .unwrap();
    let db = core::open_db(&data).unwrap();
    db.execute(
        "insert into store_cats(id,cat,image,checked,latest) values('77','[\"Templates\",\"Systems\"]',null,1e15,'{}')",
        [],
    )
    .unwrap();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();

    fake_unitypackage(&root.join("_Unsorted/FPS Engine.unitypackage"), meta("2", "1.6.2"));
    // older on disk than the old version: the version decides which one is newest, not the file time
    let hour_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(root.join("_Unsorted/FPS Engine.unitypackage"))
        .unwrap()
        .set_modified(hour_ago)
        .unwrap();
    let run = organize::organize(&root, &data, "_Unsorted", false, true, 0.0, "test").unwrap();
    assert_eq!(run.done, 1);
    assert_eq!(
        tree(&root),
        [
            "Old Stuff/FPS Engine/FPS Engine v1.0.unitypackage",
            "Systems/FPS Engine/FPS Engine v1.3.2.unitypackage",
            "Systems/FPS Engine/FPS Engine v1.6.2.unitypackage"
        ],
        "beside the newest version it had, renamed to its version"
    );
    fs::remove_dir_all(root.join("Old Stuff")).unwrap();

    // two versions without an image are still one asset, not a dump of two
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    let assets = core::load_assets(&db).unwrap();
    assert_eq!(assets.len(), 1);
    let a = &assets[0];
    assert_eq!(
        (a.kind.as_str(), a.version.as_str(), a.packages.len()),
        ("folder", "1.6.2", 2)
    );
    assert!(
        a.packages[1].path.ends_with("v1.3.2.unitypackage"),
        "the older version is listed second"
    );
    touch(&root.join("Unsorted/Foo v1.0.unitypackage"));
    touch(&root.join("Unsorted/Bar v2.0.unitypackage"));
    assert_eq!(
        core::classify(&root, None, "_Unsorted")
            .iter()
            .filter(|f| f.path.starts_with("Unsorted"))
            .count(),
        2,
        "different products in one folder stay separate"
    );
    fs::remove_dir_all(root.join("Unsorted")).unwrap();

    // deleting an older version: only this asset's packages, never the last one; logged, index follows
    let old = "Systems/FPS Engine/FPS Engine v1.3.2.unitypackage";
    let del = |p: &str, a: &core::Asset| {
        when_no_scan(|| organize::delete_package(&root, &data, "_Unsorted", a, p, &root.join(p), "test"))
    };
    assert!(del("Systems/Other.unitypackage", a).is_err());
    del(old, a).unwrap();
    assert!(!root.join(old).exists());
    let a = core::load_assets(&db).unwrap().remove(0);
    assert_eq!(a.packages.len(), 1);
    assert!(del(&a.packages[0].path.clone(), &a)
        .unwrap_err()
        .to_string()
        .contains("only package"));
    let log = organize::read_log(&data);
    assert_eq!(log.last().unwrap()["deleted"], old);
    assert!(
        organize::undo(&root, &data, None, "test").is_ok(),
        "undo passes the deletion by"
    );
}

#[test]
fn seven_zip_archives_are_read() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    let pkg = root.join("3D/Ships/Ships.7z");
    fs::create_dir_all(pkg.parent().unwrap()).unwrap();
    let mut w = sevenz_rust2::ArchiveWriter::new(fs::File::create(&pkg).unwrap()).unwrap();
    for (name, data) in [("Ships/Hull.fbx", &b"model bytes"[..]), ("Ships/Readme.txt", b"hi")] {
        w.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(data))
            .unwrap();
    }
    w.push_archive_entry::<&[u8]>(sevenz_rust2::ArchiveEntry::new_directory("Ships"), None)
        .unwrap();
    w.finish().unwrap();

    let mut files: Vec<(String, u64)> = core::package_files(&pkg, true)
        .unwrap()
        .into_iter()
        .map(|f| (f.path, f.size))
        .collect();
    files.sort();
    assert_eq!(
        files,
        [("Ships/Hull.fbx".into(), 11), ("Ships/Readme.txt".into(), 2)],
        "folders left out"
    );
    assert_eq!(
        core::extract(&pkg, "Ships/Hull.fbx").unwrap().as_deref(),
        Some(&b"model bytes"[..])
    );
    assert_eq!(core::extract(&pkg, "Ships/Missing.fbx").unwrap(), None);

    // indexed by a scan; one indexed before .7z was readable (no files, no error) is read again
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    let db = core::connect(&data).unwrap();
    let n = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(n("select count(*) from files where pkg='3D/Ships/Ships.7z'"), 2);
    db.execute_batch("delete from files; delete from files_fts; update packages set nfiles=0")
        .unwrap();
    core::open_db(&data).unwrap();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    assert_eq!(n("select count(*) from files where pkg='3D/Ships/Ships.7z'"), 2);

    // a damaged one is an error, not an empty package
    fs::write(root.join("3D/Bad.7z"), b"7z\xbc\xaf\x27\x1c not really").unwrap();
    assert!(core::package_files(&root.join("3D/Bad.7z"), false).is_err());
}

#[test]
fn recheck_renames_a_hand_placed_package() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    let odd = "Systems/FPS Engine/FPS Engine v1.6.2 (04 Nov 2026).unitypackage";
    fake_unitypackage(
        &root.join(odd),
        serde_json::json!({"id": "77", "title": "FPS Engine", "version": "1.6.2", "version_id": "2"}),
    );
    touch(&root.join("Systems/FPS Engine/Info.png"));
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    let db = core::connect(&data).unwrap();
    let asset = core::load_assets(&db).unwrap().remove(0);
    let ids = |pkg: &str| {
        db.prepare("select id from files where pkg=? order by id")
            .unwrap()
            .query_map([pkg], |r| r.get::<_, i64>(0))
            .unwrap()
            .flatten()
            .collect::<Vec<_>>()
    };
    let before = ids(odd);
    assert_eq!(before.len(), 3);

    when_no_scan(|| {
        core::rescan_asset(&root, &data, "_Unsorted", &asset.path, || {
            organize::rename_packages(&root, &data, "_Unsorted", &asset, "test")
        })
    })
    .unwrap();
    let good = "Systems/FPS Engine/FPS Engine v1.6.2.unitypackage";
    assert_eq!(tree(&root), [good, "Systems/FPS Engine/Info.png"]);
    let a = core::load_assets(&db).unwrap().remove(0);
    assert_eq!(a.packages[0].path, good);
    assert_eq!(ids(good), before, "renamed, not read again");
    let log = organize::read_log(&data);
    assert_eq!(
        (log[0]["trigger"].as_str(), log[0]["src"].as_str()),
        (Some("recheck"), Some(odd))
    );
    organize::undo(&root, &data, None, "test").unwrap();
    assert!(root.join(odd).exists(), "undo brings the old name back");
}

#[test]
fn hidden_folders_are_not_assets() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    touch(&root.join(".stfolder/x"));
    touch(&root.join("3D/.alg_meta/a.png"));
    touch(&root.join("3D/Pack/Info.png"));
    touch(&root.join("3D/Pack/.mayaSwatches/b.swatch")); // inside an asset: still part of it
    let found = core::classify(root, None, "_Unsorted");
    let names: Vec<&str> = found.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["Pack"]);
    assert!(found[0]
        .loose
        .iter()
        .any(|l| l.path.ends_with(".mayaSwatches/b.swatch")));
}

#[test]
fn a_new_cover_shows_before_the_cover_pass_ends() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    touch(&root.join("Tools/Pack/Info.PNG"));
    touch(&root.join("Tools/Pack/readme.txt"));
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    let mut found = core::classify(&root, None, "_Unsorted");
    // what replace_cover does on disk
    fs::remove_file(root.join("Tools/Pack/Info.PNG")).unwrap();
    fs::write(root.join("Tools/Pack/Info.jpg"), b"jpg").unwrap();
    let db = core::open_db(&data).unwrap();
    organize::cover_saved(&db, &root, &mut found[0], &root.join("Tools/Pack/Info.jpg")).unwrap();
    let a = &core::load_assets(&db).unwrap()[0];
    assert_eq!(a.images, ["/lib/Tools/Pack/Info.jpg"]);
    let thumb = a.thumb.as_deref().unwrap();
    assert!(
        thumb.starts_with("/thumb/Tools/Pack/Info.jpg?v=") && !thumb.ends_with("v=0"),
        "{thumb}"
    );
    let loose: Vec<&str> = found[0].loose.iter().map(|l| l.path.as_str()).collect();
    assert!(
        loose.contains(&"Tools/Pack/Info.jpg") && !loose.contains(&"Tools/Pack/Info.PNG"),
        "{loose:?}"
    );
}

#[test]
fn loose_model_folders_are_one_asset_and_file_as_3d() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    touch(&root.join("Props/Robot/source/robot.fbx"));
    touch(&root.join("Props/Robot/textures/robot_albedo.png"));
    touch(&root.join("Props/Tree/tree.glb")); // a model beside its parts
    touch(&root.join("Props/Tree/textures/bark.png"));
    touch(&root.join("Props/Tree/.thumbs/x")); // hidden folders don't count
    touch(&root.join("Models/FBX/a.fbx")); // a dump of loose models: a.fbx is an asset of its own
    touch(&root.join("Art/source/s.psd")); // parts but no model: Art stays a category
    touch(&root.join("Art/textures/t.png"));
    touch(&root.join("_Unsorted/Car/FBX/car.fbx"));
    touch(&root.join("_Unsorted/Car/OBJ/car.obj"));
    touch(&root.join("_Unsorted/Car/Textures/car.png"));
    assert_eq!(core::kind_of("Scene.GLB"), "model");

    let mut found: Vec<(String, Vec<String>)> = core::classify(&root, None, "_Unsorted")
        .into_iter()
        .map(|f| (f.name, f.category))
        .collect();
    found.sort();
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(
        found,
        [
            ("Car".into(), s(&["_Unsorted"])),
            ("Robot".into(), s(&["Props"])),
            ("Tree".into(), s(&["Props"])),
            ("a".into(), s(&["Models", "FBX"])),
            ("source".into(), s(&["Art"])),
            ("textures".into(), s(&["Art"])),
        ]
    );

    // filed from the inbox as one folder, into the 3D subcategory its name points to, and undoable
    core::open_db(&data).unwrap();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    let models: Vec<(String, usize)> = core::load_assets(&core::connect(&data).unwrap())
        .unwrap()
        .into_iter()
        .filter(|a| ["Car", "source"].contains(&a.name.as_str()))
        .map(|a| (a.name, a.models))
        .collect();
    assert!(models.contains(&("Car".into(), 2)), "{models:?}"); // car.fbx, car.obj; the png isn't one
    assert!(models.contains(&("source".into(), 0)), "{models:?}"); // a .psd only
    let before = tree(&root);
    assert_eq!(
        organize::organize(&root, &data, "_Unsorted", false, true, 0.0, "test")
            .unwrap()
            .done,
        1
    );
    assert!(tree(&root).contains(&"3D/Vehicles/Land/Car/FBX/car.fbx".to_string()));
    assert!(tree(&root).contains(&"3D/Vehicles/Land/Car/Textures/car.png".to_string()));
    organize::undo(&root, &data, None, "test").unwrap();
    assert_eq!(tree(&root), before);
}

#[test]
fn models_with_many_textures_file_as_3d() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    assert_eq!(core::kind_of("Miku.PMX"), "model"); // MikuMikuDance
    let mut files = vec!["_Unsorted/Burger truck/truck.fbx".to_string()]; // a model wearing its maps
    files.extend((0..10).map(|i| format!("_Unsorted/Burger truck/Textures/t{i}.tga")));
    files.extend((0..5).map(|i| format!("_Unsorted/Burger truck/Materials/m{i}.mat")));
    files.extend((0..4).map(|i| format!("2D/Textures & Materials/Body/body{i}.fbx"))); // filed as textures earlier
    files.extend((0..30).map(|i| format!("2D/Textures & Materials/Body/maps/b{i}.jpg")));
    files.push("2D/Textures & Materials/Ground/preview.fbx".into()); // a texture pack with a preview mesh
    files.extend((0..40).map(|i| format!("2D/Textures & Materials/Ground/g{i}.png")));
    for f in &files {
        touch(&root.join(f));
    }
    let before = tree(&root);
    core::open_db(&data).unwrap();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    organize::organize(&root, &data, "_Unsorted", false, true, 0.0, "test").unwrap();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    organize::organize(&root, &data, "_Unsorted", true, true, 0.0, "test").unwrap();
    let after = tree(&root);
    for f in [
        "3D/Vehicles/Land/Burger truck/truck.fbx",
        "3D/Body/body0.fbx",
        "2D/Textures & Materials/Ground/preview.fbx",
    ] {
        assert!(after.contains(&f.to_string()), "{f} in {after:#?}");
    }
    for _ in 0..2 {
        organize::undo(&root, &data, None, "test").unwrap();
    }
    assert_eq!(tree(&root), before);
}

#[test]
fn packs_stay_whole_and_single_models_sort_one_by_one() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    for f in [
        "_Unsorted/PoliceCar.fbx", // one model in two formats, with its sidecars
        "_Unsorted/PoliceCar.obj",
        "_Unsorted/PoliceCar.mtl",
        "_Unsorted/PoliceCar_albedo.png",
        "_Unsorted/donkey.glb",
        "_Unsorted/teapot.fbx",        // nothing in its name: plain 3D
        "_Unsorted/notes.txt",         // no model: stays
        "_Unsorted/Car Pack/car1.fbx", // a pack: moves whole
        "_Unsorted/Car Pack/car2.fbx",
        "_Unsorted/Car Pack/shared.png",
        "_Unsorted/Zombie Town/source/town.fbx",
        "_Unsorted/Zombie Town/textures/t.png",
        "_Unsorted/New folder/tree.fbx", // a dump: each model on its own
        "_Unsorted/New folder/tree_bark.png",
        "_Unsorted/New folder/SciFiSword.obj",
        "3D/FBX/dragon.fbx", // left loose in 3D earlier: a re-sort gives them a subcategory
        "3D/FBX/thing.fbx",
        "3D/Sheep/sheep.fbx",
        "3D/Characters/Aoi/aoi.fbx", // already in a subcategory: stays
    ] {
        touch(&root.join(f));
    }
    let before = tree(&root);
    core::open_db(&data).unwrap();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();

    organize::organize(&root, &data, "_Unsorted", false, true, 0.0, "test").unwrap();
    let after_inbox = tree(&root);
    for f in [
        "3D/Vehicles/Land/PoliceCar/PoliceCar.fbx",
        "3D/Vehicles/Land/PoliceCar/PoliceCar.obj",
        "3D/Vehicles/Land/PoliceCar/PoliceCar.mtl",
        "3D/Vehicles/Land/PoliceCar/PoliceCar_albedo.png",
        "3D/Characters/Animals/donkey/donkey.glb",
        "3D/teapot/teapot.fbx",
        "_Unsorted/notes.txt",
        "3D/Vehicles/Land/Car Pack/car1.fbx",
        "3D/Vehicles/Land/Car Pack/shared.png",
        "3D/Environments/Urban/Zombie Town/source/town.fbx",
        "3D/Vegetation/Trees/tree/tree.fbx",
        "3D/Vegetation/Trees/tree/tree_bark.png",
        "3D/Props/Weapons/SciFiSword/SciFiSword.obj",
    ] {
        assert!(after_inbox.contains(&f.to_string()), "{f} in {after_inbox:#?}");
    }

    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    organize::organize(&root, &data, "_Unsorted", true, true, 0.0, "test").unwrap();
    let resorted = tree(&root);
    for f in [
        "3D/Characters/Creatures/dragon/dragon.fbx",
        "3D/FBX/thing.fbx",
        "3D/Characters/Animals/Sheep/sheep.fbx",
        "3D/Characters/Aoi/aoi.fbx",
    ] {
        assert!(resorted.contains(&f.to_string()), "{f} in {resorted:#?}");
    }

    // a model move only ever takes files inside the library
    fs::write(t.path().join("outside.txt"), b"x").unwrap();
    let m = organize::Move {
        src: "3D/FBX/thing.fbx".into(),
        dst: "3D/Elsewhere".into(),
        kind: "model".into(),
        files: vec!["3D/FBX/thing.fbx".into(), "../outside.txt".into()],
        ..Default::default()
    };
    organize::apply(&root, &data, &[m], &[], "test", "test").unwrap();
    assert!(t.path().join("outside.txt").exists());
    assert!(root.join("3D/Elsewhere/thing.fbx").exists());

    for _ in 0..3 {
        organize::undo(&root, &data, None, "test").unwrap();
    }
    assert_eq!(tree(&root), before);
}

#[test]
fn back_to_back_runs_undo_separately() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    fs::create_dir_all(&root).unwrap();
    let (a, _) = organize::apply(&root, &data, &[], &[], "test", "test").unwrap();
    let (b, _) = organize::apply(&root, &data, &[], &[], "test", "test").unwrap();
    assert!(b.parse::<u64>().unwrap() > a.parse::<u64>().unwrap(), "{a} then {b}");
}

/// A minimal .blend: header, a REND block to skip, the TEST preview (w x h RGBA, bottom row first), ENDB.
fn fake_blend(w: i32, h: i32, px: &[u8]) -> Vec<u8> {
    let mut b = b"BLENDER-v300".to_vec();
    let block = |b: &mut Vec<u8>, code: &[u8], data: &[u8]| {
        b.extend(code);
        b.extend((data.len() as i32).to_le_bytes());
        b.extend([0u8; 8]); // old pointer (8 bytes: '-')
        b.extend([0u8; 8]); // SDNA index, count
        b.extend(data);
    };
    block(&mut b, b"REND", &[7u8; 24]);
    let mut test = [w.to_le_bytes(), h.to_le_bytes()].concat();
    test.extend(px);
    block(&mut b, b"TEST", &test);
    block(&mut b, b"ENDB", &[]);
    b
}

#[test]
fn blend_previews_are_read() {
    let t = tempfile::tempdir().unwrap();
    // 1 x 2: stored bottom (red) first, then top (blue)
    let blend = fake_blend(1, 2, &[255, 0, 0, 255, 0, 0, 255, 255]);
    let plain = t.path().join("a.blend");
    fs::write(&plain, &blend).unwrap();
    let gz = t.path().join("b.blend");
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(&blend).unwrap();
    fs::write(&gz, e.finish().unwrap()).unwrap();
    for p in [&plain, &gz] {
        let png = core::blend_thumb(p).unwrap().expect("a preview");
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (1, 2));
        assert_eq!(img.get_pixel(0, 0).0, [0, 0, 255, 255], "top row first");
        assert_eq!(img.get_pixel(0, 1).0, [255, 0, 0, 255]);
    }
    let none = t.path().join("c.blend");
    fs::write(
        &none,
        b"BLENDER-v300ENDB\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00",
    )
    .unwrap();
    assert_eq!(core::blend_thumb(&none).unwrap(), None);
    fs::write(&none, b"not a blend file at all").unwrap();
    assert_eq!(core::blend_thumb(&none).unwrap(), None);
}

#[test]
fn model_renders_become_card_images_and_follow_moves() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    fs::create_dir_all(root.join("_Unsorted/Truck/textures")).unwrap();
    fs::write(root.join("_Unsorted/Truck/truck.fbx"), b"big model").unwrap();
    fs::write(root.join("_Unsorted/Truck/wheel.obj"), b"obj").unwrap();
    touch(&root.join("_Unsorted/Truck/textures/t.png"));
    fs::create_dir_all(root.join("3D/Statue")).unwrap();
    fs::write(root.join("3D/Statue/statue.blend"), fake_blend(1, 1, &[1, 2, 3, 255])).unwrap();
    core::open_db(&data).unwrap();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    let db = core::connect(&data).unwrap();
    let get = |name: &str| {
        core::load_assets(&db)
            .unwrap()
            .into_iter()
            .find(|a| a.name == name)
            .unwrap()
    };

    let truck = get("Truck");
    assert_eq!(
        truck.render,
        Some(core::render_key("truck.fbx", 9)),
        "the biggest model"
    );
    assert_eq!(truck.thumb, None);
    let statue = get("Statue");
    assert_eq!(statue.render, None, "a .blend can't be drawn in the browser");
    assert!(statue
        .thumb
        .unwrap()
        .starts_with("/blendthumb/3D/Statue/statue.blend?v="));

    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(4, 3)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let png = png.into_inner();
    assert!(
        core::save_render(&db, &truck.id, "wheel.obj", 3, &png).is_err(),
        "only the main model"
    );
    assert!(core::save_render(&db, &truck.id, "truck.fbx", 9, b"not an image").is_err());
    let thumb = core::save_render(&db, &truck.id, "truck.fbx", 9, &png)
        .unwrap()
        .unwrap();
    assert!(thumb.starts_with("/render/"), "{thumb}");
    assert_eq!(
        get("Truck").thumb.as_deref(),
        Some(thumb.as_str()),
        "on the card at once"
    );

    // filed into 3D/Vehicles/Land and scanned again: the card image is still there
    organize::organize(&root, &data, "_Unsorted", false, true, 0.0, "test").unwrap();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    let moved = get("Truck");
    assert_eq!(moved.path, "3D/Vehicles/Land/Truck");
    assert_eq!(moved.thumb.as_deref(), Some(thumb.as_str()));
}

#[test]
fn recently_added_follows_arrival_not_file_dates() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000); // 2020
    let pkg = |rel: &str| {
        let p = root.join(rel);
        fake_unitypackage(&p, serde_json::json!({}));
        fs::File::options()
            .write(true)
            .open(&p)
            .unwrap()
            .set_modified(old)
            .unwrap();
    };
    let added = |name: &str| -> f64 {
        let db = core::connect(&data).unwrap();
        let mut q = db.prepare("select json from assets").unwrap();
        let all: Vec<core::Asset> = q
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|j| serde_json::from_str(&j.unwrap()).unwrap())
            .collect();
        all.iter().find(|a| a.name == name).unwrap().added
    };
    // the first index has nothing else to go by: file dates
    pkg("Tools/First/First.unitypackage");
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    assert_eq!(added("First"), 1_600_000_000.0);

    // an old package queued for a re-read before arrival times were kept is not a new arrival
    let db = core::connect(&data).unwrap();
    db.execute("update packages set added=null, mtime=-1", []).unwrap();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    assert_eq!(added("First"), 1_600_000_000.0);

    // a later arrival counts from when Curator saw it, even if the copy kept its old date
    let before = core::now_secs();
    pkg("_Unsorted/Late/Late.unitypackage");
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    let seen = added("Late");
    assert!(seen >= before, "{seen} < {before}");

    // filing it (a move) keeps that time; a re-read of a changed package does too
    fs::create_dir_all(root.join("Tools")).unwrap();
    fs::rename(root.join("_Unsorted/Late"), root.join("Tools/Late")).unwrap();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    assert_eq!(added("Late"), seen);
    core::connect(&data)
        .unwrap()
        .execute("update packages set mtime=-1", [])
        .unwrap();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    assert_eq!(added("Late"), seen);
    assert_eq!(added("First"), 1_600_000_000.0);
}

#[test]
fn packages_after_an_empty_first_scan_count_as_new() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    fs::create_dir_all(&root).unwrap();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap(); // nothing there yet
    let p = root.join("Tools/Old/Old.unitypackage");
    fake_unitypackage(&p, serde_json::json!({}));
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    fs::File::options()
        .write(true)
        .open(&p)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let before = core::now_secs();
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    let j: String = core::connect(&data)
        .unwrap()
        .query_row("select json from assets", [], |r| r.get(0))
        .unwrap();
    let a: core::Asset = serde_json::from_str(&j).unwrap();
    assert!(a.added >= before, "{} < {before}", a.added);
}

fn fps(root: &Path, rel: &str, vid: &str, v: &str, secs: u64) {
    let p = root.join(rel);
    fake_unitypackage(
        &p,
        serde_json::json!({"id": "77", "title": "FPS Engine", "version_id": vid, "version": v}),
    );
    let t = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs);
    fs::File::options()
        .write(true)
        .open(&p)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

fn deleted(data: &Path) -> Vec<String> {
    organize::read_log(data)
        .iter()
        .filter_map(|e| e["deleted"].as_str().map(String::from))
        .collect()
}

#[test]
fn older_versions_arriving_are_deleted_when_filed() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    fps(
        &root,
        "Systems/FPS Engine/FPS Engine v1.3.2.unitypackage",
        "2",
        "1.3.2",
        1_600_000_000,
    );
    // an older package, an older version's folder with its picture, one with other files, the same version again
    fps(
        &root,
        "_Unsorted/FPS Engine v1.0.unitypackage",
        "1",
        "1.0",
        1_600_000_000,
    );
    fps(
        &root,
        "_Unsorted/Old FPS/FPS Engine v1.1.unitypackage",
        "1",
        "1.1",
        1_600_000_000,
    );
    touch(&root.join("_Unsorted/Old FPS/Info.png"));
    fps(
        &root,
        "_Unsorted/Mixed/FPS Engine v1.0.unitypackage",
        "1",
        "1.0",
        1_600_000_000,
    );
    touch(&root.join("_Unsorted/Mixed/notes.txt"));
    fps(&root, "_Unsorted/FPS copy.unitypackage", "2", "1.3.2", 1_600_000_000);
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();

    let db = core::open_db(&data).unwrap();
    let (moves, _) = organize::plan(&root, &data, &db, &root.join("_Unsorted"), "_Unsorted", 0.0, false);
    let dels: Vec<&str> = moves
        .iter()
        .filter(|m| m.kind == "delete")
        .map(|m| m.src.as_str())
        .collect();
    assert_eq!(dels, ["_Unsorted/FPS Engine v1.0.unitypackage", "_Unsorted/Old FPS"]);

    organize::organize(&root, &data, "_Unsorted", false, true, 0.0, "test").unwrap();
    assert_eq!(
        deleted(&data),
        ["_Unsorted/FPS Engine v1.0.unitypackage", "_Unsorted/Old FPS"]
    );
    let files = tree(&root);
    assert!(files.contains(&"Systems/FPS Engine/FPS Engine v1.3.2.unitypackage".to_string()));
    assert!(
        files.iter().any(|f| f.ends_with("notes.txt")) && files.iter().any(|f| f.ends_with("v1.0.unitypackage")),
        "a folder with more than packages and pictures is filed, not deleted: {files:?}"
    );
    assert!(
        files.iter().any(|f| f.starts_with("_Duplicates/")),
        "the same version again is a duplicate, not deleted: {files:?}"
    );
    assert!(
        organize::undo(&root, &data, None, "test").is_ok(),
        "undo passes deletions by"
    );

    // the index says a newer version is here, but it was deleted by hand since: the older one is kept
    fps(&root, "_Unsorted/Late v0.9.unitypackage", "1", "0.9", 1_600_000_000);
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    fs::remove_file(root.join("Systems/FPS Engine/FPS Engine v1.3.2.unitypackage")).unwrap();
    organize::organize(&root, &data, "_Unsorted", false, true, 0.0, "test").unwrap();
    assert!(!deleted(&data).iter().any(|d| d.contains("Late")));
    assert!(tree(&root).iter().any(|f| f.contains("v0.9")));
}

#[test]
fn older_versions_already_here_are_deleted_on_request() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    fps(
        &root,
        "Systems/FPS Engine/FPS Engine v1.3.2.unitypackage",
        "2",
        "1.3.2",
        1_600_000_000,
    );
    fps(
        &root,
        "Systems/FPS Engine/FPS Engine v1.1.unitypackage",
        "1",
        "1.1",
        1_700_000_000,
    );
    fps(
        &root,
        "Old Stuff/FPS Engine/FPS Engine v1.0.unitypackage",
        "1",
        "1.0",
        1_600_000_000,
    );
    touch(&root.join("Old Stuff/FPS Engine/Info.png"));
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();
    let db = core::open_db(&data).unwrap();

    // an asset arrived when its newest version did, not when an older copy did
    let a = core::load_assets(&db)
        .unwrap()
        .into_iter()
        .find(|a| a.path == "Systems/FPS Engine")
        .unwrap();
    assert_eq!(a.added, 1_600_000_000.0);

    let older: Vec<String> = organize::older_versions(&db, "_Unsorted")
        .into_iter()
        .map(|o| o.path)
        .collect();
    assert_eq!(
        older,
        [
            "Old Stuff/FPS Engine/FPS Engine v1.0.unitypackage",
            "Systems/FPS Engine/FPS Engine v1.1.unitypackage"
        ]
    );
    // only what was asked for, never the newest version; a folder left with only its picture goes too
    let n = organize::delete_older(
        &root,
        &data,
        "_Unsorted",
        &[
            "Old Stuff/FPS Engine/FPS Engine v1.0.unitypackage".into(),
            "Systems/FPS Engine/FPS Engine v1.3.2.unitypackage".into(),
        ],
        "test",
    )
    .unwrap();
    assert_eq!(n, 1);
    assert_eq!(
        tree(&root),
        [
            "Systems/FPS Engine/FPS Engine v1.1.unitypackage",
            "Systems/FPS Engine/FPS Engine v1.3.2.unitypackage"
        ]
    );
    assert_eq!(
        deleted(&data),
        [
            "Old Stuff/FPS Engine/FPS Engine v1.0.unitypackage",
            "Old Stuff/FPS Engine"
        ]
    );
    organize::delete_older(
        &root,
        &data,
        "_Unsorted",
        &["Systems/FPS Engine/FPS Engine v1.1.unitypackage".into()],
        "test",
    )
    .unwrap();
    assert_eq!(tree(&root), ["Systems/FPS Engine/FPS Engine v1.3.2.unitypackage"]);
}

#[test]
fn duplicates_are_deleted_only_when_identical_to_a_copy_in_the_library() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    let put = |rel: &str, bytes: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    };
    put("Models/Island/Info.png", b"same");
    put("Models/Island/rock.fbx", b"rock");
    put("Models/Island/moss.png", b"AAAA");
    put("_Unsorted/Island/rock.fbx", b"rock"); // in the inbox: not a copy that counts
    put("_Duplicates/_Unsorted/Island/Info.png", b"same");
    put("_Duplicates/_Unsorted/Island/moss.png", b"BBBB"); // same name and size, other bytes
    put("_Duplicates/_Unsorted/Lone/tree.fbx", b"tree"); // no copy at all
    put("_Duplicates/_Unsorted/Rock/rock.fbx", b"rock");
    core::scan(&root, &data, 1, "_Unsorted", "test").unwrap();

    let all: Vec<String> = tree(&root)
        .into_iter()
        .filter(|p| p.starts_with("_Duplicates/"))
        .collect();
    let mut asked = all.clone();
    asked.push("Models/Island/rock.fbx".into()); // outside _Duplicates: never touched
    let n = organize::delete_duplicates(&root, &data, "_Unsorted", &asked, "test").unwrap();
    assert_eq!(n, 2);
    assert_eq!(
        tree(&root),
        [
            "Models/Island/Info.png",
            "Models/Island/moss.png",
            "Models/Island/rock.fbx",
            "_Duplicates/_Unsorted/Island/moss.png",
            "_Duplicates/_Unsorted/Lone/tree.fbx",
            "_Unsorted/Island/rock.fbx"
        ]
    );
    let log = organize::read_log(&data);
    assert_eq!(log.last().unwrap()["why"], "an exact copy of Models/Island/rock.fbx");
}
