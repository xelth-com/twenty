//! Q-008 `rest_path_parser`: splits a REST path into `{object, id?}`.
//!
//! Ports `packages/twenty-server/src/engine/api/rest/input-request-parsers/path-parser-utils/parse-core-path.utils.ts`.
//! The Express request becomes `(method, path)`; `ApiPath.Rest` is the
//! string `"rest"` (`packages/twenty-shared/src/types/ApiPath.ts`).
//!
//! `/{object}/{id}/restore` is honoured for PATCH only: another method's
//! wildcard route would read the id as a target (DELETE would destroy it).

use crate::port_errors::PortError;
use crate::shared_basics::is_valid_uuid;

/// `ApiPath.Rest`.
pub const API_PATH_REST: &str = "rest";

/// The result of `parseCorePath`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorePath {
    pub object: String,
    /// `None` is upstream's `id: undefined`.
    pub id: Option<String>,
}

fn invalid_query_path(path: &str) -> PortError {
    PortError::BadRequest(format!(
        "Query path '{path}' invalid. Valid examples: /rest/companies/id or /rest/companies or /rest/batch/companies"
    ))
}

/// `parseCorePath`. Errors are NestJS `BadRequestException`s (message only).
pub fn parse_core_path(method: Option<&str>, path: &str) -> Result<CorePath, PortError> {
    // `path.replace(new RegExp(`^/rest`), '')`: the FIRST occurrence only.
    let without_prefix = path
        .strip_prefix(&format!("/{API_PATH_REST}"))
        .unwrap_or(path);
    let query_action: Vec<&str> = without_prefix
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();

    let is_restore_request = method == Some("PATCH") && query_action.last() == Some(&"restore");

    let maximum_segment_count = if is_restore_request { 3 } else { 2 };

    if query_action.len() > maximum_segment_count {
        return Err(invalid_query_path(path));
    }

    if query_action.is_empty() {
        return Err(invalid_query_path(path));
    }

    if query_action.len() == 1 {
        return Ok(CorePath {
            object: query_action[0].to_string(),
            id: None,
        });
    }

    if query_action[0] == "batch" {
        return Ok(CorePath {
            object: query_action[1].to_string(),
            id: None,
        });
    }

    if query_action[1] == "duplicates" || query_action[1] == "groupBy" || query_action[1] == "merge"
    {
        return Ok(CorePath {
            object: query_action[0].to_string(),
            id: None,
        });
    }

    if is_restore_request {
        let record_id = if query_action.len() == 3 {
            Some(query_action[1])
        } else {
            None
        };

        if let Some(record_id) = record_id {
            if !is_valid_uuid(record_id) {
                return Err(PortError::BadRequest(format!(
                    "'{record_id}' is not a valid UUID"
                )));
            }
        }

        return Ok(CorePath {
            object: query_action[0].to_string(),
            id: record_id.map(str::to_string),
        });
    }

    let record_id = query_action[1];

    if !is_valid_uuid(record_id) {
        return Err(PortError::BadRequest(format!(
            "'{record_id}' is not a valid UUID"
        )));
    }

    Ok(CorePath {
        object: query_action[0].to_string(),
        id: Some(record_id.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_UUID: &str = "20202020-ef5a-4822-9e08-cf6e4a4dcd6b";

    // parse-core-path.utils.spec.ts: every case, the it.each expanded.
    #[test]
    fn spec_parses_find_one() {
        assert_eq!(
            parse_core_path(None, &format!("/rest/companies/{TEST_UUID}")).unwrap(),
            CorePath {
                object: "companies".to_string(),
                id: Some(TEST_UUID.to_string()),
            }
        );
    }

    #[test]
    fn spec_parses_find_many() {
        assert_eq!(
            parse_core_path(None, "/rest/companies").unwrap(),
            CorePath {
                object: "companies".to_string(),
                id: None,
            }
        );
    }

    #[test]
    fn spec_throws_for_wrong_path() {
        let path = format!("/rest/companies/{TEST_UUID}/toto");
        assert_eq!(
            parse_core_path(None, &path).unwrap_err().message(),
            format!("Query path '{path}' invalid. Valid examples: /rest/companies/id or /rest/companies or /rest/batch/companies")
        );
    }

    #[test]
    fn spec_throws_for_malformed_uuid() {
        let malformed = "malformed-uuid";
        assert_eq!(
            parse_core_path(None, &format!("/rest/companies/{malformed}"))
                .unwrap_err()
                .message(),
            format!("'{malformed}' is not a valid UUID")
        );
    }

    #[test]
    fn spec_throws_for_bare_rest_path() {
        assert_eq!(
            parse_core_path(None, "/rest").unwrap_err().message(),
            "Query path '/rest' invalid. Valid examples: /rest/companies/id or /rest/companies or /rest/batch/companies"
        );
    }

    #[test]
    fn spec_parses_batch() {
        assert_eq!(
            parse_core_path(None, "/rest/batch/companies").unwrap(),
            CorePath {
                object: "companies".to_string(),
                id: None,
            }
        );
    }

    #[test]
    fn spec_throws_for_over_long_batch() {
        let path = format!("/rest/batch/companies/{TEST_UUID}");
        assert_eq!(
            parse_core_path(None, &path).unwrap_err().message(),
            format!("Query path '{path}' invalid. Valid examples: /rest/companies/id or /rest/companies or /rest/batch/companies")
        );
    }

    #[test]
    fn spec_parses_duplicates() {
        assert_eq!(
            parse_core_path(None, "/rest/companies/duplicates").unwrap(),
            CorePath {
                object: "companies".to_string(),
                id: None,
            }
        );
    }

    #[test]
    fn spec_parses_restore_one() {
        assert_eq!(
            parse_core_path(
                Some("PATCH"),
                &format!("/rest/companies/{TEST_UUID}/restore")
            )
            .unwrap(),
            CorePath {
                object: "companies".to_string(),
                id: Some(TEST_UUID.to_string()),
            }
        );
    }

    #[test]
    fn spec_parses_restore_many() {
        assert_eq!(
            parse_core_path(Some("PATCH"), "/rest/companies/restore").unwrap(),
            CorePath {
                object: "companies".to_string(),
                id: None,
            }
        );
    }

    #[test]
    fn spec_throws_for_malformed_uuid_in_restore_one() {
        let malformed = "malformed-uuid";
        assert_eq!(
            parse_core_path(
                Some("PATCH"),
                &format!("/rest/companies/{malformed}/restore")
            )
            .unwrap_err()
            .message(),
            format!("'{malformed}' is not a valid UUID")
        );
    }

    #[test]
    fn spec_throws_for_over_long_restore() {
        let path = format!("/rest/companies/{TEST_UUID}/toto/restore");
        assert_eq!(
            parse_core_path(Some("PATCH"), &path).unwrap_err().message(),
            format!("Query path '{path}' invalid. Valid examples: /rest/companies/id or /rest/companies or /rest/batch/companies")
        );
    }

    #[test]
    fn spec_throws_for_restore_shape_on_other_methods() {
        for method in ["DELETE", "GET", "POST", "PUT"] {
            let path = format!("/rest/companies/{TEST_UUID}/restore");
            assert_eq!(
                parse_core_path(Some(method), &path).unwrap_err().message(),
                format!("Query path '{path}' invalid. Valid examples: /rest/companies/id or /rest/companies or /rest/batch/companies"),
                "method {method}"
            );
        }
    }

    // Own: `groupBy` and `merge` behave like `duplicates`; a path not
    // starting with /rest keeps its first segment as the object.
    #[test]
    fn parses_group_by_and_merge_and_unprefixed_paths() {
        for action in ["duplicates", "groupBy", "merge"] {
            assert_eq!(
                parse_core_path(None, &format!("/rest/companies/{action}")).unwrap(),
                CorePath {
                    object: "companies".to_string(),
                    id: None,
                },
                "action {action}"
            );
        }
        assert_eq!(
            parse_core_path(None, "/rest//companies").unwrap(),
            CorePath {
                object: "companies".to_string(),
                id: None,
            }
        );
    }
}
