//! The clauses of the rule, each from named recordings (the parent module reads them and builds the accesses).

use super::*;

/// Decides one recorded case: (the decision, the recorded outcome, the access).
fn decide(w: &World, dir: &str, case: &str) -> (Decision, Recorded, Access) {
    let rec = json(&format!("contract/v2.74.0/permissions/{dir}/{case}.json"));
    let caller = case.rsplit('.').next().expect("caller");
    let built = build(
        &Meta { objects: &w.meta },
        rec["request"]["query"].as_str().expect("query"),
    )
    .unwrap_or_else(|e| panic!("{case}: {e}"));
    let access = access_of(&built);
    (
        enforce_as(
            &w.computed[caller],
            w.table.enforcement(),
            caller_kind(caller),
            &access,
        ),
        outcome(&rec),
        access,
    )
}

/// The decision must be the recorded refusal, byte for byte.
fn refused_as_recorded(w: &World, dir: &str, case: &str, envelope: Envelope) {
    let (d, r, _) = decide(w, dir, case);
    let Recorded::Refused(entry, data_null) = r else {
        panic!("{case}: the recording is not a refusal");
    };
    assert_eq!(
        data_null,
        envelope == Envelope::DataNull,
        "{case}: the envelope"
    );
    match d {
        Decision::Refuse(x) => {
            assert_eq!(
                serde_json::to_string(&x.entry).expect("json"),
                entry,
                "{case}"
            );
            assert_eq!(x.envelope, envelope, "{case}");
        }
        other => panic!("{case}: {other:?}"),
    }
}

fn allowed_as_recorded(w: &World, dir: &str, case: &str) {
    let (d, r, _) = decide(w, dir, case);
    assert_eq!(
        r,
        Recorded::Passed,
        "{case}: the recording passed permission"
    );
    assert_eq!(d, Decision::Allow, "{case}");
}

const ALL: [&str; 5] = ["admin", "member", "guest", "demo", "key"];

#[test]
fn clause_object_refusal_is_the_object_form_whole_request() {
    // doc 13 rules 1, 3, 4: `A.rocket.*.demo` (nothing), `A.pet.write.*.demo` and Guest (read-only)
    let w = world();
    for op in [
        "read.findmany",
        "read.findone",
        "read.total",
        "read.aggregate",
        "read.groupby",
        "read.trash",
        "write.create",
        "write.update",
        "write.delete",
        "write.destroy",
        "write.restore",
        "write.merge",
        "write.mergedry",
    ] {
        refused_as_recorded(
            w,
            "A-records",
            &format!("A.rocket.{op}.demo"),
            Envelope::RootNull,
        );
    }
    for op in [
        "write.create",
        "write.createmany",
        "write.update",
        "write.updatemany",
        "write.upsert",
        "write.delete",
        "write.deletemany",
        "write.restore",
        "write.destroy",
        "write.destroymany",
        "write.merge",
    ] {
        refused_as_recorded(
            w,
            "A-records",
            &format!("A.pet.{op}.demo"),
            Envelope::RootNull,
        );
        refused_as_recorded(
            w,
            "A-records",
            &format!("A.note.{op}.guest"),
            Envelope::RootNull,
        );
    }
}

#[test]
fn clause_reads_and_the_dry_merge_need_only_read() {
    // doc 13 rule 3: Guest and the demo user on `pet` read everything and may ask the dry merge
    let w = world();
    for op in [
        "read.findmany",
        "read.findone",
        "read.total",
        "read.aggregate",
        "read.groupby",
        "read.search",
        "read.trash",
        "write.mergedry",
    ] {
        allowed_as_recorded(w, "A-records", &format!("A.pet.{op}.demo"));
        allowed_as_recorded(w, "A-records", &format!("A.note.{op}.guest"));
    }
}

#[test]
fn clause_search_has_its_own_envelope_and_is_refused_whole() {
    // doc 13 rule 4: `read.search` naming `rocket`, and `search` with no list (rocket is in scope), both with `data: null`
    let w = world();
    refused_as_recorded(
        w,
        "A-records",
        "A.rocket.read.search.demo",
        Envelope::DataNull,
    );
    refused_as_recorded(
        w,
        "A-relations",
        "X.search.all-objects.demo",
        Envelope::DataNull,
    );
    refused_as_recorded(
        w,
        "A-relations",
        "X.search.rocket-named.demo",
        Envelope::DataNull,
    );
    // the same search that names an allowed object is answered
    allowed_as_recorded(w, "A-records", "A.note.read.search.demo");
    // and the search with no list is answered to everybody who may read every searchable object
    for c in ["admin", "member", "guest", "key"] {
        allowed_as_recorded(w, "A-relations", &format!("X.search.all-objects.{c}"));
    }
}

#[test]
fn clause_an_unreadable_field_is_refused_wherever_it_appears() {
    // doc 13 rules 1 and 6: selected, filtered, ordered, aggregated, grouped, through a relation, in a mutation's answer
    let w = world();
    for case in [
        "F.company.linkedinLink.read.findmany-select.demo",
        "F.company.linkedinLink.read.findone-select.demo",
        "F.company.linkedinLink.read.filter.demo",
        "F.company.linkedinLink.read.order.demo",
        "F.company.linkedinLink.read.aggregate.demo",
        "F.company.linkedinLink.read.groupby.demo",
        "F.company.linkedinLink.read.via-relation-select.demo",
        "F.company.linkedinLink.read.via-relation-tomany.demo",
        "F.company.linkedinLink.read.filter-via-relation.demo",
        "F.company.linkedinLink.write.create-with-field-select.demo",
        "F.company.linkedinLink.write.create-without-field-select.demo",
        "F.company.linkedinLink.write.update-allowed-select-field.demo",
    ] {
        refused_as_recorded(w, "A-fields", case, Envelope::RootNull);
    }
    // the same requests without the field are answered, and everybody else may read it
    for case in [
        "F.company.linkedinLink.read.findmany-control.demo",
        "F.company.linkedinLink.read.via-relation-control.demo",
        "F.company.linkedinLink.read.findmany-select.admin",
        "F.company.linkedinLink.read.findmany-select.member",
        "F.company.linkedinLink.read.findmany-select.guest",
        "F.company.linkedinLink.read.findmany-select.key",
    ] {
        allowed_as_recorded(w, "A-fields", case);
    }
}

