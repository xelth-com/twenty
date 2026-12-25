//! The `crm-import` binary. See the library's documentation and
//! `eck/docs/wp/WP-041-importer-over-the-api.md`.

use std::process::ExitCode;
use std::time::Duration;

use anyhow::{bail, Context, Result};

use crm_import::api::{HttpApi, RetryPolicy, Secret};
use crm_import::check::{
    check_definitions, check_exit_code, check_report, compare_definitions, flaws_report,
    read_definitions, refuse_changed_model,
};
use crm_import::fill::{fill_definitions, fill_exit_code, fill_report};
use crm_import::hidden::{refuse_hidden_rows, refuse_hidden_rows_of_the_mark};
use crm_import::identity::{
    identity_import_exit_code, identity_report, identity_verify_exit_code, identity_verify_report,
    import_identity, verify_identity,
};
use crm_import::import::{now, ImportContext, Rejects};
use crm_import::mark::{describe_mark, write_mark};
use crm_import::seed::{
    describe_record, read_definition_objects, record_posthoc, record_step, state_contract_digest,
    StepInput,
};
use crm_import::state::{
    import_state, require_eck, state_import_exit_code, state_report, state_verify_exit_code,
    verify_state, StateFiles,
};
use crm_import::verify::Findings;
use crm_import::{
    beside, import_all, import_exit_code, imported_objects, load_workspace, objects_to_copy,
    parse_args, read_viewer_scoped, summary, verified_objects, verify_all, verify_exit_code,
    verify_report, Config, USAGE,
};
use crm_store::seed::{STEP_IDENTITY, STEP_RECORDS, STEP_STATE};
use crm_store::{Options, StandaloneStore};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let config = match parse_args(&args) {
        Ok(config) => config,
        Err(message) => {
            eprintln!("crm-import: {message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    // The embedded store needs worker threads with at least 10 MiB of stack
    // (eck/crates/crm-store/src/lib.rs), and the work must run on them, not on
    // the main thread.
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("crm-import: cannot start the runtime: {e}");
            return ExitCode::from(2);
        }
    };
    let outcome = runtime.block_on(async move {
        match tokio::spawn(run(config)).await {
            Ok(result) => result,
            Err(e) => Err(anyhow::anyhow!("the run panicked: {e}")),
        }
    });
    match outcome {
        Ok(code) => ExitCode::from(code as u8),
        Err(e) => {
            eprintln!("crm-import: {e:#}");
            ExitCode::from(2)
        }
    }
}

/// `--mark-only`: the mark of a store that exists, from the store and the
/// `definitions.json` beside it. Calls no API.
async fn mark_only(config: &Config) -> Result<i32> {
    let store = StandaloneStore::open_existing(
        &config.to,
        Options {
            query_timeout: Duration::from_secs(120),
        },
    )
    .await
    .with_context(|| format!("opening the store at {}", config.to.display()))?;
    refuse_changed_model(&store).await?;
    let beside_dir = beside(&config.to);
    let path = beside_dir.join("definitions.json");
    let text = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let document: serde_json::Value =
        serde_json::from_slice(&text).with_context(|| format!("{} is not JSON", path.display()))?;
    let workspace = crm_core::metadata::workspace_from_api_json(&document)
        .map_err(|e| anyhow::anyhow!("the definitions do not load: {e}"))?;
    let objects = objects_to_copy(&workspace, config.objects.as_deref())?;
    let viewer_scoped = match config.viewer_scoped_file()? {
        Some(path) => Some(read_viewer_scoped(&path, &workspace)?),
        None => None,
    };
    refuse_hidden_rows(&store, &objects, viewer_scoped.as_deref().unwrap_or(&[])).await?;
    let mark = write_mark(
        &store,
        workspace.workspace_id(),
        &config.from,
        &now(),
        &objects,
        true,
        viewer_scoped.as_deref(),
    )
    .await?;
    eprintln!("{}", describe_mark(&mark));
    Ok(0)
}

/// The seed record at the end of an import step (`crm_store::seed`).
async fn note_seed(
    config: &Config,
    store: &StandaloneStore,
    step: &str,
    contract_digest: Option<String>,
) -> Result<()> {
    let objects = read_definition_objects(&beside(&config.to)).unwrap_or_else(|e| {
        eprintln!("crm-import: the seed record has no coverage of unreadable objects: {e:#}");
        Vec::new()
    });
    let release = config.release().unwrap_or_else(|_| "unknown".into());
    let at = now();
    let record = record_step(
        store,
        step,
        &StepInput {
            options: &config.seed,
            source_url: &config.from,
            release: &release,
            at: &at,
            objects: &objects,
            contract_digest,
        },
    )
    .await?;
    eprintln!("{}", describe_record(&record));
    Ok(())
}

