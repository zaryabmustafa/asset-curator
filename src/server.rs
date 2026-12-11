//! HTTP API + the embedded Svelte UI.
use crate::auth::{self, Role, User};
use crate::core::{self, *};
use crate::organize::{self, Move};
use anyhow::Result;
use axum::extract::{ConnectInfo, Extension, Path as P, Query, Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, SocketAddr};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tower_http::compression::CompressionLayer;
use tower_http::services::ServeDir;

pub struct Config {
    pub root: PathBuf,
    pub data: PathBuf,
    pub inbox: String,
    /// CURATOR_DROP: a folder outside the library whose settled items move into the inbox
    pub drop: Option<PathBuf>,
    pub display_root: String,
    /// (name, password) of the admin; None = no sign-in (only allowed when serving this machine)
    pub admin: Option<(String, String)>,
    /// Display name for that admin (CURATOR_ADMIN_NAME)
    pub admin_name: Option<String>,
    /// --watch: file the inbox automatically, until an admin changes it in Settings
    pub watch: bool,
    pub settle: f64,
    pub workers: usize,
}

struct App {
    cfg: Config,
    job: Mutex<Option<String>>, // ponytail: one background job at a time (re-sort plan, apply, scan)
    /// password checks running at once: argon2 is slow on purpose, so guesses can't hog every thread
    argon: tokio::sync::Semaphore,
    /// failed sign-ins per client and name: (count, first failure ms)
    // ponytail: by connecting IP; behind a reverse proxy every client shares the proxy's IP, so a name's lockout
    // is everyone's (other names still sign in)
    fails: Mutex<HashMap<(IpAddr, String), (u32, u64)>>,
    /// the last inbox preview and when it was finished: one walk of the inbox at a time
    inbox_plan: Mutex<Option<(Instant, Value)>>,
}
type S = State<Arc<App>>;

#[derive(rust_embed::RustEmbed)]
#[folder = "ui/dist"]
#[allow_missing = true] // lint and test builds don't need the UI; releases build it first (Dockerfile, release.yml)
struct Ui;

pub struct E(anyhow::Error);
impl IntoResponse for E {
    fn into_response(self) -> Response {
        // a row or file that isn't there (an unknown id, a cover replaced since the page loaded) is a 404
        let no_row = matches!(
            self.0.downcast_ref::<rusqlite::Error>(),
            Some(rusqlite::Error::QueryReturnedNoRows)
        );
        let no_file = self
            .0
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound);
        let status = if no_row || no_file {
            StatusCode::NOT_FOUND
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        };
        let error = if no_row {
            "not found".to_string()
        } else {
            self.0.to_string()
        };
        (status, Json(json!({ "error": error }))).into_response()
    }
}
impl<T: Into<anyhow::Error>> From<T> for E {
    fn from(e: T) -> Self {
        E(e.into())
    }
}
type R = Result<Json<Value>, E>;

/// Run blocking DB/filesystem work off the async runtime.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T, E> {
    Ok(tokio::task::spawn_blocking(f).await??)
}

pub fn run(cfg: Config, host: &str, port: u16) -> Result<()> {
    let db = core::open_db(&cfg.data)?; // create schema before the first request
    auth::schema(&db)?;
    if let Some((name, password)) = &cfg.admin {
        auth::ensure_admin(&db, name, password)?;
    }
    let lib = ServeDir::new(&cfg.root);
    let app = Arc::new(App {
        cfg,
        job: Mutex::new(None),
        argon: tokio::sync::Semaphore::new(4),
        fails: Mutex::default(),
        inbox_plan: Mutex::default(),
    });
    let admin = Router::new()
        .route("/api/plan", post(plan_start).delete(plan_discard))
        .route("/api/plan/apply", post(plan_apply))
        .route("/api/undo", post(undo))
        .route("/api/scan", post(rescan))
        .route("/api/settings", get(settings_get).post(settings_save))
        .route("/api/covers/preview", get(covers_preview))
        .route("/api/store/recheck-all", post(store_recheck_all))
        .route("/api/asset/{id}/delete-package", post(asset_delete_package))
        .route("/api/older", get(older_list))
        .route("/api/older/delete", post(older_delete))
        .route("/api/duplicates/delete", post(duplicates_delete))
        .route("/api/users", get(users_list).post(users_save))
        .route("/api/users/{name}", axum::routing::delete(users_delete))
        .route_layer(middleware::from_fn_with_state(
            app.clone(),
            |State(a): S, r: Request, n: Next| gate(a, r, n, Role::Admin),
        ));
    let editor = Router::new()
        .route("/api/inbox/apply", post(inbox_apply))
        .route("/api/file", post(file_to))
        .route("/api/asset/{id}/recheck", post(asset_recheck))
        .route("/api/asset/{id}/render", post(asset_render))
        .route_layer(middleware::from_fn_with_state(
            app.clone(),
            |State(a): S, r: Request, n: Next| gate(a, r, n, Role::Editor),
        ));
    let need_viewer = |State(a): S, r: Request, n: Next| gate(a, r, n, Role::Viewer);
    let lib_files = Router::new()
        .nest_service("/lib", lib)
        .layer(middleware::from_fn_with_state(app.clone(), lib_guard))
        .layer(middleware::from_fn_with_state(app.clone(), need_viewer));
    let viewer = Router::new()
        .route("/api/me/password", post(my_password))
        .route("/api/summary", get(summary))
        .route("/api/assets", get(assets))
        .route("/api/asset/{id}", get(asset))
        .route("/api/files", get(files))
        .route("/api/inbox", get(inbox))
        .route("/api/review", get(review))
        .route("/api/duplicates", get(duplicates))
        .route("/api/log", get(log))
        .route("/prev/{id}", get(preview))
        .route("/thumb/{*path}", get(thumb))
        .route("/render/{key}", get(render))
        .route("/blendthumb/{*path}", get(blend_thumb))
        .route("/api/extract", get(extract_file))
        .route("/api/materials", get(materials))
        .route_layer(middleware::from_fn_with_state(app.clone(), need_viewer));
    let router = Router::new()
        .route("/healthz", get(healthz))
        .route("/api/login", post(login))
        .route("/api/logout", post(logout))
        .route("/api/me", get(me))
        .merge(viewer)
        .merge(editor)
        .merge(admin)
        .fallback(ui)
        .layer(CompressionLayer::new())
        // library files go out as they are: packages are already compressed, and a plain file keeps its size and
        // byte ranges (download progress, resume)
        .merge(lib_files)
        .layer(middleware::from_fn_with_state(app.clone(), request_guard))
        .with_state(app);
    tokio::runtime::Runtime::new()?.block_on(async {
        let l = tokio::net::TcpListener::bind((host, port)).await?;
        println!("Curator on http://{host}:{port}");
        axum::serve(l, router.into_make_service_with_connect_info::<SocketAddr>()).await
    })?;
    Ok(())
}