#[test]
fn clause_a_field_that_cannot_be_updated_refuses_any_write_that_names_it() {
    // doc 13 rule 7: `person.jobTitle`: alone, among allowed fields, create, upsert, update-many; readable in every use
    let w = world();
    for case in [
        "F.person.jobTitle.write.create-with-field.demo",
        "F.person.jobTitle.write.update-field-only.demo",
        "F.person.jobTitle.write.update-field-among-allowed.demo",
        "F.person.jobTitle.write.updatemany-field.demo",
        "F.person.jobTitle.write.upsert-field.demo",
    ] {
        refused_as_recorded(w, "A-fields", case, Envelope::RootNull);
    }
    for case in [
        "F.person.jobTitle.write.create-without-field-select.demo",
        "F.person.jobTitle.write.update-allowed-select-field.demo",
        "F.person.jobTitle.read.findmany-select.demo",
        "F.person.jobTitle.read.filter.demo",
        "F.person.jobTitle.read.order.demo",
        "F.person.jobTitle.read.aggregate.demo",
        "F.person.jobTitle.read.groupby.demo",
        "F.person.jobTitle.read.via-relation.demo",
    ] {
        allowed_as_recorded(w, "A-fields", case);
    }
}

#[test]
fn clause_the_two_silent_shapes_match_nothing() {
    // doc 13 rule 8: a filter that reaches a forbidden object only through a relation
    let w = world();
    for case in [
        "X.pet-rocket.read.filter-to-one.demo",
        "X.noteTarget-rocket.read.filter.demo",
    ] {
        let (d, r, _) = decide(w, "A-relations", case);
        assert_eq!(r, Recorded::Passed, "{case}");
        assert_eq!(d, Decision::MatchNothing, "{case}");
    }
    // everybody else is answered in full, and the foreign-key column is an ordinary field
    for case in [
        "X.pet-rocket.read.filter-to-one.admin",
        "X.noteTarget-rocket.read.filter.key",
        "X.pet-rocket.read.filter-fk.demo",
        "X.pet-rocket.read.fk-column.demo",
        "X.noteTarget-rocket.read.fk-column.demo",
    ] {
        allowed_as_recorded(w, "A-relations", case);
    }
}

#[test]
fn clause_a_relation_to_a_forbidden_object_refuses_the_whole_request() {
    // doc 13 rule 9
    let w = world();
    for case in [
        "X.pet-rocket.read.to-one.demo",
        "X.pet-rocket.read.to-many.demo",
        "X.noteTarget-rocket.read.to-one.demo",
        "X.noteTarget-rocket.read.nested.demo",
    ] {
        refused_as_recorded(w, "A-relations", case, Envelope::RootNull);
    }
}

/// The access of the recorded create that points at a `rocket`, and what the demo user is answered.
fn pointing_at_the_forbidden(w: &World) -> (Access, String) {
    let case = "X.noteTarget-rocket.write.create-pointing-at-forbidden.demo";
    let (_, r, access) = decide(w, "A-relations", case);
    let Recorded::Refused(entry, false) = r else {
        panic!("{case}: {r:?}");
    };
    (access, entry)
}

fn by_name(d: &Decision) -> &str {
    match d {
        Decision::Unsupported(why) => why,
        other => panic!("must be refused by name: {other:?}"),
    }
}

#[test]
fn clause_a_create_that_points_at_an_unreadable_object_is_refused_as_recorded() {
    let w = world();
    let enf = w.table.enforcement();
    let (access, entry) = pointing_at_the_forbidden(w);
    let names: Vec<&str> = access.pointed_at.iter().map(|o| o.name.as_str()).collect();
    assert!(
        names.contains(&"rocket") && names.contains(&"note"),
        "{names:?}"
    );
    let Decision::RefuseTarget(denial) = enforce(&w.computed["demo"], enf, &access) else {
        panic!("a refusal")
    };
    assert_eq!(serde_json::to_string(&denial.entry).expect("json"), entry);
    assert_eq!(denial.envelope, Envelope::RootNull);
    // who reads the object, and who points at one it reads, is answered; who may not create the record is told that
    for caller in ["admin", "member", "key"] {
        for at in ["forbidden", "allowed"] {
            let case = format!("X.noteTarget-rocket.write.create-pointing-at-{at}.{caller}");
            allowed_as_recorded(w, "A-relations", &case);
        }
    }
    let allowed = "X.noteTarget-rocket.write.create-pointing-at-allowed.demo";
    allowed_as_recorded(w, "A-relations", allowed);
    for case in [
        "X.noteTarget-rocket.write.create-pointing-at-forbidden.guest",
        "X.pet-rocket.write.update-fk.demo",
    ] {
        refused_as_recorded(w, "A-relations", case, Envelope::RootNull);
    }
}

#[test]
fn a_write_that_points_at_an_unreadable_object_is_refused_by_name_in_every_other_kind() {
    let w = world();
    let enf = w.table.enforcement();
    let demo = &w.computed["demo"];
    let (access, _) = pointing_at_the_forbidden(w);
    for (kind, many) in [
        (OpKind::Create, true),
        (OpKind::Upsert, false),
        (OpKind::Upsert, true),
        (OpKind::Update, false),
        (OpKind::Update, true),
    ] {
        let mut other = access.clone();
        (other.kind, other.many) = (kind, many);
        let decision = enforce(demo, enf, &other);
        let why = by_name(&decision);
        assert!(why.contains("rocket"), "{kind:?} {many}: {why}");
        // the same write that points at nothing it cannot read is the role's
        other.pointed_at.retain(|o| o.name != "rocket");
        assert_eq!(enforce(demo, enf, &other), Decision::Allow, "{kind:?}");
    }
}

