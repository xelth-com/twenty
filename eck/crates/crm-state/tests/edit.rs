//! An edit of the state, as a change of the data model makes it (WP-087, 3.2).

mod common;

use std::collections::BTreeMap;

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

fn objects() -> RootKey {
    RootKey {
        field: "objects".into(),
        args: "{}".into(),
    }
}

fn map(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn object(id: &str, label: &str) -> (EntityKey, Map<String, Value>) {
    let field = json!([{ "$ref": "Field", "id": format!("field of {id}") }]);
    let doc = json!({ "id": id, "labelSingular": label, "fieldsList": field });
    (key("Object", id), map(doc))
}

fn field(object: &str) -> (EntityKey, Map<String, Value>) {
    let id = format!("field of {object}");
    let doc = json!({ "id": id, "label": "Name", "description": null });
    (key("Field", &id), map(doc))
}

fn listed(ids: &[&str]) -> Value {
    let refs = ids.iter().map(|id| json!({ "$ref": "Object", "id": id }));
    Value::Array(refs.collect())
}

fn item(id: &str, object: &str) -> Row {
    let row = json!({"id": id, "universalIdentifier": id, "applicationId": APP, "type": "OBJECT", "position": 1.0,
        "targetObjectMetadataId": object, "isActive": true});
    Row::from_value(Kind::NavigationMenuItem, row).unwrap()
}

/// Two objects of a field each, listed, and a menu item for each.
fn state() -> State {
    let mut state = State::default();
    let entities = [
        object("a", "Alpha"),
        object("b", "Beta"),
        field("a"),
        field("b"),
    ];
    state.entities.extend(entities);
    state.roots.insert(objects(), listed(&["a", "b"]));
    state.hashes = vec![
        ("objectMetadata".into(), "imported".into()),
        ("navigationMenuItem".into(), "imported".into()),
    ];
    let items = StateEdit {
        put_rows: vec![item("item a", "a"), item("item b", "b")],
        ..StateEdit::default()
    };
    state.edited(&items, &mut Counted(0)).unwrap()
}

fn refused(edit: &StateEdit, part: &str) {
    let error = state().edited(edit, &mut Counted(0)).err();
    let error = error.expect(part).to_string();
    assert!(error.contains(part), "{error}");
}

#[test]
fn what_is_made_is_in_the_state_and_in_its_rows() {
    let before = state();
    let edit = StateEdit {
        put_entities: vec![object("c", "Gamma"), field("c")],
        put_roots: vec![(objects(), listed(&["a", "b", "c"]))],
        put_rows: vec![item("item 0", "c")],
        moved: vec!["index".into(), "objectMetadata".into()],
        ..StateEdit::default()
    };
    let after = before.edited(&edit, &mut Counted(0)).unwrap();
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
    let after = before.edited(&nothing, &mut Counted(0)).unwrap();
    assert_eq!(after.to_stored(), before.to_stored());
    let renamed = StateEdit {
        put_entities: vec![object("a", "Omega")],
        ..StateEdit::default()
    };
    let after = before.edited(&renamed, &mut Counted(0)).unwrap();
    assert_eq!(after.revision, before.revision + 1);
    assert_eq!(after.hashes, before.hashes);
}

#[test]
fn an_object_goes_with_all_that_names_it() {
    let whole = StateEdit {
        remove_entities: vec![key("Object", "b"), key("Field", "field of b")],
        put_roots: vec![(objects(), listed(&["a"]))],
        remove_rows: vec![(Kind::NavigationMenuItem, "item b".into())],
        ..StateEdit::default()
    };
    let after = state().edited(&whole, &mut Counted(0)).unwrap();
    assert_eq!(after.entities.len(), 2);
    assert_eq!(after.views.rows.len(), 1);

    let mut part = whole.clone();
    part.put_roots.clear();
    refused(&part, "refers to Object b");
    let mut part = whole.clone();
    part.remove_rows.clear();
    refused(&part, "item b names under `targetObjectMetadataId`");
    let mut part = whole.clone();
    part.remove_entities.remove(0);
    refused(&part, "Object b refers to Field field of b");
}

#[test]
fn an_edit_that_does_not_fit_the_state_is_an_error() {
    let entities = |put_entities| StateEdit {
        put_entities,
        ..StateEdit::default()
    };
    let (id, mut doc) = object("c", "Gamma");
    doc.remove("labelSingular");
    refused(
        &entities(vec![(id, doc), field("c")]),
        "has no `labelSingular`",
    );
    refused(
        &entities(vec![object("c", "Gamma")]),
        "refers to Field field of c",
    );
    let (_, doc) = object("c", "Gamma");
    refused(&entities(vec![(key("Object", "a"), doc)]), "another id");
    refused(
        &entities(vec![(key("View", "v"), Map::new())]),
        "kept as a row",
    );
    refused(&entities(vec![field("a"), field("a")]), "twice");
    let both = StateEdit {
        remove_entities: vec![key("Field", "field of a")],
        ..entities(vec![field("a")])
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
    let views = RootKey {
        field: "getViews".into(),
        args: "{}".into(),
    };
    let root = StateEdit {
        put_roots: vec![(views, json!([]))],
        ..StateEdit::default()
    };
    refused(&root, "read from the rows");
    let text = StateEdit {
        texts: vec![said("a", Shown::AsWritten)],
        ..StateEdit::default()
    };
    refused(&text, "no text that is put");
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
        put_entities: vec![object("a", "Omega")],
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
        put_entities: vec![object("a", "Alpha")],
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
