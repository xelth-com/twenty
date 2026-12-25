//! What a caller may do with records (WP-067, part C): the caller's role, found where the identity layer stored it, and its
//! computed permissions, **per request, from the stored state** (no cache to go stale).
//!
//! * A session's role is its membership's `role_id`; an API key's role is the `role_id` every key of ours carries (WP-065b: `key
//!   issue` requires one). A caller with neither, a role that is not in the stored state, or one `crm_perm::compute` refuses (three
//!   of the nine recorded roles) has every record request refused by name, with the reason: never a guess.
//! * The computed permissions and the enforcement table go to the executor as its [`crm_exec::Gate`]; the table of
//!   `universalIdentifier`s is the definitions' (`Native::open`).

use std::collections::{BTreeMap, HashMap};

use crm_perm::{compute, permission_flags, Computed, FlagDef, Intrinsics, ObjectDef, RoleDef};
use serde_json::Value;
use uuid::Uuid;

use crate::release::contract_text;
use crate::startup::{FLAGS_QUERY, OBJECTS_QUERY, ROLES_QUERY};
use crate::state::StateServing;

/// The workspace's feature flags (`currentWorkspace.featureFlags`), as the stored parts hold them.
const FEATURE_FLAGS_QUERY: &str =
    contract_text!("schema/full-selection/currentWorkspace.part-featureFlags.graphql");

/// The permission table and the objects' identifiers.
pub struct Permissions {
    pub intrinsics: Intrinsics,
    /// Per object of the workspace, its `universalIdentifier`.
    pub universal: HashMap<Uuid, String>,
    /// **Tests only** (cargo feature `test-hooks`, which the crate's own tests turn on and no binary does): the permissions every
    /// caller gets, whatever its role, so that a test of something else (identity, the actor of a write) needs no stored state.
    #[cfg(feature = "test-hooks")]
    fixed: Option<Computed>,
}

impl Permissions {
    /// The table the crate is built with and the identifiers of the definitions' objects.
    pub fn new(definitions: &Value) -> Result<Permissions, String> {
        let intrinsics = Intrinsics::builtin()
            .map_err(|e| e.to_string())?
            .with_fields(definitions);
        let mut universal = HashMap::new();
        for object in definitions["objects"].as_array().into_iter().flatten() {
            let (Some(id), Some(uid)) = (
                object["id"].as_str().and_then(|s| s.parse::<Uuid>().ok()),
                object["universalIdentifier"].as_str(),
            ) else {
                // an object without one is not asked about: the first request that touches it is refused by name
                continue;
            };
            universal.insert(id, uid.to_owned());
        }
        Ok(Permissions {
            intrinsics,
            universal,
            #[cfg(feature = "test-hooks")]
            fixed: None,
        })
    }

    /// Tests only: every caller gets these permissions (see the field).
    #[cfg(feature = "test-hooks")]
    #[doc(hidden)]
    pub fn fixed_for_tests(mut self, computed: Computed) -> Permissions {
        self.fixed = Some(computed);
        self
    }

    /// The same with nothing answered off: what the reference itself allows ([`Intrinsics::as_recorded`]).
    pub(crate) fn as_recorded(&self) -> Permissions {
        Permissions {
            intrinsics: self.intrinsics.as_recorded(),
            universal: self.universal.clone(),
            #[cfg(feature = "test-hooks")]
            fixed: self.fixed.clone(),
        }
    }

    /// The fixed permissions of a test, if any.
    #[cfg(feature = "test-hooks")]
    pub(crate) fn fixed(&self) -> Option<&Computed> {
        self.fixed.as_ref()
    }

    /// The computed permissions of a role, from the stored state.
    pub async fn computed_for_role(
        &self,
        state: &StateServing,
        role_id: &str,
    ) -> Result<Computed, String> {
        let role = role_of(state, role_id).await?;
        let catalogue = catalogue_of(state).await?;
        let objects: Vec<ObjectDef> = state.ask(OBJECTS_QUERY).await?["objects"]["edges"]
            .as_array()
            .ok_or("the object list is not in the stored state")?
            .iter()
            .map(|e| ObjectDef::from_json(&e["node"]).map_err(|r| r.to_string()))
            .collect::<Result<_, _>>()?;
        let feature_flags = feature_flags_of(state).await?;
        compute(
            &self.intrinsics,
            &role,
            &objects,
            &catalogue,
            &feature_flags,
        )
        .map_err(|r| format!("records are refused to this caller: {r}"))
    }
}

/// The permission flags of a role alone, from the stored state; the chats' flag is among them, as in the reference.
pub(crate) async fn flags_for_role(
    intrinsics: &Intrinsics,
    state: &StateServing,
    role_id: &str,
) -> Result<Vec<String>, String> {
    permission_flags(
        intrinsics,
        &role_of(state, role_id).await?,
        &catalogue_of(state).await?,
        &feature_flags_of(state).await?,
    )
    .map_err(|r| format!("the rights of this caller are not known: {r}"))
}

async fn role_of(state: &StateServing, role_id: &str) -> Result<RoleDef, String> {
    let roles = state.ask(ROLES_QUERY).await?;
    let role = roles["getRoles"]
        .as_array()
        .and_then(|all| all.iter().find(|r| r["id"].as_str() == Some(role_id)))
        .ok_or("the caller's role is not in the stored state")?;
    RoleDef::from_json(role).map_err(|r| r.to_string())
}

async fn catalogue_of(state: &StateServing) -> Result<Vec<FlagDef>, String> {
    state.ask(FLAGS_QUERY).await?["getPermissionFlags"]
        .as_array()
        .ok_or("the flag catalogue is not in the stored state")?
        .iter()
        .map(|f| FlagDef::from_json(f).map_err(|r| r.to_string()))
        .collect()
}

async fn feature_flags_of(state: &StateServing) -> Result<BTreeMap<String, bool>, String> {
    let flags = state.ask(FEATURE_FLAGS_QUERY).await?;
    Ok(flags["currentWorkspace"]["featureFlags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| Some((f["key"].as_str()?.to_owned(), f["value"].as_bool()?)))
        .collect())
}
