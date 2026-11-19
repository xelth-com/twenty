//! Native serving (WP-036): answers the record requests the gateway can serve
//! from its own store, refuses by name the ones it cannot, and leaves the rest
//! to the proxy.
//!
//! In this development mode the gateway does not check who is asking, so it
//! starts native serving only on a loopback address.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context};
use crm_core::classify::{
    classify, parse, Classification, ClassifyOptions, RefuseReason, DEFAULT_MAX_ROOT_FIELDS,
};
use crm_core::metadata::{workspace_from_api_json, ResolverMethod, WorkspaceMetadata};
use crm_core::order::TextOrder;
use crm_exec::{ExecError, Executor, Options};
use crm_store::{Options as StoreOptions, StandaloneStore, Store};
use serde_json::{json, Map, Value};
use tracing::{info, warn};

use crate::config::{NativeConfig, Unserved};

/// The header of a natively answered response.
pub const SERVED_HEADER: &str = "x-eck-served";
/// `extensions.code` of a refusal (ARCHITECTURE D4).
pub const UNSUPPORTED_CODE: &str = "eck_unsupported";

/// Upstream static root fields whose answers are computed from records and
/// would be empty from a Node server without them (`search`).
const RECORD_DERIVED_STATIC_FIELDS: &[&str] = &["search"];

/// What the gateway does with one `POST /graphql`.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// Answered from the store: the JSON body of the response.
    Answer(Value),
    /// A record request that is not served: the JSON body of the refusal.
    Refused(Value),
    /// Not ours (or not served and `ECK_CRM_UNSERVED=forward`): the proxy.
    Forward,
}

pub struct Native {
    store: Arc<dyn Store>,
    workspace: WorkspaceMetadata,
    options: Options,
    unserved: Unserved,
}

impl Native {
    /// Opens the store and the definitions of the configuration. Fails unless
    /// `listen` is a loopback address.
    pub async fn open(config: &NativeConfig, listen: SocketAddr) -> anyhow::Result<Native> {
        check_loopback(listen)?;
        if !config.store.is_dir() {
            bail!(
                "native serving: there is no store at {} (a store directory is made by the importer)",
                config.store.display()
            );
        }
        let text = std::fs::read(&config.definitions)
            .with_context(|| format!("reading {}", config.definitions.display()))?;
        let definitions: Value = serde_json::from_slice(&text)
            .with_context(|| format!("{} is not JSON", config.definitions.display()))?;
        let workspace = workspace_from_api_json(&definitions)
            .map_err(|e| anyhow::anyhow!("the definitions do not load: {e}"))?;
        let store = StandaloneStore::open(
            &config.store,
            StoreOptions {
                query_timeout: Duration::from_secs(30),
            },
        )
        .await
        .with_context(|| format!("opening the store at {}", config.store.display()))?;
        let native = Native::new(
            Arc::new(store),
            workspace,
            &config.objects,
            config.unserved,
            config.text_order,
        )?;
        if config.text_order == TextOrder::CodePoint {
            warn!(
                "ECK_CRM_TEXT_ORDER=code-point: text columns are ordered by code point, which is NOT the                  reference's order (Postgres collation). For measuring that difference only."
            );
        }
        native.ensure_objects().await?;
        match native.unserved {
            Unserved::Forward => warn!(
                "ECK_CRM_UNSERVED=forward: record requests that are not served natively go to the reference \
                 server. For comparison against a reference that holds the same data and for demonstrations; \
                 not a deployment."
            ),
            Unserved::Refuse => info!("record requests that are not served natively are refused (eck_unsupported)"),
        }
        info!(
            store = %config.store.display(),
            objects = ?config.objects,
            "native serving is on"
        );
        Ok(native)
    }

    /// Builds the serving state from an opened store. The names are objects'
    /// singular or plural names; one that names no object is an error.
    pub fn new(
        store: Arc<dyn Store>,
        workspace: WorkspaceMetadata,
        objects: &[String],
        unserved: Unserved,
        text_order: TextOrder,
    ) -> anyhow::Result<Native> {
        let mut served = HashSet::new();
        for name in objects {
            let object = workspace
                .object_by_name_singular(name)
                .or_else(|| workspace.object_by_name_plural(name))
                .with_context(|| format!("native serving: no object named {name:?}"))?;
            if !object.is_active {
                bail!("native serving: the object {name:?} is not active");
            }
            served.insert(object.id);
        }
        Ok(Native {
            store,
            workspace,
            options: Options { served, text_order },
            unserved,
        })
    }

    /// Defines the table of every object at start-up.
    pub async fn ensure_objects(&self) -> anyhow::Result<()> {
        self.executor()
            .ensure_objects()
            .await
            .context("defining the object tables")
    }

