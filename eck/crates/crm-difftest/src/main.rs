//! Entry point of the `crm-difftest` differential tester binary (WP-006).
//!
//! Arguments are parsed by hand (no argument-parsing crate). Replay is
//! strictly sequential - first A, then B - on purpose: results must be
//! reproducible. A transport failure of B is counted as `errors`, never fatal;
//! a request A does not answer is retried and, if still unanswered, counted
//! `unanswered` (in the denominator, never equal). Setup problems (bad
//! arguments, unreadable corpus or ignore file) exit 2.

#![forbid(unsafe_code)]

mod compare;
mod corpus;
mod ignore;
mod report;

use anyhow::{bail, Context, Result};
use corpus::Entry;
use graphql_parser::query::{parse_query, Definition, OperationDefinition};
use report::{Diff, Pair, Report};
use serde_json::Value;
use std::path::Path;
use std::process::ExitCode;
use std::str::FromStr;
use tracing::info;

const DEFAULT_MAX_DIFFS: usize = 20;
/// A request the reference does not answer is sent again this many times.
const DEFAULT_A_RETRIES: u32 = 2;
const DEFAULT_A_RETRY_PAUSE_MS: u64 = 5_000;
/// The reference answering slower than this counts as not answering.
const DEFAULT_A_TIMEOUT_MS: u64 = 60_000;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    info!(
        name = env!("CARGO_BIN_NAME"),
        version = env!("CARGO_PKG_VERSION"),
        "starting"
    );

    if std::env::args().any(|arg| arg == "-h" || arg == "--help") {
        print!("{}", usage());
        return ExitCode::SUCCESS;
    }

    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(err) => {
            eprintln!("error: {err:#}\n\n{}", usage());
            return ExitCode::from(2);
        }
    };

    match run(args).await {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::from(2)
        }
    }
}

async fn run(args: Args) -> Result<ExitCode> {
    if args.include_mutations {
        eprintln!(
            "warning: --include-mutations replays requests that change data; against two \
             servers that share a database the second replay changes the data under it"
        );
    }

    let entries = corpus::load(&args.corpus)?;

    let mut rules = ignore::Rules::empty();
    if let Some(path) = &args.ignore_file {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading ignore file {path}"))?;
        rules = ignore::Rules::parse(&text)?;
    }
    for warning in rules.warnings() {
        eprintln!("warning: {warning}");
    }

    let replayer = Replayer {
        client: reqwest::Client::new(),
        a: args.a.clone(),
        b: args.b.clone(),
        cookie: read_secret(&args.cookie_file, "cookie")?,
        b_cookie: read_secret(&args.b_cookie_file, "cookie")?,
        a_gap: std::time::Duration::from_millis(args.a_gap_ms),
        a_retries: args.a_retries,
        a_retry_pause: std::time::Duration::from_millis(args.a_retry_pause_ms),
        a_timeout: std::time::Duration::from_millis(args.a_timeout_ms),
        last_a: tokio::sync::Mutex::new(None),
        bearer: read_secret(&args.bearer_file, "bearer")?,
        origin: args.origin.clone(),
        b_headers: args.b_headers.clone(),
    };

    let mut rep = Report::new(&args.a, &args.b);
    rep.normalizers = rules
        .normalizers()
        .iter()
        .map(report::NormalizerInfo::from_normalizer)
        .collect();
    for entry in &entries {
        if let Some(only) = &args.only_path {
            if entry.record.request.path != *only {
                continue;
            }
        }
        if let Some(wanted) = &args.operations {
            let name = entry.record.request.operation_name().unwrap_or("");
            if !wanted.iter().any(|w| w == name) {
                continue;
            }
        }
        match decide(entry, args.include_mutations) {
            Decision::Replay => {
                rep.summary.replayed += 1;
                replay_one(&replayer, &rules, entry, &mut rep).await;
            }
            Decision::SkipMutation => rep.summary.skipped_mutation += 1,
            Decision::SkipUnparsable => rep.summary.skipped_unparsable += 1,
        }
    }

    report::print_summary(&rep);
    if args.operations.is_some() {
        report::print_operations(&rep);
    }
    report::print_differing(&rep, args.max_diffs);

    let mut failed =
        rep.summary.different > 0 || rep.summary.errors > 0 || rep.summary.unanswered > 0;
    if let Some(path) = &args.report {
        if let Err(err) = rep.write(Path::new(path)) {
            eprintln!("error: {err:#}");
            failed = true;
        }
    }

    Ok(if failed {
        ExitCode::from(1)
    } else {
        ExitCode::from(0)
    })
}

