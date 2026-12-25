//! `crm-import`: copies one workspace of a running Twenty - object and field
//! definitions and every record - into a `crm-store` on disk, using only
//! Twenty's public API and an API key (WP-041).
//!
//! The pieces: [`api`] (HTTP, pacing, retries), [`fetch`] (definitions and
//! pages of records), [`selection`] (what to ask for), [`import`] (canonicalize
//! and write), [`verify`] (compare what the store holds with what the API
//! shows).

pub mod api;
pub mod check;
pub mod empty_text;
pub mod fetch;
pub mod fill;
pub mod hidden;
pub mod identity;
pub mod import;
pub mod mark;
pub mod seed;
pub mod selection;
pub mod state;
pub mod verify;

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;

use crm_core::metadata::{workspace_from_api_json, ObjectMetadata, WorkspaceMetadata};
use crm_store::Store;

use crate::api::TwentyApi;
use crate::import::{import_object, ImportContext, ObjectReport, Outcome, Rejects};
use crate::verify::{verify_object, Findings, ObjectVerify};

/// The command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub from: String,
    /// Required except for `--mark-only`, which never calls the API.
    pub key_file: Option<PathBuf>,
    pub to: PathBuf,
    pub objects: Option<Vec<String>>,
    pub page: usize,
    pub rate: usize,
    pub verify: bool,
    /// Compute the import mark of a store that was imported before there was
    /// one, by counting; calls no API (WP-050).
    pub mark_only: bool,
    /// How many differences `--verify` prints.
    pub limit: usize,
    /// The file that names the objects whose records depend on who asks
    /// (`eck/contract/<release>/viewer-scope.json`; `@release` names the file of the release): the mark
    /// carries them (WP-052). Works with `--mark-only` too.
    pub viewer_scoped: Option<PathBuf>,
    /// `--state`: also import the workspace state (WP-062); with `--verify`, verify it too.
    pub state: bool,
    /// `--state-only`: only the workspace state, no records, no definitions.
    pub state_only: bool,
    /// `--locales`: the languages besides English in which the state is imported: `all` (the default), `none`, or a list.
    pub locales: Locales,
    /// `--identity`: only the identity (WP-065b): the users, memberships and roles a key can read, into
    /// the store's identity tables, with no password; with `--verify`, compare them with the reference.
    pub identity: bool,
    /// The `eck` directory of a checkout: the schema snapshot, the full-selection queries and the data
    /// file of the state import are read from it. Default `eck`.
    pub eck: PathBuf,
    /// The release whose `contract/<release>/` and `corpus/<release>/` directories the state import reads
    /// (`--release`); when absent, the one `<eck>/REFERENCE_VERSION` names.
    pub release: Option<String>,
    /// `--seed-label` and `--seed-dump-sha256`: what the operator says about the seed, written into the seed record
    /// (`crm_store::seed`); absent = unknown.
    pub seed: crate::seed::SeedOptions,
    /// `--record-seed`: write the seed record of a store imported before there was one, after the fact, if the
    /// store proves that only an import ever wrote to it; calls no API.
    pub record_seed: bool,
    /// `--check-definitions`: compare the `definitions.json` beside the store with the definitions its state holds
    /// (WP-087); calls no API.
    pub check_definitions: bool,
    /// `--fill-definitions`: a state of format 4 or 5 filled from the `definitions.json` beside the store.
    pub fill_definitions: bool,
}

/// The languages of a state import besides the one it is stored in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Locales {
    All,
    These(Vec<String>),
}

impl Locales {
    /// The locales to ask for, of those the reference knows.
    pub fn of(&self, known: &[String], own: &str) -> Result<Vec<String>> {
        match self {
            Locales::All => Ok(known.iter().filter(|l| *l != own).cloned().collect()),
            Locales::These(list) => {
                for l in list {
                    if l == own || !known.contains(l) {
                        bail!(
                            "--locales {l}: not one of {}",
                            known
                                .iter()
                                .filter(|k| *k != own)
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                    }
                }
                Ok(list.clone())
            }
        }
    }
}

impl Config {
    /// The release the state import is made from.
    pub fn release(&self) -> Result<String> {
        match &self.release {
            Some(release) => Ok(release.clone()),
            None => read_release(&self.eck),
        }
    }

