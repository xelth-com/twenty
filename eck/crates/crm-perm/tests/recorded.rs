//! The rule of `crm-perm` against the five recorded answers of `GetCurrentUser` (WP-066, WP-071): Object-restricted (the demo user),
//! Admin, Guest, Member and Impersonate-only, session `01-navigation` of each, and the eight roles of `getRoles`. Each clause of the rule has a
//! test; each refusal has one. Nothing here is a hand-made expected value: the expectations are the recorded answers.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crm_perm::{
    compute, permission_flags, Computed, FlagDef, Intrinsics, ObjectDef, Refusal, RoleDef,
};
use serde_json::Value;

fn eck(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

fn recorded(file: &str, operation: &str) -> Value {
    let text = std::fs::read_to_string(eck(file)).expect("a committed corpus file");
    for line in text.lines().filter(|l| l.contains(operation)) {
        let record: Value = serde_json::from_str(line).expect("a recorded line");
        if record["request"]["body"]["operationName"] == operation {
            return record["response"]["body"]["data"].clone();
        }
    }
    panic!("no {operation} in {file}");
}

struct Fixtures {
    roles: Vec<Value>,
    catalogue: Vec<FlagDef>,
    objects: Vec<ObjectDef>,
    feature_flags: BTreeMap<String, bool>,
    /// caller -> (role label, the recorded currentUserWorkspace)
    callers: Vec<(&'static str, &'static str, Value)>,
}

const CALLERS: [(&str, &str, &str); 5] = [
    (
        "object-restricted",
        "Object-restricted",
        "corpus/v2.74.0/01-navigation.jsonl",
    ),
    (
        "admin",
        "Admin",
        "corpus/v2.74.0-callers/admin/01-navigation.jsonl",
    ),
    (
        "guest",
        "Guest",
        "corpus/v2.74.0-callers/guest/01-navigation.jsonl",
    ),
    (
        "member",
        "Member",
        "corpus/v2.74.0-callers/member/01-navigation.jsonl",
    ),
    (
        "impersonate-only",
        "Impersonate-only",
        "corpus/v2.74.0-callers/impersonate-only/01-navigation.jsonl",
    ),
];

fn fixtures() -> Fixtures {
    let roles: Value = serde_json::from_str(
        &std::fs::read_to_string(eck(
            "contract/v2.74.0/non-record-state/getRoles.session.json",
        ))
        .expect("getRoles"),
    )
    .expect("json");
    let flags: Value = serde_json::from_str(
        &std::fs::read_to_string(eck(
            "contract/v2.74.0/non-record-state/getPermissionFlags.session.json",
        ))
        .expect("getPermissionFlags"),
    )
    .expect("json");
    let catalogue = flags["data"]["getPermissionFlags"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|f| FlagDef::from_json(f).expect("a flag"))
        .collect();
    let omi = recorded(CALLERS[0].2, "ObjectMetadataItems");
    let objects = omi["objects"]["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .map(|e| ObjectDef::from_json(&e["node"]).expect("an object"))
        .collect();
    let mut callers = Vec::new();
    let mut feature_flags = BTreeMap::new();
    for (caller, label, file) in CALLERS {
        let user = recorded(file, "GetCurrentUser");
        let cu = &user["currentUser"];
        if caller == "object-restricted" {
            for f in cu["currentWorkspace"]["featureFlags"]
                .as_array()
                .expect("flags")
            {
                feature_flags.insert(
                    f["key"].as_str().expect("key").to_owned(),
                    f["value"].as_bool().expect("value"),
                );
            }
        }
        callers.push((caller, label, cu["currentUserWorkspace"].clone()));
    }
    Fixtures {
        roles: roles["data"]["getRoles"].as_array().expect("roles").clone(),
        catalogue,
        objects,
        feature_flags,
        callers,
    }
}

fn role(f: &Fixtures, label: &str) -> RoleDef {
    let v = f
        .roles
        .iter()
        .find(|r| r["label"] == label)
        .unwrap_or_else(|| panic!("no role {label}"));
    RoleDef::from_json(v).expect("a role")
}

fn run(f: &Fixtures, role: &RoleDef) -> Result<Computed, Refusal> {
    let rule_fields: Value = serde_json::from_str(
        &std::fs::read_to_string(eck("contract/v2.74.0/permissions/row-rule-fields.json"))
            .expect("the fields"),
    )
    .expect("json");
    compute(
        &Intrinsics::builtin()
            .expect("table")
            .with_fields(&rule_fields)
            .as_recorded(),
        role,
        &f.objects,
        &f.catalogue,
        &f.feature_flags,
    )
}

fn names(
    f: &Fixtures,
    c: &Computed,
    get: impl Fn(&crm_perm::ObjectPermissions) -> bool,
) -> Vec<String> {
    let by_id: BTreeMap<&str, &str> = f
        .objects
        .iter()
        .map(|o| (o.id.as_str(), o.universal_identifier.as_str()))
        .collect();
    c.objects
        .iter()
        .filter(|o| get(o))
        .map(|o| by_id[o.object_id.as_str()].to_owned())
        .collect()
}

fn by_uid<'a>(f: &Fixtures, c: &'a Computed, uid: &str) -> &'a crm_perm::ObjectPermissions {
    let id = &f
        .objects
        .iter()
        .find(|o| o.universal_identifier == uid)
        .expect("an object")
        .id;
    c.objects
        .iter()
        .find(|o| &o.object_id == id)
        .expect("computed")
}