#[test]
fn a_create_that_points_at_an_unreadable_object_beside_another_refusal_is_refused_by_name() {
    let w = world();
    let enf = w.table.enforcement();
    let (access, _) = pointing_at_the_forbidden(w);
    // the answer selects the unreadable object
    let (_, _, selecting) = decide(w, "A-relations", "X.pet-rocket.read.to-one.demo");
    let mut both = access.clone();
    both.related = selecting.related;
    let decision = enforce(&w.computed["demo"], enf, &both);
    assert!(by_name(&decision).contains("beside another refusal"));
    // the role may not create the record either: only an update of one record was recorded
    let (_, _, pet) = decide(w, "A-relations", "X.pet-rocket.write.update-fk.demo");
    let mut create = pet.clone();
    create.kind = OpKind::Create;
    let decision = enforce(&w.computed["demo"], enf, &create);
    assert!(by_name(&decision).contains("beside another refusal"));
}

#[test]
fn a_write_that_points_at_an_object_read_in_part_or_by_nobody_is_refused_by_name() {
    let w = world();
    let enf = w.table.enforcement();
    let (access, _) = pointing_at_the_forbidden(w);
    let table = json("compat/permission-intrinsics.json");
    for (name, text) in [
        ("calendarEvent", "only in part"),
        ("agentTurn", "not the role's"),
        ("inboxThread", "refused by name"),
    ] {
        let known = table["objects"].as_array().expect("objects").iter();
        let uid = &known
            .clone()
            .find(|o| o["name"] == name)
            .expect("in the table")["universalIdentifier"];
        let object = w.meta.iter().find(|o| o["universalIdentifier"] == *uid);
        let target = Meta { objects: &w.meta }.use_of(object.expect("an object"), Vec::new());
        let mut pointing = access.clone();
        pointing.pointed_at = vec![target.clone()];
        let decision = enforce(&w.computed["admin"], enf, &pointing);
        assert!(by_name(&decision).contains(text), "{name}: {decision:?}");
        assert!(!crm_perm::may_point_at(
            &w.computed["admin"],
            enf,
            CallerKind::Session,
            &target
        ));
    }
}

#[test]
fn what_a_write_may_point_at_is_data_of_the_release() {
    use crm_perm::Enforcement;
    let w = world();
    let (access, _) = pointing_at_the_forbidden(w);
    let with = |value: Value| {
        let mut s = section();
        s["points_at_unreadable"] = value;
        Enforcement::parse(&s)
    };
    // a release that does not ask (v2.59.3)
    let open = with(Value::String("open".into())).expect("a table");
    assert_eq!(
        enforce(&w.computed["demo"], &open, &access),
        Decision::Allow
    );
    // a table that does not say is refused, and so is a kind or an answer it does not have
    for bad in [
        Value::Null,
        Value::String("sometimes".into()),
        serde_json::json!({ "createe": "relation-target" }),
        serde_json::json!({ "create": "nowhere" }),
    ] {
        assert!(with(bad.clone()).is_err(), "{bad}");
    }
}

#[test]
fn a_recorded_error_that_is_not_known_to_be_of_a_later_stage_is_a_refusal() {
    let answer = |message: &str| {
        serde_json::json!({ "response": { "body": { "data": { "createNote": null }, "errors": [
            { "message": message, "extensions": { "code": "BAD_USER_INPUT" } }
        ] } } })
    };
    for message in [
        "Relation target record is not readable by your current role",
        "Record does not satisfy row-level security constraints of your current role",
        "a rule no recording has shown yet",
    ] {
        assert!(
            matches!(outcome(&answer(message)), Recorded::Refused(_, false)),
            "{message}"
        );
    }
    let later =
        "null value in column \"role\" of relation \"callParticipant\" violates not-null constraint";
    assert_eq!(outcome(&answer(later)), Recorded::Passed);
}

#[test]
fn clause_system_objects_by_class() {
    // doc 13 rule 11
    let w = world();
    // denied: refused to everybody, Admin and the key included, with the object named
    for c in ALL {
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.agentTurn.read.findmany.{c}"),
            Envelope::RootNull,
        );
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.agentTurn.write.create.{c}"),
            Envelope::RootNull,
        );
    }
    // the role's: a system object is written by whom the role lets write, and Guest is refused with the object form ...
    for op in ["create", "destroy"] {
        for c in ["admin", "member", "demo", "key"] {
            allowed_as_recorded(w, "A-system", &format!("S.noteTarget.write.{op}.{c}"));
        }
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.noteTarget.write.{op}.guest"),
            Envelope::RootNull,
        );
    }
    // ... or, on the mail and calendar objects, with a form of their own per kind
    for (op, text) in [
        ("create", "does not have permission\""),
        ("delete", "are not writable through the API"),
        ("destroy", "are not writable through the API"),
    ] {
        let case = format!("S.calendarEventTarget.write.{op}.guest");
        refused_as_recorded(w, "A-system", &case, Envelope::RootNull);
        let (_, Recorded::Refused(entry, _), _) = decide(w, "A-system", &case) else {
            panic!("a refusal")
        };
        assert!(entry.contains(text), "{case}: {entry}");
        allowed_as_recorded(
            w,
            "A-system",
            &format!("S.calendarEventTarget.write.{op}.member"),
        );
    }
    // an update there is done by the reference for a row on a calendar channel the caller sees, whatever the role: by name
    for object in [
        "calendarEventTarget",
        "calendarEventParticipant",
        "callRecording",
    ] {
        let (decision, _, _) = decide(w, "A-system", &format!("S.{object}.write.update.guest"));
        assert!(
            matches!(decision, Decision::Unsupported(_)),
            "{object}: {decision:?}"
        );
    }
    allowed_as_recorded(w, "A-system", "S.calendarEventTarget.write.update.member");
    // read-only: reads answered, every write refused to everybody
    for c in ["admin", "guest", "demo"] {
        allowed_as_recorded(
            w,
            "A-system",
            &format!("S.calendarChannelEventAssociation.read.findmany.{c}"),
        );
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.calendarChannelEventAssociation.write.update.{c}"),
            Envelope::RootNull,
        );
    }
    // gated by a flag: workflow reads (Member and Guest refused), writes "Method not allowed." for everybody
    for c in ["member", "guest"] {
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.workflowRun.read.findmany.{c}"),
            Envelope::RootNull,
        );
    }
    for c in ["admin", "demo", "key"] {
        allowed_as_recorded(w, "A-system", &format!("S.workflowRun.read.findmany.{c}"));
    }
    for c in ALL {
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.workflowRun.write.create.{c}"),
            Envelope::RootNull,
        );
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.workflowRun.write.delete.{c}"),
            Envelope::RootNull,
        );
    }
    // workspaceMember: update by flag, create / destroy / restore refused to everybody, soft-delete a fixed bad request
    for c in ["admin", "demo", "key"] {
        allowed_as_recorded(
            w,
            "A-system",
            &format!("S.workspaceMember.write.update.{c}"),
        );
    }
    for c in ["member", "guest"] {
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.workspaceMember.write.update.{c}"),
            Envelope::RootNull,
        );
    }
    for c in ALL {
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.workspaceMember.write.create.{c}"),
            Envelope::RootNull,
        );
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.workspaceMember.write.delete.{c}"),
            Envelope::RootNull,
        );
    }
}