/// Which requests may be replayed (WP-006, "Which requests are replayed"):
/// GET always; a POST whose `query` parses and defines no `mutation`
/// operation; everything else is a mutation-shaped request and skipped
/// unless `--include-mutations`. Unparsable GraphQL is counted separately.
enum Decision {
    Replay,
    SkipMutation,
    SkipUnparsable,
}

fn decide(entry: &Entry, include_mutations: bool) -> Decision {
    let request = &entry.record.request;
    if request.method.eq_ignore_ascii_case("GET") {
        return Decision::Replay;
    }
    if request.method.eq_ignore_ascii_case("POST") {
        if let Some(query) = request.graphql_query() {
            return match parse_query::<&str>(query) {
                Err(_) => Decision::SkipUnparsable,
                Ok(document) => {
                    let is_mutation = document.definitions.iter().any(|definition| {
                        matches!(
                            definition,
                            Definition::Operation(OperationDefinition::Mutation(_))
                        )
                    });
                    if is_mutation && !include_mutations {
                        Decision::SkipMutation
                    } else {
                        Decision::Replay
                    }
                }
            };
        }
    }
    Decision::SkipMutation
}

/// One answered request: status code and body parsed as JSON (a body that
/// is not JSON becomes its raw text, so a difference still shows up).
struct Reply {
    status: u16,
    body: Value,
}

struct Replayer {
    client: reqwest::Client,
    a: String,
    b: String,
    cookie: Option<String>,
    /// The cookie B is sent when it differs from A's (a gateway with native identity knows only its own sessions).
    b_cookie: Option<String>,
    /// The least time between two requests to A (the reference is shared and limits its callers).
    a_gap: std::time::Duration,
    /// How often a request A does not answer is sent again, and the pause before each new try.
    a_retries: u32,
    a_retry_pause: std::time::Duration,
    a_timeout: std::time::Duration,
    last_a: tokio::sync::Mutex<Option<std::time::Instant>>,
    bearer: Option<String>,
    origin: Option<String>,
    b_headers: Vec<(String, String)>,
}

impl Replayer {
    /// Replay one entry against `base`; `extra` headers go to B only. The
    /// recorded headers, the auth headers and the body go to both. Error
    /// strings carry `label` ("A" or "B") and never the auth values.
    async fn send(
        &self,
        base: &str,
        label: &str,
        entry: &Entry,
        extra: &[(String, String)],
    ) -> std::result::Result<Reply, String> {
        let request = &entry.record.request;
        if label == "A" && !self.a_gap.is_zero() {
            let mut last = self.last_a.lock().await;
            if let Some(at) = *last {
                if let Some(wait) = self.a_gap.checked_sub(at.elapsed()) {
                    tokio::time::sleep(wait).await;
                }
            }
            *last = Some(std::time::Instant::now());
        }
        let url = format!("{}{}", base.trim_end_matches('/'), request.target());
        let method = reqwest::Method::from_str(&request.method)
            .map_err(|err| format!("{label}: invalid method `{}`: {err}", request.method))?;
        let mut req = self.client.request(method, &url);
        if label == "A" && !self.a_timeout.is_zero() {
            req = req.timeout(self.a_timeout);
        }
        for (name, value) in &request.headers {
            req = req.header(name.as_str(), value.as_str());
        }
        if let Some(origin) = &self.origin {
            req = req.header("Origin", origin.as_str());
        }
        let cookie = if label == "B" {
            self.b_cookie.as_ref().or(self.cookie.as_ref())
        } else {
            self.cookie.as_ref()
        };
        if let Some(cookie) = cookie {
            req = req.header("Cookie", cookie.as_str());
        }
        if let Some(bearer) = &self.bearer {
            req = req.header("Authorization", format!("Bearer {bearer}"));
        }
        for (name, value) in extra {
            req = req.header(name.as_str(), value.as_str());
        }
        let body = request.body_bytes();
        if !body.is_empty() {
            req = req.body(body);
        }
        let response = req
            .send()
            .await
            .map_err(|err| format!("{label}: request failed: {err}"))?;
        let status = response.status().as_u16();
        let bytes = response
            .bytes()
            .await
            .map_err(|err| format!("{label}: reading body failed: {err}"))?;
        let body = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
        Ok(Reply { status, body })
    }
}