#[test]
fn the_five_recorded_answers_are_reproduced_exactly() {
    let f = fixtures();
    let table: Value = serde_json::from_str(crm_perm::INTRINSICS).unwrap();
    let mut ruled = 0;
    for (caller, label, recorded) in &f.callers {
        let computed = run(&f, &role(&f, label)).unwrap_or_else(|r| panic!("{caller}: {r}"));
        // the flags, in the order recorded
        let flags: Vec<&str> = recorded["permissionFlags"]
            .as_array()
            .expect("flags")
            .iter()
            .map(|x| x.as_str().expect("flag"))
            .collect();
        assert_eq!(
            computed.permission_flags, flags,
            "{caller}: permission flags"
        );
        // the objects, in the order recorded, every number and both lists
        let objects = recorded["objectRecordsPermissions"]
            .as_array()
            .expect("objects");
        assert_eq!(
            computed.objects.len(),
            objects.len(),
            "{caller}: number of objects"
        );
        for (mine, theirs) in computed.objects.iter().zip(objects) {
            let text = |k: &str| -> Vec<String> {
                theirs[k]
                    .as_array()
                    .expect("a list")
                    .iter()
                    .map(|x| x.as_str().expect("id").to_owned())
                    .collect()
            };
            assert_eq!(
                mine.object_id,
                theirs["objectMetadataId"].as_str().expect("id"),
                "{caller}: order"
            );
            let five = [
                (mine.can_create, "canCreateAllRecords"),
                (mine.can_read, "canReadAllRecords"),
                (mine.can_update, "canUpdateAllRecords"),
                (mine.can_soft_delete, "canSoftDeleteAllRecords"),
                (mine.can_destroy, "canDestroyAllRecords"),
                (mine.can_read_some, "canReadSomeRecords"),
            ];
            for (value, key) in five {
                assert_eq!(
                    value,
                    theirs[key].as_bool().expect("bool"),
                    "{caller}: {} {key}",
                    mine.object_id
                );
            }
            assert_eq!(
                mine.unreadable_fields,
                text("unreadableFields"),
                "{caller}: {} unreadableFields",
                mine.object_id
            );
            assert_eq!(
                mine.uneditable_fields,
                text("uneditableFields"),
                "{caller}: {} uneditableFields",
                mine.object_id
            );
            // the rule over the rows: told in the recorded shape, or named in the table as one this server cannot tell
            let uid = &f
                .objects
                .iter()
                .find(|o| o.id == mine.object_id)
                .unwrap()
                .universal_identifier;
            let entry = table["objects"]
                .as_array()
                .unwrap()
                .iter()
                .find(|o| o["universalIdentifier"] == uid.as_str());
            let not_told = entry.is_some_and(|e| e["rules_not_told"] == true);
            match (&mine.rule, theirs["rowLevelRecordsPermissions"].as_array()) {
                (None, None) => {}
                (None, Some(_)) => assert!(not_told, "{caller}: {uid} has a rule"),
                (Some(_), None) => panic!("{caller}: {uid} has no rule"),
                (Some(rule), Some(recorded)) => {
                    ruled += 1;
                    let [recorded] = recorded.as_slice() else {
                        panic!("{caller}: {uid} has one rule")
                    };
                    for (value, key) in [
                        (rule.can_create, "canCreateRecords"),
                        (true, "canReadRecords"),
                        (rule.can_update, "canUpdateRecords"),
                        (rule.can_soft_delete, "canSoftDeleteRecords"),
                        (rule.can_destroy, "canDestroyRecords"),
                    ] {
                        assert_eq!(recorded[key], value, "{caller}: {uid} {key}");
                    }
                    let field = rule.empty_field.as_ref().expect("the field of the rule");
                    assert_eq!(recorded["predicates"][0]["fieldMetadataId"], field.as_str());
                    assert_eq!(recorded["predicates"][0]["operand"], "IS_EMPTY");
                }
            }
        }
    }
    assert_eq!(ruled, 10); // the attachments and the call recordings, five callers
}

