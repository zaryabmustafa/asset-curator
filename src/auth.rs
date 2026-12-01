//! Accounts, sessions and roles. The admin account comes from the environment; the admin creates the rest.
use crate::core::{digest, now_ms};
use anyhow::{anyhow, bail, Result};
use argon2::password_hash::rand_core::{OsRng, RngCore};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};

/// Viewer browses and downloads; Editor also files the inbox and Needs review; Admin also re-sorts, undoes,
/// rescans and manages users.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Viewer,
    Editor,
    Admin,
}

impl Role {
    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "viewer" => Some(Role::Viewer),
            "editor" => Some(Role::Editor),
            "admin" => Some(Role::Admin),
            _ => None,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Role::Viewer => "viewer",
            Role::Editor => "editor",
            Role::Admin => "admin",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct User {
    pub name: String,
    pub role: Role,
}

const SESSION_MS: f64 = 30.0 * 86_400_000.0;
pub const MIN_PASSWORD: usize = 8;

/// Example passwords (docs, compose files, the usual guesses): Curator won't start with one as the admin's.
pub fn is_placeholder_password(p: &str) -> bool {
    const LIST: &[&str] = &[
        "change-me-please",
        "changeme",
        "change-me",
        "password",
        "password1",
        "admin",
        "administrator",
        "12345678",
        "123456789",
        "qwerty123",
        "letmein123",
        "curator",
        "curator123",
    ];
    LIST.iter().any(|x| x.eq_ignore_ascii_case(p.trim()))
}

/// sessions.token holds digest(token): a copy of the database can't be used to sign in.
pub fn schema(db: &Connection) -> Result<()> {
    db.execute_batch(
        "create table if not exists users(name text primary key collate nocase, hash text not null, role text not null,
            created real, env int not null default 0);
        create table if not exists sessions(token text primary key, name text not null collate nocase, expires real);",
    )?;
    Ok(())
}

fn hash(password: &str) -> Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Ok(Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow!("{e}"))?
        .to_string())
}

fn verify(password: &str, stored: &str) -> bool {
    PasswordHash::new(stored).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
}

/// The environment's admin is rewritten on every start, so its password is whatever the environment says.
/// The environment is the only source of that account: a previous one (CURATOR_ADMIN_USER renamed) is removed.
pub fn ensure_admin(db: &Connection, name: &str, password: &str) -> Result<()> {
    check_name(name)?;
    db.execute(
        "delete from sessions where name in (select name from users where env=1 and name<>?1)",
        [name],
    )?;
    db.execute("delete from users where env=1 and name<>?1", [name])?;
    let stored: Option<String> = db
        .query_row("select hash from users where name=?", [name], |r| r.get(0))
        .optional()?;
    if stored.is_some_and(|h| !verify(password, &h)) {
        db.execute("delete from sessions where name=?", [name])?; // a new password signs the admin out everywhere
    }
    db.execute(
        "insert into users(name,hash,role,created,env) values(?1,?2,'admin',?3,1)
         on conflict(name) do update set hash=?2, role='admin', env=1",
        params![name, hash(password)?, now_ms() as f64],
    )?;
    Ok(())
}