    fn executor(&self) -> Executor<'_> {
        Executor {
            store: self.store.as_ref(),
            workspace: &self.workspace,
            options: &self.options,
        }
    }

    fn unserved_verdict(&self, why: String) -> Verdict {
        match self.unserved {
            Unserved::Forward => {
                info!(%why, "forwarded: not served natively");
                Verdict::Forward
            }
            Unserved::Refuse => {
                info!(%why, "refused: not served natively");
                Verdict::Refused(refusal(&why))
            }
        }
    }

    /// Decides one request body of `POST /graphql`.
    pub async fn handle(&self, body: &[u8]) -> Verdict {
        let started = Instant::now();
        let Ok(Value::Object(request)) = serde_json::from_slice::<Value>(body) else {
            // Not a single JSON request object (a batch, a malformed body):
            // not something this layer classifies.
            return Verdict::Forward;
        };
        let Some(query) = request.get("query").and_then(Value::as_str) else {
            return Verdict::Forward;
        };
        let operation_name = request.get("operationName").and_then(Value::as_str);
        let variables = match request.get("variables") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => return Verdict::Forward,
        };

        let document = match parse(query) {
            Ok(document) => document,
            Err(reason) => return self.unserved_verdict(describe(&reason)),
        };
        let options = ClassifyOptions {
            max_root_fields: DEFAULT_MAX_ROOT_FIELDS,
            record_derived_static_fields: RECORD_DERIVED_STATIC_FIELDS,
        };
        let request = match classify(&document, operation_name, &self.workspace, &options) {
            Classification::Forward => return Verdict::Forward,
            Classification::Refuse(reason) => return self.unserved_verdict(describe(&reason)),
            Classification::Records(request) => request,
        };
        for operation in &request.operations {
            if !matches!(
                operation.method,
                ResolverMethod::FindMany | ResolverMethod::FindOne
            ) {
                return self.unserved_verdict(format!(
                    "the {:?} operation `{}`",
                    operation.method, operation.field_name
                ));
            }
        }
        let label = request
            .operations
            .iter()
            .map(|operation| operation.field_name.as_str())
            .collect::<Vec<_>>()
            .join(",");
        match self
            .executor()
            .execute(&request, &document, &variables)
            .await
        {
            Ok(executed) => {
                info!(
                    operation = operation_name.unwrap_or(""),
                    roots = %label,
                    ms = started.elapsed().as_millis() as u64,
                    "served natively"
                );
                let mut body = Map::new();
                body.insert("data".into(), executed.data);
                if !executed.errors.is_empty() {
                    body.insert("errors".into(), Value::Array(executed.errors));
                }
                Verdict::Answer(Value::Object(body))
            }
            Err(ExecError::Unsupported(why)) => self.unserved_verdict(why),
            Err(ExecError::Store(error)) => {
                warn!(%error, "the store failed");
                Verdict::Refused(json!({
                    "errors": [{
                        "message": format!("the store failed: {error}"),
                        "extensions": { "code": "eck_store_error" }
                    }],
                    "data": null
                }))
            }
        }
    }
}

/// Native serving only starts where the gateway cannot be reached from
/// elsewhere: in this mode it does not check who is asking.
pub fn check_loopback(listen: SocketAddr) -> anyhow::Result<()> {
    if listen.ip().is_loopback() {
        Ok(())
    } else {
        bail!(
            "native serving needs a loopback listen address (127.0.0.1 or ::1), not {listen}: \
             in development mode the gateway does not check who is asking"
        )
    }
}

/// The body of a refusal: HTTP 200, a GraphQL error, `extensions.code`
/// `eck_unsupported`, a message that names what was not supported.
pub fn refusal(message: &str) -> Value {
    json!({
        "errors": [{
            "message": format!("not served natively: {message}"),
            "extensions": { "code": UNSUPPORTED_CODE }
        }],
        "data": null
    })
}

fn describe(reason: &RefuseReason) -> String {
    match reason {
        RefuseReason::MixedRootFields(name)
        | RefuseReason::MixedOwnership(name)
        | RefuseReason::UnsupportedOperation(name)
        | RefuseReason::RecordDerivedStaticField(name)
        | RefuseReason::MethodKindMismatch(name)
        | RefuseReason::DuplicateRootField(name)
        | RefuseReason::DuplicateResponseKey(name) => {
            format!("{} `{name}`", reason.label())
        }
        other => other.label().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_serving_refuses_to_start_on_a_non_loopback_address() {
        for ok in ["127.0.0.1:3410", "[::1]:3410", "127.0.0.2:1"] {
            assert!(check_loopback(ok.parse().unwrap()).is_ok(), "{ok}");
        }
        for bad in [
            "0.0.0.0:3410",
            "192.168.1.5:3410",
            "[::]:3410",
            "10.0.0.1:1",
        ] {
            let err = check_loopback(bad.parse().unwrap()).unwrap_err();
            assert!(format!("{err}").contains("loopback"), "{bad}: {err}");
        }
    }

    #[test]
    fn a_refusal_is_http_200_material_with_the_code_and_a_name() {
        let body = refusal("filter operator `startsWith` on `name.firstName`");
        assert_eq!(body["errors"][0]["extensions"]["code"], "eck_unsupported");
        assert!(body["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("startsWith"));
        assert_eq!(body["data"], Value::Null);
    }
}