// ---- clause 1: the flags --------------------------------------------------------------------------------------------

#[test]
fn clause_1_settings_flags_follow_can_update_all_settings_and_tool_flags_follow_can_access_all_tools(
) {
    let f = fixtures();
    let mut r = role(&f, "Member"); // tools only
    let tools = run(&f, &r).unwrap().permission_flags;
    assert_eq!(tools.len(), 12);
    r.can_update_all_settings = true;
    assert_eq!(run(&f, &r).unwrap().permission_flags.len(), 27);
    r.can_access_all_tools = false;
    r.can_access_all_agent_chat_channels = false; // the two must agree (clause 3)
    let settings = run(&f, &r).unwrap().permission_flags;
    assert_eq!(settings.len(), 15);
    assert!(settings.iter().all(|s| !tools.contains(s)));
    r.can_update_all_settings = false;
    assert!(run(&f, &r).unwrap().permission_flags.is_empty());
}

#[test]
fn clause_1_a_role_adds_the_flags_of_its_own_and_an_unknown_one_is_refused() {
    let f = fixtures();
    let mut r = role(&f, "Guest");
    r.own_flags = vec!["WORKFLOWS".into()];
    let c = run(&f, &r).unwrap();
    assert_eq!(c.permission_flags, ["WORKFLOWS"]);
    r.own_flags = vec!["NOT_IN_THE_CATALOGUE".into()];
    assert!(refusal_of(&f, &r).contains("NOT_IN_THE_CATALOGUE"));
}

// ---- clause 2: a non-system object follows the role ----------------------------------------------------------------

#[test]
fn clause_2_a_non_system_object_follows_the_role_and_create_follows_update() {
    let f = fixtures();
    let mut r = role(&f, "Guest");
    let listed = uid_of_class_all("role");
    let company = f
        .objects
        .iter()
        .find(|o| !o.is_system && listed.contains(&o.universal_identifier))
        .expect("a standard object that is not a system one")
        .universal_identifier
        .as_str();
    let guest = run(&f, &r).unwrap();
    let c = by_uid(&f, &guest, company);
    assert_eq!(
        (
            c.can_create,
            c.can_read,
            c.can_update,
            c.can_soft_delete,
            c.can_destroy
        ),
        (false, true, false, false, false)
    );
    r.can_update_all = true;
    r.can_soft_delete_all = true;
    r.can_destroy_all = true;
    let c = by_uid(&f, &run(&f, &r).unwrap(), company).clone();
    assert_eq!(
        (
            c.can_create,
            c.can_read,
            c.can_update,
            c.can_soft_delete,
            c.can_destroy
        ),
        (true, true, true, true, true)
    );
}

