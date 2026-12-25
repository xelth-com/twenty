//! `GET /rest/metadata/...`: the views and what hangs on them, from the stored rows. The rest of the metadata routes is refused by name.

use crm_port::error_mapping::RestApiException;
use crm_port::metadata_pagination::{
    paginate_metadata_rest_items, HasId, MetadataRestPaginationQuery,
};
use crm_state::viewstate::{list_of, view_id_of, ViewState, KINDS};
use crm_views::Kind;
use serde_json::{json, Value};

use super::{unserved, Failure, RestMetadata};
use crate::native::Native;

/// The metadata routes the reference has; any other name falls to the record routes.
const ROUTES: [&str; 13] = [
    "objects",
    "fields",
    "views",
    "viewfields",
    "viewfilters",
    "viewfiltergroups",
    "viewgroups",
    "viewsorts",
    "pagelayouts",
    "pagelayouttabs",
    "pagelayoutwidgets",
    "webhooks",
    "apikeys",
];

#[derive(Clone)]
struct Item(String, Value);

impl HasId for Item {
    fn id(&self) -> &str {
        &self.0
    }
}

fn not_found(kind: Kind, id: &str) -> Failure {
    let (name, code) = match kind {
        Kind::View => ("View", "VIEW"),
        Kind::ViewField => ("View field", "VIEW_FIELD"),
        Kind::ViewFilter => ("View filter", "VIEW_FILTER"),
        Kind::ViewFilterGroup => ("View filter group", "VIEW_FILTER_GROUP"),
        Kind::ViewSort => ("View sort", "VIEW_SORT"),
        Kind::ViewGroup => ("View group", "VIEW_GROUP"),
        Kind::ViewFieldGroup => ("View field group", "VIEW_FIELD_GROUP"),
        // no route has it
        Kind::NavigationMenuItem => ("Navigation menu item", "NAVIGATION_MENU_ITEM"),
    };
    let mut failure = Failure::exception(404, "Error", &format!("{name} (id: {id}) not found"));
    failure.body["code"] = format!("{code}_NOT_FOUND").into();
    failure
}

fn plain(exception: RestApiException) -> Failure {
    let status = exception.status();
    Failure {
        status,
        body: json!({"message": exception.message(), "error": "Bad Request", "statusCode": status}),
    }
}

/// `None` when the path is none of the metadata routes.
pub(super) async fn answer(
    native: &Native,
    rest: &RestMetadata,
    segments: &[&str],
    query: &Value,
) -> Option<Result<Value, Failure>> {
    let route = segments[0].to_ascii_lowercase();
    if segments.len() > 2 || !ROUTES.contains(&route.as_str()) {
        return None;
    }
    let kind = KINDS
        .into_iter()
        .find(|kind| list_of(*kind).eq_ignore_ascii_case(&route));
    let Some(kind) = kind else {
        return Some(Err(unserved(format!(
            "the route `/rest/metadata/{}`",
            segments[0]
        ))));
    };
    Some(views(native, rest, kind, segments.get(1).copied(), query).await)
}

/// The keys of the reference's flat row that are other rows' universal identifiers.
fn with_universal_identifiers(
    rest: &RestMetadata,
    views: &ViewState,
    kind: Kind,
    mut row: Value,
) -> Result<Value, Failure> {
    let (field, target) = ("fieldMetadataId", "relationTargetFieldMetadataId");
    let names: &[&str] = match kind {
        Kind::ViewFilter => &[
            "applicationId",
            field,
            "viewId",
            target,
            "viewFilterGroupId",
        ],
        Kind::ViewSort => &["applicationId", field, target, "viewId"],
        Kind::ViewGroup => &["applicationId", "viewId"],
        _ => {
            return Err(unserved(format!(
                "a row of `/rest/metadata/{}`: the state does not hold every key of it",
                list_of(kind)
            )))
        }
    };
    for name in names {
        let universal = match row[*name].as_str() {
            None => None,
            Some(id) => Some(
                match *name {
                    "applicationId" => rest.applications.get(id).cloned(),
                    "viewId" => universal_of(views, Kind::View, id),
                    "viewFilterGroupId" => universal_of(views, Kind::ViewFilterGroup, id),
                    _ => rest
                        .metadata
                        .field_or_none(id)
                        .map(|f| f.universal_identifier.clone()),
                }
                .ok_or_else(|| unserved(format!("the universal identifier of `{name}` {id}")))?,
            ),
        };
        let key = name.replace("Id", "UniversalIdentifier");
        row[key] = universal.map_or(Value::Null, Value::String);
    }
    Ok(row)
}

fn universal_of(views: &ViewState, kind: Kind, id: &str) -> Option<String> {
    let row = views.get(kind, id)?.row.to_value();
    row["universalIdentifier"].as_str().map(str::to_owned)
}

async fn views(
    native: &Native,
    rest: &RestMetadata,
    kind: Kind,
    id: Option<&str>,
    query: &Value,
) -> Result<Value, Failure> {
    let why = |e: String| unserved(format!("the stored views: {e}"));
    let state = native
        .state()
        .ok_or_else(|| why("the stored state is not on".into()))?;
    let state = state.fresh().await.map_err(why)?;
    let mut items: Vec<Item> = Vec::new();
    for held in state.views.of_kind(kind) {
        if !held.absent.is_empty() {
            return Err(why(
                "a row of which the import did not have every key".into()
            ));
        }
        let row = held.row.to_value();
        let private = match kind {
            Kind::View => row["isPrivate"] == true,
            _ => view_id_of(&held.row)
                .and_then(|view| state.views.get(Kind::View, view))
                .is_some_and(|view| view.row.to_value()["isPrivate"] == true),
        };
        // every caller sees the views that are not private; who sees a private one was not observed
        if private {
            return Err(why("the workspace has private views".into()));
        }
        items.push(Item(row["id"].as_str().unwrap_or_default().to_owned(), row));
    }
    let completed = |row| with_universal_identifiers(rest, &state.views, kind, row);
    if let Some(id) = id {
        let found = items.into_iter().find(|item| item.0 == id);
        return completed(found.ok_or_else(|| not_found(kind, id))?.1);
    }
    let parent = match kind {
        Kind::View => "objectMetadataId",
        _ => "viewId",
    };
    match query.get(parent) {
        None => {}
        Some(Value::String(wanted)) if !wanted.is_empty() => {
            items.retain(|item| item.1[parent] == *wanted);
        }
        Some(_) => return Err(unserved(format!("the parameter `{parent}` as it is given"))),
    }
    let query = MetadataRestPaginationQuery {
        limit: query.get("limit"),
        starting_after: query.get("starting_after"),
        ending_before: query.get("ending_before"),
    };
    let page = paginate_metadata_rest_items(&items, &query)
        .map_err(|e| plain(RestApiException::BadRequest(e.message().to_owned())))?;
    // the reference reads the rows without an order: it is not a function of what the rows hold
    if items.len() > 1 {
        return Err(unserved(format!(
            "the order of `/rest/metadata/{}`",
            list_of(kind)
        )));
    }
    let data: Vec<Value> = page
        .data
        .into_iter()
        .map(|item| completed(item.1))
        .collect::<Result<_, _>>()?;
    let info = page.page_info;
    Ok(json!({
        "data": data,
        "pageInfo": {
            "hasNextPage": info.has_next_page, "hasPreviousPage": info.has_previous_page,
            "startCursor": info.start_cursor, "endCursor": info.end_cursor,
        },
        "totalCount": page.total_count,
    }))
}