/// For `curator health` and Docker's HEALTHCHECK: no sign-in, 200 "ok" while the server answers and its index
/// opens, 503 otherwise. Says nothing about the library.
async fn healthz(State(a): S) -> Response {
    match blocking(move || Ok(db(&a)?.query_row("select 1", [], |r| r.get::<_, i64>(0))?)).await {
        Ok(_) => "ok".into_response(),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "index unavailable").into_response(),
    }
}

/// Ask a running `serve` on this machine whether it is healthy; for a container HEALTHCHECK (the image has no
/// curl). A server listening on every address (0.0.0.0, ::) is asked on loopback.
pub fn health(host: &str, port: u16) -> Result<()> {
    let host = match host {
        "0.0.0.0" | "" => "127.0.0.1",
        "::" | "[::]" => "[::1]",
        h if h.contains(':') && !h.starts_with('[') => return health(&format!("[{h}]"), port),
        h => h,
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(5)))
        .build()
        .into();
    let body = agent
        .get(&format!("http://{host}:{port}/healthz"))
        .call()?
        .body_mut()
        .read_to_string()?;
    println!("{body}");
    Ok(())
}

// ------------------------------------------------------------------ request checks

/// Other web pages can't drive Curator: a write whose Origin isn't this server is refused (CSRF), and without
/// sign-in only requests addressed to this machine are served (DNS rebinding). `hosts`: the Host header, then
/// X-Forwarded-Host if a reverse proxy rewrote Host.
pub fn request_ok(read_only: bool, origin: Option<&str>, hosts: &[&str], local: bool) -> bool {
    let same_origin = origin.is_none_or(|o| {
        o.split_once("://")
            .is_some_and(|(_, o)| hosts.iter().any(|h| h.eq_ignore_ascii_case(o)))
    });
    let this_machine = hosts.first().is_some_and(|h| {
        let name = if h.starts_with('[') {
            h.split_inclusive(']').next().unwrap_or(h)
        } else {
            h.split(':').next().unwrap_or(h)
        };
        matches!(name.to_ascii_lowercase().as_str(), "127.0.0.1" | "localhost" | "[::1]")
    });
    (read_only || same_origin) && (!local || this_machine)
}

async fn request_guard(State(a): S, req: Request, next: Next) -> Response {
    let ok = {
        let h = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok());
        let hosts: Vec<&str> = [h("host"), h("x-forwarded-host")].into_iter().flatten().collect();
        request_ok(
            matches!(*req.method(), Method::GET | Method::HEAD),
            h("origin"),
            &hosts,
            a.cfg.admin.is_none(),
        )
    };
    if !ok {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error": "request from another site refused"})),
        )
            .into_response();
    }
    next.run(req).await
}

/// Whether /lib may show a file inline: images and audio only. Anything else (HTML, SVG, PDF...) from an asset
/// pack downloads instead of running as Curator's own page.
pub fn lib_inline(content_type: &str) -> bool {
    let ct = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    ct.starts_with("audio/")
        || matches!(
            ct.as_str(),
            "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/bmp" | "image/x-tga" | "image/tiff"
        )
}

/// /lib: 404 for paths that leave the library (through a symlink too); never sniffed, sandboxed, and only images
/// and audio inline.
async fn lib_guard(State(a): S, req: Request, next: Next) -> Response {
    let p = req.uri().path();
    let rel = percent_encoding::percent_decode_str(p.strip_prefix("/lib").unwrap_or(p).trim_start_matches('/'))
        .decode_utf8_lossy()
        .into_owned();
    let root = a.cfg.root.clone();
    if !blocking(move || Ok(under(&root, &rel).is_some()))
        .await
        .unwrap_or(false)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    let inline = h
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(lib_inline);
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox"));
    if !inline {
        h.insert(header::CONTENT_DISPOSITION, HeaderValue::from_static("attachment"));
    }
    res
}

// ------------------------------------------------------------------ sign-in

const COOKIE: &str = "curator_session";

fn session_token(req_headers: &axum::http::HeaderMap) -> Option<String> {
    req_headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|c| {
            let (k, v) = c.trim().split_once('=')?;
            (k == COOKIE).then(|| v.to_string())
        })
}

/// Who is asking: the session's user, or with no admin configured (serving this machine only), a local admin.
fn current_user(a: &App, headers: &axum::http::HeaderMap) -> Option<User> {
    if a.cfg.admin.is_none() {
        return Some(User {
            name: "local".into(),
            role: Role::Admin,
        });
    }
    auth::session(&db(a).ok()?, &session_token(headers)?)
}

async fn gate(a: Arc<App>, mut req: Request, next: Next, min: Role) -> Response {
    let a2 = a.clone();
    let headers = req.headers().clone();
    let user = tokio::task::spawn_blocking(move || current_user(&a2, &headers))
        .await
        .ok()
        .flatten();
    match user {
        None => (StatusCode::UNAUTHORIZED, Json(json!({"error": "sign in first"}))).into_response(),
        Some(u) if u.role < min => (
            StatusCode::FORBIDDEN,
            Json(json!({"error": "your role can't do this; ask an admin"})),
        )
            .into_response(),
        Some(u) => {
            req.extensions_mut().insert(u);
            next.run(req).await
        }
    }
}

#[derive(Deserialize)]
struct LoginB {
    name: String,
    password: String,
}

const LOCK_FAILS: u32 = 10;
const LOCK_MS: u64 = 15 * 60_000;

/// Minutes a client must wait: it failed LOCK_FAILS sign-ins within LOCK_MS of its first failure.
pub fn locked_minutes(fails: Option<(u32, u64)>, now: u64) -> Option<u64> {
    let (n, since) = fails?;
    let left = (since + LOCK_MS).saturating_sub(now);
    (n >= LOCK_FAILS && left > 0).then(|| left.div_ceil(60_000))
}

/// The client's failures after one more: counted from the first failure, starting over once LOCK_MS passed.
pub fn one_more_failure(fails: Option<(u32, u64)>, now: u64) -> (u32, u64) {
    match fails {
        Some((n, since)) if now < since + LOCK_MS => (n + 1, since),
        _ => (1, now),
    }
}

