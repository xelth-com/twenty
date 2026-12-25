//! Reading from Twenty: the definitions, and an object's records page by
//! page.

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};

use crm_core::metadata::{
    ObjectMetadata, APPLICATIONS_QUERY, FIELDS_QUERY, OBJECTS_QUERY, WORKSPACE_QUERY,
};

use crate::api::{Endpoint, GraphqlErrors, TwentyApi};

/// A GraphQL answer's `data`, or an error that says what the server said.
pub fn data_of(body: &Value, what: &str) -> Result<Value> {
    if let Some(errors) = GraphqlErrors::of(body) {
        bail!("{what}: {}", errors.text());
    }
    body.get("data")
        .cloned()
        .ok_or_else(|| anyhow!("{what}: the answer has no data"))
}

/// Follows a cursor-paged connection of the metadata API to its end and
/// returns every node, and the number of requests that took.
pub(crate) async fn all_nodes(
    api: &dyn TwentyApi,
    query: &str,
    root: &str,
) -> Result<(Vec<Value>, usize)> {
    let mut nodes = Vec::new();
    let mut requests = 0;
    let mut after = Value::Null;
    loop {
        let body = api
            .post(Endpoint::Metadata, query, json!({ "after": after }))
            .await
            .with_context(|| format!("reading {root}"))?;
        requests += 1;
        let data = data_of(&body, root)?;
        let connection = data
            .get(root)
            .ok_or_else(|| anyhow!("{root}: no such key in the answer"))?;
        for edge in connection
            .get("edges")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("{root}: no edges"))?
        {
            nodes.push(edge.get("node").cloned().unwrap_or(Value::Null));
        }
        let page_info = connection.get("pageInfo");
        let more = page_info
            .and_then(|p| p.get("hasNextPage"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let cursor = page_info
            .and_then(|p| p.get("endCursor"))
            .cloned()
            .unwrap_or(Value::Null);
        if !more || cursor.is_null() || cursor == after {
            break;
        }
        after = cursor;
    }
    Ok((nodes, requests))
}

/// The definitions document `crm_core::metadata::workspace_from_api_json`
/// reads: the workspace id, every object, every field and the applications,
/// each as the nodes the API answered with.
pub async fn fetch_definitions(api: &dyn TwentyApi) -> Result<Value> {
    let body = api
        .post(Endpoint::Metadata, WORKSPACE_QUERY, json!({}))
        .await
        .context("reading the workspace")?;
    let workspace = data_of(&body, "currentWorkspace")?;
    let workspace_id = workspace
        .get("currentWorkspace")
        .and_then(|w| w.get("id"))
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("the answer has no workspace id"))?
        .to_string();

    let (objects, _) = all_nodes(api, OBJECTS_QUERY, "objects").await?;
    let (fields, _) = all_nodes(api, FIELDS_QUERY, "fields").await?;

    let body = api
        .post(Endpoint::Metadata, APPLICATIONS_QUERY, json!({}))
        .await
        .context("reading the applications")?;
    // The applications only tell the standard objects from the rest; a key
    // that may not list them does not stop an import.
    let applications = match data_of(&body, "findManyApplications") {
        Ok(data) => data
            .get("findManyApplications")
            .cloned()
            .unwrap_or_else(|| json!([])),
        Err(_) => json!([]),
    };

    Ok(json!({
        "workspaceId": workspace_id,
        "objects": objects,
        "fields": fields,
        "applications": applications,
    }))
}

/// Why an object's records could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadFailure {
    /// The answer says the key may not read this object.
    NotReadable(String),
    /// Anything else: a refused query, a broken answer, an unreachable server.
    Failed(String),
}

impl std::fmt::Display for ReadFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReadFailure::NotReadable(why) => write!(f, "not readable: {why}"),
            ReadFailure::Failed(why) => write!(f, "failed: {why}"),
        }
    }
}

/// One object's records, a page at a time.
pub struct Pager<'a> {
    api: &'a dyn TwentyApi,
    object: String,
    query: String,
    after: Value,
    done: bool,
    pub pages: u64,
    /// `totalCount` of the first page, when the server gave one.
    pub total: Option<u64>,
}

impl<'a> Pager<'a> {
    pub fn new(api: &'a dyn TwentyApi, object: &ObjectMetadata, query: String) -> Self {
        Pager {
            api,
            object: object.name_plural.clone(),
            query,
            after: Value::Null,
            done: false,
            pages: 0,
            total: None,
        }
    }

    /// The next page's record nodes; `None` after the last page.
    pub async fn next_page(&mut self) -> Result<Option<Vec<Value>>, ReadFailure> {
        if self.done {
            return Ok(None);
        }
        let body = self
            .api
            .post(
                Endpoint::Graphql,
                &self.query,
                json!({ "after": self.after }),
            )
            .await
            .map_err(|e| ReadFailure::Failed(e.to_string()))?;
        if let Some(errors) = GraphqlErrors::of(&body) {
            return Err(if errors.is_permission_refusal() {
                ReadFailure::NotReadable(errors.text())
            } else {
                ReadFailure::Failed(errors.text())
            });
        }
        let connection = body
            .get("data")
            .and_then(|d| d.get(&self.object))
            .ok_or_else(|| ReadFailure::Failed("the answer has no data for the object".into()))?;
        let edges = connection
            .get("edges")
            .and_then(Value::as_array)
            .ok_or_else(|| ReadFailure::Failed("the answer has no edges".into()))?;
        self.pages += 1;
        if self.total.is_none() {
            self.total = connection.get("totalCount").and_then(Value::as_u64);
        }
        let nodes: Vec<Value> = edges
            .iter()
            .map(|edge| edge.get("node").cloned().unwrap_or(Value::Null))
            .collect();
        let page_info = connection.get("pageInfo");
        let more = page_info
            .and_then(|p| p.get("hasNextPage"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let cursor = page_info
            .and_then(|p| p.get("endCursor"))
            .cloned()
            .unwrap_or(Value::Null);
        if !more {
            self.done = true;
        } else if cursor.is_null() || cursor == self.after || nodes.is_empty() {
            return Err(ReadFailure::Failed(
                "the server says there is a next page but gives no new cursor".into(),
            ));
        } else {
            self.after = cursor;
        }
        Ok(Some(nodes))
    }
}
