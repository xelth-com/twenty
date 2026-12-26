//! The navigation menu items in the stored state (WP-075): rows that survive the store's form, a list per viewer, a collection listed
//! from its first token on, and a state of the format before refused.

use std::collections::BTreeSet;

use crm_state::locale::Catalog;
use crm_state::navigation::Viewer;
use crm_state::norm::State;
use crm_state::viewstate::{Held, Written};
use crm_views::{Caller, CallerKind, Context, Kind, Mutation, Row, Rules, Source};
use serde_json::{json, Value};

const APP: &str = "c2a8c66c-6085-41e3-a809-38b0d6dc515a";
const WS: &str = "20202020-1c25-4d02-bf25-6aeccf7ea419";

struct Counted(u32);

impl Source for Counted {
    fn id(&mut self) -> String {
        self.token()
    }
    fn now(&mut self) -> String {
        "2026-11-02T00:00:00.000Z".into()
    }
    fn token(&mut self) -> String {
        self.0 += 1;
        format!("0b3f0f1a-0000-4000-8000-{:012}", self.0)
    }
}

fn state(items: &[(&str, Option<&str>, f64, Option<&str>)]) -> State {
    let mut state = State::from_rows(
        [],
        [(
            "navigationMenuItems".to_owned(),
            "{}".to_owned(),
            "[]".to_owned(),
        )],
    )
    .unwrap();
    for (ord, (id, owner, position, record)) in items.iter().enumerate() {
        let row = Row::from_value(
            Kind::NavigationMenuItem,
            json!({"id": id, "universalIdentifier": id, "applicationId": APP, "type": "RECORD", "position": position,
                "targetRecordId": record, "targetObjectMetadataId": record.map(|_| APP), "userWorkspaceId": owner, "isActive": true}),
        )
        .unwrap();
        let held = Held {
            ord: ord as _,
            row,
            absent: BTreeSet::new(),
        };
        state
            .views
            .rows
            .insert((Kind::NavigationMenuItem, (*id).to_owned()), held);
    }
    state.views.next_ord = items.len() as _;
    state.views.custom_application_id = Some(APP.into());
    state
}

fn shown(state: &State, viewer: &Viewer) -> Vec<String> {
    let items = state.navigation_shown(viewer).unwrap();
    items.into_iter().map(|i| i.id.clone()).collect()
}

#[test]
fn a_list_is_by_position_and_by_who_reads_it() {
    let state = state(&[
        ("late", None, 3.0, None),
        ("ann", Some("ann"), 1.5, None),
        ("ben", Some("ben"), 1.0, None),
        ("early", None, 0.0, None),
    ]);
    let ann = Viewer::User("ann".into());
    assert_eq!(shown(&state, &ann), ["early", "ann", "late"]);
    assert_eq!(shown(&state, &Viewer::Key), ["early", "late"]);
    assert!(state.navigation_shown(&Viewer::Unknown).is_err());
    let back = State::from_stored(state.to_stored()).unwrap();
    assert_eq!(shown(&back, &ann), ["early", "ann", "late"]);
}

#[test]
fn the_items_of_a_record_go_and_new_collections_are_listed_in_the_reference_order() {
    let mut state = state(&[
        ("one", None, 0.0, Some("gone")),
        ("two", Some("ann"), 1.0, Some("stays")),
    ]);
    state.hashes = vec![
        ("agent".into(), "a".into()),
        ("workflow".into(), "w".into()),
    ];
    let context = Context {
        workspace_id: WS.into(),
        application_id: APP.into(),
    };
    let records = BTreeSet::from(["gone".to_owned()]);
    let (after, effects) = state
        .without_items_of(&context, &records, &mut Counted(0))
        .unwrap();
    assert_eq!(effects.removes.len(), 1);
    assert_eq!(shown(&after, &Viewer::User("ann".into())), ["two"]);
    let names: Vec<&str> = after.hashes.iter().map(|(c, _)| c.as_str()).collect();
    let order: Vec<String> = collections()
        .filter(|c| names.contains(&c.as_str()))
        .collect();
    assert_eq!(names, order);
    assert!(names.contains(&"navigationMenuItem"));
}

/// Every collection with a hash, in the order the reference lists them.
fn collections() -> impl Iterator<Item = String> {
    let rules: Value =
        serde_json::from_str(include_str!("../../../../compat/navigation-rules.json")).unwrap();
    let names: Vec<String> = serde_json::from_value(rules["collections"].clone()).unwrap();
    names.into_iter()
}

