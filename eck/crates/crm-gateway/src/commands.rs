//! The local commands of `eck-crm` (WP-065b): `user set-password`, `user list`, `key issue`, `key revoke`,
//! `session revoke-all`. Each works on a store directory and never over the network; none creates a store
//! (`StandaloneStore::open_existing`), and none can run while a gateway holds the store open (the
//! embedded engine owns its directory).
//!
//! **A password enters the store only here**, read from standard input - never from an argument, never
//! from an environment variable, never from a file. Read without echo when standard input is a terminal
//! (and asked twice); otherwise the first line of what is piped in, minus its line end. The text lives in
//! a buffer that is zeroed when dropped, becomes a [`crm_auth::Password`] (also zeroed when dropped), and
//! is hashed with Argon2id by `crm_auth::set_password`; the store receives the hash. No command prints a
//! password or a hash: `user list` shows e-mails and whether a password is set, `key issue` prints the
//! secret of the new key once (that is its job) and nothing of any other secret.

use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use crm_auth::{
    issue_api_key, revoke_api_key, set_password, Argon2Hasher, Password, RngCoreAdapter, RoleId,
    Timestamp,
};
use crm_store::{AuthStore, Options, StandaloneStore};
use rand_core::OsRng;
use zeroize::Zeroizing;

/// The usage text of the local commands.
pub const USAGE: &str = "usage: eck-crm user set-password --store <dir> --email <email>     (the password is read from standard input)
       eck-crm user list --store <dir>
       eck-crm key issue --store <dir> --name <name> --role <role id> [--expires-days <n>]   (prints the secret once)
       eck-crm key revoke --store <dir> --id <key id>
       eck-crm key list --store <dir>
       eck-crm session revoke-all --store <dir> --email <email>
       eck-crm surface     (prints what the gateway answers, field by field, as JSON; needs no store)
 Each of the others works on a store directory that already exists and is not open in a running gateway.";

/// Whether `args` (the arguments after the program name) name a local command.
pub fn is_command(args: &[String]) -> bool {
    matches!(
        args.first().map(String::as_str),
        Some("user" | "key" | "session" | "surface")
    )
}

/// The options of a command: `--name value` pairs after the two words.
struct Opts {
    store: PathBuf,
    values: Vec<(String, String)>,
}

impl Opts {
    fn parse(args: &[String]) -> Result<Opts> {
        let mut store = None;
        let mut values = Vec::new();
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            let name = arg
                .strip_prefix("--")
                .ok_or_else(|| anyhow!("unexpected argument `{arg}`"))?;
            let value = iter
                .next()
                .ok_or_else(|| anyhow!("--{name} needs a value"))?;
            if name == "store" {
                store = Some(PathBuf::from(value));
            } else {
                values.push((name.to_owned(), value.clone()));
            }
        }
        Ok(Opts {
            store: store.ok_or_else(|| anyhow!("--store <dir> is required"))?,
            values,
        })
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    fn need(&self, name: &str) -> Result<&str> {
        self.get(name)
            .ok_or_else(|| anyhow!("--{name} is required"))
    }

    /// Refuses an option the command does not know.
    fn only(&self, allowed: &[&str]) -> Result<()> {
        match self
            .values
            .iter()
            .find(|(n, _)| !allowed.contains(&n.as_str()))
        {
            Some((n, _)) => bail!("unknown option --{n}"),
            None => Ok(()),
        }
    }
}

