# Building and testing (WP-097)

## What to type

From `eck/`, after `bash scripts/engine.sh` (once, and again when a file under `patches/` changes):

| you want | command |
|---|---|
| the programs | `cargo build --workspace --bins`, or one crate: `cargo build -p crm-gateway --bins` |
| the tests of one crate | `cargo test -p crm-store` |
| the unit tests alone | `cargo test -p crm-store --lib` |
| one file of the integration tests | `cargo test -p crm-gateway --test it routing::` |
| one test, also an ignored one | `cargo test -p crm-store --test it -- --ignored --nocapture probe_edits_01000` |
| everything a merge must pass | `corpus/round/full-check.sh` |

Any `-p` or `--workspace`, `test`, `build` or `clippy`, debug or release: the third-party crates are compiled once per profile (clippy has a pass of
its own) and every other command reuses them. `cargo test -p crm-core` and the other crates without I/O never compile the database engine, not even in an empty target.

A name after `it` is a filter on `<file>::<test>`; several names may follow `--`: `cargo test -p crm-exec --test it -- write:: search::`.
Older notes say `--test routing` and `tests/routing.rs`; that is `--test it routing::` and `tests/it/routing.rs` now.

## One feature set

Cargo resolves the features of a shared crate for the packages it is asked for. Each `-p` selection gave serde, libc, smallvec and twenty more another set than
`--workspace` did, and each other set compiled the engine again. So every crate of ours depends on one empty crate that asks for all of them:

- **`crates/workspace-hack`**, written by `cargo hakari generate` from `.config/hakari.toml`, never by hand. For every crate that has the engine, an HTTP server or client in its graph.
- **`crates/workspace-hack-pure`**, kept by hand, for the crates without I/O: `crm-auth`, `crm-collate`, `crm-core`, `crm-perm`, `crm-port`, `crm-search`, `crm-state`,
  `crm-views`. The generated crate would bring them tokio, TLS and an HTTP client. It holds the same lines for the few crates those have.

Neither has code, and a crate of ours can still name only its own direct dependencies.

**`scripts/check-features.sh`** (offline, no build, under a minute; part of `full-check.sh`) fails when a selection resolves other features than the workspace, and names the crate
and the features. What to do then:

| after | do |
|---|---|
| a changed dependency or feature, a merge with conflicts in `crates/workspace-hack` or `Cargo.lock` | `cargo hakari generate`; commit it with `Cargo.lock` |
| a new crate | `cargo hakari manage-deps`; one without I/O gets `workspace-hack-pure.workspace = true` instead and its name in `final-excludes` of `.config/hakari.toml` |
| "workspace-hack-pure does not give it" | copy the line of that crate from `crates/workspace-hack/Cargo.toml` (or add the named features) to `crates/workspace-hack-pure/Cargo.toml` |

The tool: `cargo install --locked cargo-hakari` (0.9.39 here; on our server `~/eck-build/tools/bin`). It wants every crate of `Cargo.lock` downloaded, also those of other
systems: `cargo fetch` once. Without the tool the check looks at the features alone. The set is made for `x86_64-unknown-linux-gnu`: on another
system some selections compile a crate twice, and the check says that it did not look.

## One test program a crate

`tests/it/main.rs` names a module for each file beside it; shared helpers are `tests/it/common/`. Each program links the whole engine, so there is one a crate and not one a file.

What follows from it: tests of two files now run at the same time, in one process. A test may not set an environment variable, change the current directory or use a fixed
port or directory (port 0, `tempfile::tempdir()`); a stack overflow ends the program and with it every test after it. A test that cannot keep to that stays a program of its own, `tests/<name>.rs`,
with a `[[test]]` in the crate's `Cargo.toml` that says why. There is one:

| program | why |
|---|---|
| `crm-store` `short_read` | keeps every core busy for twenty seconds, which the tests that look at the clock would feel; it proves something on 2 to 4 cores only, so it is run under `taskset` |

**A branch whose new test file still lies in the old place** (`tests/<name>.rs`):

