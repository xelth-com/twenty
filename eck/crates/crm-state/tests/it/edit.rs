//! An edit of the state, as a change of the data model makes it (WP-087, 3.2).

use crate::common;

use std::collections::BTreeMap;

use crm_state::definitions::MORPH_TAIL;
use crm_state::edit::{Shown, ShownText, StateEdit};
use crm_state::locale::{LocaleTexts, SeenTexts};
use crm_state::norm::{EntityKey, RootKey, State};
use crm_views::rows::{Kind, Row};
use crm_views::Source;
use serde_json::{json, Map, Value};

const APP: &str = "c2a8c66c-6085-41e3-a809-38b0d6dc515a";

struct Counted(u32);

impl Source for Counted {
    fn id(&mut self) -> String {
        self.token()
    }
    fn now(&mut self) -> String {
        "2026-12-25T09:30:00.000Z".into()
    }
    fn token(&mut self) -> String {
        self.0 += 1;
        format!("token {}", self.0)
    }
}

fn key(type_name: &str, id: &str) -> EntityKey {
    EntityKey {
        type_name: type_name.into(),
        id: id.into(),
    }
}

fn root(field: &str, args: &str) -> RootKey {
    RootKey {
        field: field.into(),
        args: args.into(),
    }
}

fn map(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

/// An object, its copy in the short listing and its one field.
fn object(id: &str, label: &str) -> Vec<(EntityKey, Map<String, Value>)> {
    let field = format!("field of {id}");
    let fields = json!([{ "$ref": "Field", "id": field }]);
    let doc = json!({ "id": id, "labelSingular": label, "fieldsList": fields });
    let short = json!({ "id": id, "labelSingular": label });
    let name = json!({ "id": field, "label": "Name", "description": null, "objectMetadataId": id });
    vec![
        (key("Object", id), map(doc)),
        (key("MinimalObjectMetadata", id), map(short)),
        (key("Field", &field), map(name)),
    ]
}

/// The two listings of the objects.
fn listed(ids: &[&str]) -> Vec<(RootKey, Value)> {
    let refs = |type_name: &str| -> Vec<Value> {
        let refs = ids.iter().map(|id| json!({ "$ref": type_name, "id": id }));
        refs.collect()
    };
    let edges = refs("Object")
        .into_iter()
        .map(|node| json!({ "node": node }));
    let edges: Vec<Value> = edges.collect();
    vec![
        (
            root("objects", r#"{"paging":{"first":1000}}"#),
            json!({ "edges": edges }),
        ),
        (
            root("minimalMetadata", "{}"),
            json!({ "objectMetadataItems": refs("MinimalObjectMetadata") }),
        ),
    ]
}

fn item(id: &str, object: &str) -> Row {
    let row = json!({"id": id, "universalIdentifier": id, "applicationId": APP, "type": "OBJECT", "position": 1.0,
        "targetObjectMetadataId": object, "isActive": true});
    Row::from_value(Kind::NavigationMenuItem, row).unwrap()
}

/// Two objects of a field each, listed, and a menu item for each.
fn state() -> State {
    let mut state = State::default();
    let application = (key("Application", APP), map(json!({ "id": APP })));
    state.entities.extend([application]);
    state.entities.extend(object("a", "Alpha"));
    state.entities.extend(object("b", "Beta"));
    state.roots.extend(listed(&["a", "b"]));
    let applications = json!([{ "$ref": "Application", "id": APP }]);
    state
        .roots
        .insert(root("findManyApplications", "{}"), applications);
    state.hashes = vec![
        ("objectMetadata".into(), "imported".into()),
        ("navigationMenuItem".into(), "imported".into()),
    ];
    let items = StateEdit {
        put_rows: vec![item("item a", "a"), item("item b", "b")],
        ..StateEdit::default()
    };
    state
        .edited(&common::config(), &items, &mut Counted(0))
        .unwrap()
}

fn refused(edit: &StateEdit, part: &str) {
    let error = state()
        .edited(&common::config(), edit, &mut Counted(0))
        .err();
    let error = error.expect(part).to_string();
    assert!(error.contains(part), "{error}");
}

#[test]
fn what_is_made_is_in_the_state_and_in_its_rows() {
    let before = state();
    let edit = StateEdit {
        put_entities: object("c", "Gamma"),
        put_roots: listed(&["a", "b", "c"]),
        put_rows: vec![item("item 0", "c")],
        moved: vec!["index".into(), "objectMetadata".into()],
        ..StateEdit::default()
    };
    let after = before
        .edited(&common::config(), &edit, &mut Counted(0))
        .unwrap();
    assert_eq!(after.revision, before.revision + 1);
    assert!(after.entity("Object", "c").is_some());
    let order: Vec<&str> = after
        .views
        .of_kind(Kind::NavigationMenuItem)
        .iter()
        .map(|held| held.row.id())
        .collect();
    assert_eq!(order, ["item a", "item b", "item 0"]);
    let hashes: Vec<(&str, &str)> = after
        .hashes
        .iter()
        .map(|(collection, token)| (collection.as_str(), token.as_str()))
        .collect();
    assert_eq!(
        hashes,
        [
            ("objectMetadata", "token 2"),
            ("index", "token 1"),
            ("navigationMenuItem", "imported")
        ]
    );
    let stored = State::from_stored(after.to_stored()).unwrap();
    assert_eq!(stored.to_stored(), after.to_stored());
}

#[test]
fn an_edit_of_nothing_is_no_change_and_an_edit_of_one_text_is_one() {
    let before = state();
    let nothing = StateEdit::default();
    let after = before
        .edited(&common::config(), &nothing, &mut Counted(0))
        .unwrap();
    assert_eq!(after.to_stored(), before.to_stored());
    let renamed = StateEdit {
        put_entities: object("a", "Omega"),
        ..StateEdit::default()
    };
    let after = before
        .edited(&common::config(), &renamed, &mut Counted(0))
        .unwrap();
    assert_eq!(after.revision, before.revision + 1);
    assert_eq!(after.hashes, before.hashes);
}

#[test]
fn an_object_goes_with_all_that_names_it() {
    let whole = StateEdit {
        remove_entities: vec![
            key("Object", "b"),
            key("MinimalObjectMetadata", "b"),
            key("Field", "field of b"),
        ],
        put_roots: listed(&["a"]),
        remove_rows: vec![(Kind::NavigationMenuItem, "item b".into())],
        ..StateEdit::default()
    };
    let after = state()
        .edited(&common::config(), &whole, &mut Counted(0))
        .unwrap();
    assert_eq!(after.entities.len(), 4);
    assert_eq!(after.views.rows.len(), 1);

    let mut part = whole.clone();
    part.put_roots.clear();
    refused(&part, "MinimalObjectMetadata b in minimalMetadata({})");
    let mut part = whole.clone();
    part.remove_rows.clear();
    refused(
        &part,
        "Object b in NavigationMenuItem item b.targetObjectMetadataId",
    );
    let mut part = whole.clone();
    part.remove_entities.pop();
    refused(
        &part,
        "Field field of b in Object.fieldsList: it is not listed",
    );
    let mut part = whole.clone();
    part.remove_entities.remove(1);
    refused(
        &part,
        "MinimalObjectMetadata b in Object: it is the copy of none",
    );
}

#[test]
fn an_edit_that_does_not_fit_the_state_is_an_error() {
    let entities = |put_entities| StateEdit {
        put_entities,
        ..StateEdit::default()
    };
    let mut lacking = object("c", "Gamma");
    lacking[0].1.remove("labelSingular");
    refused(&entities(lacking), "has no `labelSingular`");
    refused(&entities(object("c", "Gamma")), "it is not listed");
    let aged = object("a", "Omega").into_iter().take(1).collect();
    refused(
        &entities(aged),
        "Object a in MinimalObjectMetadata a.labelSingular: the copy says something else",
    );
    let (_, doc) = object("c", "Gamma").remove(0);
    refused(&entities(vec![(key("Object", "a"), doc)]), "another id");
    refused(
        &entities(vec![(key("View", "v"), Map::new())]),
        "kept as a row",
    );
    let field = || object("a", "Alpha").remove(2);
    refused(&entities(vec![field(), field()]), "twice");
    let both = StateEdit {
        remove_entities: vec![key("Field", "field of a")],
        ..entities(vec![field()])
    };
    refused(&both, "twice");
    let removed = StateEdit {
        remove_entities: vec![key("Object", "c")],
        ..StateEdit::default()
    };
    refused(&removed, "is not stored");
    let moved = StateEdit {
        moved: vec!["nothing".into()],
        ..StateEdit::default()
    };
    refused(&moved, "no collection nothing");
    let views = StateEdit {
        put_roots: vec![(root("getViews", "{}"), json!([]))],
        ..StateEdit::default()
    };
    refused(&views, "read from the rows");
    let text = StateEdit {
        texts: vec![said("a", Shown::AsWritten)],
        ..StateEdit::default()
    };
    refused(&text, "no text that is put");
}

#[test]
fn an_edit_answers_for_its_own_flaws_only() {
    let mut old = state();
    let id = key("Object", "b");
    old.entities.get_mut(&id).unwrap()["labelSingular"] = json!("Aged");
    let edit = StateEdit {
        put_entities: object("a", "Omega"),
        ..StateEdit::default()
    };
    let config = common::config();
    assert!(old.edited(&config, &edit, &mut Counted(0)).is_ok());
}

#[test]
fn a_branch_is_referred_to_by_the_field_the_edit_keeps() {
    let config = common::config();
    let before = state();
    let head = |tails: &[&str]| {
        let entries = tails
            .iter()
            .map(|id| json!({ "sourceFieldMetadata": { "$ref": "Field", "id": id } }));
        let entries: Vec<Value> = entries.collect();
        let (key, mut doc) = object("a", "Alpha").remove(2);
        doc.insert("name".into(), json!("target"));
        doc.insert("morphRelations".into(), json!(entries));
        (key, doc)
    };
    let tail = |name: &str| {
        let doc = json!({ "id": "t", "name": name, "type": "MORPH_RELATION" });
        (key(MORPH_TAIL, "t"), map(doc))
    };
    let made = StateEdit {
        put_entities: vec![head(&["t"]), tail("targetA")],
        ..StateEdit::default()
    };
    let after = before.edited(&config, &made, &mut Counted(0)).unwrap();
    // by the name of its head
    let field = json!({ "id": "t", "name": "target" });
    assert_eq!(after.entity("Field", "t"), field.as_object());

    let mut renamed_head = head(&["t"]);
    renamed_head.1["name"] = json!("omega");
    let renamed = StateEdit {
        put_entities: vec![renamed_head, tail("omegaA")],
        ..StateEdit::default()
    };
    let after = after.edited(&config, &renamed, &mut Counted(0)).unwrap();
    assert_eq!(after.entity("Field", "t").unwrap()["name"], "omega");

    let by_hand = StateEdit {
        remove_entities: vec![key("Field", "t")],
        ..StateEdit::default()
    };
    let error = after.edited(&config, &by_hand, &mut Counted(0)).err();
    let error = error.expect("the branch stays").to_string();
    assert!(error.contains("kept as its head is"), "{error}");
    let forgotten = StateEdit {
        remove_entities: vec![key(MORPH_TAIL, "t")],
        ..StateEdit::default()
    };
    assert!(after.edited(&config, &forgotten, &mut Counted(0)).is_err());
    let removed = StateEdit {
        put_entities: vec![head(&[])],
        ..forgotten
    };
    let after = after.edited(&config, &removed, &mut Counted(0)).unwrap();
    assert!(after.entity("Field", "t").is_none());
}

fn said(object: &str, shown: Shown) -> ShownText {
    ShownText {
        type_name: "Object".into(),
        id: object.into(),
        field: "labelSingular".into(),
        shown,
    }
}

#[test]
fn a_new_text_says_what_it_reads_in_another_language() {
    let config = common::config();
    let before = state();
    let seen = |a: &str, b: &str| -> SeenTexts {
        [("a", a), ("b", b)]
            .into_iter()
            .map(|(id, text)| {
                let fields = BTreeMap::from([("labelSingular".to_owned(), Some(text.to_owned()))]);
                (("Object".to_owned(), id.to_owned()), fields)
            })
            .collect()
    };
    let texts = LocaleTexts::from_passes("de-DE", &seen("Alpha", "Beta"), &seen("Alfa", "Beeta"));
    let renamed = |texts| StateEdit {
        put_entities: vec![object("a", "Omega").remove(0)],
        texts,
        ..StateEdit::default()
    };
    let shown = |texts: &LocaleTexts, id: &str, english: &str| {
        texts
            .text("Object", id, "labelSingular", english)
            .map(str::to_string)
    };

    let error = texts.edited(&config, &before, &renamed(vec![])).err();
    let error = error.expect("a new text").to_string();
    assert!(error.contains("nobody says"), "{error}");
    let elsewhere = Shown::In(BTreeMap::from([("fr-FR".into(), "Oméga".into())]));
    let edit = renamed(vec![said("a", elsewhere)]);
    assert!(texts.edited(&config, &before, &edit).is_err());

    let german = Shown::In(BTreeMap::from([("de-DE".into(), "Das Ende".into())]));
    for (says, reads) in [(Shown::AsWritten, "Omega"), (german, "Das Ende")] {
        let edit = renamed(vec![said("a", says)]);
        let after = texts.edited(&config, &before, &edit).unwrap();
        assert_eq!(shown(&after, "a", "Omega").unwrap(), reads);
        assert_eq!(shown(&after, "b", "Beta").unwrap(), "Beeta");
        let read = LocaleTexts::from_text("de-DE", &after.to_text()).unwrap();
        assert_eq!(read, after);
        assert!(!after.to_text().contains("Alfa"));
    }
    let edit = renamed(vec![said("a", Shown::NotKnown)]);
    let after = texts.edited(&config, &before, &edit).unwrap();
    assert!(shown(&after, "a", "Omega").is_err());

    let same = StateEdit {
        put_entities: object("a", "Alpha"),
        ..StateEdit::default()
    };
    assert_eq!(texts.edited(&config, &before, &same).unwrap(), texts);
    let removed = StateEdit {
        remove_entities: vec![key("Object", "a")],
        ..StateEdit::default()
    };
    let after = texts.edited(&config, &before, &removed).unwrap();
    assert_eq!(after.counts(), (1, 0));
}