#[test]
fn clause_the_viewer_scoped_objects_are_refused_by_name() {
    // WP-067 decision 4; doc 13, 2.3: which rows another caller sees is not derived
    let w = world();
    let enf = w.table.enforcement();
    let table = json("compat/permission-intrinsics.json");
    for name in ["inboxThread", "inboxThreadParticipant", "inboxThreadTarget"] {
        let uid = table["objects"]
            .as_array()
            .expect("objects")
            .iter()
            .find(|o| o["name"] == name)
            .expect("in the table")["universalIdentifier"]
            .as_str()
            .expect("uid")
            .to_owned();
        assert!(enf.refused(&uid).is_some(), "{name}");
    }
    let (d, _, _) = decide(
        w,
        "A-system",
        "S.inboxThreadParticipant.read.findmany.admin",
    );
    assert!(matches!(d, Decision::Unsupported(_)), "{d:?}");
}

#[test]
fn every_system_object_has_an_enforcement_entry() {
    // WP-067 Part A: "A system object with no entry is refused" - and none of the table's is missing one
    let w = world();
    let mut system = 0;
    for o in w.meta.iter().filter(|o| o["isSystem"] == true) {
        system += 1;
        let uid = o["universalIdentifier"].as_str().expect("uid");
        assert!(
            w.table.enforcement().knows(uid),
            "{} has no enforcement entry",
            o["nameSingular"]
        );
    }
    assert_eq!(system, w.table.enforcement().len());
    assert_eq!(system, 34);
}

#[test]
fn a_system_object_without_an_entry_and_other_unrecorded_shapes_are_unsupported() {
    let w = world();
    let enf = w.table.enforcement();
    let (_, _, mut access) = decide(w, "A-records", "A.note.read.findmany.admin");
    let computed = &w.computed["admin"];
    assert_eq!(enforce(computed, enf, &access), Decision::Allow);
    // an unknown system object
    let mut unknown = access.root.clone().expect("root");
    unknown.is_system = true;
    unknown.universal_identifier = "00000000-0000-0000-0000-000000000000".into();
    let mut a = access.clone();
    a.root = Some(unknown);
    assert!(matches!(
        enforce(computed, enf, &a),
        Decision::Unsupported(_)
    ));
    // an object the role's permissions do not list
    let mut ghost = access.root.clone().expect("root");
    ghost.id = "no-such-object".into();
    let mut a = access.clone();
    a.root = Some(ghost);
    assert!(matches!(
        enforce(computed, enf, &a),
        Decision::Unsupported(_)
    ));
    // a search with a root, a read that writes, a request with no root, a search with no scope
    let mut a = access.clone();
    a.kind = OpKind::Search;
    assert!(matches!(
        enforce(computed, enf, &a),
        Decision::Unsupported(_)
    ));
    let mut a = access.clone();
    a.written.push(FieldUse {
        id: "x".into(),
        name: "x".into(),
    });
    assert!(matches!(
        enforce(computed, enf, &a),
        Decision::Unsupported(_)
    ));
    let mut a = access.clone();
    a.root = None;
    assert!(matches!(
        enforce(computed, enf, &a),
        Decision::Unsupported(_)
    ));
    access.root = None;
    access.kind = OpKind::Search;
    assert!(matches!(
        enforce(computed, enf, &access),
        Decision::Unsupported(_)
    ));
}

#[test]
fn a_filter_through_a_relation_under_or_or_not_or_in_a_write_is_unsupported() {
    // doc 13 rule 8 was recorded for a plain predicate only
    let w = world();
    let enf = w.table.enforcement();
    let (d, _, access) = decide(w, "A-relations", "X.pet-rocket.read.filter-to-one.demo");
    assert_eq!(d, Decision::MatchNothing);
    let computed = &w.computed["demo"];
    for position in [Position::UnderOr, Position::UnderNot] {
        let mut a = access.clone();
        a.crossings[0].position = position;
        assert!(
            matches!(enforce(computed, enf, &a), Decision::Unsupported(_)),
            "{position:?}"
        );
    }
    for kind in [OpKind::Aggregate, OpKind::Update, OpKind::Destroy] {
        let mut a = access.clone();
        a.kind = kind;
        let d = enforce(computed, enf, &a);
        assert!(!matches!(d, Decision::MatchNothing), "{kind:?}: {d:?}");
    }
}

