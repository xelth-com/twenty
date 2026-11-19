# WP-001  Cargo workspace skeleton

Phase: 0    Depends on: none    Executor: code worker

## Objective

Create the Rust workspace under `eck/` with its five crates compiling, linted
and tested, so that every later package adds a module to an existing crate
instead of inventing project structure.

## Read first

- `eck/docs/ARCHITECTURE.md` - section 4 (components) and decision D7
  (licensing).

## Deliverable

```
eck/Cargo.toml                     workspace root
eck/rustfmt.toml
eck/crates/crm-core/Cargo.toml      + src/lib.rs
eck/crates/crm-pg/Cargo.toml        + src/lib.rs
eck/crates/crm-auth/Cargo.toml      + src/lib.rs
eck/crates/crm-gateway/Cargo.toml   + src/main.rs
eck/crates/crm-difftest/Cargo.toml  + src/main.rs
```

`Cargo.lock` is committed (the workspace builds binaries).

## Specification

**Workspace root** (`eck/Cargo.toml`): `resolver = "2"`, members
`crates/*`. Shared metadata in `[workspace.package]`: `version = "0.1.0"`,
`edition = "2021"`, `license = "AGPL-3.0-only"`,
`repository = "https://github.com/xelth-com/twenty"`. Every crate inherits
these with `*.workspace = true`.

**Shared dependency versions** in `[workspace.dependencies]`; crates refer to
them with `workspace = true` and never state a version themselves:

| Crate | Version | Features |
|---|---|---|
| `tokio` | 1 | `full` |
| `axum` | 0.8 | default |
| `reqwest` | 0.12 | `default-features = false`; `rustls-tls`, `stream`, `json` |
| `sqlx` | 0.8 | `default-features = false`; `runtime-tokio`, `tls-rustls`, `postgres`, `json`, `uuid`, `chrono` |
| `serde` | 1 | `derive` |
| `serde_json` | 1 | `preserve_order` |
| `thiserror` | 2 | |
| `anyhow` | 1 | |
| `tracing` | 0.1 | |
| `tracing-subscriber` | 0.3 | `env-filter` |
| `graphql-parser` | 0.4 | |
| `uuid` | 1 | `v4`, `serde` |
| `base64` | 0.22 | |
| `regex` | 1 | |
| `toml` | 0.8 | |

If a listed major version does not exist on crates.io, use the newest release
and say so in the report. Do not add crates that are not in this table.

**What each crate depends on** (this is the layering the architecture relies
on; do not add edges):

| Crate | Kind | May depend on |
|---|---|---|
| `crm-core` | lib | `serde`, `serde_json`, `thiserror`, `graphql-parser`, `uuid`, `base64` - **nothing async, no I/O** |
| `crm-pg` | lib | `crm-core`, `sqlx`, `tokio`, `serde_json`, `thiserror`, `tracing`, `uuid` |
| `crm-auth` | lib | `crm-core`, `crm-pg`, `thiserror`, `tracing`, `uuid` |
| `crm-gateway` | bin `eck-crm` | all three libraries, `axum`, `tokio`, `reqwest`, `serde`, `serde_json`, `anyhow`, `tracing`, `tracing-subscriber` |
| `crm-difftest` | bin `crm-difftest` | `crm-core`, `tokio`, `reqwest`, `serde`, `serde_json`, `anyhow`, `tracing`, `tracing-subscriber`, `graphql-parser`, `regex`, `toml` |

**Contents.** Each library's `lib.rs` has a crate-level doc comment of two or
three sentences taken from the crate's responsibility in ARCHITECTURE
section 4, `#![forbid(unsafe_code)]`, and one unit test that asserts
something trivially true about the crate (for example that its
`CARGO_PKG_NAME` is the expected name) so that `cargo test` exercises every
crate. Each binary's `main.rs` initialises `tracing_subscriber` from the
`RUST_LOG` environment variable, logs its own name and version at `info`, and
exits successfully. No other behaviour.

**`rustfmt.toml`:** `edition = "2021"`, `max_width = 100`.

## Acceptance

Run from `eck/`. All four must succeed.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo tree -p crm-core -e normal --prefix none | grep -E '^(tokio|reqwest|sqlx|hyper|axum) ' ; test $? -eq 1
```

The last line passes when `grep` finds nothing: `crm-core` must not pull in an
async runtime or a network or database client.

Also required: `cargo tree --workspace -i openssl-sys` reports that the
package is not found. TLS is rustls only.

Then, from the repository root: `eck/scripts/check-fork-diff.sh` prints `OK`.

## Out of scope

No proxy, no configuration loading, no HTTP routes, no database code. No
`build.rs`. No CI workflow files (they would live outside `eck/`).