async fn login(
    State(a): S,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: axum::http::HeaderMap,
    Json(b): Json<LoginB>,
) -> Result<Response, E> {
    let key = (addr.ip(), b.name.trim().to_lowercase());
    if let Some(m) = locked_minutes(a.fails.lock().unwrap().get(&key).copied(), now_ms()) {
        let error = format!(
            "too many failed sign-ins, try again in {m} minute{}",
            if m == 1 { "" } else { "s" }
        );
        return Ok((StatusCode::TOO_MANY_REQUESTS, Json(json!({"error": error}))).into_response());
    }
    // behind an HTTPS reverse proxy the browser must only send the cookie over HTTPS
    let secure = headers
        .get("x-forwarded-proto")
        .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"https"));
    let found = {
        let _turn = a.argon.acquire().await?;
        let app = a.clone();
        blocking(move || auth::login(&db(&app)?, b.name.trim(), &b.password)).await?
    };
    Ok(match found {
        Some((token, user)) => {
            a.fails.lock().unwrap().remove(&key);
            let cookie = format!(
                "{COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{}",
                30 * 86_400,
                if secure { "; Secure" } else { "" }
            );
            ([(header::SET_COOKIE, cookie)], Json(me_json(&a, &user))).into_response()
        }
        None => {
            {
                let now = now_ms();
                let mut f = a.fails.lock().unwrap();
                f.retain(|_, (_, since)| now < *since + LOCK_MS); // forget old failures so the map stays small
                let n = one_more_failure(f.get(&key).copied(), now);
                f.insert(key, n);
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await; // slows down password guessing
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({"error": "wrong name or password"})),
            )
                .into_response()
        }
    })
}

async fn logout(State(a): S, headers: axum::http::HeaderMap) -> Result<Response, E> {
    if let Some(t) = session_token(&headers) {
        blocking(move || auth::logout(&db(&a)?, &t)).await?;
    }
    let gone = format!("{COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0");
    Ok(([(header::SET_COOKIE, gone)], Json(json!({"ok": true}))).into_response())
}

/// `env`: this is the admin from CURATOR_ADMIN_USER, whose password lives in the environment.
/// `display`: the name to show, CURATOR_ADMIN_NAME for that admin, else the sign-in name.
fn me_json(a: &App, u: &auth::User) -> Value {
    let env = a
        .cfg
        .admin
        .as_ref()
        .is_some_and(|(n, _)| n.eq_ignore_ascii_case(&u.name));
    let display = if env {
        a.cfg.admin_name.as_deref().map(str::trim).filter(|n| !n.is_empty())
    } else {
        None
    };
    json!({"name": u.name, "display": display.unwrap_or(&u.name), "role": u.role, "signin": a.cfg.admin.is_some(), "env": env})
}

/// The signed-in user (401 when signed out), and whether this server uses sign-in at all.
async fn me(State(a): S, headers: axum::http::HeaderMap) -> Result<Response, E> {
    let app = a.clone();
    let user = blocking(move || Ok(current_user(&a, &headers))).await?;
    Ok(match user {
        Some(u) => Json(me_json(&app, &u)).into_response(),
        None => (StatusCode::UNAUTHORIZED, Json(json!({"error": "sign in first"}))).into_response(),
    })
}

async fn users_list(State(a): S) -> R {
    Ok(Json(json!(blocking(move || auth::list(&db(&a)?)).await?)))
}

#[derive(Deserialize)]
struct UserB {
    name: String,
    password: Option<String>,
    role: String,
}

async fn users_save(State(a): S, Json(b): Json<UserB>) -> R {
    let role = Role::parse(&b.role).ok_or_else(|| anyhow::anyhow!("role must be viewer, editor or admin"))?;
    blocking(move || {
        auth::upsert(
            &db(&a)?,
            b.name.trim(),
            b.password.as_deref().filter(|p| !p.is_empty()),
            role,
        )
    })
    .await?;
    Ok(Json(json!({"ok": true})))
}