#[test]
fn two_different_refusals_in_one_request_are_unsupported() {
    // the order the reference reports them in was never recorded
    let w = world();
    let enf = w.table.enforcement();
    // a field refusal (company.linkedinLink) and an object refusal (rocket, through a selected relation) in one read
    let (_, _, company) = decide(
        w,
        "A-fields",
        "F.company.linkedinLink.read.findmany-select.demo",
    );
    let (_, _, rocket) = decide(w, "A-relations", "X.pet-rocket.read.to-one.demo");
    let mut a = company.clone();
    a.related.extend(rocket.related.clone());
    assert!(matches!(
        enforce(&w.computed["demo"], enf, &a),
        Decision::Unsupported(_)
    ));
    // the same refusal twice is one refusal
    let mut a = rocket.clone();
    a.related.extend(rocket.related.clone());
    assert!(matches!(
        enforce(&w.computed["demo"], enf, &a),
        Decision::Refuse(_)
    ));
    // a refusal with a match-nothing filter
    let (_, _, filter) = decide(w, "A-relations", "X.pet-rocket.read.filter-to-one.demo");
    let mut a = rocket.clone();
    a.crossings = filter.crossings.clone();
    assert!(matches!(
        enforce(&w.computed["demo"], enf, &a),
        Decision::Unsupported(_)
    ));
}

#[test]
fn clause_a_denied_object_names_the_form_the_recording_names_for_each_kind() {
    // WP-067 Part A: `upsert` on a denied or read-only system object is refused as "not readable", every other write as "not
    // writable" (S.<o>.write.upsert.* against S.<o>.write.create.*): the table has one rule per kind, not one per object
    let w = world();
    for c in ALL {
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.agentTurn.write.upsert.{c}"),
            Envelope::RootNull,
        );
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.agentTurn.write.update.{c}"),
            Envelope::RootNull,
        );
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.shortLink.read.total.{c}"),
            Envelope::RootNull,
        );
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.shortLink.write.upsert.{c}"),
            Envelope::RootNull,
        );
    }
    let (_, Recorded::Refused(upsert, _), _) =
        decide(w, "A-system", "S.agentTurn.write.upsert.admin")
    else {
        panic!("a refusal")
    };
    let (_, Recorded::Refused(update, _), _) =
        decide(w, "A-system", "S.agentTurn.write.update.admin")
    else {
        panic!("a refusal")
    };
    assert!(upsert.contains("not readable"), "{upsert}");
    assert!(update.contains("not writable"), "{update}");
}

#[test]
fn clause_the_many_form_of_a_write_has_its_own_rule_on_a_system_object() {
    // workspaceMember: update-one reaches the row for the flag holders, update-many is refused to everybody
    let w = world();
    for c in ["admin", "demo", "key"] {
        allowed_as_recorded(
            w,
            "A-system",
            &format!("S.workspaceMember.write.update.{c}"),
        );
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.workspaceMember.write.updatemany.{c}"),
            Envelope::RootNull,
        );
    }
    // every many form was recorded on every system object (stage 2: `system-many`): the many form of a delete is its own rule, and
    // where the recordings show nothing but an empty list it is unsupported, never borrowed from the one form
    for c in ALL {
        for op in ["deletemany", "destroymany"] {
            let case = format!("S.noteTarget.write.{op}.{c}");
            if c == "guest" {
                refused_as_recorded(w, "A-system", &case, Envelope::RootNull);
            } else {
                allowed_as_recorded(w, "A-system", &case);
            }
        }
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.workspaceMember.write.destroymany.{c}"),
            Envelope::RootNull,
        );
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.calendarChannelEventAssociation.write.restoremany.{c}"),
            Envelope::RootNull,
        );
    }
    let (_, _, mut access) = decide(w, "A-system", "S.calendarEventTarget.write.update.admin");
    assert_eq!(
        enforce(&w.computed["admin"], w.table.enforcement(), &access),
        Decision::Allow
    );
    access.many = true;
    assert!(matches!(
        enforce(&w.computed["admin"], w.table.enforcement(), &access),
        Decision::Unsupported(_)
    ));
    // while on a non-system object the many form follows the role (A.pet.write.deletemany.demo)
    refused_as_recorded(
        w,
        "A-records",
        "A.pet.write.deletemany.demo",
        Envelope::RootNull,
    );
    allowed_as_recorded(w, "A-records", "A.pet.write.deletemany.admin");
}

#[test]
fn clause_unsettled_kinds_and_merge_of_a_system_object_are_unsupported() {
    // a kind whose every recording is a validation error of its own: whether validation or permission comes first is not settled
    let w = world();
    for case in [
        "S.blocklist.write.update.admin",
        "S.calendarEvent.write.updatemany.member",
        "S.callRecording.write.updatemany.guest",
        "S.blocklist.write.create.guest",
        "S.timelineActivity.write.create.guest",
        "S.timelineActivity.write.upsert.admin",
    ] {
        let (d, _, _) = decide(w, "A-system", case);
        assert!(matches!(d, Decision::Unsupported(_)), "{case}: {d:?}");
    }
    // the merge of a system object is refused by validation, before permission: the compile step's, not this rule's
    for case in [
        "S.noteTarget.write.merge.admin",
        "S.agentTurn.write.mergedry.guest",
        "S.workspaceMember.write.merge.member",
    ] {
        let (d, r, _) = decide(w, "A-system", case);
        assert_eq!(r, Recorded::Validation, "{case}");
        assert!(matches!(d, Decision::Unsupported(_)), "{case}: {d:?}");
    }
}

