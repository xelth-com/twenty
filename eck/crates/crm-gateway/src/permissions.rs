//! What a caller may do with records (WP-067, part C): the caller's role, found where the identity layer stored it, and its
//! computed permissions, from the stored state the request is answered by ([`crate::snapshot`]).
//!
//! * A session's role is its membership's `role_id`; an API key's role is the `role_id` every key of ours carries (WP-065b: `key
//!   issue` requires one). A caller with neither, a role that is not in the stored state, or one `crm_perm::compute` refuses (three
//!   of the nine recorded roles) has every record request refused by name, with the reason: never a guess.
//! * The computed permissions and the enforcement table go to the executor as its [`crm_exec::Gate`]; the table of
//!   `universalIdentifier`s is the definitions'.

use std::collections::{BTreeMap, HashMap};

use crm_perm::{compute, permission_flags, Computed, FlagDef, Intrinsics, ObjectDef, RoleDef};
use serde_json::Value;
use uuid::Uuid;

use crate::release::contract_text;
use crate::startup::{FLAGS_QUERY, OBJECTS_QUERY, ROLES_QUERY};

/// The workspace's feature flags (`currentWorkspace.featureFlags`), as the stored parts hold them.
const FEATURE_FLAGS_QUERY: &str =
    contract_text!("schema/full-selection/currentWorkspace.part-featureFlags.graphql");

/// By which table permissions are computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Table {
    /// What this server allows.
    Served,
    /// The same with nothing answered off: what the reference itself allows ([`Intrinsics::as_recorded`]).
    Recorded,
}

/// The permission table and the objects' identifiers.
pub(crate) struct Permissions {
    pub(crate) intrinsics: Intrinsics,
    recorded: Intrinsics,
    /// Per object of the workspace, its `universalIdentifier`.
    pub(crate) universal: HashMap<Uuid, String>,
}

impl Permissions {
    /// The table the crate is built with and the identifiers of the definitions' objects.
    pub(crate) fn new(definitions: &Value) -> Result<Permissions, String> {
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
            recorded: intrinsics.as_recorded(),
            intrinsics,
            universal,
        })
    }

    pub(crate) fn table(&self, table: Table) -> &Intrinsics {
        match table {
            Table::Served => &self.intrinsics,
            Table::Recorded => &self.recorded,
        }
    }
}

/// What the stored state says about roles: what [`compute`] reads.
pub(crate) struct RoleInputs {
    /// The answer of `getRoles`: a role is read when it is asked for, so that one that does not read is refused alone.
    roles: Vec<Value>,
    objects: Vec<ObjectDef>,
    catalogue: Vec<FlagDef>,
    feature_flags: BTreeMap<String, bool>,
}

impl RoleInputs {
    pub(crate) fn read(ask: &dyn Fn(&str) -> Result<Value, String>) -> Result<RoleInputs, String> {
        let roles = match ask(ROLES_QUERY)?["getRoles"].take() {
            Value::Array(roles) => roles,
            _ => Vec::new(),
        };
        let catalogue = ask(FLAGS_QUERY)?["getPermissionFlags"]
            .as_array()
            .ok_or("the flag catalogue is not in the stored state")?
            .iter()
            .map(|f| FlagDef::from_json(f).map_err(|r| r.to_string()))
            .collect::<Result<_, _>>()?;
        let objects = ask(OBJECTS_QUERY)?["objects"]["edges"]
            .as_array()
            .ok_or("the object list is not in the stored state")?
            .iter()
            .map(|e| ObjectDef::from_json(&e["node"]).map_err(|r| r.to_string()))
            .collect::<Result<_, _>>()?;
        let feature_flags = ask(FEATURE_FLAGS_QUERY)?["currentWorkspace"]["featureFlags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| Some((f["key"].as_str()?.to_owned(), f["value"].as_bool()?)))
            .collect();
        Ok(RoleInputs {
            roles,
            objects,
            catalogue,
            feature_flags,
        })
    }

    /// The role as the metadata API shows it.
    pub(crate) fn role(&self, role_id: &str) -> Result<&Value, String> {
        self.roles
            .iter()
            .find(|r| r["id"].as_str() == Some(role_id))
            .ok_or_else(|| "the caller's role is not in the stored state".to_owned())
    }

    /// What the role allows; `refused` begins the sentence of a role the rule refuses.
    pub(crate) fn computed(
        &self,
        table: &Intrinsics,
        role_id: &str,
        refused: &str,
    ) -> Result<Computed, String> {
        let role = RoleDef::from_json(self.role(role_id)?).map_err(|r| r.to_string())?;
        compute(
            table,
            &role,
            &self.objects,
            &self.catalogue,
            &self.feature_flags,
        )
        .map_err(|r| format!("{refused}: {r}"))
    }

    /// The permission flags of a role alone; the chats' flag is among them, as in the reference.
    pub(crate) fn flags(&self, table: &Intrinsics, role_id: &str) -> Result<Vec<String>, String> {
        let role = RoleDef::from_json(self.role(role_id)?).map_err(|r| r.to_string())?;
        permission_flags(table, &role, &self.catalogue, &self.feature_flags)
            .map_err(|r| format!("the rights of this caller are not known: {r}"))
    }
}