impl Replayer {
    /// A is asked up to `1 + a_retries` times; the last transport failure is the answer when it never replies.
    async fn send_to_a(&self, entry: &Entry) -> std::result::Result<Reply, String> {
        let mut attempt = 0;
        loop {
            match self.send(&self.a, "A", entry, &[]).await {
                Ok(reply) => return Ok(reply),
                Err(err) if attempt >= self.a_retries => return Err(err),
                Err(_) => {
                    attempt += 1;
                    tokio::time::sleep(self.a_retry_pause).await;
                }
            }
        }
    }
}

async fn replay_one(replayer: &Replayer, rules: &ignore::Rules, entry: &Entry, rep: &mut Report) {
    let outcome = replay_pair(replayer, rules, entry, rep).await;
    let name = entry
        .record
        .request
        .operation_name()
        .unwrap_or("(none)")
        .to_owned();
    let counts = rep.operations.entry(name).or_default();
    counts.requests += 1;
    match outcome {
        "different" => counts.different += 1,
        "key_order" => counts.key_order += 1,
        "unsupported" => counts.unsupported += 1,
        "error" => counts.errors += 1,
        "unanswered" => counts.unanswered += 1,
        _ => counts.equal += 1,
    }
}

/// The reason of an `eck_unsupported` refusal, when B's answer is one: either
/// HTTP 501 with an `eck_unsupported` key (the first form of the tester), or an
/// HTTP 200 GraphQL answer whose first error carries
/// `extensions.code == "eck_unsupported"` (what the gateway answers, ARCHITECTURE D4).
fn unsupported_reason(status: u16, body: &Value) -> Option<String> {
    if status == 501 {
        if let Some(value) = body.as_object().and_then(|map| map.get("eck_unsupported")) {
            return Some(
                value
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| value.to_string()),
            );
        }
    }
    let error = body.get("errors")?.as_array()?.first()?;
    if error.pointer("/extensions/code")?.as_str()? == "eck_unsupported" {
        return Some(
            error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
        );
    }
    None
}