async fn users_delete(State(a): S, Extension(me): Extension<User>, P(name): P<String>) -> R {
    if name.eq_ignore_ascii_case(&me.name) {
        return Err(anyhow::anyhow!("you can't delete your own account").into());
    }
    blocking(move || auth::delete(&db(&a)?, &name)).await?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct PasswordB {
    old: String,
    new: String,
}

/// Change your own password; your other sessions are signed out.
async fn my_password(
    State(a): S,
    Extension(me): Extension<User>,
    headers: axum::http::HeaderMap,
    Json(b): Json<PasswordB>,
) -> R {
    let keep = session_token(&headers).unwrap_or_default();
    blocking(move || auth::change_password(&db(&a)?, &me.name, &b.old, &b.new, &keep)).await?;
    Ok(Json(json!({"ok": true})))
}

async fn ui(uri: axum::http::Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") {
        return (StatusCode::NOT_FOUND, Json(json!({"error": "no such API endpoint"}))).into_response();
    }
    let (file, name) = match Ui::get(path) {
        Some(f) => (f, path),
        None => match Ui::get("index.html") {
            Some(f) => (f, "index.html"),
            None => return (StatusCode::NOT_FOUND, "UI not built: run `npm run build` in ui/").into_response(),
        },
    };
    // index.html must be re-checked so a new build loads; hashed assets never change
    let cache = if name == "index.html" {
        "no-cache"
    } else {
        "max-age=31536000, immutable"
    };
    (
        [
            (header::CONTENT_TYPE, file.metadata.mimetype().to_string()),
            (header::CACHE_CONTROL, cache.into()),
            // other sites can't frame Curator (clickjacking) or have a file read as another type
            (
                header::CONTENT_SECURITY_POLICY,
                "frame-ancestors 'none'; object-src 'none'; base-uri 'self'".into(),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
            (header::REFERRER_POLICY, "same-origin".into()),
        ],
        file.data,
    )
        .into_response()
}

fn db(a: &App) -> Result<Connection> {
    core::connect(&a.cfg.data)
}

/// root/rel for a client-supplied library path, or None unless every part is a plain name: no "..", ".", root or
/// drive (nor "..." / ".. ", which Windows trims to nothing), and the deepest part that exists still resolves
/// inside the library (no symlink out), so a request can't reach outside the library.
pub fn under(root: &Path, rel: &str) -> Option<PathBuf> {
    let p = Path::new(rel);
    let plain = |c: Component| matches!(c, Component::Normal(s) if !s.to_string_lossy().trim_end_matches(['.', ' ']).is_empty());
    if p.components().next().is_none() || !p.components().all(plain) {
        return None;
    }
    let full = root.join(p);
    let real = full.ancestors().find(|a| a.exists())?.canonicalize().ok()?;
    real.starts_with(root.canonicalize().ok()?).then_some(full)
}

use organize::in_dir; // strictly inside dir (not dir itself); same as inDir in ui/src/lib.js

// ------------------------------------------------------------------ reads

async fn summary(State(a): S) -> R {
    let a2 = a.clone();
    let v = blocking(move || {
        let db = db(&a2)?;
        let all = load_assets(&db)?;
        let (inbox, review) = (&a2.cfg.inbox, organize::REVIEW);
        let mut cats: BTreeMap<String, (usize, u64)> = BTreeMap::new();
        for x in all.iter().filter(|x| !in_dir(&x.path, inbox) && !in_dir(&x.path, review)) {
            for n in 1..=x.category.len().min(2) {
                let e = cats.entry(x.category[..n].join("/")).or_default();
                e.0 += 1;
                e.1 += x.size;
            }
        }
        let dupes = walk_files(&a2.cfg.root.join("_Duplicates"), &a2.cfg.root).len();
        let st = |k| get_state(&db, k).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        Ok(json!({
            "root": a2.cfg.display_root, "inbox_name": inbox,
            "counts": {
                "assets": all.iter().filter(|x| !in_dir(&x.path, inbox) && !in_dir(&x.path, review)).count(),
                "inbox": all.iter().filter(|x| in_dir(&x.path, inbox)).count(),
                "review": all.iter().filter(|x| in_dir(&x.path, review)).count(),
                "duplicates": dupes,
                "updates": all.iter().filter(|x| x.latest.as_ref().is_some_and(|l| l["newer"] == true)).count(),
            },
            "categories": cats.into_iter().map(|(k, (n, s))| json!({"path": k, "count": n, "size": s})).collect::<Vec<_>>(),
            "scan": {"running": st("scan_running") == 1, "done": st("scan_done"), "total": st("scan_total"), "last": st("last_scan"),
                     "started": st("scan_started"), "phase": get_state(&db, "scan_phase").unwrap_or_default(),
                     "by": get_state(&db, "scan_by").unwrap_or_default()},
        }))
    })
    .await?;
    let mut v = v;
    v["job"] = json!(*a.job.lock().unwrap());
    Ok(Json(v))
}

async fn assets(State(a): S) -> R {
    Ok(Json(json!(blocking(move || load_assets(&db(&a)?)).await?)))
}

async fn asset(State(a): S, P(id): P<String>) -> R {
    let v = blocking(move || {
        let db = db(&a)?;
        let j: String = db.query_row("select json from assets where id=?", [&id], |r| r.get(0))?;
        let asset: core::Asset = serde_json::from_str(&j)?;
        let mut files = Vec::new();
        for p in &asset.packages {
            let mut st =
                db.prepare("select id,path,size,preview is not null from files where pkg=? order by path limit 5000")?;
            let rows = st.query_map([&p.path], |r| {
                Ok(file_json(
                    r.get(1)?,
                    r.get(2)?,
                    if r.get::<_, bool>(3)? {
                        Some(format!("/prev/{}", r.get::<_, i64>(0)?))
                    } else {
                        None
                    },
                    None,
                    Some(&p.path),
                ))
            })?;
            files.extend(rows.flatten());
        }
        let mut st = db.prepare("select path,size from loose where asset=? order by path limit 5000")?;
        let loose = st.query_map([&id], |r| {
            let p: String = r.get(0)?;
            let url = format!("/lib/{}", url_path(&p));
            let shown = p.strip_prefix(&format!("{}/", asset.path)).unwrap_or(&p).to_string();
            Ok(file_json(shown, r.get(1)?, None, Some(url), None))
        })?;
        files.extend(loose.flatten());
        Ok(json!({"asset": asset, "files": files}))
    })
    .await?;
    Ok(Json(v))
}

/// pkg: the package a file lives in (absent for loose files, which have a /lib url instead).
fn file_json(path: String, size: u64, preview: Option<String>, url: Option<String>, pkg: Option<&str>) -> Value {
    json!({"name": path.rsplit('/').next().unwrap_or(&path), "kind": kind_of(&path), "path": path, "size": size, "preview": preview, "url": url, "pkg": pkg})
}

#[derive(Deserialize)]
struct FilesQ {
    q: String,
    kind: Option<String>,
}

/// Search every file inside every package (trigram full-text index) plus loose files.
async fn files(State(a): S, Query(q): Query<FilesQ>) -> R {
    let v = blocking(move || {
        let db = db(&a)?;
        let terms: Vec<String> = q.q.to_lowercase().split_whitespace().take(6).map(String::from).collect();
        if terms.is_empty() {
            return Ok(json!({"total": 0, "kinds": {}, "groups": []}));
        }
        let long: Vec<String> = terms.iter().filter(|t| t.chars().count() >= 3).map(|t| format!("\"{}\"", t.replace('"', ""))).collect();
        let like = terms.iter().map(|_| "lower(f.path) like ?").collect::<Vec<_>>().join(" and ");
        let pats: Vec<String> = terms.iter().map(|t| format!("%{t}%")).collect();
        let mut args = pats.clone();
        let sql = if long.is_empty() {
            format!("select f.id,f.pkg,f.path,f.size,f.preview is not null from files f where {like} limit 2000")
        } else {
            args.insert(0, long.join(" AND "));
            format!("select f.id,f.pkg,f.path,f.size,f.preview is not null from files_fts s join files f on f.id=s.rowid where files_fts match ? and {like} limit 2000")
        };
        let mut rows: Vec<(String, Value)> = db
            .prepare(&sql)?
            .query_map(rusqlite::params_from_iter(&args), |r| {
                let prev = if r.get::<_, bool>(4)? { Some(format!("/prev/{}", r.get::<_, i64>(0)?)) } else { None };
                let pkg: String = r.get(1)?;
                let f = file_json(r.get(2)?, r.get(3)?, prev, None, Some(&pkg));
                Ok((pkg, f))
            })?
            .flatten()
            .collect();
        let all = load_assets(&db)?;
        let owner: HashMap<&str, &core::Asset> = all.iter().flat_map(|x| x.packages.iter().map(move |p| (p.path.as_str(), x))).collect();
        let by_id: HashMap<&str, &core::Asset> = all.iter().map(|x| (x.id.as_str(), x)).collect();
        let loose: Vec<(String, Value)> = db
            .prepare(&format!("select asset,path,size from loose f where {like} limit 500"))?
            .query_map(rusqlite::params_from_iter(&pats), |r| {
                let p: String = r.get(1)?;
                Ok((r.get::<_, String>(0)?, file_json(p.clone(), r.get(2)?, None, Some(format!("/lib/{}", url_path(&p))), None)))
            })?
            .flatten()
            .collect();
        let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
        for (_, f) in rows.iter().chain(&loose) {
            *kinds.entry(f["kind"].as_str().unwrap_or("other").into()).or_default() += 1;
        }
        let total = rows.len() + loose.len();
        let keep = |f: &Value| q.kind.as_deref().is_none_or(|k| f["kind"] == k);
        let mut groups: Vec<(String, Vec<Value>)> = Vec::new();
        let mut push = |id: &str, f: Value| match groups.iter_mut().find(|g| g.0 == id) {
            Some(g) => g.1.push(f),
            None => groups.push((id.to_string(), vec![f])),
        };
        for (pkg, mut f) in rows.drain(..).filter(|(_, f)| keep(f)) {
            if let Some(x) = owner.get(pkg.as_str()) {
                // several versions of a package hold the same files: say which one this is
                if x.packages.len() > 1 {
                    f["version"] = x.packages.iter().find(|p| p.path == pkg).map(|p| p.version.clone()).into();
                }
                push(&x.id, f);
            }
        }
        for (id, f) in loose.into_iter().filter(|(_, f)| keep(f)) {
            push(&id, f);
        }
        groups.sort_by_key(|g| std::cmp::Reverse(g.1.len()));
        let groups: Vec<Value> = groups
            .into_iter()
            .filter_map(|(id, fs)| {
                let x = by_id.get(id.as_str())?;
                Some(json!({"asset": {"id": x.id, "name": x.name, "category": x.category, "thumb": x.thumb}, "count": fs.len(), "files": fs}))
            })
            .collect();
        Ok(json!({"total": total, "kinds": kinds, "groups": groups}))
    })
    .await?;
    Ok(Json(v))
}

async fn inbox(State(a): S) -> R {
    let asked = Instant::now();
    let v = blocking(move || {
        // Walking a big inbox on a busy disk takes minutes. Requests that arrive meanwhile wait for that walk and
        // share its answer instead of starting walks of their own, which pile up and slow everything down.
        let mut last = a.inbox_plan.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, v)) = last.as_ref().filter(|(done, _)| *done >= asked) {
            return Ok(v.clone());
        }
        let db = db(&a)?;
        let start = a.cfg.root.join(&a.cfg.inbox);
        if !start.exists() {
            return Ok(json!({"moves": [], "notes": []}));
        }
        // a preview: cached store answers only, the lookups happen when it is filed
        let (moves, notes) = organize::plan(&a.cfg.root, &a.cfg.data, &db, &start, &a.cfg.inbox, a.cfg.settle, false);
        let v = json!({"moves": moves, "notes": notes});
        *last = Some((Instant::now(), v.clone()));
        Ok(v)
    })
    .await?;
    Ok(Json(v))
}

