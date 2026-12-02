use curator::auth::{self, Role};

#[test]
fn accounts_sessions_roles() {
    let t = tempfile::tempdir().unwrap();
    let db = curator::core::open_db(t.path()).unwrap();
    auth::schema(&db).unwrap();

    // admin comes from the environment and is protected from UI edits
    auth::ensure_admin(&db, "admin", "first-password").unwrap();
    assert!(auth::login(&db, "admin", "wrong-password").unwrap().is_none());
    let (token, me) = auth::login(&db, "ADMIN", "first-password")
        .unwrap()
        .expect("names are case-insensitive");
    assert_eq!(me.role, Role::Admin);
    assert_eq!(auth::session(&db, &token).unwrap().name, "admin");
    let stored: Vec<String> = db
        .prepare("select token from sessions")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .flatten()
        .collect();
    assert!(
        !stored.is_empty() && !stored.contains(&token),
        "only a hash of the token is stored"
    );
    auth::ensure_admin(&db, "admin", "first-password").unwrap(); // restart, same password: still signed in
    assert!(auth::session(&db, &token).is_some());
    auth::ensure_admin(&db, "admin", "second-password").unwrap(); // restart with a new env password
    assert!(auth::login(&db, "admin", "first-password").unwrap().is_none());
    assert!(
        auth::session(&db, &token).is_none(),
        "a new env password signs the admin out"
    );
    let (token, _) = auth::login(&db, "admin", "second-password").unwrap().unwrap();
    assert!(auth::upsert(&db, "admin", None, Role::Viewer).is_err());
    assert!(auth::delete(&db, "admin").is_err());

    // admin-created users
    assert!(
        auth::upsert(&db, "sam", Some("short"), Role::Viewer).is_err(),
        "minimum length"
    );
    assert!(
        auth::upsert(&db, "sam", None, Role::Viewer).is_err(),
        "new users need a password"
    );
    assert!(auth::upsert(&db, "bad name!", Some("long-enough"), Role::Viewer).is_err());
    auth::upsert(&db, "sam", Some("sam-password"), Role::Viewer).unwrap();
    let (sam, u) = auth::login(&db, "sam", "sam-password").unwrap().unwrap();
    assert_eq!(u.role, Role::Viewer);
    auth::upsert(&db, "sam", None, Role::Editor).unwrap();
    assert_eq!(
        auth::session(&db, &sam).unwrap().role,
        Role::Editor,
        "role changes apply to live sessions"
    );
    assert!(Role::Editor > Role::Viewer && Role::Admin > Role::Editor);

    let (here, _) = auth::login(&db, "sam", "sam-password").unwrap().unwrap();
    auth::change_password(&db, "sam", "sam-password", "new-sam-password", &here).unwrap();
    assert!(auth::session(&db, &here).is_some(), "the session that changed it stays");
    assert!(auth::session(&db, &sam).is_none(), "other sessions are signed out");
    assert!(auth::change_password(&db, "sam", "wrong", "whatever-long", &here).is_err());
    auth::upsert(&db, "sam", Some("reset-by-admin"), Role::Editor).unwrap();
    assert!(
        auth::session(&db, &here).is_none(),
        "a password reset signs the user out"
    );

    let (sam2, _) = auth::login(&db, "sam", "reset-by-admin").unwrap().unwrap();
    auth::delete(&db, "sam").unwrap();
    assert!(auth::session(&db, &sam2).is_none(), "deleted users lose their sessions");
    auth::logout(&db, &token).unwrap();
    assert!(auth::session(&db, &token).is_none());

    // renaming the env admin (CURATOR_ADMIN_USER) replaces the old account and signs it out
    let (old, _) = auth::login(&db, "admin", "second-password").unwrap().unwrap();
    auth::ensure_admin(&db, "boss", "boss-password").unwrap();
    assert!(
        auth::login(&db, "admin", "second-password").unwrap().is_none(),
        "old env admin is gone"
    );
    assert!(auth::session(&db, &old).is_none());
    assert_eq!(
        auth::login(&db, "boss", "boss-password").unwrap().unwrap().1.role,
        Role::Admin
    );
    auth::ensure_admin(&db, "BOSS", "boss-password").unwrap(); // same name in another case is the same account
    assert!(auth::login(&db, "boss", "boss-password").unwrap().is_some());
}

#[test]
fn placeholder_admin_passwords() {
    for p in ["change-me-please", "CHANGEME", "Password1", "curator123", "12345678"] {
        assert!(auth::is_placeholder_password(p), "{p}");
    }
    assert!(!auth::is_placeholder_password("correct horse battery staple"));
}

#[test]
fn health_check_asks_the_running_server() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("lib"), t.path().join("data"));
    std::fs::create_dir_all(&root).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    assert!(
        curator::server::health("127.0.0.1", port).is_err(),
        "nothing listening yet"
    );
    let cfg = curator::server::Config {
        root,
        data,
        inbox: "_Unsorted".into(),
        drop: None,
        display_root: String::new(),
        admin: Some(("admin".into(), "a long test password".into())), // sign-in on: /healthz still answers
        admin_name: None,
        watch: false,
        settle: 0.0,
        workers: 1,
    };
    std::thread::spawn(move || curator::server::run(cfg, "127.0.0.1", port));
    let up = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        curator::server::health("0.0.0.0", port).is_ok() // a server on every address is asked on loopback
    });
    assert!(up, "healthy once serving");
}