/// A new session token for a correct name and password.
pub fn login(db: &Connection, name: &str, password: &str) -> Result<Option<(String, User)>> {
    let row: Option<(String, String, String)> = db
        .query_row("select name,hash,role from users where name=?", [name], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let Some((name, stored, role)) = row else {
        let _ = hash(password); // same work as a real check, so timing doesn't reveal which names exist
        return Ok(None);
    };
    if !verify(password, &stored) {
        return Ok(None);
    }
    let mut b = [0u8; 32];
    OsRng.fill_bytes(&mut b);
    let token: String = b.iter().map(|x| format!("{x:02x}")).collect();
    let now = now_ms() as f64;
    db.execute("delete from sessions where expires < ?", [now])?;
    db.execute(
        "insert into sessions values(?,?,?)",
        params![digest(&token), name, now + SESSION_MS],
    )?;
    Ok(Some((
        token,
        User {
            name,
            role: Role::parse(&role).unwrap_or(Role::Viewer),
        },
    )))
}

/// The signed-in user for a session token. Roles are read live, so changes apply immediately.
pub fn session(db: &Connection, token: &str) -> Option<User> {
    db.query_row(
        "select u.name,u.role from sessions s join users u on u.name=s.name where s.token=? and s.expires>?",
        params![digest(token), now_ms() as f64],
        |r| {
            Ok(User {
                name: r.get(0)?,
                role: Role::parse(&r.get::<_, String>(1)?).unwrap_or(Role::Viewer),
            })
        },
    )
    .ok()
}

pub fn logout(db: &Connection, token: &str) -> Result<()> {
    db.execute("delete from sessions where token=?", [digest(token)])?;
    Ok(())
}

pub fn list(db: &Connection) -> Result<Vec<Value>> {
    let mut st = db.prepare("select name,role,created,env from users order by env desc, name")?;
    let rows = st.query_map([], |r| {
        Ok(json!({"name": r.get::<_, String>(0)?, "role": r.get::<_, String>(1)?, "created": r.get::<_, f64>(2)?, "env": r.get::<_, i64>(3)? == 1}))
    })?;
    Ok(rows.flatten().collect())
}

fn check_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 64 || !name.chars().all(|c| c.is_alphanumeric() || "._-".contains(c)) {
        bail!("user names use letters, digits, dots, dashes or underscores (up to 64)");
    }
    Ok(())
}

fn is_env(db: &Connection, name: &str) -> bool {
    db.query_row("select env from users where name=?", [name], |r| r.get::<_, i64>(0))
        .is_ok_and(|e| e == 1)
}

/// Create a user, or change an existing one's role and/or password. The environment's admin is managed there.
pub fn upsert(db: &Connection, name: &str, password: Option<&str>, role: Role) -> Result<()> {
    check_name(name)?;
    if is_env(db, name) {
        bail!("{name} comes from the environment (CURATOR_ADMIN_USER); change it there");
    }
    if let Some(p) = password {
        if p.chars().count() < MIN_PASSWORD {
            bail!("passwords need at least {MIN_PASSWORD} characters");
        }
        db.execute(
            "insert into users(name,hash,role,created) values(?1,?2,?3,?4) on conflict(name) do update set hash=?2, role=?3",
            params![name, hash(p)?, role.as_str(), now_ms() as f64],
        )?;
        db.execute("delete from sessions where name=?", [name])?; // a reset password signs the user out everywhere
    } else if db.execute("update users set role=? where name=?", params![role.as_str(), name])? == 0 {
        bail!("a new user needs a password");
    }
    Ok(())
}

pub fn delete(db: &Connection, name: &str) -> Result<()> {
    if is_env(db, name) {
        bail!("{name} comes from the environment and can't be deleted here");
    }
    db.execute("delete from sessions where name=?", [name])?;
    db.execute("delete from users where name=?", [name])?;
    Ok(())
}

/// `keep`: the session asking; the user's other sessions are signed out.
pub fn change_password(db: &Connection, name: &str, old: &str, new: &str, keep: &str) -> Result<()> {
    if is_env(db, name) {
        bail!("this account's password comes from the environment (CURATOR_ADMIN_PASSWORD)");
    }
    let stored: String = db.query_row("select hash from users where name=?", [name], |r| r.get(0))?;
    if !verify(old, &stored) {
        bail!("the current password is wrong");
    }
    if new.chars().count() < MIN_PASSWORD {
        bail!("passwords need at least {MIN_PASSWORD} characters");
    }
    db.execute("update users set hash=? where name=?", params![hash(new)?, name])?;
    db.execute(
        "delete from sessions where name=? and token<>?",
        params![name, digest(keep)],
    )?;
    Ok(())
}