/// Items in _Needs Review with why they landed there, a suggested category and where they came from.
async fn review(State(a): S) -> R {
    let v = blocking(move || {
        let db = db(&a)?;
        let log = organize::read_log(&a.cfg.data);
        let items: Vec<Value> = load_assets(&db)?
            .into_iter()
            .filter(|x| in_dir(&x.path, organize::REVIEW))
            .map(|x| {
                let pk: Vec<String> = x.packages.iter().map(|p| p.path.clone()).collect();
                let loose: Vec<String> = db
                    .prepare("select path from loose where asset=?")
                    .and_then(|mut s| s.query_map([&x.id], |r| r.get(0))?.collect())
                    .unwrap_or_default();
                let ids: Vec<String> = x
                    .packages
                    .iter()
                    .filter_map(|p| organize::store_id(p.store.as_ref()?))
                    .collect();
                // store_cats: no row = never answered; latest '{}' with no image = 404; otherwise no category on the page
                let looked: Vec<(Option<String>, Option<String>, Option<String>)> = ids
                    .iter()
                    .filter_map(|i| {
                        db.query_row("select cat,image,latest from store_cats where id=?", [i], |r| {
                            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                        })
                        .ok()
                    })
                    .collect();
                // the store may have answered since it was filed here
                let store_cat: Option<Vec<String>> = looked
                    .iter()
                    .find_map(|(c, _, _)| serde_json::from_str(c.as_deref()?).ok());
                let why = if pk.iter().any(|p| ext(p) == "rar") {
                    "Can't look inside .rar files".to_string()
                } else if ids.is_empty() {
                    "Not on the Asset Store".into()
                } else if let Some(c) = &store_cat {
                    format!("On the Asset Store as {}", c.join(" / "))
                } else if looked.is_empty() {
                    "Asset Store not reached yet; Curator retries on the next scan".into()
                } else if looked
                    .iter()
                    .all(|(c, i, l)| c.is_none() && i.is_none() && l.as_deref() == Some("{}"))
                {
                    "No longer on the Asset Store".into()
                } else {
                    "Its store page has no category".into()
                };
                let from = log
                    .iter()
                    .rev()
                    .find(|e| e["dst"].as_str().is_some_and(|d| d == x.path || in_dir(d, &x.path)))
                    .and_then(|e| e["src"].as_str())
                    .map(String::from);
                let suggest = store_cat.or_else(|| organize::content_category(&a.cfg.root, &db, &pk, &loose, false));
                json!({"asset": x, "why": why, "from": from, "suggest": suggest})
            })
            .collect();
        Ok(json!(items))
    })
    .await?;
    Ok(Json(v))
}

async fn duplicates(State(a): S) -> R {
    let v = blocking(move || Ok(json!(walk_files(&a.cfg.root.join("_Duplicates"), &a.cfg.root)))).await?;
    Ok(Json(v))
}

