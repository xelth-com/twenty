//! Q-001 `port_errors`: the exception types every other ported module throws.
//!
//! Ports, file by file (all under `packages/twenty-server/src/`):
//!
//! - `engine/api/common/common-query-runners/errors/common-query-runner.exception.ts`
//!   -> [`CommonQueryRunnerExceptionCode`], [`CommonQueryRunnerException`]
//! - `engine/api/graphql/graphql-query-runner/errors/graphql-query-runner.exception.ts`
//!   -> [`GraphqlQueryRunnerExceptionCode`], [`GraphqlQueryRunnerException`]
//! - `engine/api/graphql/direct-execution/errors/graphql-direct-execution.exception.ts`
//!   -> [`GraphqlDirectExecutionExceptionCode`], [`GraphqlDirectExecutionException`]
//! - `engine/api/rest/input-request-parsers/rest-input-request-parser.exception.ts`
//!   -> [`RestInputRequestParserExceptionCode`], [`RestInputRequestParserException`]
//!   (every code maps to a default user-friendly message)
//! - `engine/core-modules/record-transformer/record-transformer.exception.ts`
//!   -> [`RecordTransformerExceptionCode`], [`RecordTransformerException`]
//!   (every code maps to a default user-friendly message)
//! - `engine/record-filter/exceptions/record-filter.exception.ts`
//!   -> [`RecordFilterExceptionCode`], [`RecordFilterException`]
//! - `engine/constants/standard-error-message.constant.ts`
//!   -> [`STANDARD_ERROR_MESSAGE`]
//!
//! Each upstream class extends `CustomException`
//! (`src/utils/custom-exception.ts`, not opened) carrying `message`, `code`
//! and a lingui `userFriendlyMessage` descriptor; that shape is modelled once
//! as [`CustomException`] with the English message text as a plain `String`.
//! The upstream files interpolate no `${...}` values, so no interpolation is
//! reproduced here. Ported functions return [`PortError`], which also carries
//! the NestJS `BadRequestException` (HTTP 400, message only, no code) and the
//! GraphQL `UserInputError` (message only) that some parsers throw instead.

use std::fmt;

/// `STANDARD_ERROR_MESSAGE`, the fallback user-facing text of
/// `engine/constants/standard-error-message.constant.ts`.
pub const STANDARD_ERROR_MESSAGE: &str = "An error occurred.";