#[test]
fn clause_a_field_both_written_and_selected_is_refused_as_a_read() {
    // `create-with-field-select`: the same field written and selected in the answer is named as a read
    let w = world();
    refused_as_recorded(
        w,
        "A-fields",
        "F.company.linkedinLink.write.create-with-field-select.demo",
        Envelope::RootNull,
    );
    let (_, Recorded::Refused(entry, _), access) = decide(
        w,
        "A-fields",
        "F.company.linkedinLink.write.create-with-field-select.demo",
    ) else {
        panic!("a refusal")
    };
    assert!(entry.contains("to read field"), "{entry}");
    assert!(!access.written.is_empty());
    // filtering, ordering or grouping by it is refused without naming the field
    for case in [
        "read.filter",
        "read.order",
        "read.groupby",
        "read.filter-via-relation",
    ] {
        let (_, Recorded::Refused(entry, _), _) = decide(
            w,
            "A-fields",
            &format!("F.company.linkedinLink.{case}.demo"),
        ) else {
            panic!("a refusal")
        };
        assert!(!entry.contains("field"), "{case}: {entry}");
        refused_as_recorded(
            w,
            "A-fields",
            &format!("F.company.linkedinLink.{case}.demo"),
            Envelope::RootNull,
        );
    }
}

#[test]
fn soft_delete_restore_and_destroy_cannot_be_told_apart_by_any_computed_role() {
    // WP-067: the booleans are equal in every role `compute` accepts, so which of them a kind of operation needs is not settled
    // by the recordings; the rule uses the one the reference's words name (soft-delete for soft-delete and restore)
    let w = world();
    for (caller, c) in &w.computed {
        for o in &c.objects {
            assert_eq!(
                o.can_soft_delete, o.can_destroy,
                "{caller}: {}",
                o.object_id
            );
        }
    }
}

// ---- the table's own parser refuses what it does not understand ----------------------------------------------------------------

fn section() -> Value {
    json("compat/permission-intrinsics.json")["enforcement"].clone()
}

#[test]
fn the_enforcement_table_is_parsed_strictly() {
    use crm_perm::Enforcement;
    assert!(Enforcement::parse(&section()).is_ok());
    let object_with = |f: &dyn Fn(&mut Value)| {
        let mut s = section();
        // the first object that has a rule for `read`
        let o = s["objects"]
            .as_array_mut()
            .expect("objects")
            .iter_mut()
            .find(|o| o["read"].is_string())
            .expect("an object");
        f(o);
        s
    };
    // an unknown rule word
    let bad = object_with(&|o| o["read"] = Value::String("sometimes".into()));
    assert!(Enforcement::parse(&bad).is_err());
    // a rule that is not text
    let bad = object_with(&|o| o["read"] = Value::Bool(true));
    assert!(Enforcement::parse(&bad).is_err());
    // an unknown kind of operation (a misspelt one must not silently not apply)
    let bad = object_with(&|o| {
        o["readd"] = Value::String("role".into());
    });
    assert!(Enforcement::parse(&bad).is_err());
    // an unknown kind among the unsettled ones, and a reason that is not text
    let bad = object_with(&|o| o["unsettled"] = serde_json::json!({ "createe": "why" }));
    assert!(Enforcement::parse(&bad).is_err());
    let bad = object_with(&|o| o["unsettled"] = serde_json::json!({ "create": 1 }));
    assert!(Enforcement::parse(&bad).is_err());
    // a rule that names an answer the table lacks
    let bad = object_with(&|o| o["read"] = Value::String("answer:nowhere".into()));
    assert!(Enforcement::parse(&bad).is_err());
    // a missing answer, each of the five the rules need
    for name in ["object", "field", "api-read", "api-write", "not-allowed"] {
        let mut s = section();
        s["answers"].as_object_mut().expect("answers").remove(name);
        assert!(Enforcement::parse(&s).is_err(), "without the answer {name}");
    }
    // an answer that is not an error entry
    let mut s = section();
    s["answers"]["object"] = Value::String("no".into());
    assert!(Enforcement::parse(&s).is_err());
    // no answers, no objects, an object listed twice
    let mut s = section();
    s.as_object_mut().expect("map").remove("answers");
    assert!(Enforcement::parse(&s).is_err());
    let mut s = section();
    s.as_object_mut().expect("map").remove("objects");
    assert!(Enforcement::parse(&s).is_err());
    let mut s = section();
    let first = s["objects"][0].clone();
    s["objects"].as_array_mut().expect("objects").push(first);
    assert!(Enforcement::parse(&s).is_err());
    // an object without its identifier
    let mut s = section();
    s["objects"][0]
        .as_object_mut()
        .expect("map")
        .remove("universalIdentifier");
    assert!(Enforcement::parse(&s).is_err());
}

#[test]
fn what_this_server_does_not_serve_is_answered_off_and_nothing_else_changes() {
    // WP-067 decision 6: `AI`, `IS_MCP_SERVERS_ENABLED`, `CUSTOM_ROLES`: data in the table
    let w = world();
    let served = w.table.not_served();
    assert_eq!(served.permission_flags, ["AI"]);
    assert_eq!(served.feature_flags, ["IS_MCP_SERVERS_ENABLED"]);
    assert_eq!(served.entitlements, ["CUSTOM_ROLES"]);
    let recorded_table = w.table.as_recorded();
    for caller in ["admin", "member", "guest", "demo"] {
        let as_recorded = compute(
            &recorded_table,
            &w.roles[caller],
            &w.objects,
            &w.catalogue,
            &w.feature_flags,
        )
        .expect("computed");
        let now = &w.computed[caller];
        // the flag AI is held by nobody
        let without: Vec<String> = as_recorded
            .permission_flags
            .iter()
            .filter(|f| *f != "AI")
            .cloned()
            .collect();
        assert_eq!(now.permission_flags, without, "{caller}");
        assert!(!now.permission_flags.contains(&"AI".to_string()));
        // the three chat objects are all-false for everybody; every other object is as recorded
        assert_eq!(now.objects.len(), as_recorded.objects.len());
        let mut changed = 0;
        for (a, b) in now.objects.iter().zip(as_recorded.objects.iter()) {
            if a != b {
                changed += 1;
                assert!(
                    !a.can_create
                        && !a.can_read
                        && !a.can_read_some
                        && !a.can_update
                        && !a.can_soft_delete
                        && !a.can_destroy,
                    "{caller}"
                );
            }
        }
        // Guest's recorded answer for them is already all false: nothing to change
        assert_eq!(changed, if caller == "guest" { 0 } else { 3 }, "{caller}");
    }
    // the stored workspace: the flag and the entitlement are answered off, the others stay
    let ws =
        recorded(CALLER_ROLE[0].2, "GetCurrentUser")["currentUser"]["currentWorkspace"].clone();
    let mut workspace = ws.as_object().expect("workspace").clone();
    assert!(workspace["featureFlags"]
        .as_array()
        .expect("flags")
        .iter()
        .any(|f| f["key"] == "IS_MCP_SERVERS_ENABLED" && f["value"] == true));
    let before = workspace.clone();
    let changed = served.apply_to_workspace(&mut workspace);
    assert!(changed >= 1, "{changed}");
    for f in workspace["featureFlags"].as_array().expect("flags") {
        let was = before["featureFlags"]
            .as_array()
            .expect("flags")
            .iter()
            .find(|b| b["key"] == f["key"])
            .expect("the same flag");
        if f["key"] == "IS_MCP_SERVERS_ENABLED" {
            assert_eq!(f["value"], false);
        } else {
            assert_eq!(f, was);
        }
    }
    // it is idempotent
    assert_eq!(served.apply_to_workspace(&mut workspace), 0);
}