#[test]
fn clause_2_an_object_permission_replaces_the_roles_values_for_that_object() {
    let f = fixtures();
    let r = role(&f, "Object-restricted");
    let own: Vec<_> = r
        .object_permissions
        .iter()
        .filter(|p| {
            f.objects
                .iter()
                .any(|o| o.id == p.object_id && !o.is_system)
        })
        .collect();
    assert_eq!((r.object_permissions.len(), own.len()), (17, 2));
    let c = run(&f, &r).unwrap();
    let rocket = own.iter().find(|p| p.read == Some(false)).expect("rocket");
    let pet = own.iter().find(|p| p.read == Some(true)).expect("pet");
    let one = |id: &str| {
        c.objects
            .iter()
            .find(|o| o.object_id == id)
            .expect("computed")
    };
    let (rk, pt) = (one(&rocket.object_id), one(&pet.object_id));
    assert_eq!(
        (
            rk.can_create,
            rk.can_read,
            rk.can_update,
            rk.can_soft_delete,
            rk.can_destroy
        ),
        (false, false, false, false, false)
    );
    assert_eq!(
        (
            pt.can_create,
            pt.can_read,
            pt.can_update,
            pt.can_soft_delete,
            pt.can_destroy
        ),
        (false, true, false, false, false)
    );
}

#[test]
fn clause_2_create_follows_update_only_with_the_feature_flag_off() {
    let mut f = fixtures();
    f.feature_flags
        .insert("IS_CREATE_RECORDS_PERMISSION_ENABLED".into(), true);
    let err = run(&f, &role(&f, "Admin")).unwrap_err();
    assert!(
        err.0.contains("IS_CREATE_RECORDS_PERMISSION_ENABLED"),
        "{err}"
    );
}

// ---- clause 3: a system object is the table's ----------------------------------------------------------------------

fn uid_where(wanted: impl Fn(&Value) -> bool) -> String {
    let table: Value = serde_json::from_str(crm_perm::INTRINSICS).expect("json");
    let entry = table["objects"]
        .as_array()
        .expect("objects")
        .iter()
        .find(|o| wanted(o));
    entry.expect("an entry")["universalIdentifier"]
        .as_str()
        .expect("uid")
        .to_owned()
}

fn told(o: &crm_perm::ObjectPermissions) -> [bool; 6] {
    [
        o.can_create,
        o.can_read,
        o.can_update,
        o.can_soft_delete,
        o.can_destroy,
        o.can_read_some,
    ]
}

#[test]
fn clause_3_a_system_object_follows_the_role_and_a_denied_one_does_not() {
    let f = fixtures();
    let guest = run(&f, &role(&f, "Guest")).unwrap();
    let admin = run(&f, &role(&f, "Admin")).unwrap();
    let denied = uid_where(|o| o["class"] == "denied");
    for c in [&guest, &admin] {
        assert_eq!(told(by_uid(&f, c, &denied)), [false; 6]);
    }
    let plain = f
        .objects
        .iter()
        .find(|o| {
            o.is_system
                && uid_of_class_all("role").contains(&o.universal_identifier)
                && !role(&f, "Admin")
                    .object_permissions
                    .iter()
                    .any(|p| p.object_id == o.id)
        })
        .expect("a system object no role mentions");
    let uid = plain.universal_identifier.as_str();
    assert_eq!(told(by_uid(&f, &admin, uid)), [true; 6]);
    assert_eq!(
        told(by_uid(&f, &guest, uid)),
        [false, true, false, false, false, true]
    );
}

