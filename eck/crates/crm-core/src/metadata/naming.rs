//! Name derivation: Postgres names and GraphQL operation names
//! (WP-010 section 2). All functions are pure.

use uuid::Uuid;

/// The application universal identifier of Twenty's standard application;
/// an object belonging to it is a standard object.
pub const STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER: Uuid =
    Uuid::from_u128(0x20202020_64aa_4b6f_b003_9c74b97cee20);

/// The UUID's 128 bits as an unsigned integer, written in base 36 with
/// digits `0-9a-z`, no leading zeros (zero is `"0"`).
pub fn uuid_to_base36(uuid: Uuid) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut n: u128 = uuid.as_u128();
    if n == 0 {
        return "0".to_string();
    }
    // 2^128 < 36^25, so 25 digits always suffice.
    let mut buf = [0u8; 25];
    let mut i = buf.len();
    while n > 0 {
        i -= 1;
        buf[i] = DIGITS[(n % 36) as usize];
        n /= 36;
    }
    String::from_utf8(buf[i..].to_vec()).expect("base36 digits are ASCII")
}

/// `"workspace_"` + `uuid_to_base36`.
pub fn workspace_schema_name(workspace_id: Uuid) -> String {
    format!("workspace_{}", uuid_to_base36(workspace_id))
}

/// `name_singular`, prefixed with `_` when the object does not belong to
/// the standard application.
pub fn table_name(name_singular: &str, is_standard_app: bool) -> String {
    if is_standard_app {
        name_singular.to_string()
    } else {
        format!("_{}", name_singular)
    }
}

/// `field_name` + `sub_field_name` with its first character upper-cased.
pub fn composite_column_name(field_name: &str, sub_field_name: &str) -> String {
    format!("{}{}", field_name, upper_first(sub_field_name))
}

/// `field_name` + `"Id"`.
pub fn join_column_name(field_name: &str) -> String {
    format!("{}Id", field_name)
}

fn upper_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// True when the whole name matches `^[a-z]+([0-9]*[A-Z][a-z]+)*[0-9]*$`,
/// implemented by hand: no regex dependency in `crm-core`. For such names
/// lodash `camelCase` is the identity.
pub fn is_plain_camel_case(name: &str) -> bool {
    let bytes = name.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    // [a-z]+
    let start = i;
    while i < len && bytes[i].is_ascii_lowercase() {
        i += 1;
    }
    if i == start {
        return false;
    }
    // ([0-9]*[A-Z][a-z]+)*
    loop {
        let saved = i;
        let mut j = i;
        while j < len && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j < len && bytes[j].is_ascii_uppercase() {
            j += 1;
            let lower_start = j;
            while j < len && bytes[j].is_ascii_lowercase() {
                j += 1;
            }
            if j > lower_start {
                i = j;
                continue;
            }
        }
        i = saved;
        break;
    }
    // [0-9]*$
    while i < len && bytes[i].is_ascii_digit() {
        i += 1;
    }
    i == len
}

/// The fifteen resolver methods upstream generates for every object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResolverMethod {
    FindMany,
    FindOne,
    FindDuplicates,
    GroupBy,
    CreateOne,
    CreateMany,
    UpdateOne,
    UpdateMany,
    DeleteOne,
    DeleteMany,
    DestroyOne,
    DestroyMany,
    RestoreOne,
    RestoreMany,
    MergeMany,
}

impl ResolverMethod {
    pub const ALL: [ResolverMethod; 15] = [
        ResolverMethod::FindMany,
        ResolverMethod::FindOne,
        ResolverMethod::FindDuplicates,
        ResolverMethod::GroupBy,
        ResolverMethod::CreateOne,
        ResolverMethod::CreateMany,
        ResolverMethod::UpdateOne,
        ResolverMethod::UpdateMany,
        ResolverMethod::DeleteOne,
        ResolverMethod::DeleteMany,
        ResolverMethod::DestroyOne,
        ResolverMethod::DestroyMany,
        ResolverMethod::RestoreOne,
        ResolverMethod::RestoreMany,
        ResolverMethod::MergeMany,
    ];

    pub fn is_read(&self) -> bool {
        matches!(
            self,
            ResolverMethod::FindMany
                | ResolverMethod::FindOne
                | ResolverMethod::FindDuplicates
                | ResolverMethod::GroupBy
        )
    }
}

/// The raw composition of an operation name from an object's names, exactly
/// as upstream's `get-resolver-name.util.ts`, without any camel-casing.
pub(crate) fn compose_operation_name(
    name_singular: &str,
    name_plural: &str,
    method: &ResolverMethod,
) -> String {
    match method {
        ResolverMethod::FindMany => name_plural.to_string(),
        ResolverMethod::FindOne => name_singular.to_string(),
        ResolverMethod::FindDuplicates => format!("{}Duplicates", name_singular),
        ResolverMethod::GroupBy => format!("{}GroupBy", name_plural),
        ResolverMethod::CreateOne => format!("create{}", upper_first(name_singular)),
        ResolverMethod::CreateMany => format!("create{}", upper_first(name_plural)),
        ResolverMethod::UpdateOne => format!("update{}", upper_first(name_singular)),
        ResolverMethod::UpdateMany => format!("update{}", upper_first(name_plural)),
        ResolverMethod::DeleteOne => format!("delete{}", upper_first(name_singular)),
        ResolverMethod::DeleteMany => format!("delete{}", upper_first(name_plural)),
        ResolverMethod::DestroyOne => format!("destroy{}", upper_first(name_singular)),
        ResolverMethod::DestroyMany => format!("destroy{}", upper_first(name_plural)),
        ResolverMethod::RestoreOne => format!("restore{}", upper_first(name_singular)),
        ResolverMethod::RestoreMany => format!("restore{}", upper_first(name_plural)),
        ResolverMethod::MergeMany => format!("merge{}", upper_first(name_plural)),
    }
}