1. Merge. Git follows the renames, so changes to existing files arrive in `tests/it/` by themselves; new files stay where the branch has them.
2. `bash scripts/tests-into-it.sh`: moves the new files, names them in `main.rs`, mends `mod common;`, `include_str!` and `#[path]`, formats.
3. In scripts and notes, `--test <name>` becomes `--test it <name>::`.
4. `bash scripts/check-features.sh`, and what the table above says when it fails.
5. Commit with the merge. `scripts/tests-into-it.sh --check` (part of `full-check.sh`) fails while a file is left behind.

## Tests that look at the clock

On a loaded machine a failure of one of these is asked again before it is believed (`cargo test -p <crate> --test it <file>::`). Waits that only bound a hang (30 seconds and more) and lower bounds are not listed.

| test | fails when |
|---|---|
| `crm-store` `store::timeout` | a read limited to 100 ms is refused after more than 400 ms |
| `crm-store` `store::t10_large_batch_over_ten_objects` | a batch over ten objects takes 1.5 times the same batch over one, five times in a row |
| `crm-gateway` `view_writes::the_frames_of_a_write_leave_after_an_answer_made_just_before_it` | the test is held up for the 150 ms (`FRAME_DELAY`) between an answer and the frame that follows it |
| `crm-gateway` `proxy::t05_streaming_response` | the first of three chunks sent 300 ms apart takes 600 ms to arrive |
| `crm-gateway` `navigation_writes`, `view_writes`, `model_changes` | a frame takes more than 3 to 5 s |
| `crm-gateway` `record` (every test), `model_moves::*` that wait for the menu | a line of the recording, the menu after a change, take more than 5 s |
| `crm-gateway` `proxy::t13_client_disconnect_cancels_upstream` | the upstream connection is open 10 s after the client left |
| `crm-gateway` unit tests of `stream.rs` | a frame, or the end of a stream, is later than the wait of the test |

`view_writes::a_read_overtaken_every_time_is_made_with_the_view_writes_held_back` and the "nothing was announced" checks can only pass wrongly under load, never fail.

## The engine

`scripts/engine.sh` puts the published `surrealdb-core` with our patch into `vendor/`, outside git and outside the workspace (`exclude`), and `Cargo.toml` patches it in. Cargo treats it as a
third-party crate for the profile, but as a package from a path for freshness: a file newer than the last build compiles it again. Therefore

- the script does nothing while `vendor/` is up to date, so a pull, a push to a tree or a checkout touches no file of it;
- a fresh copy gets the same fixed old times as every other, so it fits a target built elsewhere from the same patch;
- another patch must compile it again although the times are old: the script gives the patch's sum to a feature nobody turns on, and cargo compares the list of features.

## On our server, and elsewhere

`~/eck-build/wt-job.sh` sets the following for every job. None of it is needed to build; each answers something of that machine.

| set there | why | without our server |
|---|---|---|
| `RUSTC_WRAPPER=rustc-one-engine.sh` | compiling the engine takes 6.2 GB and ten minutes; two trees at once were killed at the 8 GB all jobs share | nothing on 16 GB with one cargo at a time. Do not build two checkouts at once |
| `TMPDIR` on `/dev/shm` | the tests' small stores sync at every step; on spinning disks that others keep busy a close took up to a minute | nothing on an SSD. On a slow disk, a `TMPDIR` in memory makes the tests with stores five to seven times faster |
| `RUST_MIN_STACK=16777216` | an unoptimised build now and then overflowed a database thread's 2 MiB | see "The dev profile" |
| `CARGO_BUILD_JOBS=2`, `RUST_TEST_THREADS=3`, `CARGO_INCREMENTAL=0` | three cores for all of us | leave them unset |
| `CARGO_PROFILE_DEV_DEBUG=line-tables-only` | a smaller target; backtraces keep their lines | your choice, but one choice for a target: another value compiles everything again |

## The dev profile

Third-party crates are compiled at `opt-level = 2`, our own at 0, and so is the engine, `surrealdb-core`. **Do not try the engine at 2 again on this server:** on 2026-12-26 its rustc held 6.9 GB
and was not done after 651 seconds of processor time (806 s on the clock) when it was stopped, with 7.2 of the 8 GB all jobs share in use. At 0 the same measure says 6.2 GB, 562 seconds of processor and done: that still fits beside other jobs,
which is worth more to us than a faster debug engine. Not measured: the engine at 1, or at 2 with fewer codegen units or without line tables.

## Numbers

NOT MEASURED YET.