fn uid_of_class_all(class: &str) -> Vec<String> {
    let table: Value = serde_json::from_str(crm_perm::INTRINSICS).expect("json");
    table["objects"]
        .as_array()
        .expect("objects")
        .iter()
        .filter(|o| o["class"] == class)
        .map(|o| o["universalIdentifier"].as_str().expect("uid").to_owned())
        .collect()
}

#[test]
fn clause_3_an_object_read_in_part_is_read_by_everybody_whose_role_refuses_it() {
    let f = fixtures();
    let uid = uid_where(|o| o["some"] == true);
    let id = &f
        .objects
        .iter()
        .find(|o| o.universal_identifier == uid)
        .unwrap()
        .id;
    for label in ["Admin", "Guest"] {
        let mut r = role(&f, label);
        let c = run(&f, &r).unwrap();
        assert_eq!(
            told(by_uid(&f, &c, &uid)),
            [false, false, false, false, false, true]
        );
        r.object_permissions.retain(|p| &p.object_id != id);
        assert!(refusal_of(&f, &r).contains("read in part"));
    }
}

#[test]
fn clause_3_what_comes_with_a_flag_this_server_does_not_serve_is_nobodys() {
    let f = fixtures();
    let uid = uid_where(|o| o["create_with"].is_object());
    let admin = role(&f, "Admin");
    let recorded = run(&f, &admin).unwrap();
    assert!(by_uid(&f, &recorded, &uid).can_create);
    let served = compute(
        &Intrinsics::builtin().unwrap(),
        &admin,
        &f.objects,
        &f.catalogue,
        &f.feature_flags,
    )
    .unwrap();
    assert_eq!(told(by_uid(&f, &served, &uid)), [false; 6]);
}