fn destroyed(of_an_application: bool) -> Written {
    let view = "33f6e1f1-22e8-49a7-a622-09e79e403907";
    let object = "2ab92952-e431-4607-ae85-0cee76f46de2";
    let mut state = state(&[
        ("points", Some("ann"), 0.0, None),
        ("other", None, 1.0, None),
    ]);
    state.hashes = collections().map(|c| (c, APP.to_owned())).collect();
    let entity = json!({"id": object, "labelIdentifierFieldMetadataId": null});
    let entities = [("Object".to_owned(), object.to_owned(), entity.to_string())];
    state.entities = State::from_rows(entities, []).unwrap().entities;
    let held = |row: Row, ord: u32| Held {
        ord: ord as _,
        row,
        absent: BTreeSet::new(),
    };
    let row = json!({"id": view, "universalIdentifier": view, "applicationId": APP, "objectMetadataId": object, "name": "All",
        "type": "TABLE", "icon": "I", "position": 0, "isPrivate": false, "isCompact": false, "isActive": true, "key": null,
        "openRecordIn": "SIDE_PANEL", "shouldHideEmptyGroups": false, "shouldDisplayGroupsAsTabs": false,
        "isSystemSideEffect": false, "groupLoadLimit": 8, "workspaceId": WS});
    state.views.rows.insert(
        (Kind::View, view.to_owned()),
        held(Row::from_value(Kind::View, row).unwrap(), 5),
    );
    let application = if of_an_application { object } else { APP };
    let item = json!({"id": "points", "universalIdentifier": "points", "applicationId": application, "type": "VIEW",
        "position": 0, "viewId": view, "userWorkspaceId": "ann", "isActive": true});
    state.views.rows.insert(
        (Kind::NavigationMenuItem, "points".to_owned()),
        held(Row::from_value(Kind::NavigationMenuItem, item).unwrap(), 0),
    );
    let caller = Caller {
        kind: CallerKind::User,
        user_workspace_id: Some("ann".into()),
        flags: ["VIEWS".to_owned()].into(),
    };
    let context = Context {
        workspace_id: WS.into(),
        application_id: APP.into(),
    };
    let mutation = Mutation {
        name: "destroyView",
        variables: &json!({"id": view}),
    };
    let rules = Rules::embedded();
    state
        .write(
            rules,
            &caller,
            &context,
            &|_| true,
            mutation,
            &mut Counted(0),
        )
        .unwrap()
}

#[test]
fn a_destroyed_view_takes_the_items_of_the_workspace_with_it() {
    let Written::Applied { state, effects } = destroyed(false) else {
        panic!("not applied");
    };
    assert_eq!(shown(&state, &Viewer::User("ann".into())), ["other"]);
    let told: usize = effects.frames.iter().map(Vec::len).sum();
    assert_eq!(told, 1, "only the view is announced");
    assert!(matches!(destroyed(true), Written::Unsupported(_)));
}

const LOCALIZED: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../contract/v2.74.0/navigation-writes/locale/cases"
);

/// The recorded names of menu items in three languages: every read, and `before` and `after` of every frame, is the catalog's word for the
/// name as it was written; `diff` is the name as it was written. The only stream of the run in German is the Guest's, by the profile.
#[test]
fn recorded_names_are_those_of_the_catalog() {
    let catalog = Catalog::parse(include_str!(
        "../../../../contract/v2.74.0/locales/messages.json"
    ))
    .unwrap();
    let (mut reads, mut sides, mut translated) = (0, 0, 0);
    for entry in std::fs::read_dir(LOCALIZED).unwrap() {
        let path = entry.unwrap().path();
        let case: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let at = path.display();
        let written = case["reads"]["key en"].as_object().unwrap();
        for locale in ["de-DE", "fr-FR"] {
            for (id, name) in case["reads"][format!("key {locale}")].as_object().unwrap() {
                let name = name.as_str().unwrap();
                let expected = catalog.menu_name(locale, written[id].as_str().unwrap());
                assert_eq!(name, expected, "{at}: {id} in {locale}");
                reads += 1;
            }
        }
        let frames = case["frames"].as_object().unwrap();
        for (stream, frames) in frames {
            let locale = if stream == "guest en" { "de-DE" } else { "en" };
            for event in frames
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|f| f.as_array().unwrap())
            {
                let properties = &event["properties"];
                for side in ["before", "after"] {
                    let Some(name) = properties[side]["name"].as_str() else {
                        continue;
                    };
                    let plain = match properties["diff"]["name"][side].as_str() {
                        Some(plain) => plain,
                        None => match name {
                            "Startseite" => "Home",
                            "Automatisierungen" => "Automations",
                            other => other,
                        },
                    };
                    assert_eq!(
                        name,
                        catalog.menu_name(locale, plain),
                        "{at}: {stream} {side}"
                    );
                    sides += 1;
                    translated += usize::from(name != plain);
                }
            }
        }
    }
    assert!(reads > 0 && sides > 0 && translated > 0);
    println!("{reads} reads, {sides} names in frames, {translated} of them translated");
}