/// The GraphQL operation name for an object and method, or `None` unless
/// both names are plain camel case.
pub fn resolver_name(
    name_singular: &str,
    name_plural: &str,
    method: &ResolverMethod,
) -> Option<String> {
    if !is_plain_camel_case(name_singular) || !is_plain_camel_case(name_plural) {
        return None;
    }
    Some(compose_operation_name(name_singular, name_plural, method))
}

/// An operation name reduced to the characters lodash `camelCase` cannot
/// erase: ASCII letters and digits, lower-cased.
pub(crate) fn clash_key(name: &str) -> String {
    name.bytes()
        .filter(|b| b.is_ascii_alphanumeric())
        .map(|b| b.to_ascii_lowercase() as char)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uuid(s: &str) -> Uuid {
        Uuid::parse_str(s).unwrap()
    }

    #[test]
    fn workspace_schema_name_vectors() {
        assert_eq!(
            workspace_schema_name(uuid("20202020-1c25-4d02-bf25-6aeccf7ea419")),
            "workspace_1wgvd1injqtife6y4rvfbu3h5"
        );
        assert_eq!(
            workspace_schema_name(uuid("3b8e6458-5fc1-4e63-8563-008ccddaa6db")),
            "workspace_3ixj3i1a5avy16ptijtb3lae3"
        );
        assert_eq!(
            workspace_schema_name(uuid("00000000-0000-0000-0000-000000000000")),
            "workspace_0"
        );
        assert_eq!(
            workspace_schema_name(uuid("00000000-0000-0000-0000-000000000001")),
            "workspace_1"
        );
        assert_eq!(
            workspace_schema_name(uuid("ffffffff-ffff-ffff-ffff-ffffffffffff")),
            "workspace_f5lxx1zz5pnorynqglhzmsp33"
        );
    }

    #[test]
    fn table_name_vectors() {
        assert_eq!(table_name("person", true), "person");
        assert_eq!(table_name("rocket", false), "_rocket");
    }

    #[test]
    fn composite_column_name_vectors() {
        assert_eq!(composite_column_name("name", "firstName"), "nameFirstName");
        assert_eq!(
            composite_column_name("address", "addressStreet1"),
            "addressAddressStreet1"
        );
        assert_eq!(
            composite_column_name("createdBy", "source"),
            "createdBySource"
        );
    }

    #[test]
    fn join_column_name_vector() {
        assert_eq!(join_column_name("company"), "companyId");
    }

    #[test]
    fn standard_application_identifier_value() {
        assert_eq!(
            STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER,
            uuid("20202020-64aa-4b6f-b003-9c74b97cee20")
        );
    }

    #[test]
    fn is_plain_camel_case_vectors() {
        for name in [
            "person",
            "workspaceMember",
            "addressStreet1",
            "person2Company",
        ] {
            assert!(is_plain_camel_case(name), "{}", name);
        }
        for name in ["a1b", "myHTTPApi", "Person", "my_object", "", "1abc"] {
            assert!(!is_plain_camel_case(name), "{}", name);
        }
    }

    #[test]
    fn resolver_name_all_fifteen_methods() {
        let cases = [
            (ResolverMethod::FindMany, "people"),
            (ResolverMethod::FindOne, "person"),
            (ResolverMethod::FindDuplicates, "personDuplicates"),
            (ResolverMethod::GroupBy, "peopleGroupBy"),
            (ResolverMethod::CreateOne, "createPerson"),
            (ResolverMethod::CreateMany, "createPeople"),
            (ResolverMethod::UpdateOne, "updatePerson"),
            (ResolverMethod::UpdateMany, "updatePeople"),
            (ResolverMethod::DeleteOne, "deletePerson"),
            (ResolverMethod::DeleteMany, "deletePeople"),
            (ResolverMethod::DestroyOne, "destroyPerson"),
            (ResolverMethod::DestroyMany, "destroyPeople"),
            (ResolverMethod::RestoreOne, "restorePerson"),
            (ResolverMethod::RestoreMany, "restorePeople"),
            (ResolverMethod::MergeMany, "mergePeople"),
        ];
        for (method, expected) in cases {
            assert_eq!(
                resolver_name("person", "people", &method).as_deref(),
                Some(expected)
            );
        }
    }

    #[test]
    fn resolver_name_other_vectors() {
        assert_eq!(
            resolver_name(
                "workspaceMember",
                "workspaceMembers",
                &ResolverMethod::CreateOne
            )
            .as_deref(),
            Some("createWorkspaceMember")
        );
        for method in ResolverMethod::ALL {
            assert!(resolver_name("myHTTPApi", "myHTTPApis", &method).is_none());
        }
    }

    #[test]
    fn resolver_method_all_and_is_read() {
        assert_eq!(ResolverMethod::ALL.len(), 15);
        for method in ResolverMethod::ALL {
            assert_eq!(
                method.is_read(),
                matches!(
                    method,
                    ResolverMethod::FindMany
                        | ResolverMethod::FindOne
                        | ResolverMethod::FindDuplicates
                        | ResolverMethod::GroupBy
                )
            );
        }
    }
}