/// `--record-seed`: the seed record of a store imported before there was one; calls no API.
async fn record_seed(config: &Config) -> Result<i32> {
    let store = StandaloneStore::open_existing(
        &config.to,
        Options {
            query_timeout: Duration::from_secs(120),
        },
    )
    .await
    .with_context(|| format!("opening the store at {}", config.to.display()))?;
    let record = record_posthoc(
        &store,
        &beside(&config.to),
        config.release.as_deref(),
        &config.seed,
        &now(),
    )
    .await?;
    eprintln!("{}", describe_record(&record));
    if let Some(recorded) = &record.recorded {
        println!(
            "recorded after the fact; the store proved: {}",
            serde_json::to_string(&recorded.proof)?
        );
    }
    Ok(0)
}

/// `--fill-definitions`: the state of a store that exists, from the `definitions.json` beside it. Calls no API.
async fn fill(config: &Config) -> Result<i32> {
    let file = read_definitions(&config.to)?;
    let store = StandaloneStore::open_existing(
        &config.to,
        Options {
            query_timeout: Duration::from_secs(120),
        },
    )
    .await
    .with_context(|| format!("opening the store at {}", config.to.display()))?;
    refuse_changed_model(&store).await?;
    let filled = fill_definitions(&store, &file, &now()).await?;
    print!("{}", fill_report(&filled));
    Ok(fill_exit_code(&filled))
}

/// The store that is imported into. One whose model was changed is refused before a page is asked for or a file written.
async fn open_to_import(config: &Config) -> Result<Option<StandaloneStore>> {
    if !config.to.exists() {
        return Ok(None);
    }
    let store = open(config).await?;
    refuse_changed_model(&store).await?;
    Ok(Some(store))
}

async fn open(config: &Config) -> Result<StandaloneStore> {
    StandaloneStore::open(
        &config.to,
        Options {
            query_timeout: Duration::from_secs(120),
        },
    )
    .await
    .with_context(|| format!("opening the store at {}", config.to.display()))
}

async fn run(config: Config) -> Result<i32> {
    if config.mark_only {
        return mark_only(&config).await;
    }
    if config.record_seed {
        return record_seed(&config).await;
    }
    if config.check_definitions {
        let (check, flaws) = check_definitions(&config.to).await?;
        print!("{}{}", check_report(&check), flaws_report(&flaws));
        return Ok(check_exit_code(&check).max(i32::from(!flaws.is_empty())));
    }
    if config.fill_definitions {
        return fill(&config).await;
    }
    let key_file = config.key_file.as_ref().context("--key-file is required")?;
    let key = Secret::from_file(key_file)
        .with_context(|| format!("reading the key file {}", key_file.display()))?;
    if key.is_empty() {
        bail!("the key file is empty");
    }
    let api = HttpApi::new(
        &config.from,
        key,
        config.rate,
        Duration::from_secs(60),
        RetryPolicy::default(),
    )?;
    // The workspace state is imported in one language: the reference translates labels and names by
    // the request's `x-locale` (the data file says which).
    let api = if config.state || config.state_only {
        let release = config.release()?;
        require_eck(&config.eck, &release)?;
        api.with_locale(&StateFiles::load(&config.eck, &release)?.config.locale)
    } else {
        api
    };
    if config.state_only {
        return run_state_only(&config, &api).await;
    }
    if config.identity {
        return run_identity(&config, &api).await;
    }
    let beside_dir = beside(&config.to);
    let there = open_to_import(&config).await?;
    let (workspace, _) = load_workspace(&api, &beside_dir).await?;
    eprintln!(
        "workspace {}: {} objects, {} active",
        workspace.workspace_id(),
        workspace.objects().len(),
        workspace.objects().iter().filter(|o| o.is_active).count()
    );
    let objects = objects_to_copy(&workspace, config.objects.as_deref())?;
    let viewer_scoped = match config.viewer_scoped_file()? {
        Some(path) => Some(read_viewer_scoped(&path, &workspace)?),
        None => None,
    };

    if config.verify && !config.to.exists() {
        bail!("there is no store at {}", config.to.display());
    }
    std::fs::create_dir_all(&beside_dir)?;
    let store = match there {
        Some(store) => store,
        None => open(&config).await?,
    };

    let started = std::time::Instant::now();
    let code = if config.verify {
        let mut findings = Findings::new(config.limit);
        let results = verify_all(&api, &store, &objects, config.page, &mut findings).await;
        print!("{}", verify_report(&results, &findings));
        let code = verify_exit_code(&results);
        if code == 0 {
            let clean = verified_objects(&objects, &results);
            refuse_hidden_rows_of_the_mark(&store, &workspace, &clean, viewer_scoped.as_deref())
                .await?;
            let mark = write_mark(
                &store,
                workspace.workspace_id(),
                &config.from,
                &now(),
                &clean,
                false,
                viewer_scoped.as_deref(),
            )
            .await?;
            eprintln!("{}", describe_mark(&mark));
        }
        code
    } else {
        let mut rejects = Rejects::create(&beside_dir.join("rejected.jsonl"))?;
        let ctx = ImportContext {
            api: &api,
            store: &store,
            workspace: workspace.workspace_id(),
            page: config.page,
            at: now(),
        };
        let reports = import_all(&ctx, &objects, &mut rejects).await;
        print!("{}", summary(&reports));
        let code = import_exit_code(&reports);
        if code == 0 {
            let copied = imported_objects(&objects, &reports);
            refuse_hidden_rows_of_the_mark(&store, &workspace, &copied, viewer_scoped.as_deref())
                .await?;
            let mark = write_mark(
                &store,
                workspace.workspace_id(),
                &config.from,
                &now(),
                &copied,
                false,
                viewer_scoped.as_deref(),
            )
            .await?;
            eprintln!("{}", describe_mark(&mark));
            let digest = match config.viewer_scoped_file()? {
                Some(path) => Some(crm_import::seed::contract_digest(
                    &beside(&path),
                    std::slice::from_ref(&path),
                )?),
                None => None,
            };
            note_seed(&config, &store, STEP_RECORDS, digest).await?;
        }
        code
    };
    let code = if config.state {
        let state_code = run_state(&config, &api, &store).await?;
        code.max(state_code)
    } else {
        code
    };
    eprintln!(
        "{} requests, {:.1}s",
        api.requests_sent(),
        started.elapsed().as_secs_f64()
    );
    Ok(code)
}