/// Runs from moves.log (newest first) plus the saved re-sort plan, if any.
async fn log(State(a): S) -> R {
    let v = blocking(move || {
        let entries = organize::read_log(&a.cfg.data);
        let undone: HashMap<&str, &Value> = entries.iter().filter_map(|e| Some((e["undo"].as_str()?, &e["by"]))).collect();
        let mut runs: Vec<(String, Value)> = Vec::new();
        for e in entries.iter().filter(|e| e["run"].is_string() && e["src"].is_string()) {
            let run = e["run"].as_str().unwrap().to_string();
            let mv = json!({"src": e["src"], "dst": e["dst"]});
            match runs.iter_mut().find(|r| r.0 == run) {
                Some(r) => r.1["moves"].as_array_mut().unwrap().push(mv),
                None => runs.push((run.clone(), json!({"run": run, "trigger": e["trigger"], "by": e["by"], "undone": undone.contains_key(run.as_str()),
                    "undone_by": undone.get(run.as_str()), "moves": [mv]}))),
            }
        }
        let runs: Vec<Value> = runs.into_iter().rev().take(100).map(|r| r.1).collect();
        let plan: Option<Value> = std::fs::read_to_string(a.cfg.data.join("plan.json")).ok().and_then(|s| serde_json::from_str(&s).ok());
        // deletions can't be undone, so they're listed apart from the runs
        let deleted: Vec<&Value> = entries.iter().rev().filter(|e| e["deleted"].is_string()).take(200).collect();
        Ok(json!({"runs": runs, "plan": plan, "deleted": deleted}))
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct XQ {
    pkg: String,
    path: Option<String>,
    /// look a file up by its name instead (textures a model refers to)
    name: Option<String>,
    /// "image": convert TGA/TIFF/BMP/PSD textures to PNG for the browser
    #[serde(rename = "as")]
    as_: Option<String>,
}

/// Read a result cached under data/extract, else compute and store it (written whole, then renamed into place).
/// ponytail: cache never evicted; delete data/extract to reclaim space
fn cached(path: &Path, f: impl FnOnce() -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    if let Ok(b) = std::fs::read(path) {
        return Ok(b);
    }
    let b = f()?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_file_name(format!("{}.{:?}.tmp", fname(path), std::thread::current().id()));
    std::fs::write(&tmp, &b)?;
    std::fs::rename(&tmp, path)?;
    Ok(b)
}

/// Only files the index lists for this package are extracted (and cached).
fn indexed(db: &Connection, pkg: &str, path: &str) -> Result<()> {
    db.query_row("select 1 from files where pkg=? and path=?", [pkg, path], |_| Ok(()))
        .map_err(|_| anyhow::anyhow!("{path} is not in {pkg}"))
}

/// One file out of an indexed package, cached under data/extract (for the 3D viewer and its textures).
async fn extract_file(State(a): S, Query(q): Query<XQ>) -> Result<Response, E> {
    let (bytes, inner) = blocking(move || {
        let db = db(&a)?;
        // only packages in the index: this endpoint can't be pointed at arbitrary files
        db.query_row("select 1 from packages where path=?", [&q.pkg], |_| Ok(()))?;
        let full = under(&a.cfg.root, &q.pkg).ok_or_else(|| anyhow::anyhow!("no such item: {}", q.pkg))?;
        let inner: String = match (&q.path, &q.name) {
            (Some(p), _) => p.clone(),
            (None, Some(n)) => db.query_row(
                "select path from files where pkg=?1 and (lower(path) like '%/' || lower(?2) or lower(path) = lower(?2)) limit 1",
                params![q.pkg, n],
                |r| r.get(0),
            )?,
            _ => anyhow::bail!("path or name required"),
        };
        indexed(&db, &q.pkg, &inner)?;
        let as_image = q.as_.as_deref() == Some("image") && !matches!(ext(&inner).as_str(), "png" | "jpg" | "jpeg");
        let out_name = if as_image { format!("{inner}.png") } else { inner.clone() };
        let cache = a.cfg.data.join("extract").join(format!("{}.{}", digest(&format!("{}|{out_name}", q.pkg)), ext(&out_name)));
        let b = cached(&cache, || {
            let b = core::extract(&full, &inner)?.ok_or_else(|| anyhow::anyhow!("{inner} is not in {}", q.pkg))?;
            if as_image { core::browser_image(b, &inner) } else { Ok(b) }
        })?;
        Ok((b, out_name))
    })
    .await?;
    let ct = match ext(&inner).as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gltf" => "model/gltf+json",
        "glb" => "model/gltf-binary",
        _ => "application/octet-stream",
    };
    Ok((
        [(header::CONTENT_TYPE, ct), (header::CACHE_CONTROL, "max-age=604800")],
        bytes,
    )
        .into_response())
}

#[derive(Deserialize)]
struct MQ {
    pkg: String,
    path: String,
}

/// The Unity materials a model in a package would use (colors, texture paths), cached per model.
async fn materials(State(a): S, Query(q): Query<MQ>) -> R {
    let v = blocking(move || {
        indexed(&db(&a)?, &q.pkg, &q.path)?;
        let full = under(&a.cfg.root, &q.pkg).ok_or_else(|| anyhow::anyhow!("no such item: {}", q.pkg))?;
        let cache = a
            .cfg
            .data
            .join("extract")
            .join(format!("{}.materials.json", digest(&format!("{}|{}", q.pkg, q.path))));
        let compute = || Ok(core::package_materials(&full, &q.path)?.to_string().into_bytes());
        match serde_json::from_slice::<Value>(&cached(&cache, compute)?) {
            Ok(v) => Ok(v),
            Err(_) => {
                let _ = std::fs::remove_file(&cache); // damaged cache file: compute it again
                Ok(serde_json::from_slice::<Value>(&cached(&cache, compute)?)?)
            }
        }
    })
    .await?;
    Ok(Json(v))
}

async fn preview(State(a): S, P(id): P<i64>) -> Result<Response, E> {
    let png: Vec<u8> =
        blocking(move || Ok(db(&a)?.query_row("select preview from files where id=?", [id], |r| r.get(0))?)).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "max-age=604800"),
        ],
        png,
    )
        .into_response())
}

#[derive(Deserialize)]
struct RenderQ {
    name: String,
    size: u64,
}

/// A card image the browser rendered from the asset's main model (the image is the body), kept in the index.
async fn asset_render(State(a): S, P(id): P<String>, Query(q): Query<RenderQ>, body: axum::body::Bytes) -> R {
    let thumb = blocking(move || core::save_render(&db(&a)?, &id, &q.name, q.size, &body)).await?;
    Ok(Json(json!({ "thumb": thumb })))
}

/// An image response, PNG or JPEG by its first bytes, kept by browsers for good (its URL changes with it).
fn image_response(b: Vec<u8>) -> Response {
    let kind = if b.starts_with(b"\x89PNG") {
        "image/png"
    } else {
        "image/jpeg"
    };
    (
        [
            (header::CONTENT_TYPE, kind),
            (header::CACHE_CONTROL, "private, max-age=31536000, immutable"),
        ],
        b,
    )
        .into_response()
}

async fn render(State(a): S, P(key): P<String>) -> Result<Response, E> {
    let img: Vec<u8> =
        blocking(move || Ok(db(&a)?.query_row("select img from renders where key=?", [key], |r| r.get(0))?)).await?;
    Ok(image_response(img))
}

/// The preview Blender keeps in a library .blend, as PNG, cached in data/thumbs like grid thumbnails.
async fn blend_thumb(State(a): S, P(rel): P<String>) -> Result<Response, E> {
    let png = blocking(move || {
        let full = under(&a.cfg.root, &rel).ok_or_else(|| anyhow::anyhow!("no such item: {rel}"))?;
        let m = std::fs::metadata(&full)?;
        anyhow::ensure!(m.is_file() && ext(&rel) == "blend", "not a .blend: {rel}");
        let key = digest(&format!("blend|{rel}|{}|{:?}", m.len(), m.modified()?));
        cached(&a.cfg.data.join("thumbs").join(key), || {
            core::blend_thumb(&full)?.ok_or_else(|| anyhow::anyhow!("{rel} has no preview"))
        })
    })
    .await?;
    Ok(image_response(png))
}

/// A grid-sized copy of a library image, made on first request and kept in data/thumbs (keyed by path, size and
/// time, so a changed image gets a new one). GIF, WebP and images it can't read are served as they are from /lib.
// ponytail: old copies stay in data/thumbs after an image changes; a cleanup pass if that folder ever matters
async fn thumb(State(a): S, P(rel): P<String>) -> Result<Response, E> {
    let r = rel.clone();
    let small = blocking(move || {
        let full = under(&a.cfg.root, &r).ok_or_else(|| anyhow::anyhow!("no such item: {r}"))?;
        let m = std::fs::metadata(&full)?;
        let e = ext(&r);
        anyhow::ensure!(m.is_file() && IMG_EXT.contains(&e.as_str()), "not an image: {r}");
        if !matches!(e.as_str(), "png" | "jpg" | "jpeg") {
            return Ok(None);
        }
        let key = digest(&format!("{r}|{}|{:?}", m.len(), m.modified()?));
        Ok(cached(&a.cfg.data.join("thumbs").join(key), || {
            core::thumb(&std::fs::read(&full)?)
        })
        .ok())
    })
    .await?;
    Ok(match small {
        Some(b) => image_response(b),
        None => axum::response::Redirect::temporary(&format!("/lib/{}", url_path(&rel))).into_response(),
    })
}