fn now() -> Timestamp {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    Timestamp(i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
}

async fn open(path: &Path) -> Result<StandaloneStore> {
    StandaloneStore::open_existing(
        path,
        Options {
            query_timeout: Duration::from_secs(30),
        },
    )
    .await
    .with_context(|| {
        format!(
            "cannot open the store at {} (it must exist, and no running gateway may hold it)",
            path.display()
        )
    })
}

/// Reads a password: without echo (and twice) from a terminal, otherwise the first line of `input`
/// without its line end. The buffer is zeroed when dropped.
fn read_password(input: &mut (dyn BufRead + Send), terminal: bool) -> Result<Zeroizing<String>> {
    if terminal {
        let first = Zeroizing::new(
            rpassword::prompt_password("password: ").context("reading the password")?,
        );
        let again = Zeroizing::new(
            rpassword::prompt_password("password again: ").context("reading the password")?,
        );
        if *first != *again {
            bail!("the two entries differ; nothing was changed");
        }
        return Ok(first);
    }
    let mut line = Zeroizing::new(String::new());
    let read = input
        .read_line(&mut line)
        .context("reading the password from standard input")?;
    if read == 0 {
        bail!("standard input is empty: the password is read from it");
    }
    while line.ends_with('\n') || line.ends_with('\r') {
        line.pop();
    }
    Ok(line)
}

/// Runs a local command. `input` is standard input and `out` standard output; `terminal` says whether
/// standard input is a terminal (the password is then read without echo).
pub async fn run_with(
    args: &[String],
    input: &mut (dyn BufRead + Send),
    terminal: bool,
    out: &mut (dyn Write + Send),
) -> Result<()> {
    if args.first().is_some_and(|a| a == "surface") {
        if args.len() > 1 {
            bail!("{USAGE}");
        }
        let text = serde_json::to_string_pretty(&crate::surface::listing()?)?;
        writeln!(out, "{text}")?;
        return Ok(());
    }
    let (Some(group), Some(verb)) = (args.first(), args.get(1)) else {
        bail!("{USAGE}");
    };
    let opts = Opts::parse(&args[2..])?;
    match (group.as_str(), verb.as_str()) {
        ("user", "set-password") => {
            opts.only(&["email"])?;
            let email = opts.need("email")?;
            // the store is opened first: no password is read for a store that cannot take it
            let store = open(&opts.store).await?;
            let user = store
                .user_by_email(email)
                .await?
                .ok_or_else(|| anyhow!("no user with the e-mail {email}"))?;
            let text = read_password(input, terminal)?;
            let password =
                Password::new(&text).map_err(|e| anyhow!("the password is not taken: {e}"))?;
            drop(text);
            // the hash is computed here, by the crate; the store is handed the hash
            let change = set_password(
                &Argon2Hasher::new(),
                &mut RngCoreAdapter(OsRng),
                &user,
                &password,
                now(),
            )
            .map_err(|e| anyhow!("the password could not be hashed: {e}"))?;
            drop(password);
            if !store.set_password(&change).await? {
                bail!("no user with the e-mail {email}");
            }
            // a store that holds a seed record notes the step; one that holds none stays without
            crm_store::seed::note_step(
                &store,
                crm_store::seed::STEP_SET_PASSWORD,
                &crm_exec::instant_now(),
            )
            .await
            .map_err(|e| anyhow!("the seed record was not updated: {e}"))?;
            writeln!(out, "password set for {}", user.email)?;
        }
        ("user", "list") => {
            opts.only(&[])?;
            let store = open(&opts.store).await?;
            for user in store.list_users().await? {
                writeln!(
                    out,
                    "{}\tpassword: {}\t{}\t{}",
                    user.email,
                    if user.password_hash.is_some() {
                        "set"
                    } else {
                        "not set"
                    },
                    if user.deleted_at.is_some() {
                        "deleted"
                    } else {
                        "live"
                    },
                    user.id.as_str()
                )?;
            }
        }
        ("key", "issue") => {
            opts.only(&["name", "role", "expires-days"])?;
            let name = opts.need("name")?;
            let role =
                RoleId::new(opts.need("role")?).map_err(|_| anyhow!("--role is not a role id"))?;
            let expires_days: Option<i64> = opts
                .get("expires-days")
                .map(|d| d.parse::<i64>().ok().filter(|d| *d > 0))
                .map(|d| d.ok_or_else(|| anyhow!("--expires-days is a whole number above zero")))
                .transpose()?;
            let store = open(&opts.store).await?;
            let mark = store.read_identity_mark().await?.ok_or_else(|| {
                anyhow!("the store holds no identity (crm-import --identity): a key belongs to its workspace")
            })?;
            let at = now();
            let expires =
                expires_days.map(|d| Timestamp(at.0.saturating_add(d.saturating_mul(86_400_000))));
            let issued = issue_api_key(
                &mut RngCoreAdapter(OsRng),
                mark.workspace.clone(),
                role,
                name,
                expires,
                at,
            )
            .map_err(|e| anyhow!("the key is not issued: {e}"))?;
            store.insert_api_key(&issued.stored).await?;
            writeln!(out, "id {}", issued.stored.id.as_str())?;
            writeln!(out, "secret {}", issued.shown.expose())?;
        }
        ("key", "revoke") => {
            opts.only(&["id"])?;
            let id = crm_auth::ApiKeyId::new(opts.need("id")?)
                .map_err(|_| anyhow!("--id is not a key id"))?;
            let store = open(&opts.store).await?;
            let key = store
                .api_key_by_id(&id)
                .await?
                .ok_or_else(|| anyhow!("no key with that id"))?;
            if store.revoke_api_key(&revoke_api_key(&key, now())).await? {
                writeln!(out, "revoked {}", id.as_str())?;
            } else {
                writeln!(out, "already revoked {}", id.as_str())?;
            }
        }
        ("key", "list") => {
            opts.only(&[])?;
            let store = open(&opts.store).await?;
            for key in store.list_api_keys().await? {
                writeln!(
                    out,
                    "{}\t{}\trole {}\t{}",
                    key.id.as_str(),
                    key.name,
                    key.role_id.as_str(),
                    if key.revoked_at.is_some() {
                        "revoked"
                    } else {
                        "live"
                    }
                )?;
            }
        }
        ("session", "revoke-all") => {
            opts.only(&["email"])?;
            let email = opts.need("email")?;
            let store = open(&opts.store).await?;
            let user = store
                .user_by_email(email)
                .await?
                .ok_or_else(|| anyhow!("no user with the e-mail {email}"))?;
            let revoked = store.revoke_user_sessions(&user.id, now()).await?;
            writeln!(out, "revoked {revoked} sessions of {}", user.email)?;
        }
        _ => bail!("{USAGE}"),
    }
    Ok(())
}

/// Runs a local command on the process's standard input and output.
pub async fn run(args: &[String]) -> Result<()> {
    let terminal = std::io::stdin().is_terminal();
    let mut input = std::io::BufReader::new(std::io::stdin());
    let mut out = std::io::stdout();
    run_with(args, &mut input, terminal, &mut out).await
}