macro_rules! exception_codes {
    (
        $(#[$meta:meta])*
        $name:ident {
            $( $variant:ident = $value:literal ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $( $variant ),+
        }

        impl $name {
            /// Every code of the upstream enum, in upstream declaration order.
            pub const ALL: &'static [Self] = &[ $( Self::$variant ),+ ];

            /// The exact upstream string of this code.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $( Self::$variant => $value ),+
                }
            }

            /// Parses an upstream code string; `None` when the string is not
            /// one of the codes.
            pub fn from_code(code: &str) -> Option<Self> {
                match code {
                    $( $value => Some(Self::$variant), )+
                    _ => None,
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

exception_codes! {
    /// `CommonQueryRunnerExceptionCode` of
    /// `engine/api/common/common-query-runners/errors/common-query-runner.exception.ts`.
    CommonQueryRunnerExceptionCode {
        MissingFlatIndexMaps = "MISSING_FLAT_INDEX_MAPS",
        RecordNotFound = "RECORD_NOT_FOUND",
        InvalidQueryInput = "INVALID_QUERY_INPUT",
        InvalidAuthContext = "INVALID_AUTH_CONTEXT",
        ArgsConflict = "ARGS_CONFLICT",
        InvalidArgsData = "INVALID_ARGS_DATA",
        InvalidArgsFilter = "INVALID_ARGS_FILTER",
        InvalidArgsFirst = "INVALID_ARGS_FIRST",
        InvalidArgsLast = "INVALID_ARGS_LAST",
        UpsertMultipleMatchingRecordsConflict = "UPSERT_MULTIPLE_MATCHING_RECORDS_CONFLICT",
        MissingSystemField = "MISSING_SYSTEM_FIELD",
        InvalidCursor = "INVALID_CURSOR",
        TooManyRecordsToUpdate = "TOO_MANY_RECORDS_TO_UPDATE",
        BadRequest = "BAD_REQUEST",
        InternalServerError = "INTERNAL_SERVER_ERROR",
        TooComplexQuery = "TOO_COMPLEX_QUERY",
        MissingTimezoneForDateGroupBy = "MISSING_TIMEZONE_FOR_DATE_GROUP_BY",
        InvalidTimezone = "INVALID_TIMEZONE",
    }
}

exception_codes! {
    /// `GraphqlQueryRunnerExceptionCode` of
    /// `engine/api/graphql/graphql-query-runner/errors/graphql-query-runner.exception.ts`.
    GraphqlQueryRunnerExceptionCode {
        InvalidQueryInput = "INVALID_QUERY_INPUT",
        MaxDepthReached = "MAX_DEPTH_REACHED",
        InvalidCursor = "INVALID_CURSOR",
        InvalidDirection = "INVALID_DIRECTION",
        UnsupportedOperator = "UNSUPPORTED_OPERATOR",
        ArgsConflict = "ARGS_CONFLICT",
        FieldNotFound = "FIELD_NOT_FOUND",
        MissingSystemField = "MISSING_SYSTEM_FIELD",
        ObjectMetadataNotFound = "OBJECT_METADATA_NOT_FOUND",
        RecordNotFound = "RECORD_NOT_FOUND",
        InvalidArgsFirst = "INVALID_ARGS_FIRST",
        InvalidArgsLast = "INVALID_ARGS_LAST",
        RelationSettingsNotFound = "RELATION_SETTINGS_NOT_FOUND",
        RelationTargetObjectMetadataNotFound = "RELATION_TARGET_OBJECT_METADATA_NOT_FOUND",
        NotImplemented = "NOT_IMPLEMENTED",
        InvalidPostHookPayload = "INVALID_POST_HOOK_PAYLOAD",
        UpsertMultipleMatchingRecordsConflict = "UPSERT_MULTIPLE_MATCHING_RECORDS_CONFLICT",
        UpsertMaxRecordsExceeded = "UPSERT_MAX_RECORDS_EXCEEDED",
    }
}

exception_codes! {
    /// `GraphqlDirectExecutionExceptionCode` of
    /// `engine/api/graphql/direct-execution/errors/graphql-direct-execution.exception.ts`.
    GraphqlDirectExecutionExceptionCode {
        InvalidQueryInput = "INVALID_QUERY_INPUT",
        UnknownMethod = "UNKNOWN_METHOD",
        InvalidResultType = "INVALID_RESULT_TYPE",
    }
}

exception_codes! {
    /// `RestInputRequestParserExceptionCode` of
    /// `engine/api/rest/input-request-parsers/rest-input-request-parser.exception.ts`.
    RestInputRequestParserExceptionCode {
        InvalidAggregateFieldsQueryParam = "INVALID_AGGREGATE_FIELDS_QUERY_PARAM",
        InvalidGroupByQueryParam = "INVALID_GROUP_BY_QUERY_PARAM",
        InvalidOrderByWithGroupByQueryParam = "INVALID_ORDER_BY_WITH_GROUP_BY_QUERY_PARAM",
        InvalidOrderByQueryParam = "INVALID_ORDER_BY_QUERY_PARAM",
        InvalidDepthQueryParam = "INVALID_DEPTH_QUERY_PARAM",
        InvalidFieldsQueryParam = "INVALID_FIELDS_QUERY_PARAM",
        InvalidLimitQueryParam = "INVALID_LIMIT_QUERY_PARAM",
        InvalidFilterQueryParam = "INVALID_FILTER_QUERY_PARAM",
    }
}

exception_codes! {
    /// `RecordTransformerExceptionCode` of
    /// `engine/core-modules/record-transformer/record-transformer.exception.ts`.
    RecordTransformerExceptionCode {
        InvalidUrl = "INVALID_URL",
        InvalidPhoneNumber = "INVALID_PHONE_NUMBER",
        InvalidPhoneCountryCode = "INVALID_PHONE_COUNTRY_CODE",
        InvalidPhoneCallingCode = "INVALID_PHONE_CALLING_CODE",
        ConflictingPhoneCountryCode = "CONFLICTING_PHONE_COUNTRY_CODE",
        ConflictingPhoneCallingCode = "CONFLICTING_PHONE_CALLING_CODE",
        ConflictingPhoneCallingCodeAndCountryCode =
            "CONFLICTING_PHONE_CALLING_CODE_AND_COUNTRY_CODE",
    }
}

exception_codes! {
    /// `RecordFilterExceptionCode` of
    /// `engine/record-filter/exceptions/record-filter.exception.ts`.
    RecordFilterExceptionCode {
        InvalidQueryInput = "INVALID_QUERY_INPUT",
        UnsupportedOperator = "UNSUPPORTED_OPERATOR",
    }
}

/// The shape of upstream's `CustomException` base class
/// (`src/utils/custom-exception.ts`, not opened): `message`, `code` and a
/// `userFriendlyMessage` (a lingui descriptor upstream; its English text
/// here).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomException<C> {
    pub message: String,
    pub code: C,
    pub user_friendly_message: String,
}

impl<C: fmt::Display> CustomException<C> {
    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn code(&self) -> &C {
        &self.code
    }

    pub fn user_friendly_message(&self) -> &str {
        &self.user_friendly_message
    }
}

impl<C: fmt::Display> fmt::Display for CustomException<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl<C: fmt::Debug + fmt::Display> std::error::Error for CustomException<C> {}

/// `CommonQueryRunnerException`.
pub type CommonQueryRunnerException = CustomException<CommonQueryRunnerExceptionCode>;

impl CommonQueryRunnerException {
    /// `new CommonQueryRunnerException(message, code, { userFriendlyMessage })`
    /// — the user-friendly message is required for this family.
    pub fn new(
        message: impl Into<String>,
        code: CommonQueryRunnerExceptionCode,
        user_friendly_message: impl Into<String>,
    ) -> Self {
        Self {
            message: message.into(),
            code,
            user_friendly_message: user_friendly_message.into(),
        }
    }
}

/// `GraphqlQueryRunnerException`.
pub type GraphqlQueryRunnerException = CustomException<GraphqlQueryRunnerExceptionCode>;

impl GraphqlQueryRunnerException {
    /// `new GraphqlQueryRunnerException(message, code, { userFriendlyMessage })`
    /// — the user-friendly message is required for this family.
    pub fn new(
        message: impl Into<String>,
        code: GraphqlQueryRunnerExceptionCode,
        user_friendly_message: impl Into<String>,
    ) -> Self {
        Self {
            message: message.into(),
            code,
            user_friendly_message: user_friendly_message.into(),
        }
    }
}

/// `GraphqlDirectExecutionException`.
pub type GraphqlDirectExecutionException = CustomException<GraphqlDirectExecutionExceptionCode>;

impl GraphqlDirectExecutionException {
    /// `new GraphqlDirectExecutionException(message, code, { userFriendlyMessage })`
    /// — the user-friendly message is required for this family.
    pub fn new(
        message: impl Into<String>,
        code: GraphqlDirectExecutionExceptionCode,
        user_friendly_message: impl Into<String>,
    ) -> Self {
        Self {
            message: message.into(),
            code,
            user_friendly_message: user_friendly_message.into(),
        }
    }
}

/// `getRestInputRequestParserExceptionUserFriendlyMessage`: the default
/// user-friendly text of every `RestInputRequestParserExceptionCode`.
pub fn rest_input_request_parser_default_user_friendly_message(
    code: RestInputRequestParserExceptionCode,
) -> &'static str {
    match code {
        RestInputRequestParserExceptionCode::InvalidAggregateFieldsQueryParam => {
            "Invalid aggregate fields parameter."
        }
        RestInputRequestParserExceptionCode::InvalidGroupByQueryParam => {
            "Invalid group by parameter."
        }
        RestInputRequestParserExceptionCode::InvalidOrderByWithGroupByQueryParam => {
            "Invalid order by with group by parameter."
        }
        RestInputRequestParserExceptionCode::InvalidOrderByQueryParam => {
            "Invalid order by parameter."
        }
        RestInputRequestParserExceptionCode::InvalidDepthQueryParam => "Invalid depth parameter.",
        RestInputRequestParserExceptionCode::InvalidFieldsQueryParam => "Invalid fields parameter.",
        RestInputRequestParserExceptionCode::InvalidLimitQueryParam => "Invalid limit parameter.",
        RestInputRequestParserExceptionCode::InvalidFilterQueryParam => "Invalid filter parameter.",
    }
}

/// `RestInputRequestParserException`: the user-friendly message defaults per
/// code and may be overridden.
pub type RestInputRequestParserException = CustomException<RestInputRequestParserExceptionCode>;

impl RestInputRequestParserException {
    /// `new RestInputRequestParserException(message, code, {})` — the
    /// user-friendly message is the code's default text.
    pub fn new(message: impl Into<String>, code: RestInputRequestParserExceptionCode) -> Self {
        Self {
            message: message.into(),
            code,
            user_friendly_message: rest_input_request_parser_default_user_friendly_message(code)
                .to_string(),
        }
    }

    /// `new RestInputRequestParserException(message, code, { userFriendlyMessage })`
    /// — an explicit descriptor overrides the default.
    pub fn with_user_friendly_message(
        message: impl Into<String>,
        code: RestInputRequestParserExceptionCode,
        user_friendly_message: impl Into<String>,
    ) -> Self {
        Self {
            message: message.into(),
            code,
            user_friendly_message: user_friendly_message.into(),
        }
    }
}

/// `getRecordTransformerExceptionUserFriendlyMessage`: the default
/// user-friendly text of every `RecordTransformerExceptionCode`.
pub fn record_transformer_default_user_friendly_message(
    code: RecordTransformerExceptionCode,
) -> &'static str {
    match code {
        RecordTransformerExceptionCode::InvalidUrl => "Invalid URL format.",
        RecordTransformerExceptionCode::InvalidPhoneNumber => "Invalid phone number.",
        RecordTransformerExceptionCode::InvalidPhoneCountryCode => "Invalid phone country code.",
        RecordTransformerExceptionCode::InvalidPhoneCallingCode => "Invalid phone calling code.",
        RecordTransformerExceptionCode::ConflictingPhoneCountryCode => {
            "Conflicting phone country code."
        }
        RecordTransformerExceptionCode::ConflictingPhoneCallingCode => {
            "Conflicting phone calling code."
        }
        RecordTransformerExceptionCode::ConflictingPhoneCallingCodeAndCountryCode => {
            "Conflicting phone calling code and country code."
        }
    }
}

/// `RecordTransformerException`: the user-friendly message defaults per code
/// and may be overridden.
pub type RecordTransformerException = CustomException<RecordTransformerExceptionCode>;

impl RecordTransformerException {
    /// `new RecordTransformerException(message, code, {})` — the
    /// user-friendly message is the code's default text.
    pub fn new(message: impl Into<String>, code: RecordTransformerExceptionCode) -> Self {
        Self {
            message: message.into(),
            code,
            user_friendly_message: record_transformer_default_user_friendly_message(code)
                .to_string(),
        }
    }

    /// `new RecordTransformerException(message, code, { userFriendlyMessage })`
    /// — an explicit descriptor overrides the default.
    pub fn with_user_friendly_message(
        message: impl Into<String>,
        code: RecordTransformerExceptionCode,
        user_friendly_message: impl Into<String>,
    ) -> Self {
        Self {
            message: message.into(),
            code,
            user_friendly_message: user_friendly_message.into(),
        }
    }
}

/// `RecordFilterException`.
pub type RecordFilterException = CustomException<RecordFilterExceptionCode>;

impl RecordFilterException {
    /// `new RecordFilterException({ message, code, userFriendlyMessage })` —
    /// the user-friendly message is required for this family.
    pub fn new(
        message: impl Into<String>,
        code: RecordFilterExceptionCode,
        user_friendly_message: impl Into<String>,
    ) -> Self {
        Self {
            message: message.into(),
            code,
            user_friendly_message: user_friendly_message.into(),
        }
    }
}

/// The error every ported function returns: one variant per exception family
/// above, plus the two code-less exceptions upstream's parsers also throw.
#[derive(Debug, Clone, PartialEq)]
pub enum PortError {
    CommonQueryRunner(CommonQueryRunnerException),
    GraphqlQueryRunner(GraphqlQueryRunnerException),
    GraphqlDirectExecution(GraphqlDirectExecutionException),
    RestInputRequestParser(RestInputRequestParserException),
    RecordTransformer(RecordTransformerException),
    RecordFilter(RecordFilterException),
    /// NestJS `BadRequestException`: HTTP 400, message only, no code and no
    /// user-friendly message.
    BadRequest(String),
    /// GraphQL `UserInputError`: message only, no code.
    UserInputError(String),
}

impl PortError {
    pub fn message(&self) -> &str {
        match self {
            PortError::CommonQueryRunner(e) => e.message(),
            PortError::GraphqlQueryRunner(e) => e.message(),
            PortError::GraphqlDirectExecution(e) => e.message(),
            PortError::RestInputRequestParser(e) => e.message(),
            PortError::RecordTransformer(e) => e.message(),
            PortError::RecordFilter(e) => e.message(),
            PortError::BadRequest(message) => message,
            PortError::UserInputError(message) => message,
        }
    }

    /// The exception family's code string, or `None` for the code-less
    /// `BadRequest` / `UserInputError` variants.
    pub fn code(&self) -> Option<&str> {
        match self {
            PortError::CommonQueryRunner(e) => Some(e.code().as_str()),
            PortError::GraphqlQueryRunner(e) => Some(e.code().as_str()),
            PortError::GraphqlDirectExecution(e) => Some(e.code().as_str()),
            PortError::RestInputRequestParser(e) => Some(e.code().as_str()),
            PortError::RecordTransformer(e) => Some(e.code().as_str()),
            PortError::RecordFilter(e) => Some(e.code().as_str()),
            PortError::BadRequest(_) | PortError::UserInputError(_) => None,
        }
    }

    /// The exception's user-friendly message, or `None` for the code-less
    /// variants, which upstream never gives one.
    pub fn user_friendly_message(&self) -> Option<&str> {
        match self {
            PortError::CommonQueryRunner(e) => Some(e.user_friendly_message()),
            PortError::GraphqlQueryRunner(e) => Some(e.user_friendly_message()),
            PortError::GraphqlDirectExecution(e) => Some(e.user_friendly_message()),
            PortError::RestInputRequestParser(e) => Some(e.user_friendly_message()),
            PortError::RecordTransformer(e) => Some(e.user_friendly_message()),
            PortError::RecordFilter(e) => Some(e.user_friendly_message()),
            PortError::BadRequest(_) | PortError::UserInputError(_) => None,
        }
    }
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for PortError {}

impl From<CommonQueryRunnerException> for PortError {
    fn from(error: CommonQueryRunnerException) -> Self {
        PortError::CommonQueryRunner(error)
    }
}

impl From<GraphqlQueryRunnerException> for PortError {
    fn from(error: GraphqlQueryRunnerException) -> Self {
        PortError::GraphqlQueryRunner(error)
    }
}

impl From<GraphqlDirectExecutionException> for PortError {
    fn from(error: GraphqlDirectExecutionException) -> Self {
        PortError::GraphqlDirectExecution(error)
    }
}

impl From<RestInputRequestParserException> for PortError {
    fn from(error: RestInputRequestParserException) -> Self {
        PortError::RestInputRequestParser(error)
    }
}

impl From<RecordTransformerException> for PortError {
    fn from(error: RecordTransformerException) -> Self {
        PortError::RecordTransformer(error)
    }
}

impl From<RecordFilterException> for PortError {
    fn from(error: RecordFilterException) -> Self {
        PortError::RecordFilter(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_error_message_is_upstreams_text() {
        assert_eq!(STANDARD_ERROR_MESSAGE, "An error occurred.");
    }

    #[test]
    fn common_query_runner_codes_are_exactly_upstreams() {
        assert_eq!(
            CommonQueryRunnerExceptionCode::ALL
                .iter()
                .map(|code| code.as_str())
                .collect::<Vec<_>>(),
            vec![
                "MISSING_FLAT_INDEX_MAPS",
                "RECORD_NOT_FOUND",
                "INVALID_QUERY_INPUT",
                "INVALID_AUTH_CONTEXT",
                "ARGS_CONFLICT",
                "INVALID_ARGS_DATA",
                "INVALID_ARGS_FILTER",
                "INVALID_ARGS_FIRST",
                "INVALID_ARGS_LAST",
                "UPSERT_MULTIPLE_MATCHING_RECORDS_CONFLICT",
                "MISSING_SYSTEM_FIELD",
                "INVALID_CURSOR",
                "TOO_MANY_RECORDS_TO_UPDATE",
                "BAD_REQUEST",
                "INTERNAL_SERVER_ERROR",
                "TOO_COMPLEX_QUERY",
                "MISSING_TIMEZONE_FOR_DATE_GROUP_BY",
                "INVALID_TIMEZONE",
            ]
        );
    }

    #[test]
    fn graphql_query_runner_codes_are_exactly_upstreams() {
        assert_eq!(
            GraphqlQueryRunnerExceptionCode::ALL
                .iter()
                .map(|code| code.as_str())
                .collect::<Vec<_>>(),
            vec![
                "INVALID_QUERY_INPUT",
                "MAX_DEPTH_REACHED",
                "INVALID_CURSOR",
                "INVALID_DIRECTION",
                "UNSUPPORTED_OPERATOR",
                "ARGS_CONFLICT",
                "FIELD_NOT_FOUND",
                "MISSING_SYSTEM_FIELD",
                "OBJECT_METADATA_NOT_FOUND",
                "RECORD_NOT_FOUND",
                "INVALID_ARGS_FIRST",
                "INVALID_ARGS_LAST",
                "RELATION_SETTINGS_NOT_FOUND",
                "RELATION_TARGET_OBJECT_METADATA_NOT_FOUND",
                "NOT_IMPLEMENTED",
                "INVALID_POST_HOOK_PAYLOAD",
                "UPSERT_MULTIPLE_MATCHING_RECORDS_CONFLICT",
                "UPSERT_MAX_RECORDS_EXCEEDED",
            ]
        );
    }

    #[test]
    fn graphql_direct_execution_codes_are_exactly_upstreams() {
        assert_eq!(
            GraphqlDirectExecutionExceptionCode::ALL
                .iter()
                .map(|code| code.as_str())
                .collect::<Vec<_>>(),
            vec![
                "INVALID_QUERY_INPUT",
                "UNKNOWN_METHOD",
                "INVALID_RESULT_TYPE",
            ]
        );
    }

    #[test]
    fn rest_input_request_parser_codes_are_exactly_upstreams() {
        assert_eq!(
            RestInputRequestParserExceptionCode::ALL
                .iter()
                .map(|code| code.as_str())
                .collect::<Vec<_>>(),
            vec![
                "INVALID_AGGREGATE_FIELDS_QUERY_PARAM",
                "INVALID_GROUP_BY_QUERY_PARAM",
                "INVALID_ORDER_BY_WITH_GROUP_BY_QUERY_PARAM",
                "INVALID_ORDER_BY_QUERY_PARAM",
                "INVALID_DEPTH_QUERY_PARAM",
                "INVALID_FIELDS_QUERY_PARAM",
                "INVALID_LIMIT_QUERY_PARAM",
                "INVALID_FILTER_QUERY_PARAM",
            ]
        );
    }

    #[test]
    fn record_transformer_codes_are_exactly_upstreams() {
        assert_eq!(
            RecordTransformerExceptionCode::ALL
                .iter()
                .map(|code| code.as_str())
                .collect::<Vec<_>>(),
            vec![
                "INVALID_URL",
                "INVALID_PHONE_NUMBER",
                "INVALID_PHONE_COUNTRY_CODE",
                "INVALID_PHONE_CALLING_CODE",
                "CONFLICTING_PHONE_COUNTRY_CODE",
                "CONFLICTING_PHONE_CALLING_CODE",
                "CONFLICTING_PHONE_CALLING_CODE_AND_COUNTRY_CODE",
            ]
        );
    }

    #[test]
    fn record_filter_codes_are_exactly_upstreams() {
        assert_eq!(
            RecordFilterExceptionCode::ALL
                .iter()
                .map(|code| code.as_str())
                .collect::<Vec<_>>(),
            vec!["INVALID_QUERY_INPUT", "UNSUPPORTED_OPERATOR",]
        );
    }

    #[test]
    fn every_code_round_trips_through_from_code() {
        macro_rules! round_trip {
            ($family:ident) => {
                for code in $family::ALL {
                    assert_eq!($family::from_code(code.as_str()), Some(*code));
                }
                assert_eq!($family::from_code("NOT_A_CODE"), None);
            };
        }
        round_trip!(CommonQueryRunnerExceptionCode);
        round_trip!(GraphqlQueryRunnerExceptionCode);
        round_trip!(GraphqlDirectExecutionExceptionCode);
        round_trip!(RestInputRequestParserExceptionCode);
        round_trip!(RecordTransformerExceptionCode);
        round_trip!(RecordFilterExceptionCode);
    }

    #[test]
    fn rest_parser_codes_default_their_user_friendly_message() {
        assert_eq!(
            rest_input_request_parser_default_user_friendly_message(
                RestInputRequestParserExceptionCode::InvalidAggregateFieldsQueryParam
            ),
            "Invalid aggregate fields parameter."
        );
        assert_eq!(
            rest_input_request_parser_default_user_friendly_message(
                RestInputRequestParserExceptionCode::InvalidGroupByQueryParam
            ),
            "Invalid group by parameter."
        );
        assert_eq!(
            rest_input_request_parser_default_user_friendly_message(
                RestInputRequestParserExceptionCode::InvalidOrderByWithGroupByQueryParam
            ),
            "Invalid order by with group by parameter."
        );
        assert_eq!(
            rest_input_request_parser_default_user_friendly_message(
                RestInputRequestParserExceptionCode::InvalidOrderByQueryParam
            ),
            "Invalid order by parameter."
        );
        assert_eq!(
            rest_input_request_parser_default_user_friendly_message(
                RestInputRequestParserExceptionCode::InvalidDepthQueryParam
            ),
            "Invalid depth parameter."
        );
        assert_eq!(
            rest_input_request_parser_default_user_friendly_message(
                RestInputRequestParserExceptionCode::InvalidFieldsQueryParam
            ),
            "Invalid fields parameter."
        );
        assert_eq!(
            rest_input_request_parser_default_user_friendly_message(
                RestInputRequestParserExceptionCode::InvalidLimitQueryParam
            ),
            "Invalid limit parameter."
        );
        assert_eq!(
            rest_input_request_parser_default_user_friendly_message(
                RestInputRequestParserExceptionCode::InvalidFilterQueryParam
            ),
            "Invalid filter parameter."
        );
    }

    #[test]
    fn record_transformer_codes_default_their_user_friendly_message() {
        assert_eq!(
            record_transformer_default_user_friendly_message(
                RecordTransformerExceptionCode::InvalidUrl
            ),
            "Invalid URL format."
        );
        assert_eq!(
            record_transformer_default_user_friendly_message(
                RecordTransformerExceptionCode::InvalidPhoneNumber
            ),
            "Invalid phone number."
        );
        assert_eq!(
            record_transformer_default_user_friendly_message(
                RecordTransformerExceptionCode::InvalidPhoneCountryCode
            ),
            "Invalid phone country code."
        );
        assert_eq!(
            record_transformer_default_user_friendly_message(
                RecordTransformerExceptionCode::InvalidPhoneCallingCode
            ),
            "Invalid phone calling code."
        );
        assert_eq!(
            record_transformer_default_user_friendly_message(
                RecordTransformerExceptionCode::ConflictingPhoneCountryCode
            ),
            "Conflicting phone country code."
        );
        assert_eq!(
            record_transformer_default_user_friendly_message(
                RecordTransformerExceptionCode::ConflictingPhoneCallingCode
            ),
            "Conflicting phone calling code."
        );
        assert_eq!(
            record_transformer_default_user_friendly_message(
                RecordTransformerExceptionCode::ConflictingPhoneCallingCodeAndCountryCode
            ),
            "Conflicting phone calling code and country code."
        );
    }

    #[test]
    fn required_friendly_families_keep_message_code_and_friendly_text() {
        let error = CommonQueryRunnerException::new(
            "boom",
            CommonQueryRunnerExceptionCode::InvalidCursor,
            "The cursor is broken.",
        );
        assert_eq!(error.message(), "boom");
        assert_eq!(error.code(), &CommonQueryRunnerExceptionCode::InvalidCursor);
        assert_eq!(error.user_friendly_message(), "The cursor is broken.");
        assert_eq!(error.to_string(), "boom");

        let error = GraphqlQueryRunnerException::new(
            "nope",
            GraphqlQueryRunnerExceptionCode::MaxDepthReached,
            "Too deep.",
        );
        assert_eq!(
            error.code(),
            &GraphqlQueryRunnerExceptionCode::MaxDepthReached
        );

        let error = GraphqlDirectExecutionException::new(
            "what",
            GraphqlDirectExecutionExceptionCode::UnknownMethod,
            "Unknown method.",
        );
        assert_eq!(
            error.code(),
            &GraphqlDirectExecutionExceptionCode::UnknownMethod
        );

        let error = RecordFilterException::new(
            "bad operator",
            RecordFilterExceptionCode::UnsupportedOperator,
            "Unsupported.",
        );
        assert_eq!(
            error.code(),
            &RecordFilterExceptionCode::UnsupportedOperator
        );
    }

    #[test]
    fn rest_parser_exception_defaults_and_overrides_its_friendly_text() {
        let error = RestInputRequestParserException::new(
            "bad",
            RestInputRequestParserExceptionCode::InvalidLimitQueryParam,
        );
        assert_eq!(error.message(), "bad");
        assert_eq!(error.user_friendly_message(), "Invalid limit parameter.");

        let error = RestInputRequestParserException::with_user_friendly_message(
            "bad",
            RestInputRequestParserExceptionCode::InvalidLimitQueryParam,
            "Use a smaller limit.",
        );
        assert_eq!(error.user_friendly_message(), "Use a smaller limit.");
    }

    #[test]
    fn record_transformer_exception_defaults_and_overrides_its_friendly_text() {
        let error = RecordTransformerException::new(
            "bad",
            RecordTransformerExceptionCode::InvalidPhoneNumber,
        );
        assert_eq!(error.message(), "bad");
        assert_eq!(error.user_friendly_message(), "Invalid phone number.");

        let error = RecordTransformerException::with_user_friendly_message(
            "bad",
            RecordTransformerExceptionCode::InvalidPhoneNumber,
            "Check the number.",
        );
        assert_eq!(error.user_friendly_message(), "Check the number.");
    }

    #[test]
    fn port_error_exposes_message_code_and_friendly_text_per_family() {
        let error = PortError::CommonQueryRunner(CommonQueryRunnerException::new(
            "boom",
            CommonQueryRunnerExceptionCode::InvalidCursor,
            "The cursor is broken.",
        ));
        assert_eq!(error.message(), "boom");
        assert_eq!(error.code(), Some("INVALID_CURSOR"));
        assert_eq!(error.user_friendly_message(), Some("The cursor is broken."));

        let error = PortError::GraphqlQueryRunner(GraphqlQueryRunnerException::new(
            "boom",
            GraphqlQueryRunnerExceptionCode::FieldNotFound,
            "No such field.",
        ));
        assert_eq!(error.code(), Some("FIELD_NOT_FOUND"));

        let error = PortError::GraphqlDirectExecution(GraphqlDirectExecutionException::new(
            "boom",
            GraphqlDirectExecutionExceptionCode::InvalidResultType,
            "Wrong type.",
        ));
        assert_eq!(error.code(), Some("INVALID_RESULT_TYPE"));

        let error = PortError::RestInputRequestParser(RestInputRequestParserException::new(
            "boom",
            RestInputRequestParserExceptionCode::InvalidFilterQueryParam,
        ));
        assert_eq!(error.code(), Some("INVALID_FILTER_QUERY_PARAM"));
        assert_eq!(
            error.user_friendly_message(),
            Some("Invalid filter parameter.")
        );

        let error = PortError::RecordTransformer(RecordTransformerException::new(
            "boom",
            RecordTransformerExceptionCode::InvalidUrl,
        ));
        assert_eq!(error.code(), Some("INVALID_URL"));

        let error = PortError::RecordFilter(RecordFilterException::new(
            "boom",
            RecordFilterExceptionCode::InvalidQueryInput,
            "Bad query.",
        ));
        assert_eq!(error.code(), Some("INVALID_QUERY_INPUT"));
    }

    #[test]
    fn code_less_variants_carry_no_code_and_no_friendly_text() {
        let error = PortError::BadRequest("limit must be a number".to_string());
        assert_eq!(error.message(), "limit must be a number");
        assert_eq!(error.code(), None);
        assert_eq!(error.user_friendly_message(), None);
        assert_eq!(error.to_string(), "limit must be a number");

        let error = PortError::UserInputError("after and before cannot combine".to_string());
        assert_eq!(error.message(), "after and before cannot combine");
        assert_eq!(error.code(), None);
        assert_eq!(error.user_friendly_message(), None);
    }
}