/// Replays one entry against both servers and returns its outcome label:
/// `equal`, `key_order`, `unsupported`, `different`, `unanswered` or `error`.
async fn replay_pair(
    replayer: &Replayer,
    rules: &ignore::Rules,
    entry: &Entry,
    rep: &mut Report,
) -> &'static str {
    let reply_a = match replayer.send_to_a(entry).await {
        Ok(reply) => reply,
        Err(err) => {
            rep.summary.unanswered += 1;
            rep.pairs.push(Pair::unanswered(entry, err));
            return "unanswered";
        }
    };
    let reply_b = match replayer
        .send(&replayer.b, "B", entry, &replayer.b_headers)
        .await
    {
        Ok(reply) => reply,
        Err(err) => {
            rep.summary.errors += 1;
            rep.pairs.push(Pair::error(entry, err));
            return "error";
        }
    };

    // The "unsupported" answer: the pair is classed unsupported, not compared.
    if let Some(reason) = unsupported_reason(reply_b.status, &reply_b.body) {
        *rep.unsupported_reasons.entry(reason.clone()).or_insert(0) += 1;
        rep.summary.unsupported += 1;
        rep.pairs.push(Pair::unsupported(
            entry,
            reply_a.status,
            reply_b.status,
            reason,
        ));
        return "unsupported";
    }

    let normalized_a = rules.normalize(&reply_a.body);
    let normalized_b = rules.normalize(&reply_b.body);
    let differences = compare::compare(&normalized_a, &normalized_b);

    let mut value_diffs = 0u64;
    let mut key_order_diffs = 0u64;
    let mut ignored = 0u64;
    let mut pair_diffs = Vec::with_capacity(differences.len());
    for difference in &differences {
        let matched = rules.match_ignore(&difference.path);
        let is_ignored = matched.is_some();
        if is_ignored {
            ignored += 1;
        }
        match difference.class {
            compare::Class::Value if !is_ignored => value_diffs += 1,
            compare::Class::KeyOrder if !is_ignored => key_order_diffs += 1,
            _ => {}
        }
        pair_diffs.push(Diff::from_difference(difference, matched));
    }
    rep.summary.ignored += ignored;

    let outcome = if reply_a.status != reply_b.status || value_diffs > 0 {
        "different"
    } else if key_order_diffs > 0 {
        "key_order"
    } else {
        "equal"
    };
    match outcome {
        "different" => rep.summary.different += 1,
        "key_order" => rep.summary.key_order += 1,
        _ => rep.summary.equal += 1,
    }
    // An equal pair still goes into the report when it carries ignored
    // differences, so a reader sees what was ignored and why.
    if outcome != "equal" || !pair_diffs.is_empty() {
        rep.pairs.push(Pair::compared(
            entry,
            outcome,
            reply_a.status,
            reply_b.status,
            pair_diffs,
        ));
    }
    outcome
}

/// Read an authentication secret (cookie or bearer) from a file. The content
/// is trimmed and validated as a header value; it is never printed.
fn read_secret(path: &Option<String>, what: &str) -> Result<Option<String>> {
    let Some(path) = path else {
        return Ok(None);
    };
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {what} file {path}"))?;
    let value = text.trim().to_owned();
    if value.is_empty() {
        return Ok(None);
    }
    reqwest::header::HeaderValue::from_str(&value)
        .with_context(|| format!("{what} file {path} is not a valid header value"))?;
    Ok(Some(value))
}

struct Args {
    corpus: Vec<String>,
    a: String,
    b: String,
    cookie_file: Option<String>,
    b_cookie_file: Option<String>,
    a_gap_ms: u64,
    a_retries: u32,
    a_retry_pause_ms: u64,
    a_timeout_ms: u64,
    bearer_file: Option<String>,
    origin: Option<String>,
    b_headers: Vec<(String, String)>,
    include_mutations: bool,
    ignore_file: Option<String>,
    report: Option<String>,
    max_diffs: usize,
    /// Replay only requests with one of these operation names.
    operations: Option<Vec<String>>,
    /// Replay only requests to this path (`/graphql`): an operation name may
    /// exist on two endpoints.
    only_path: Option<String>,
}