/// `--identity`: users, memberships and roles, nothing else. The workspace is the one of the
/// `definitions.json` beside the store; the store is made if it is not there (`--verify` needs it).
async fn run_identity(config: &Config, api: &HttpApi) -> Result<i32> {
    if config.verify && !config.to.exists() {
        bail!("there is no store at {}", config.to.display());
    }
    let path = beside(&config.to).join("definitions.json");
    let text = std::fs::read(&path).with_context(|| {
        format!(
            "reading {} (the workspace's id is read from it; import the records first)",
            path.display()
        )
    })?;
    let document: serde_json::Value =
        serde_json::from_slice(&text).with_context(|| format!("{} is not JSON", path.display()))?;
    let workspace = crm_auth::WorkspaceId::new(
        document
            .get("workspaceId")
            .and_then(serde_json::Value::as_str)
            .context("definitions.json has no workspaceId")?,
    )
    .map_err(|_| anyhow::anyhow!("the workspace id of definitions.json is not an id"))?;
    let release = config.release()?;
    require_eck(&config.eck, &release)?;
    let reference = StateFiles::load(&config.eck, &release)?.config.reference;
    let store = open(config).await?;
    let started = std::time::Instant::now();
    let code = if config.verify {
        let source = crm_import::mark::origin_of(&config.from)?;
        let verified = verify_identity(api, &store, &workspace, &source, config.limit).await?;
        print!("{}", identity_verify_report(&verified));
        identity_verify_exit_code(&verified)
    } else {
        let source = crm_import::mark::origin_of(&config.from)?;
        let done = import_identity(api, &store, &workspace, &reference, &source, &now()).await?;
        print!("{}", identity_report(&done));
        note_seed(config, &store, STEP_IDENTITY, None).await?;
        identity_import_exit_code(&done)
    };
    eprintln!(
        "{} requests, {:.1}s",
        api.requests_sent(),
        started.elapsed().as_secs_f64()
    );
    Ok(code)
}

/// `--state-only`: the workspace state, nothing else; the store is made if it is not there.
async fn run_state_only(config: &Config, api: &HttpApi) -> Result<i32> {
    if config.verify && !config.to.exists() {
        bail!("there is no store at {}", config.to.display());
    }
    if let Some(parent) = config.to.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let store = match open_to_import(config).await? {
        Some(store) => store,
        None => open(config).await?,
    };
    let started = std::time::Instant::now();
    let code = run_state(config, api, &store).await?;
    eprintln!(
        "{} requests, {:.1}s",
        api.requests_sent(),
        started.elapsed().as_secs_f64()
    );
    Ok(code)
}

/// The workspace state: imported, or with `--verify` compared with the store.
async fn run_state(config: &Config, api: &HttpApi, store: &StandaloneStore) -> Result<i32> {
    let release = config.release()?;
    require_eck(&config.eck, &release)?;
    let files = StateFiles::load(&config.eck, &release)?;
    if config.verify {
        let (fetch, verified) = verify_state(api, store, &files, true).await?;
        print!("{}", state_report(&fetch, None, Some(&verified)));
        Ok(state_verify_exit_code(&fetch, &verified))
    } else {
        let locales = config
            .locales
            .of(&files.config.locales, &files.config.locale)?;
        let done = import_state(api, store, &files, &config.from, &now(), &locales, true).await?;
        print!("{}", state_report(&done.fetch, done.written.as_ref(), None));
        if done.written.is_some() {
            let digest = state_contract_digest(&config.eck, &release)?;
            note_seed(config, store, STEP_STATE, Some(digest)).await?;
        }
        let code = state_import_exit_code(&done);
        if done.written.is_none() || !beside(&config.to).join("definitions.json").exists() {
            return Ok(code);
        }
        // the records and the state are two imports: the reference may have moved between them
        let built = done.fetch.state.definitions_document()?;
        let check = compare_definitions(&read_definitions(&config.to)?, &built)?;
        print!(
            "definitions.json against the state:\n{}",
            check_report(&check)
        );
        Ok(code.max(check_exit_code(&check)))
    }
}