    /// The viewer-scope file, `@release` resolved to the release's own.
    pub fn viewer_scoped_file(&self) -> Result<Option<PathBuf>> {
        match &self.viewer_scoped {
            Some(path) if path.as_os_str() == "@release" => Ok(Some(
                self.eck
                    .join("contract")
                    .join(self.release()?)
                    .join("viewer-scope.json"),
            )),
            other => Ok(other.clone()),
        }
    }
}

/// A release is a directory name under `contract/` and `corpus/`: letters, digits, `.`, `-` and `_` only.
pub fn is_release_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// The release a checkout is built against: the one line of `<eck>/REFERENCE_VERSION`.
pub fn read_release(eck: &Path) -> Result<String> {
    let path = eck.join("REFERENCE_VERSION");
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("reading {} (or pass --release)", path.display()))?;
    let release = text.trim();
    if !is_release_name(release) {
        bail!("{} does not hold a release name", path.display());
    }
    Ok(release.to_owned())
}

pub const USAGE: &str = "usage: crm-import --from <base url> --key-file <path> --to <store directory> [--objects a,b,c] [--page 60] [--rate 60] [--viewer-scoped <file>] [--verify [--limit 50]]
       crm-import --mark-only --from <base url> --to <store directory> --objects a,b,c [--viewer-scoped <file>]   (no API call: the mark of an existing store, by counting)
       crm-import --state-only --from <base url> --key-file <path> --to <store directory> [--rate 60] [--eck eck] [--verify]   (the workspace state only: definitions with labels, views, page layouts, navigation, applications; --state does it after the records)
       crm-import --identity --from <base url> --key-file <path> --to <store directory> [--rate 60] [--eck eck] [--verify [--limit 50]]   (the identity only: users, memberships and roles, never a password)
       crm-import --record-seed --to <store directory> [--release <name>] [--seed-label <text>] [--seed-dump-sha256 <hex>]   (no API call: the seed record of a store imported before there was one, written only if the store proves that nothing but an import wrote to it)
       crm-import --check-definitions --to <store directory>   (no API call: the definitions.json beside the store against the definitions the stored state holds; opening a store writes to it, so give it a copy of one that must stay as it is)
       crm-import --fill-definitions --to <store directory>   (no API call: a state of format 4 or 5 gets the branch fields of the morph relations from the definitions.json beside the store and becomes format 5; written only if file and state agree on everything else; a state of format 5 is only compared)
       --seed-label, --seed-dump-sha256: what you say about the dump the import came from, written into the seed record (absent = unknown); every import step updates the record
       --viewer-scoped: the JSON file of the objects whose records depend on who asks (`viewer_scoped`: a list of object ids), written into the mark; `@release` is the file of the release (eck/contract/<release>/viewer-scope.json)
       --locales: with --state or --state-only, the languages besides English to import the workspace's labels and names in: all (the default), none, or a list like de-DE,fr-FR; a language that is not imported is refused by the gateway
       --release: the release whose schema, full-selection queries and corpus the state import reads (eck/contract/<release>/, eck/corpus/<release>/); default: the one in eck/REFERENCE_VERSION";