#[test]
fn a_crossing_is_conjunctive_only_below_and_alone() {
    // WP-067 instruction: one `or` or `not` anywhere above a crossing makes it non-conjunctive, however deep it sits
    use crm_perm::FilterOp::{And, Not, Or};
    let walk = |ops: &[crm_perm::FilterOp]| {
        ops.iter()
            .fold(Position::Conjunctive, |p, op| p.within(*op))
    };
    assert_eq!(walk(&[]), Position::Conjunctive);
    assert_eq!(walk(&[And]), Position::Conjunctive);
    assert_eq!(walk(&[And, And]), Position::Conjunctive);
    assert_eq!(walk(&[Or]), Position::UnderOr);
    assert_eq!(walk(&[Not]), Position::UnderNot);
    // two levels down
    assert_eq!(walk(&[Or, And]), Position::UnderOr);
    assert_eq!(walk(&[And, Or]), Position::UnderOr);
    assert_eq!(walk(&[And, Not]), Position::UnderNot);
    assert_eq!(walk(&[Not, And]), Position::UnderNot);
    // three levels, and never conjunctive again
    assert_eq!(walk(&[Or, And, And]), Position::UnderOr);
    assert_ne!(walk(&[Not, Not]), Position::Conjunctive);
    assert_ne!(walk(&[Or, Not, And, And]), Position::Conjunctive);
}

#[test]
fn the_merge_of_a_system_object_is_the_one_validation_the_compile_step_answers() {
    // WP-067 instruction 5: the executor answers "Merge is not available on system object" for every system object, and the table says
    // `validation` for the merge and the dry merge of exactly those (a non-system object has no entry and merges by the role)
    let w = world();
    let table = json("compat/permission-intrinsics.json");
    let mut checked = 0;
    for entry in table["enforcement"]["objects"].as_array().expect("objects") {
        let uid = entry["universalIdentifier"].as_str().expect("uid");
        let meta = w
            .meta
            .iter()
            .find(|o| o["universalIdentifier"] == uid)
            .expect("an object");
        assert_eq!(meta["isSystem"], true, "{uid}");
        if entry["refused"].is_string() {
            continue;
        }
        assert_eq!(entry["merge"], "validation", "{}", entry["name"]);
        assert_eq!(entry["mergeDry"], "validation", "{}", entry["name"]);
        checked += 1;
    }
    assert_eq!(checked, 31);
    // and the recordings are what the executor answers: one entry shape, the object named
    let recorded =
        json("contract/v2.74.0/permissions/A-system/S.noteTarget.write.merge.admin.json");
    let entry = &recorded["response"]["body"]["errors"][0];
    assert_eq!(
        entry["message"],
        "Merge is not available on system object 'noteTarget'."
    );
    assert_eq!(entry["extensions"]["subCode"], "INVALID_QUERY_INPUT");
    assert_eq!(
        entry["extensions"]["userFriendlyMessage"],
        "This type of record cannot be merged."
    );
    assert_eq!(entry["extensions"]["code"], "BAD_USER_INPUT");
}

#[test]
fn a_restricted_relation_field_is_unsupported_in_every_use_by_the_rule_itself() {
    // WP-067 stage 2 review, item 1: the pure rule, on the access of a recorded read (note, Admin)
    let w = world();
    let enf = w.table.enforcement();
    let (_, _, access) = decide(w, "A-records", "A.note.read.findmany.admin");
    let root = access.root.clone().expect("a root");
    let relation = FieldUse {
        id: "relation-field".into(),
        name: "company".into(),
    };
    let mut computed = w.computed["admin"].clone();
    let object_of = |c: &mut Computed| -> usize {
        c.objects
            .iter()
            .position(|o| o.object_id == root.id)
            .expect("the object")
    };
    // no restriction: the relation field in `relations` changes nothing
    let mut with = access.clone();
    with.root
        .as_mut()
        .expect("root")
        .relations
        .push(relation.clone());
    assert_eq!(enforce(&computed, enf, &with), Decision::Allow);
    // cannot read (and update): any use of the relation field is unsupported, naming it
    let at = object_of(&mut computed);
    computed.objects[at]
        .unreadable_fields
        .push(relation.id.clone());
    computed.objects[at]
        .uneditable_fields
        .push(relation.id.clone());
    let Decision::Unsupported(why) = enforce(&computed, enf, &with) else {
        panic!("a restricted relation field must be unsupported")
    };
    assert!(
        why.contains("`company`")
            && why.contains("no recording covers a restricted relation field"),
        "{why}"
    );
    // the same through a related object, an ordering through a relation, and a crossing
    let mut related = access.clone();
    related.related.push(ObjectUse {
        relations: vec![relation.clone()],
        ..root.clone()
    });
    assert!(matches!(
        enforce(&computed, enf, &related),
        Decision::Unsupported(_)
    ));
    let mut ordered = access.clone();
    ordered.ordered_through.push(ObjectUse {
        relations: vec![relation.clone()],
        ..root.clone()
    });
    assert!(matches!(
        enforce(&computed, enf, &ordered),
        Decision::Unsupported(_)
    ));
    // a written join column
    let mut written = access.clone();
    written.written_relations.push(relation.clone());
    assert!(
        matches!(enforce(&computed, enf, &written), Decision::Unsupported(_)),
        "{written:?}"
    );
    // cannot update only: reading it is fine, writing the join column is not
    computed.objects[at].unreadable_fields.clear();
    assert_eq!(enforce(&computed, enf, &with), Decision::Allow);
    assert!(matches!(
        enforce(&computed, enf, &written),
        Decision::Unsupported(_)
    ));
}