// ------------------------------------------------------------------ writes

/// Marks the job finished when dropped, so a panicking job can't leave Curator busy for good.
struct JobDone(Arc<App>);
impl Drop for JobDone {
    fn drop(&mut self) {
        *self.0.job.lock().unwrap_or_else(|e| e.into_inner()) = None;
        organize::JOB_RUNNING.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Run a job in the background unless another one is busy; rescans afterwards so the UI catches up. The job is
/// over when `f` returns: the rescan may wait behind another scan and shows its own progress.
fn start_job(
    a: &Arc<App>,
    name: &str,
    by: &str,
    f: impl FnOnce(&App) -> Result<()> + Send + 'static,
) -> Result<Json<Value>, E> {
    {
        let mut j = a.job.lock().unwrap();
        if let Some(cur) = j.as_ref() {
            return Err(anyhow::anyhow!("busy: {cur}").into());
        }
        *j = Some(name.to_string());
        organize::JOB_RUNNING.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let (a, by) = (a.clone(), by.to_string());
    tokio::task::spawn_blocking(move || {
        let done = JobDone(a.clone());
        let r = f(&a);
        drop(done);
        if let Err(e) = r.and_then(|_| scan(&a.cfg.root, &a.cfg.data, a.cfg.workers, &a.cfg.inbox, &by)) {
            eprintln!("{e}");
        }
    });
    Ok(Json(json!({"started": name})))
}

async fn rescan(State(a): S, Extension(me): Extension<User>) -> R {
    start_job(&a, "Scanning library", &me.name, |_| Ok(())) // start_job rescans after every job
}

async fn inbox_apply(State(a): S, Extension(me): Extension<User>) -> R {
    start_job(&a, "Filing inbox", &me.name.clone(), move |a| {
        if let Some(d) = &a.cfg.drop {
            organize::intake(d, &a.cfg.root.join(&a.cfg.inbox), a.cfg.settle);
        }
        organize::organize(
            &a.cfg.root,
            &a.cfg.data,
            &a.cfg.inbox,
            false,
            true,
            a.cfg.settle,
            &me.name,
        )
        .map(|_| ())
    })
}

#[derive(Deserialize)]
struct FileTo {
    path: String,
    category: String,
}

/// Move items (e.g. from Needs review) into categories, keeping their names. One job, one undoable run.
async fn file_to(State(a): S, Extension(me): Extension<User>, Json(items): Json<Vec<FileTo>>) -> R {
    let mut moves = Vec::new();
    for b in items {
        if !(in_dir(&b.path, organize::REVIEW) || in_dir(&b.path, &a.cfg.inbox)) {
            return Err(anyhow::anyhow!(
                "only items in Needs review or the inbox can be filed by hand: {}",
                b.path
            )
            .into());
        }
        let src = under(&a.cfg.root, &b.path).filter(|s| s.exists() && under(&a.cfg.root, &b.category).is_some());
        let Some(src) = src else {
            return Err(anyhow::anyhow!("no such item: {}", b.path).into());
        };
        let name = fname(&src);
        let name = if src.is_dir() {
            name
        } else {
            Path::new(&name)
                .file_stem()
                .map_or(name.clone(), |s| s.to_string_lossy().into_owned())
        };
        let dst = b
            .category
            .split('/')
            .map(organize::safe)
            .chain([organize::safe(&name)])
            .collect::<Vec<_>>()
            .join("/");
        // a single model takes the files named after it along
        let files = core::model_groups(
            &std::fs::read_dir(src.parent().unwrap_or(&a.cfg.root))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file())
                .collect::<Vec<_>>(),
        )
        .into_iter()
        .find(|g| g.contains(&src))
        .filter(|_| src.is_file())
        .map(|g| g.iter().map(|f| rel(f, &a.cfg.root)).collect::<Vec<_>>());
        let kind = match (&files, src.is_dir()) {
            (_, true) => "folder",
            (Some(_), _) => "model",
            _ => "package",
        };
        moves.push(Move {
            src: b.path,
            dst,
            kind: kind.into(),
            files: files.unwrap_or_default(),
            ..Default::default()
        });
    }
    start_job(&a, "Filing items", &me.name.clone(), move |a| {
        let keep = [a.cfg.root.join(&a.cfg.inbox), a.cfg.root.join(organize::REVIEW)];
        organize::apply(&a.cfg.root, &a.cfg.data, &moves, &keep, "manual", &me.name).map(|_| ())
    })
}

/// Dry run of the whole library, saved to plan.json for review before applying.
async fn plan_start(State(a): S, Extension(me): Extension<User>) -> R {
    start_job(&a, "Planning re-sort", &me.name.clone(), move |a| {
        let o = organize::organize(
            &a.cfg.root,
            &a.cfg.data,
            &a.cfg.inbox,
            true,
            false,
            a.cfg.settle,
            &me.name,
        )?;
        let plan = json!({"created": now_ms(), "moves": o.moves, "notes": o.notes});
        std::fs::write(a.cfg.data.join("plan.json"), plan.to_string())?;
        Ok(())
    })
}

async fn plan_apply(State(a): S, Extension(me): Extension<User>) -> R {
    start_job(&a, "Applying re-sort", &me.name.clone(), move |a| {
        let p = a.cfg.data.join("plan.json");
        let plan: Value = serde_json::from_str(&std::fs::read_to_string(&p)?)?;
        let moves: Vec<Move> = serde_json::from_value(plan["moves"].clone())?;
        let moves: Vec<Move> = moves.into_iter().filter(|m| a.cfg.root.join(&m.src).exists()).collect(); // plan may be stale
        organize::apply(
            &a.cfg.root,
            &a.cfg.data,
            &moves,
            &[a.cfg.root.join(&a.cfg.inbox)],
            "all",
            &me.name,
        )?;
        std::fs::remove_file(p)?;
        Ok(())
    })
}

async fn plan_discard(State(a): S) -> R {
    let _ = std::fs::remove_file(a.cfg.data.join("plan.json"));
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct UndoB {
    run: String,
}

async fn undo(State(a): S, Extension(me): Extension<User>, Json(b): Json<UndoB>) -> R {
    start_job(&a, "Undoing", &me.name.clone(), move |a| {
        organize::undo(&a.cfg.root, &a.cfg.data, Some(&b.run), &me.name)
    })
}

// ------------------------------------------------------------------ settings and store re-checks

/// Admin settings: automatic inbox filing, the settle time, the folder map (data/folders.json) and Asset Store
/// lookup counts ("unanswered": products the store never answered for; a scan retries them).
async fn settings_get(State(a): S) -> R {
    let v = blocking(move || {
        let db = db(&a)?;
        let folders: Value = std::fs::read_to_string(a.cfg.data.join("folders.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(json!({}));
        let ids = organize::store_ids(&db)?;
        let unanswered = ids
            .iter()
            .filter(|i| {
                db.query_row("select 1 from store_cats where id=?", [i], |_| Ok(()))
                    .is_err()
            })
            .count();
        Ok(json!({
            "auto_file": organize::auto_file(&db, a.cfg.watch), "settle": a.cfg.settle, "folders": folders,
            "inbox": a.cfg.inbox,
            "drop": a.cfg.drop.as_ref().map(|d| d.display().to_string().trim_start_matches(r"\\?\").to_string()),
            "replace_covers": organize::replace_covers(&db),
            "offline": organize::OFFLINE.load(std::sync::atomic::Ordering::Relaxed),
            "store": {"products": ids.len(), "unanswered": unanswered},
        }))
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct SettingsB {
    auto_file: Option<bool>,
    replace_covers: Option<bool>,
    folders: Option<BTreeMap<String, Option<String>>>,
}

async fn settings_save(State(a): S, Json(b): Json<SettingsB>) -> R {
    blocking(move || {
        if let Some(on) = b.auto_file {
            set_state(&db(&a)?, "auto_file", on as u8)?;
        }
        if let Some(on) = b.replace_covers {
            set_state(&db(&a)?, "replace_covers", on as u8)?;
        }
        if let Some(map) = b.folders {
            // old folder -> category ("A/B") or null (leave it where it is); both stay inside the library
            for (k, v) in &map {
                if under(&a.cfg.root, k).is_none() || v.as_deref().is_some_and(|c| under(&a.cfg.root, c).is_none()) {
                    anyhow::bail!("folder map entries are paths inside the library, like \"Old/Props\": {k}");
                }
            }
            std::fs::write(a.cfg.data.join("folders.json"), serde_json::to_string_pretty(&map)?)?;
        }
        Ok(())
    })
    .await?;
    Ok(Json(json!({"ok": true})))
}

/// Re-read one asset from disk (a package swapped by hand), then look its products up on the store again now (a
/// few seconds), and return the updated asset.
async fn asset_recheck(State(a): S, Extension(me): Extension<User>, P(id): P<String>) -> R {
    let v = blocking(move || {
        let db = db(&a)?;
        let j: String = db.query_row("select json from assets where id=?", [&id], |r| r.get(0))?;
        let asset: core::Asset = serde_json::from_str(&j)?;
        under(&a.cfg.root, &asset.path).ok_or_else(|| anyhow::anyhow!("bad path"))?;
        let (root, data, inbox) = (&a.cfg.root, &a.cfg.data, &a.cfg.inbox);
        core::rescan_asset(root, data, inbox, &asset.path, || {
            organize::rename_packages(root, data, inbox, &asset, &me.name)
        })?;
        let j: String = db.query_row("select json from assets where id=?", [&id], |r| r.get(0))?;
        let asset: core::Asset = serde_json::from_str(&j)?;
        let ids: Vec<String> = asset
            .packages
            .iter()
            .filter_map(|p| organize::store_id(p.store.as_ref()?))
            .collect();
        if ids.is_empty() {
            anyhow::bail!("this asset isn't from the Asset Store");
        }
        organize::recheck_store(&db, &ids)?;
        let j: String = db.query_row("select json from assets where id=?", [&id], |r| r.get(0))?;
        Ok(serde_json::from_str::<Value>(&j)?)
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct DeletePkgB {
    path: String,
}

/// Delete an older package of an asset from the library for good, then re-read the asset.
async fn asset_delete_package(
    State(a): S,
    Extension(me): Extension<User>,
    P(id): P<String>,
    Json(b): Json<DeletePkgB>,
) -> R {
    blocking(move || {
        let db = db(&a)?;
        let j: String = db.query_row("select json from assets where id=?", [&id], |r| r.get(0))?;
        let asset: core::Asset = serde_json::from_str(&j)?;
        let full = under(&a.cfg.root, &b.path).ok_or_else(|| anyhow::anyhow!("bad path"))?;
        organize::delete_package(&a.cfg.root, &a.cfg.data, &a.cfg.inbox, &asset, &b.path, &full, &me.name)
    })
    .await?;
    Ok(Json(json!({"ok": true})))
}

/// Older versions of products the library also holds newer (Settings preview). Reads only.
async fn older_list(State(a): S) -> R {
    Ok(Json(json!(
        blocking(move || Ok(organize::older_versions(&db(&a)?, &a.cfg.inbox))).await?
    )))
}

#[derive(Deserialize)]
struct OlderB {
    paths: Vec<String>,
}

/// Delete the older versions the preview listed, for good, as a job; the rescan after it updates the index.
async fn older_delete(State(a): S, Extension(me): Extension<User>, Json(b): Json<OlderB>) -> R {
    start_job(&a, "Deleting older versions", &me.name.clone(), move |a| {
        let n = organize::delete_older(&a.cfg.root, &a.cfg.data, &a.cfg.inbox, &b.paths, &me.name)?;
        println!("deleted {n} older versions");
        Ok(())
    })
}

/// Delete the duplicates the Duplicates view listed that have an identical copy in the library, as a job.
async fn duplicates_delete(State(a): S, Extension(me): Extension<User>, Json(b): Json<OlderB>) -> R {
    start_job(&a, "Deleting duplicates", &me.name.clone(), move |a| {
        let n = organize::delete_duplicates(&a.cfg.root, &a.cfg.data, &a.cfg.inbox, &b.paths, &me.name)?;
        println!("deleted {n} duplicates");
        Ok(())
    })
}

/// Look every product up again, ignoring the weekly cache: marks them all stale, and the job's rescan re-reads
/// them (one request per second, with progress).
async fn store_recheck_all(State(a): S, Extension(me): Extension<User>) -> R {
    if organize::OFFLINE.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(anyhow::anyhow!("Curator is running with --offline, so it can't reach the Asset Store").into());
    }
    start_job(&a, "Re-checking the Asset Store", &me.name.clone(), |a| {
        db(a)?.execute("update store_cats set checked=0", [])?;
        Ok(())
    })
}

/// Which folders a scan would give the store cover, and which Info images that would delete. Reads only.
async fn covers_preview(State(a): S) -> R {
    Ok(Json(json!(blocking(move || organize::cover_preview(&db(&a)?)).await?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_things_are_404() {
        let status = |e: anyhow::Error| E(e).into_response().status();
        assert_eq!(
            status(rusqlite::Error::QueryReturnedNoRows.into()),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            status(std::io::Error::from(std::io::ErrorKind::NotFound).into()),
            StatusCode::NOT_FOUND
        );
        assert_eq!(status(anyhow::anyhow!("busy")), StatusCode::INTERNAL_SERVER_ERROR);
    }
}
