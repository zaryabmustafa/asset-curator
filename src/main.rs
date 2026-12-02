use clap::{Parser, Subcommand};
use curator::{core, organize, server};
use std::path::PathBuf;

/// Curator: a self-hosted library manager for Unity assets.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Your asset library folder
    #[arg(long, env = "CURATOR_ROOT", global = true)]
    root: Option<PathBuf>,
    /// Where the index, moves.log and folders.json live
    #[arg(long, env = "CURATOR_DATA", default_value = "curator-data", global = true)]
    data: PathBuf,
    /// The inbox: a folder inside the library that Curator previews and files from, e.g. _Unsorted or Unsorted
    #[arg(long, env = "CURATOR_INBOX", default_value = "_Unsorted", global = true)]
    inbox: String,
    /// Optional drop folder outside the library (its own mount); settled items move into the inbox
    #[arg(long, env = "CURATOR_DROP", global = true)]
    drop: Option<PathBuf>,
    /// Leave items changed in the last N seconds alone (still being copied)
    #[arg(long, default_value_t = 600.0, global = true)]
    settle: f64,
    /// Packages read in parallel; keep near the number of disks
    #[arg(long, env = "CURATOR_WORKERS", default_value_t = 4, global = true)]
    workers: usize,
    /// Never contact the Asset Store (no category lookups or covers beyond what's cached)
    #[arg(long, env = "CURATOR_OFFLINE", global = true)]
    offline: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Index the library (incremental)
    Scan,
    /// Web UI and API; --watch also keeps the inbox sorted and the index fresh
    Serve {
        #[arg(long, env = "CURATOR_HOST", default_value = "127.0.0.1")]
        host: String,
        #[arg(long, env = "CURATOR_PORT", default_value_t = 8777)]
        port: u16,
        /// Path shown and copied in the UI, e.g. "U:" if your team maps the share
        #[arg(long, env = "CURATOR_DISPLAY_ROOT")]
        display_root: Option<String>,
        /// Admin account name (created/updated on every start)
        #[arg(long, env = "CURATOR_ADMIN_USER", default_value = "admin")]
        admin_user: String,
        /// Admin's display name in the UI, e.g. "Zaryab Mustafa" (sign-in still uses CURATOR_ADMIN_USER)
        #[arg(long, env = "CURATOR_ADMIN_NAME")]
        admin_name: Option<String>,
        /// Admin password. Without it there is no sign-in, and Curator only serves this machine.
        #[arg(long, env = "CURATOR_ADMIN_PASSWORD", hide_env_values = true)]
        admin_password: Option<String>,
        /// File the inbox automatically; once an admin sets this in Settings, the saved setting wins
        #[arg(long)]
        watch: bool,
        /// watch: seconds between inbox checks
        #[arg(long, default_value_t = 60)]
        every: u64,
    },
    /// Sort the inbox (or everything with --all) into Asset Store categories. Dry run unless --apply.
    Organize {
        #[arg(long)]
        all: bool,
        #[arg(long)]
        apply: bool,
    },
    /// Reverse an organize run (default: the last one)
    Undo {
        #[arg(long)]
        run: Option<String>,
    },
    /// Sort the inbox every --every seconds and re-index after moves and daily
    Watch {
        #[arg(long, default_value_t = 60)]
        every: u64,
    },
    /// Exit 0 if `serve` on this machine answers (for a container HEALTHCHECK)
    Health {
        #[arg(long, env = "CURATOR_HOST", default_value = "127.0.0.1")]
        host: String,
        #[arg(long, env = "CURATOR_PORT", default_value_t = 8777)]
        port: u16,
    },
}

fn main() -> anyhow::Result<()> {
    let mut c = Cli::parse();
    if let Cmd::Health { host, port } = &c.cmd {
        return server::health(host, *port); // before the library checks: it only asks the server
    }
    organize::OFFLINE.store(c.offline, std::sync::atomic::Ordering::Relaxed);
    let root = c
        .root
        .ok_or_else(|| anyhow::anyhow!("--root (or CURATOR_ROOT) is required"))?;
    let shown_root = root.to_string_lossy().into_owned(); // as typed: canonical Windows paths carry a verbatim prefix
    let root = std::fs::canonicalize(&root)?;
    core::check_data_dir(&root, &c.data)?;
    let inbox = core::inbox_name(&root, &c.inbox)?;
    if curator::server::under(&root, &inbox).is_none() {
        anyhow::bail!("CURATOR_INBOX (--inbox) must be a folder inside the library, not a link out of it");
    }
    if inbox != c.inbox {
        println!("inbox: using the folder {inbox:?} for CURATOR_INBOX={:?}", c.inbox);
    } else {
        println!("inbox: {inbox}");
    }
    c.inbox = inbox;
    let drop = c
        .drop
        .as_deref()
        .map(|d| core::check_drop_dir(&root, &c.data, d))
        .transpose()?;
    match c.cmd {
        Cmd::Scan => core::scan(&root, &c.data, c.workers, &c.inbox, "command line")?,
        Cmd::Organize { all, apply } => {
            let o = organize::organize(&root, &c.data, &c.inbox, all, apply, c.settle, "cli")?;
            for n in &o.notes {
                println!("  note {}: {}", n.path, n.why);
            }
            if !apply {
                for m in &o.moves {
                    println!("  {}  ->  {}", m.src, m.dst);
                }
                println!(
                    "dry run: {} to move, {} notes. Add --apply to do it.",
                    o.moves.len(),
                    o.notes.len()
                );
            }
        }
        Cmd::Undo { run } => {
            organize::undo(&root, &c.data, run.as_deref(), "cli")?;
        }
        Cmd::Health { .. } => unreachable!("handled above"),
        Cmd::Watch { every } => organize::watch(
            &root,
            &c.data,
            c.workers,
            &c.inbox,
            drop.as_deref(),
            every,
            c.settle,
            true,
        ),
        Cmd::Serve {
            host,
            port,
            display_root,
            admin_user,
            admin_name,
            admin_password,
            watch,
            every,
        } => {
            let local = host == "127.0.0.1" || host == "localhost" || host == "::1";
            if admin_password.is_none() && !local {
                anyhow::bail!("set CURATOR_ADMIN_PASSWORD (or --admin-password) before serving on {host}: without it anyone on the network could move your files");
            }
            if admin_password
                .as_deref()
                .is_some_and(curator::auth::is_placeholder_password)
            {
                anyhow::bail!("CURATOR_ADMIN_PASSWORD is still an example password: set a real CURATOR_ADMIN_PASSWORD before starting Curator");
            }
            if admin_password
                .as_ref()
                .is_some_and(|p| p.chars().count() < curator::auth::MIN_PASSWORD)
            {
                anyhow::bail!(
                    "CURATOR_ADMIN_PASSWORD needs at least {} characters",
                    curator::auth::MIN_PASSWORD
                );
            }
            // always keep the index fresh; --watch also files the inbox by itself
            let (r, d, i, w, s, dr) = (
                root.clone(),
                c.data.clone(),
                c.inbox.clone(),
                c.workers,
                c.settle,
                drop.clone(),
            );
            std::thread::spawn(move || organize::watch(&r, &d, w, &i, dr.as_deref(), every, s, watch));
            let display = display_root.unwrap_or(shown_root);
            let admin = admin_password.map(|p| (admin_user, p));
            server::run(
                server::Config {
                    root,
                    data: c.data,
                    inbox: c.inbox,
                    drop,
                    display_root: display,
                    admin,
                    admin_name,
                    watch,
                    settle: c.settle,
                    workers: c.workers,
                },
                &host,
                port,
            )?;
        }
    }
    Ok(())
}