pub fn parse_args(args: &[String]) -> Result<Config, String> {
    let mut from = None;
    let mut key_file = None;
    let mut to = None;
    let mut objects = None;
    let mut page = 60usize;
    let mut rate = 60usize;
    let mut verify = false;
    let mut mark_only = false;
    let mut limit = 50usize;
    let mut viewer_scoped = None;
    let mut state = false;
    let mut state_only = false;
    let mut identity = false;
    let mut locales = Locales::All;
    let mut eck = PathBuf::from("eck");
    let mut release = None;
    let mut seed_label = None;
    let mut seed_dump_sha256 = None;
    let mut record_seed = false;
    let mut check_definitions = false;
    let mut fill_definitions = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| {
            iter.next()
                .cloned()
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match arg.as_str() {
            "--from" => from = Some(value("--from")?),
            "--key-file" => key_file = Some(PathBuf::from(value("--key-file")?)),
            "--to" => to = Some(PathBuf::from(value("--to")?)),
            "--objects" => {
                objects = Some(
                    value("--objects")?
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>(),
                )
            }
            "--page" => {
                page = value("--page")?
                    .parse()
                    .map_err(|_| "--page is a number".to_string())?
            }
            "--rate" => {
                rate = value("--rate")?
                    .parse()
                    .map_err(|_| "--rate is a number".to_string())?
            }
            "--limit" => {
                limit = value("--limit")?
                    .parse()
                    .map_err(|_| "--limit is a number".to_string())?
            }
            "--viewer-scoped" => viewer_scoped = Some(PathBuf::from(value("--viewer-scoped")?)),
            "--verify" => verify = true,
            "--mark-only" => mark_only = true,
            "--state" => state = true,
            "--state-only" => state_only = true,
            "--locales" => {
                locales = match value("--locales")?.as_str() {
                    "all" => Locales::All,
                    "none" => Locales::These(Vec::new()),
                    list => Locales::These(
                        list.split(',')
                            .map(|l| l.trim().to_string())
                            .filter(|l| !l.is_empty())
                            .collect(),
                    ),
                }
            }
            "--identity" => identity = true,
            "--eck" => eck = PathBuf::from(value("--eck")?),
            "--seed-label" => seed_label = Some(value("--seed-label")?),
            "--seed-dump-sha256" => seed_dump_sha256 = Some(value("--seed-dump-sha256")?),
            "--record-seed" => record_seed = true,
            "--check-definitions" => check_definitions = true,
            "--fill-definitions" => fill_definitions = true,
            "--release" => {
                let name = value("--release")?;
                if !is_release_name(&name) {
                    return Err(format!("--release {name} is not a release name"));
                }
                release = Some(name);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if page == 0 || rate == 0 {
        return Err("--page and --rate are at least 1".into());
    }
    if state_only && (mark_only || objects.is_some()) {
        return Err(
            "--state-only imports no records: it takes neither --mark-only nor --objects".into(),
        );
    }
    if identity && (mark_only || state || state_only || objects.is_some()) {
        return Err(
            "--identity imports the identity only: it takes neither --mark-only, --state, --state-only nor --objects"
                .into(),
        );
    }
    if record_seed && (mark_only || state || state_only || identity || verify || objects.is_some())
    {
        return Err(
            "--record-seed is a run of its own: it takes none of --mark-only, --state, --state-only, --identity, --verify, --objects"
                .into(),
        );
    }
    if (check_definitions || fill_definitions)
        && (mark_only
            || state
            || state_only
            || identity
            || verify
            || record_seed
            || (check_definitions && fill_definitions)
            || objects.is_some())
    {
        return Err(
            "--check-definitions and --fill-definitions are runs of their own: they take none of --mark-only, --state, --state-only, --identity, --verify, --record-seed, --objects"
                .into(),
        );
    }
    let offline = record_seed || check_definitions || fill_definitions;
    let seed = crate::seed::SeedOptions::checked(seed_label, seed_dump_sha256)?;
    if mark_only && state {
        return Err("--mark-only and --state are two different runs".into());
    }
    if mark_only {
        if verify {
            return Err("--mark-only and --verify are two different runs".into());
        }
        // A store cannot tell an object that is empty from one the key was not
        // allowed to read (both have an empty table), so the objects are named.
        if objects.as_ref().is_none_or(Vec::is_empty) {
            return Err(
                "--mark-only needs --objects: the store cannot tell an empty object from one                  the key could not read, so name the objects that were imported"
                    .into(),
            );
        }
    } else if key_file.is_none() && !offline {
        return Err("--key-file is required".into());
    }
    Ok(Config {
        from: match (from, offline) {
            (Some(from), _) => from,
            (None, true) => String::new(),
            (None, false) => return Err("--from is required".into()),
        },
        key_file,
        to: to.ok_or("--to is required")?,
        objects,
        page,
        rate,
        verify,
        mark_only,
        limit,
        viewer_scoped,
        state,
        state_only,
        locales,
        identity,
        eck,
        release,
        seed,
        record_seed,
        check_definitions,
        fill_definitions,
    })
}

/// The object ids of a viewer-scope file: `{"viewer_scoped": [ids]}`, or a bare list of ids. Every id must be an
/// object of the workspace, and the list is sorted and without repeats.
pub fn read_viewer_scoped(path: &Path, workspace: &WorkspaceMetadata) -> Result<Vec<uuid::Uuid>> {
    let text = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let document: Value =
        serde_json::from_slice(&text).with_context(|| format!("{} is not JSON", path.display()))?;
    let list = match &document {
        Value::Array(list) => list,
        Value::Object(map) => map
            .get("viewer_scoped")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("{} has no `viewer_scoped` list", path.display()))?,
        _ => bail!("{} is neither a list nor an object", path.display()),
    };
    let mut ids = Vec::new();
    for item in list {
        let id = item
            .as_str()
            .and_then(|text| uuid::Uuid::parse_str(text).ok())
            .ok_or_else(|| anyhow!("`viewer_scoped` holds {item}, which is not an object id"))?;
        if workspace.object_by_id(id).is_none() {
            bail!("`viewer_scoped` names {id}, which is no object of these definitions");
        }
        ids.push(id);
    }
    ids.sort();
    ids.dedup();
    Ok(ids)
}

/// The directory `definitions.json` and `rejected.jsonl` go to: beside the
/// store, that is in the store directory's parent.
pub fn beside(store_dir: &Path) -> PathBuf {
    match store_dir.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// The active objects to copy: all of them, or the ones named (singular or
/// plural name). A name that is no object is an error; an inactive object
/// named is an error too, its records are not served.
pub fn objects_to_copy<'a>(
    workspace: &'a WorkspaceMetadata,
    names: Option<&[String]>,
) -> Result<Vec<&'a ObjectMetadata>> {
    match names {
        None => Ok(workspace.objects().iter().filter(|o| o.is_active).collect()),
        Some(names) => {
            let mut out = Vec::new();
            for name in names {
                let object = workspace
                    .object_by_name_singular(name)
                    .or_else(|| workspace.object_by_name_plural(name))
                    .ok_or_else(|| anyhow!("no object named {name}"))?;
                if !object.is_active {
                    bail!("the object {name} is not active");
                }
                out.push(object);
            }
            Ok(out)
        }
    }
}

/// Copies the objects, one after the other.
pub async fn import_all(
    ctx: &ImportContext<'_>,
    objects: &[&ObjectMetadata],
    rejects: &mut Rejects,
) -> Vec<ObjectReport> {
    let mut reports = Vec::new();
    for object in objects {
        let report = import_object(ctx, object, rejects).await;
        eprintln!("{}", object_line(&report));
        reports.push(report);
    }
    rejects.flush();
    reports
}

fn object_line(r: &ObjectReport) -> String {
    let status = match &r.outcome {
        Outcome::Done => String::new(),
        Outcome::NotReadable(why) => format!("  NOT READABLE ({why})"),
        Outcome::Failed(why) => format!("  FAILED ({why})"),
    };
    let total = match r.api_total {
        Some(total) if total != r.read && r.outcome == Outcome::Done => {
            format!("  !! the server counts {total}, read {}", r.read)
        }
        _ => String::new(),
    };
    format!(
        "{:<42} read {:>6}  created {:>6}  unchanged {:>6}  replaced {:>4}  rejected {:>4}  pages {:>3}  {:>6.1}s{}{}",
        r.object, r.read, r.created, r.unchanged, r.replaced, r.rejected, r.pages, r.seconds, status, total
    )
}

/// The summary table of an import.
pub fn summary(reports: &[ObjectReport]) -> String {
    let mut out = String::new();
    out.push_str("object                                     records read, created, unchanged, replaced, rejected; pages; seconds\n");
    for report in reports {
        out.push_str(&object_line(report));
        out.push('\n');
    }
    let sum = |f: fn(&ObjectReport) -> u64| reports.iter().map(f).sum::<u64>();
    let imported = reports
        .iter()
        .filter(|r| r.outcome == Outcome::Done)
        .count();
    out.push_str(&format!(
        "total: {} objects imported; read {}, created {}, unchanged {}, replaced {}, rejected {}, pages {}, {:.1}s\n",
        imported,
        sum(|r| r.read),
        sum(|r| r.created),
        sum(|r| r.unchanged),
        sum(|r| r.replaced),
        sum(|r| r.rejected),
        sum(|r| r.pages),
        reports.iter().map(|r| r.seconds).sum::<f64>(),
    ));
    let holding: Vec<String> = reports
        .iter()
        .flat_map(|r| {
            r.empty_text
                .iter()
                .map(move |(leaf, n)| format!("  {}.{leaf}: {n}", r.object))
        })
        .collect();
    out.push_str(&format!(
        "empty texts kept apart from null (text fields that hold '' in the reference, records each): {}\n",
        holding.len()
    ));
    for line in holding {
        out.push_str(&line);
        out.push('\n');
    }
    let unasked: Vec<String> = reports
        .iter()
        .flat_map(|r| {
            r.empty_text_unasked
                .iter()
                .map(move |(leaf, why)| format!("  {}.{leaf} ({why})", r.object))
        })
        .collect();
    if !unasked.is_empty() {
        out.push_str(&format!(
            "text fields the API would not say which records hold '' for (left null): {}\n",
            unasked.len()
        ));
        for line in unasked {
            out.push_str(&line);
            out.push('\n');
        }
    }
    let not_readable: Vec<_> = reports
        .iter()
        .filter_map(|r| match &r.outcome {
            Outcome::NotReadable(why) => Some(format!("  {} ({})", r.object, why)),
            _ => None,
        })
        .collect();
    out.push_str(&format!("not readable: {}\n", not_readable.len()));
    for line in not_readable {
        out.push_str(&line);
        out.push('\n');
    }
    let failed: Vec<_> = reports
        .iter()
        .filter_map(|r| match &r.outcome {
            Outcome::Failed(why) => Some(format!("  {} ({})", r.object, why)),
            _ => None,
        })
        .collect();
    if !failed.is_empty() {
        out.push_str(&format!("failed: {}\n", failed.len()));
        for line in failed {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

/// The exit code of an import: non-zero when anything was rejected or an
/// object failed. An object the key may not read does not count.
pub fn import_exit_code(reports: &[ObjectReport]) -> i32 {
    let bad = reports
        .iter()
        .any(|r| r.rejected > 0 || matches!(r.outcome, Outcome::Failed(_)));
    i32::from(bad)
}

/// The objects an import copied (the ones the key could read and whose copy
/// did not fail), in the order of `objects`, which `reports` follow.
pub fn imported_objects<'a>(
    objects: &[&'a ObjectMetadata],
    reports: &[ObjectReport],
) -> Vec<&'a ObjectMetadata> {
    objects
        .iter()
        .zip(reports)
        .filter(|(_, report)| report.outcome == Outcome::Done)
        .map(|(object, _)| *object)
        .collect()
}

/// The objects a verification found equal to the API, record by record.
pub fn verified_objects<'a>(
    objects: &[&'a ObjectMetadata],
    results: &[ObjectVerify],
) -> Vec<&'a ObjectMetadata> {
    objects
        .iter()
        .zip(results)
        .filter(|(_, result)| result.is_clean() && result.unread.is_none())
        .map(|(object, _)| *object)
        .collect()
}

/// Verifies the objects, one after the other.
pub async fn verify_all(
    api: &dyn TwentyApi,
    store: &dyn Store,
    objects: &[&ObjectMetadata],
    page: usize,
    findings: &mut Findings,
) -> Vec<ObjectVerify> {
    let mut results = Vec::new();
    for object in objects {
        let result = verify_object(api, store, object, page, findings).await;
        eprintln!("{}", verify_line(&result));
        results.push(result);
    }
    results
}

fn verify_line(r: &ObjectVerify) -> String {
    format!(
        "{:<42} compared {:>6}  differences {:>5}  missing {:>4}  extra {:>4}  rejected {:>4}  pages {:>3}  {:>6.1}s{}",
        r.object,
        r.compared,
        r.differences,
        r.missing_in_store,
        r.extra_in_store,
        r.rejected,
        r.pages,
        r.seconds,
        r.unread
            .as_ref()
            .map(|why| {
                let label = if r.not_readable { "NOT READABLE" } else { "UNREAD" };
                format!("  {label} ({why})")
            })
            .unwrap_or_default()
    )
}

fn show(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() > 160 {
        format!("{}...", text.chars().take(160).collect::<String>())
    } else {
        text
    }
}

/// The report of a verification: counts, the differences by cause, and the
/// first ones in full.
pub fn verify_report(results: &[ObjectVerify], findings: &Findings) -> String {
    let mut out = String::new();
    let compared: u64 = results.iter().map(|r| r.compared).sum();
    let differences: u64 = results.iter().map(|r| r.differences).sum();
    let missing: u64 = results.iter().map(|r| r.missing_in_store).sum();
    let extra: u64 = results.iter().map(|r| r.extra_in_store).sum();
    let rejected: u64 = results.iter().map(|r| r.rejected).sum();
    let unread = results
        .iter()
        .filter(|r| r.unread.is_some() && !r.not_readable)
        .count();
    let not_readable = results.iter().filter(|r| r.not_readable).count();
    out.push_str(&format!(
        "verify: {} objects, {} records compared; {} value differences, {} records missing in the store, {} extra in the store, {} records the API shows that do not canonicalize, {} objects not readable, {} objects unread\n",
        results.len(), compared, differences, missing, extra, rejected, not_readable, unread
    ));
    // WP-052: the empty texts and the nulls, per text field, the store against the reference
    let checked: usize = results.iter().map(|r| r.empty_text.checked.len()).sum();
    let wrong: usize = results.iter().map(|r| r.empty_text.wrong().count()).sum();
    let unchecked: Vec<String> = results
        .iter()
        .flat_map(|r| {
            r.empty_text
                .unchecked
                .iter()
                .map(move |(leaf, why)| format!("  {}.{leaf} ({why})", r.object))
        })
        .collect();
    let holding: Vec<String> = results
        .iter()
        .flat_map(|r| {
            crate::empty_text::holders(&r.empty_text)
                .into_iter()
                .map(move |(leaf, (store, reference))| {
                    format!(
                        "  {}.{leaf}: '' in the store {}, in the reference {}; null in the store {}, in the reference {}",
                        r.object, store.empty, reference.empty, store.null, reference.null
                    )
                })
        })
        .collect();
    out.push_str(&format!(
        "verify empty text: {checked} text fields checked ('' and null counted in the store and in the reference), {} hold an empty text, {wrong} counts differ, {} not askable\n",
        holding.len(),
        unchecked.len()
    ));
    for line in holding.iter().chain(&unchecked) {
        out.push_str(line);
        out.push('\n');
    }
    if !findings.by_cause.is_empty() {
        out.push_str("differences by cause (object, key: count, first example):\n");
        for ((object, key), (count, example)) in &findings.by_cause {
            out.push_str(&format!(
                "  {object}.{key}: {count}; id {}; stored {}; shown {}; api {}\n",
                example.id,
                show(&example.stored),
                show(&example.shown),
                show(&example.api)
            ));
        }
        out.push_str(&format!("the first {} differences:\n", findings.kept.len()));
        for d in &findings.kept {
            out.push_str(&format!(
                "  {} {} {}: stored {}; shown {}; api {}\n",
                d.object,
                d.id,
                d.key,
                show(&d.stored),
                show(&d.shown),
                show(&d.api)
            ));
        }
    }
    out
}

pub fn verify_exit_code(results: &[ObjectVerify]) -> i32 {
    i32::from(results.iter().any(|r| !r.is_clean()))
}

/// Reads the definitions from Twenty, writes them as `definitions.json`
/// beside the store and builds the model.
pub async fn load_workspace(
    api: &dyn TwentyApi,
    beside_dir: &Path,
) -> Result<(WorkspaceMetadata, Value)> {
    let document = fetch::fetch_definitions(api).await?;
    std::fs::create_dir_all(beside_dir)
        .with_context(|| format!("creating {}", beside_dir.display()))?;
    let path = beside_dir.join("definitions.json");
    std::fs::write(&path, serde_json::to_string_pretty(&document)?)
        .with_context(|| format!("writing {}", path.display()))?;
    let workspace = workspace_from_api_json(&document)
        .map_err(|e| anyhow!("the definitions do not load: {e}"))?;
    Ok((workspace, document))
}

#[cfg(test)]
mod release_tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    const BASE: [&str; 6] = ["--from", "http://x", "--key-file", "k", "--to", "s"];

    fn config(extra: &[&str]) -> Config {
        let mut list = BASE.to_vec();
        list.extend_from_slice(extra);
        parse_args(&args(&list)).expect("parses")
    }

    #[test]
    fn the_release_is_the_one_named_or_the_one_of_the_checkout() {
        let dir = std::env::temp_dir().join(format!("crm-import-release-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        std::fs::write(dir.join("REFERENCE_VERSION"), "v9.9.9\n").expect("write");
        let eck = dir.to_str().expect("utf-8 path");

        let named = config(&["--eck", eck, "--release", "v1.2.3"]);
        assert_eq!(named.release().expect("release"), "v1.2.3");
        let from_file = config(&["--eck", eck]);
        assert_eq!(from_file.release().expect("release"), "v9.9.9");

        std::fs::remove_file(dir.join("REFERENCE_VERSION")).expect("remove");
        assert!(from_file.release().is_err(), "no file, no release");
        std::fs::write(dir.join("REFERENCE_VERSION"), "../x\n").expect("write");
        assert!(from_file.release().is_err(), "a path is no release");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_release_that_is_a_path_is_refused() {
        for bad in ["", "..", "../x", "a/b", r"a\b", "v1 2", "v1..2"] {
            assert!(!is_release_name(bad), "{bad:?}");
        }
        for good in ["v2.59.3", "v2.65.1", "v2.65.1-rc_1"] {
            assert!(is_release_name(good), "{good:?}");
        }
        let mut list = BASE.to_vec();
        list.extend_from_slice(&["--release", "../x"]);
        assert!(parse_args(&args(&list)).is_err());
    }

    #[test]
    fn the_viewer_scope_file_of_a_release_is_found_by_name() {
        let named = config(&[
            "--eck",
            "e",
            "--release",
            "v1.2.3",
            "--viewer-scoped",
            "@release",
        ]);
        assert_eq!(
            named.viewer_scoped_file().expect("file"),
            Some(PathBuf::from("e/contract/v1.2.3/viewer-scope.json"))
        );
        let plain = config(&["--viewer-scoped", "some/file.json"]);
        assert_eq!(
            plain.viewer_scoped_file().expect("file"),
            Some(PathBuf::from("some/file.json"))
        );
    }
}

#[cfg(test)]
mod seed_args_tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_seed_is_said_with_a_label_and_a_digest_and_is_unknown_otherwise() {
        let plain = parse_args(&args(&[
            "--from",
            "http://x",
            "--key-file",
            "k",
            "--to",
            "s",
        ]))
        .expect("parses");
        assert_eq!(plain.seed, seed::SeedOptions::default());
        let said = parse_args(&args(&[
            "--from",
            "http://x",
            "--key-file",
            "k",
            "--to",
            "s",
            "--seed-label",
            "dump of 2026-12-02",
            "--seed-dump-sha256",
            &"AB".repeat(32),
        ]))
        .expect("parses");
        assert_eq!(said.seed.label.as_deref(), Some("dump of 2026-12-02"));
        assert_eq!(said.seed.dump_sha256, Some("ab".repeat(32)));
        assert!(parse_args(&args(&[
            "--from",
            "http://x",
            "--key-file",
            "k",
            "--to",
            "s",
            "--seed-dump-sha256",
            "nope",
        ]))
        .is_err());
    }

    #[test]
    fn recording_a_seed_needs_no_key_and_no_url_and_takes_no_other_run() {
        let record = parse_args(&args(&[
            "--record-seed",
            "--to",
            "s",
            "--release",
            "v2.59.3",
        ]))
        .expect("parses");
        assert!(record.record_seed && record.key_file.is_none());
        for other in ["--verify", "--state", "--state-only", "--identity"] {
            assert!(
                parse_args(&args(&["--record-seed", "--to", "s", other])).is_err(),
                "{other}"
            );
        }
        assert!(
            parse_args(&args(&["--to", "s", "--key-file", "k"])).is_err(),
            "--from is required"
        );
    }

    #[test]
    fn checking_the_definitions_needs_no_key_and_no_url_and_takes_no_other_run() {
        let check = parse_args(&args(&["--check-definitions", "--to", "s"])).expect("parses");
        assert!(check.check_definitions && check.key_file.is_none());
        for other in ["--verify", "--state", "--identity", "--record-seed"] {
            assert!(
                parse_args(&args(&["--check-definitions", "--to", "s", other])).is_err(),
                "{other}"
            );
        }
        let fill = parse_args(&args(&["--fill-definitions", "--to", "s"])).expect("parses");
        assert!(fill.fill_definitions && !fill.check_definitions);
        for other in ["--verify", "--state-only", "--check-definitions"] {
            assert!(
                parse_args(&args(&["--fill-definitions", "--to", "s", other])).is_err(),
                "{other}"
            );
        }
    }
}