#[test]
fn clause_3_a_gated_system_object_needs_its_flag() {
    let f = fixtures();
    let mut member = role(&f, "Member");
    let gated: Vec<String> = {
        let table: Value = serde_json::from_str(crm_perm::INTRINSICS).unwrap();
        table["objects"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|o| o["class"] == "gated")
            .map(|o| o["universalIdentifier"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(gated.len(), 2);
    let before = run(&f, &member).unwrap();
    member.can_update_all_settings = true; // the settings flags: WORKFLOWS and WORKSPACE_MEMBERS among them
    let after = run(&f, &member).unwrap();
    let changed = |uid: &str| {
        let (a, b) = (by_uid(&f, &before, uid), by_uid(&f, &after, uid));
        (a.can_read, a.can_update, b.can_read, b.can_update)
    };
    let mut seen = Vec::new();
    for uid in &gated {
        seen.push(changed(uid));
    }
    // the workflow runs: nothing, then everything; the workspace members: read stays, writes appear
    assert!(seen.contains(&(false, false, true, true)));
    assert!(seen.contains(&(true, false, true, true)));
}

#[test]
fn clause_3_a_gate_whose_two_candidate_causes_disagree_is_refused() {
    let f = fixtures();
    let mut r = role(&f, "Member");
    r.can_access_all_agent_chat_channels = false; // has the AI flag, has not the channels
    let err = run(&f, &r).unwrap_err();
    assert!(
        err.0.contains("canAccessAllAgentChatChannels") && err.0.contains("disagree"),
        "{err}"
    );
}

// ---- clause 4: fields -----------------------------------------------------------------------------------------------

#[test]
fn clause_4_field_lists_are_the_roles_field_permissions_and_the_search_vectors_in_the_objects_order(
) {
    let f = fixtures();
    let r = role(&f, "Object-restricted");
    assert_eq!(r.field_permissions.len(), 2);
    let c = run(&f, &r).unwrap();
    let cannot_read_nor_update = r
        .field_permissions
        .iter()
        .find(|p| p.can_read == Some(false))
        .unwrap();
    let cannot_update = r
        .field_permissions
        .iter()
        .find(|p| p.can_read.is_none())
        .unwrap();
    let o = c
        .objects
        .iter()
        .find(|o| o.object_id == cannot_read_nor_update.object_id)
        .unwrap();
    assert_eq!(
        o.unreadable_fields,
        vec![cannot_read_nor_update.field_id.clone()]
    );
    assert!(o
        .uneditable_fields
        .contains(&cannot_read_nor_update.field_id));
    let o = c
        .objects
        .iter()
        .find(|o| o.object_id == cannot_update.object_id)
        .unwrap();
    assert!(o.unreadable_fields.is_empty());
    assert!(o.uneditable_fields.contains(&cannot_update.field_id));
    // every object lists its search vector
    for obj in &f.objects {
        let computed = c.objects.iter().find(|x| x.object_id == obj.id).unwrap();
        for field in obj.fields.iter().filter(|x| x.field_type == "TS_VECTOR") {
            assert!(
                computed.uneditable_fields.contains(&field.id),
                "{}",
                obj.universal_identifier
            );
        }
    }
}

// ---- clause 5: the order -----------------------------------------------------------------------------------------------

#[test]
fn clause_5_the_tables_objects_come_first_and_the_others_by_creation_time() {
    let f = fixtures();
    let admin = run(&f, &role(&f, "Admin")).unwrap();
    let uids = names(&f, &admin, |_| true);
    let table: Value = serde_json::from_str(crm_perm::INTRINSICS).unwrap();
    let listed = |after: bool| -> Vec<&str> {
        table["objects"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|o| (o["after_others"] == true) == after)
            .map(|o| o["universalIdentifier"].as_str().unwrap())
            .collect()
    };
    let (first, last) = (listed(false), listed(true));
    assert!(!last.is_empty());
    assert_eq!(&uids[..first.len()], &first[..]);
    assert_eq!(&uids[uids.len() - last.len()..], &last[..]);
    let later: Vec<&ObjectDef> = uids[first.len()..uids.len() - last.len()]
        .iter()
        .map(|u| {
            f.objects
                .iter()
                .find(|o| &o.universal_identifier == u)
                .unwrap()
        })
        .collect();
    assert!(!later.is_empty());
    assert!(later.windows(2).all(|w| w[0].created_at <= w[1].created_at));
}

// ---- the refusals -----------------------------------------------------------------------------------------------------

fn refusal_of(f: &Fixtures, r: &RoleDef) -> String {
    run(f, r).unwrap_err().0
}

#[test]
fn a_permission_related_feature_flag_that_is_on_is_refused() {
    for flag in [
        "IS_ACCESS_GROUPS_ENABLED",
        "IS_PRIVATE_RECORDS_ENABLED",
        "IS_PERMISSION_TABLES_ENABLED",
        "IS_RECORD_LEVEL_SHARING_ENABLED",
        "IS_ROW_LEVEL_PERMISSION_RELATION_HOP_ENABLED",
    ] {
        let mut f = fixtures();
        f.feature_flags.insert(flag.into(), true);
        assert!(refusal_of(&f, &role(&f, "Admin")).contains(flag));
    }
}

#[test]
fn a_role_with_row_level_permissions_is_refused() {
    let f = fixtures();
    let mut r = role(&f, "Admin");
    r.has_row_level = true;
    assert!(refusal_of(&f, &r).contains("row-level"));
    let mut v = f
        .roles
        .iter()
        .find(|x| x["label"] == "Admin")
        .unwrap()
        .clone();
    v["rowLevelPermissionPredicates"] = serde_json::json!([{ "id": "x" }]);
    assert!(RoleDef::from_json(&v).unwrap().has_row_level);
}

#[test]
fn a_role_that_cannot_read_all_records_is_refused() {
    let f = fixtures();
    let mut r = role(&f, "Admin");
    r.can_read_all = false;
    assert!(refusal_of(&f, &r).contains("cannot read all records"));
}

#[test]
fn a_role_whose_records_are_refused_still_has_its_flags() {
    let f = fixtures();
    let intrinsics = Intrinsics::builtin().unwrap();
    let mut r = role(&f, "Guest");
    r.can_read_all = false;
    r.has_row_level = true;
    let held = |r: &RoleDef| permission_flags(&intrinsics, r, &f.catalogue, &f.feature_flags);
    assert_eq!(held(&r).unwrap(), Vec::<String>::new());
    r.own_flags = vec!["ROLES".into()];
    assert!(refusal_of(&f, &r).contains("row-level"));
    assert_eq!(held(&r).unwrap(), ["ROLES"]);
    r.can_update_all_settings = true;
    assert!(held(&r).unwrap().contains(&"WORKSPACE".into()));
    r.own_flags = vec!["NOT_IN_THE_CATALOGUE".into()];
    assert!(held(&r).is_err());
}

#[test]
fn a_role_whose_write_settings_differ_is_refused() {
    let f = fixtures();
    let mut r = role(&f, "Admin");
    r.can_destroy_all = false;
    assert!(refusal_of(&f, &r).contains("differ"));
}

#[test]
fn an_object_permission_in_a_shape_no_recorded_role_has_is_refused() {
    let f = fixtures();
    for (read, update) in [
        (Some(true), Some(true)),
        (None, Some(false)),
        (Some(false), Some(true)),
    ] {
        let mut r = role(&f, "Object-restricted");
        r.object_permissions[0].read = read;
        r.object_permissions[0].update = update;
        r.object_permissions[0].soft_delete = update;
        r.object_permissions[0].destroy = update;
        assert!(
            refusal_of(&f, &r).contains("no recorded role has"),
            "{read:?} {update:?}"
        );
    }
    let mut r = role(&f, "Object-restricted");
    r.object_permissions[0].carries_more = true;
    assert!(refusal_of(&f, &r).contains("no recorded one does"));
}

#[test]
fn a_field_permission_in_a_shape_no_recorded_role_has_is_refused() {
    let f = fixtures();
    for (read, update) in [
        (Some(true), Some(false)),
        (None, Some(true)),
        (Some(false), None),
        (None, None),
    ] {
        let mut r = role(&f, "Object-restricted");
        r.field_permissions[0].can_read = read;
        r.field_permissions[0].can_update = update;
        assert!(
            refusal_of(&f, &r).contains("shape no recorded role has"),
            "{read:?} {update:?}"
        );
    }
}

#[test]
fn a_field_permission_on_a_system_object_or_a_permission_on_an_unknown_object_is_refused() {
    let f = fixtures();
    let system = f.objects.iter().find(|o| o.is_system).unwrap().clone();
    let mut r = role(&f, "Object-restricted");
    r.field_permissions[0].object_id = system.id.clone();
    assert!(refusal_of(&f, &r).contains("system object"));
    let mut r = role(&f, "Object-restricted");
    r.object_permissions[0].object_id = "00000000-0000-0000-0000-000000000000".into();
    assert!(refusal_of(&f, &r).contains("does not have"));
}

#[test]
fn a_system_object_the_table_does_not_know_is_refused() {
    let f = fixtures();
    let mut table: Value = serde_json::from_str(crm_perm::INTRINSICS).unwrap();
    let list = table["objects"].as_array_mut().unwrap();
    let at = list.iter().position(|o| o["some"] == true).unwrap();
    list.remove(at);
    let intr = Intrinsics::parse(&table.to_string()).unwrap();
    let err = compute(
        &intr,
        &role(&f, "Admin"),
        &f.objects,
        &f.catalogue,
        &f.feature_flags,
    )
    .unwrap_err();
    assert!(
        err.0
            .contains("system object the recorded answers do not show"),
        "{err}"
    );
}

#[test]
fn an_inactive_or_a_remote_object_is_refused() {
    let mut f = fixtures();
    f.objects[0].is_active = false;
    assert!(refusal_of(&f, &role(&f, "Admin")).contains("inactive"));
    let mut f = fixtures();
    f.objects[0].is_remote = true;
    assert!(refusal_of(&f, &role(&f, "Admin")).contains("remote"));
}

#[test]
fn a_malformed_input_is_a_refusal_and_not_a_panic() {
    assert!(RoleDef::from_json(&serde_json::json!({})).is_err());
    assert!(ObjectDef::from_json(&serde_json::json!({ "id": "x" })).is_err());
    assert!(FlagDef::from_json(&serde_json::json!([])).is_err());
    assert!(Intrinsics::parse("not json").is_err());
    assert!(Intrinsics::parse(r#"{"objects": [{"universalIdentifier": "a", "order": 0, "class": "mystery", "uneditable": "all"}], "feature_flags_observed_false": []}"#).is_err());
}

// ---- a damaged table or catalogue refuses; it never weakens a rule ------------------------------------------------------

#[test]
fn a_non_text_entry_in_the_table_is_a_refusal_not_a_skipped_entry() {
    let table: Value = serde_json::from_str(crm_perm::INTRINSICS).unwrap();
    // feature_flags_observed_false: a flag that is not text would leave a permission-related flag unchecked
    let mut t = table.clone();
    t["feature_flags_observed_false"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!(7));
    assert!(Intrinsics::parse(&t.to_string())
        .unwrap_err()
        .0
        .contains("feature_flags_observed_false"));
    let mut t = table.clone();
    t["feature_flags_observed_false"] = serde_json::json!("IS_X");
    assert!(Intrinsics::parse(&t.to_string()).is_err());
    // must_agree_with: a setting that is not text would leave a gate's two causes unchecked
    let mut t = table.clone();
    let gated = t["objects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|o| o["create_with"].is_object())
        .unwrap();
    gated["create_with"]["must_agree_with"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!(null));
    assert!(Intrinsics::parse(&t.to_string())
        .unwrap_err()
        .0
        .contains("must_agree_with"));
    let mut t = table.clone();
    let gated = t["objects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|o| o["create_with"].is_object())
        .unwrap();
    gated["create_with"]["must_agree_with"] = serde_json::json!("canAccessAllTools");
    assert!(Intrinsics::parse(&t.to_string()).is_err());
    // all_except: a field that is not text would make that field uneditable by the rule "all but these"
    let mut t = table.clone();
    let except = t["objects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|o| o["uneditable"].is_object())
        .unwrap();
    except["uneditable"]["all_except"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!(1));
    assert!(Intrinsics::parse(&t.to_string())
        .unwrap_err()
        .0
        .contains("all_except"));
    // the untouched table still parses
    assert!(Intrinsics::parse(&table.to_string()).is_ok());
}

#[test]
fn a_catalogue_flag_of_an_unknown_type_is_refused_not_skipped() {
    let mut f = fixtures();
    f.catalogue.push(FlagDef {
        key: "SOMETHING_NEW".into(),
        kind: "billing".into(),
    });
    let err = refusal_of(&f, &role(&f, "Admin"));
    assert!(err.contains("neither settings nor tool"), "{err}");
}

#[test]
fn each_of_the_eight_roles_is_computed_or_refused_by_name_and_the_five_recorded_ones_are_computed()
{
    let f = fixtures();
    let mut computed = Vec::new();
    let mut refused = Vec::new();
    for v in &f.roles {
        let label = v["label"].as_str().unwrap().to_owned();
        let role = RoleDef::from_json(v).unwrap();
        match run(&f, &role) {
            Ok(c) => {
                assert_eq!(
                    c.objects.len(),
                    f.objects.len(),
                    "{label}: one entry per object"
                );
                computed.push(label);
            }
            Err(r) => {
                assert!(!r.0.is_empty(), "{label}: a refusal says why");
                refused.push((label, r.0));
            }
        }
    }
    for (_, label, _) in &f.callers {
        assert!(
            computed.iter().any(|c| c == label),
            "{label} is a recorded caller and must be computed"
        );
    }
    println!("computed: {computed:?}");
    println!("refused: {refused:#?}");
    assert_eq!((computed.len(), refused.len()), (5, 3));
}