impl Args {
    fn parse(argv: impl IntoIterator<Item = String>) -> Result<Args> {
        let argv: Vec<String> = argv.into_iter().collect();
        let mut args = Args {
            corpus: Vec::new(),
            a: String::new(),
            b: String::new(),
            cookie_file: None,
            b_cookie_file: None,
            a_gap_ms: 0,
            a_retries: DEFAULT_A_RETRIES,
            a_retry_pause_ms: DEFAULT_A_RETRY_PAUSE_MS,
            a_timeout_ms: DEFAULT_A_TIMEOUT_MS,
            bearer_file: None,
            origin: None,
            b_headers: Vec::new(),
            include_mutations: false,
            ignore_file: None,
            report: None,
            max_diffs: DEFAULT_MAX_DIFFS,
            operations: None,
            only_path: None,
        };
        let mut i = 0;
        while i < argv.len() {
            let flag = argv[i].as_str();
            i += 1;
            match flag {
                "--corpus" => {
                    let before = args.corpus.len();
                    while i < argv.len() && !argv[i].starts_with("--") {
                        args.corpus.push(argv[i].clone());
                        i += 1;
                    }
                    if args.corpus.len() == before {
                        bail!("--corpus needs at least one file");
                    }
                }
                "--a" => args.a = take_value(&argv, &mut i, flag)?,
                "--b" => args.b = take_value(&argv, &mut i, flag)?,
                "--cookie-file" => args.cookie_file = Some(take_value(&argv, &mut i, flag)?),
                "--a-gap-ms" => {
                    let raw = take_value(&argv, &mut i, flag)?;
                    args.a_gap_ms = raw
                        .parse()
                        .with_context(|| format!("--a-gap-ms expects a number, got `{raw}`"))?;
                }
                "--a-retries" => {
                    let raw = take_value(&argv, &mut i, flag)?;
                    args.a_retries = raw
                        .parse()
                        .with_context(|| format!("--a-retries expects a number, got `{raw}`"))?;
                }
                "--a-retry-pause-ms" => {
                    let raw = take_value(&argv, &mut i, flag)?;
                    args.a_retry_pause_ms = raw.parse().with_context(|| {
                        format!("--a-retry-pause-ms expects a number, got `{raw}`")
                    })?;
                }
                "--a-timeout-ms" => {
                    let raw = take_value(&argv, &mut i, flag)?;
                    args.a_timeout_ms = raw
                        .parse()
                        .with_context(|| format!("--a-timeout-ms expects a number, got `{raw}`"))?;
                }
                "--b-cookie-file" => args.b_cookie_file = Some(take_value(&argv, &mut i, flag)?),
                "--bearer-file" => args.bearer_file = Some(take_value(&argv, &mut i, flag)?),
                "--origin" => args.origin = Some(take_value(&argv, &mut i, flag)?),
                "--ignore-file" => args.ignore_file = Some(take_value(&argv, &mut i, flag)?),
                "--report" => args.report = Some(take_value(&argv, &mut i, flag)?),
                "--max-diffs" => {
                    let raw = take_value(&argv, &mut i, flag)?;
                    args.max_diffs = raw
                        .parse()
                        .with_context(|| format!("--max-diffs expects a number, got `{raw}`"))?;
                }
                "--b-header" => {
                    let raw = take_value(&argv, &mut i, flag)?;
                    let (name, value) = raw.split_once('=').with_context(|| {
                        format!("--b-header expects <name>=<value>, got `{raw}`")
                    })?;
                    reqwest::header::HeaderName::from_bytes(name.as_bytes())
                        .with_context(|| format!("--b-header: invalid header name `{name}`"))?;
                    reqwest::header::HeaderValue::from_str(value).with_context(|| {
                        format!("--b-header: invalid value for header `{name}`")
                    })?;
                    args.b_headers.push((name.to_owned(), value.to_owned()));
                }
                "--operations" => {
                    let raw = take_value(&argv, &mut i, flag)?;
                    args.operations = Some(
                        raw.split(',')
                            .map(|name| name.trim().to_owned())
                            .filter(|name| !name.is_empty())
                            .collect(),
                    );
                }
                "--only-path" => args.only_path = Some(take_value(&argv, &mut i, flag)?),
                "--include-mutations" => args.include_mutations = true,
                other => bail!("unknown argument `{other}`"),
            }
        }
        if args.corpus.is_empty() {
            bail!("--corpus is required");
        }
        if args.a.is_empty() {
            bail!("--a is required");
        }
        if args.b.is_empty() {
            bail!("--b is required");
        }
        Ok(args)
    }
}

fn take_value(argv: &[String], i: &mut usize, flag: &str) -> Result<String> {
    let value = argv
        .get(*i)
        .with_context(|| format!("`{flag}` needs a value"))?;
    *i += 1;
    Ok(value.clone())
}

fn usage() -> &'static str {
    concat!(
        "usage: crm-difftest --corpus <file.jsonl>... --a <base-url> --b <base-url>\n",
        "                    [--cookie-file <path>] [--b-cookie-file <path>] [--a-gap-ms <n>] [--bearer-file <path>] [--origin <url>]\n",
        "                    [--a-retries <n>] [--a-retry-pause-ms <n>] [--a-timeout-ms <n>]\n",
        "                    [--b-header <name>=<value>]... [--include-mutations]\n",
        "                    [--ignore-file <path.toml>] [--report <path.json>] [--max-diffs <n>]\n",
    )
}