#[test]
fn a_key_is_refused_by_name_where_the_reference_answers_it_differently_from_a_session_of_its_role()
{
    // `messageThread`: every session is refused, the key gets past permission to the row
    let w = world();
    let enf = w.table.enforcement();
    for op in ["update", "delete", "restore", "destroy"] {
        let (d, _, access) = decide(w, "A-system", &format!("S.messageThread.write.{op}.key"));
        let Decision::Unsupported(why) = d else {
            panic!("{op}: a key must be refused by name, got {d:?}")
        };
        assert!(why.contains("a key is answered differently"), "{why}");
        // the same access, asked as the Admin session of the same role, is refused in the reference's words
        assert!(
            matches!(
                enforce_as(&w.computed["admin"], enf, CallerKind::Session, &access),
                Decision::Refuse(_)
            ),
            "{op}"
        );
        refused_as_recorded(
            w,
            "A-system",
            &format!("S.messageThread.write.{op}.admin"),
            Envelope::RootNull,
        );
    }
    // a key on an object where its answers equal a session's is unchanged
    let (d, r, _) = decide(w, "A-system", "S.noteTarget.write.create.key");
    assert_eq!((d, r), (Decision::Allow, Recorded::Passed));
    // the parser holds the table's `key` section to kinds with reasons
    let mut s = section();
    let o = s["objects"]
        .as_array_mut()
        .expect("objects")
        .iter_mut()
        .find(|o| o["name"] == "messageThread")
        .expect("messageThread");
    o["key"]["updat"] = Value::String("x".into());
    assert!(crm_perm::Enforcement::parse(&s).is_err());
}

#[test]
fn an_objects_own_not_found_text_is_data_of_the_table() {
    // no object of v2.74.0 has one in the table (the blocklist's writes are unsettled): the reading of it, on a table that does
    let mut s = section();
    let own = serde_json::json!({ "message": "Blocklist item not found", "extensions": { "code": "NOT_FOUND" } });
    s["answers"]["own"] = own.clone();
    let o = s["objects"]
        .as_array_mut()
        .expect("objects")
        .iter_mut()
        .find(|o| o["name"] == "noteTarget")
        .expect("noteTarget");
    o["not_found"] = serde_json::json!({ "update": "own" });
    let uid = o["universalIdentifier"].as_str().expect("uid").to_owned();
    let enf = crm_perm::Enforcement::parse(&s).expect("a table");
    assert_eq!(enf.not_found(&uid, OpKind::Update, false), Some(&own));
    assert!(enf.not_found(&uid, OpKind::Read, false).is_none());
    assert!(enf.not_found(&uid, OpKind::Update, true).is_none());
    // a not_found entry that names an answer the table lacks is refused
    let o = s["objects"]
        .as_array_mut()
        .expect("objects")
        .iter_mut()
        .find(|o| o["name"] == "noteTarget")
        .expect("noteTarget");
    o["not_found"]["update"] = Value::String("nowhere".into());
    assert!(crm_perm::Enforcement::parse(&s).is_err());
}

#[test]
fn a_write_that_fills_the_field_of_a_row_rule_is_unsupported() {
    // `callRecording`: a role's rights hold on the rows with no `calendarEvent`. Its writes are unsettled in the
    // table; with a table that let the role decide, naming the event would still be refused by name
    let w = world();
    let (d, _, _) = decide(w, "A-system", "S.callRecording.write.create.member");
    assert!(matches!(d, Decision::Unsupported(_)), "{d:?}");
    let mut s = section();
    let o = s["objects"]
        .as_array_mut()
        .expect("objects")
        .iter_mut()
        .find(|o| o["name"] == "callRecording")
        .expect("callRecording");
    o["create"] = Value::String("role".into());
    o["unsettled"]
        .as_object_mut()
        .expect("kinds")
        .remove("create");
    let enf = &crm_perm::Enforcement::parse(&s).expect("the table");
    let (_, _, access) = decide(w, "A-system", "S.callRecording.write.create.member");
    let computed = &w.computed["member"];
    assert_eq!(enforce(computed, enf, &access), Decision::Allow);
    let root = access.root.clone().expect("a root");
    let id = computed
        .objects
        .iter()
        .find(|o| o.object_id == root.id)
        .and_then(|o| o.rule.as_ref()?.empty_field.clone())
        .expect("the field of the rule");
    let mut filling = access.clone();
    filling.written_relations.push(FieldUse {
        id,
        name: "calendarEventId".into(),
    });
    let Decision::Unsupported(why) = enforce(computed, enf, &filling) else {
        panic!("must be refused by name")
    };
    assert!(why.contains("`calendarEventId`"), "{why}");
    // a caller without the right is refused as recorded, whatever the write names
    assert!(matches!(
        enforce(&w.computed["guest"], enf, &filling),
        Decision::Refuse(_)
    ));
}
