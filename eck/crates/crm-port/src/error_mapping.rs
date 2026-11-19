//! Q-056 `error_mapping`: what a client sees for each error code.
//!
//! Ports, file by file (all under `packages/twenty-server/src/`):
//!
//! - `engine/api/common/common-query-runners/utils/common-query-runner-to-rest-api-exception-handler.util.ts`
//!   -> [`common_query_runner_to_rest_api_exception_handler`]
//! - `engine/api/common/common-query-runners/utils/common-query-runner-to-graphql-api-exception-handler.util.ts`
//!   -> [`common_query_runner_to_graphql_api_exception_handler`]
//! - `engine/api/graphql/workspace-query-runner/utils/record-filter-graphql-api-exception-handler.util.ts`
//!   -> [`record_filter_graphql_api_exception_handler`]
//! - `engine/core-modules/record-transformer/utils/record-transformer-graphql-api-exception-handler.util.ts`
//!   -> [`record_transformer_graphql_api_exception_handler`]
//! - `engine/api/rest/utils/workspace-query-runner-rest-api-exception-handler.util.ts`
//!   -> [`workspace_query_runner_rest_api_exception_handler`] and
//!   [`format_common_select_fields_rest_error`]
//!
//! The NestJS HTTP exceptions become [`RestApiException`] (status + message);
//! the GraphQL error classes of
//! `engine/core-modules/graphql/utils/graphql-errors.util.ts` become
//! [`GraphqlApiException`] with their `ErrorCode` extension strings
//! (`NOT_FOUND`, `BAD_USER_INPUT`, `UNAUTHENTICATED`,
//! `INTERNAL_SERVER_ERROR`), the wrapped `CustomException`'s code as
//! `subCode` and its `userFriendlyMessage`.
//!
//! Branches NOT ported, per the queue note: `RecordShareException`,
//! `UsageLimitException`, `ThrottlerException`, `TwentyOrmException` (its
//! `isTwentyOrmUserInputError` branch) — none is a Q-001 exception type —
//! and `RecordValidationRuleException`, an Enterprise-licensed feature whose
//! exception was deliberately neither read nor ported. The
//! `CommonSelectFieldsException` branch is ported only as its message format
//! ([`format_common_select_fields_rest_error`]); the exception type itself
//! is not modelled. The dispatcher's `default: throw error` becomes
//! [`WorkspaceQueryRunnerRestError::Unhandled`].

use crate::port_errors::{
    CommonQueryRunnerException, CommonQueryRunnerExceptionCode, PortError, RecordFilterException,
    RecordTransformerException,
};

/// A NestJS HTTP exception: status code and message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestApiException {
    /// `BadRequestException` (400).
    BadRequest(String),
    /// `UnauthorizedException` (401).
    Unauthorized(String),
    /// `NotFoundException` (404).
    NotFound(String),
    /// `InternalServerErrorException` (500).
    InternalServerError(String),
}

impl RestApiException {
    pub fn status(&self) -> u16 {
        match self {
            RestApiException::BadRequest(_) => 400,
            RestApiException::Unauthorized(_) => 401,
            RestApiException::NotFound(_) => 404,
            RestApiException::InternalServerError(_) => 500,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            RestApiException::BadRequest(message)
            | RestApiException::Unauthorized(message)
            | RestApiException::NotFound(message)
            | RestApiException::InternalServerError(message) => message,
        }
    }
}

/// The `ErrorCode` extension strings of the four GraphQL error classes used
/// by the ported handlers (`graphql-errors.util.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GraphqlErrorCode {
    /// `NotFoundError`.
    NotFound,
    /// `UserInputError`.
    BadUserInput,
    /// `AuthenticationError`.
    Unauthenticated,
    /// `InternalServerError`.
    InternalServerError,
}

impl GraphqlErrorCode {
    /// The exact `ErrorCode` string of `graphql-errors.util.ts`.
    pub const fn as_str(self) -> &'static str {
        match self {
            GraphqlErrorCode::NotFound => "NOT_FOUND",
            GraphqlErrorCode::BadUserInput => "BAD_USER_INPUT",
            GraphqlErrorCode::Unauthenticated => "UNAUTHENTICATED",
            GraphqlErrorCode::InternalServerError => "INTERNAL_SERVER_ERROR",
        }
    }
}

/// A GraphQL error class wrapping a `CustomException`: its class code, the
/// wrapped exception's message, `subCode` (the exception's code) and
/// `userFriendlyMessage` — exactly the extensions `BaseGraphQLError` builds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphqlApiException {
    pub code: GraphqlErrorCode,
    pub message: String,
    pub sub_code: String,
    pub user_friendly_message: String,
}

/// `commonQueryRunnerToRestApiExceptionHandler`.
pub fn common_query_runner_to_rest_api_exception_handler(
    error: &CommonQueryRunnerException,
) -> RestApiException {
    match error.code {
        CommonQueryRunnerExceptionCode::ArgsConflict
        | CommonQueryRunnerExceptionCode::InvalidArgsFirst
        | CommonQueryRunnerExceptionCode::InvalidArgsLast
        | CommonQueryRunnerExceptionCode::InvalidQueryInput
        | CommonQueryRunnerExceptionCode::InvalidArgsData
        | CommonQueryRunnerExceptionCode::InvalidArgsFilter
        | CommonQueryRunnerExceptionCode::UpsertMultipleMatchingRecordsConflict
        | CommonQueryRunnerExceptionCode::InvalidCursor
        | CommonQueryRunnerExceptionCode::TooManyRecordsToUpdate
        | CommonQueryRunnerExceptionCode::BadRequest
        | CommonQueryRunnerExceptionCode::TooComplexQuery
        | CommonQueryRunnerExceptionCode::MissingTimezoneForDateGroupBy
        | CommonQueryRunnerExceptionCode::InvalidTimezone => {
            RestApiException::BadRequest(error.message.clone())
        }
        // `new NotFoundException('Record not found')` — fixed text, not the
        // exception's own message.
        CommonQueryRunnerExceptionCode::RecordNotFound => {
            RestApiException::NotFound("Record not found".to_string())
        }
        CommonQueryRunnerExceptionCode::InvalidAuthContext => {
            RestApiException::Unauthorized(error.message.clone())
        }
        CommonQueryRunnerExceptionCode::MissingFlatIndexMaps
        | CommonQueryRunnerExceptionCode::MissingSystemField
        | CommonQueryRunnerExceptionCode::InternalServerError => {
            RestApiException::InternalServerError(error.message.clone())
        }
    }
}

/// `commonQueryRunnerToGraphqlApiExceptionHandler`.
pub fn common_query_runner_to_graphql_api_exception_handler(
    error: &CommonQueryRunnerException,
) -> GraphqlApiException {
    let code = match error.code {
        CommonQueryRunnerExceptionCode::RecordNotFound => GraphqlErrorCode::NotFound,
        CommonQueryRunnerExceptionCode::ArgsConflict
        | CommonQueryRunnerExceptionCode::InvalidArgsFirst
        | CommonQueryRunnerExceptionCode::InvalidArgsLast
        | CommonQueryRunnerExceptionCode::InvalidQueryInput
        | CommonQueryRunnerExceptionCode::InvalidArgsData
        | CommonQueryRunnerExceptionCode::InvalidArgsFilter
        | CommonQueryRunnerExceptionCode::UpsertMultipleMatchingRecordsConflict
        | CommonQueryRunnerExceptionCode::InvalidCursor
        | CommonQueryRunnerExceptionCode::TooManyRecordsToUpdate
        | CommonQueryRunnerExceptionCode::BadRequest
        | CommonQueryRunnerExceptionCode::TooComplexQuery
        | CommonQueryRunnerExceptionCode::MissingTimezoneForDateGroupBy
        | CommonQueryRunnerExceptionCode::InvalidTimezone => GraphqlErrorCode::BadUserInput,
        CommonQueryRunnerExceptionCode::InvalidAuthContext => GraphqlErrorCode::Unauthenticated,
        CommonQueryRunnerExceptionCode::MissingFlatIndexMaps
        | CommonQueryRunnerExceptionCode::MissingSystemField
        | CommonQueryRunnerExceptionCode::InternalServerError => {
            GraphqlErrorCode::InternalServerError
        }
    };
    GraphqlApiException {
        code,
        message: error.message.clone(),
        sub_code: error.code.as_str().to_string(),
        user_friendly_message: error.user_friendly_message.clone(),
    }
}

/// `recordFilterGraphqlApiExceptionHandler`: every record-filter code is a
/// `UserInputError`.
pub fn record_filter_graphql_api_exception_handler(
    error: &RecordFilterException,
) -> GraphqlApiException {
    GraphqlApiException {
        code: GraphqlErrorCode::BadUserInput,
        message: error.message.clone(),
        sub_code: error.code.as_str().to_string(),
        user_friendly_message: error.user_friendly_message.clone(),
    }
}

/// `recordTransformerGraphqlApiExceptionHandler`: every record-transformer
/// code is a `UserInputError`.
pub fn record_transformer_graphql_api_exception_handler(
    error: &RecordTransformerException,
) -> GraphqlApiException {
    GraphqlApiException {
        code: GraphqlErrorCode::BadUserInput,
        message: error.message.clone(),
        sub_code: error.code.as_str().to_string(),
        user_friendly_message: error.user_friendly_message.clone(),
    }
}

/// The `'fields' parameter invalid. <message>` message of the dispatcher's
/// `CommonSelectFieldsException` branch.
pub fn format_common_select_fields_rest_error(message: &str) -> String {
    format!("'fields' parameter invalid. {message}")
}

/// The outcome of [`workspace_query_runner_rest_api_exception_handler`]: a
/// mapped HTTP exception, or the original error rethrown (`default: throw
/// error`).
#[derive(Debug, Clone, PartialEq)]
pub enum WorkspaceQueryRunnerRestError {
    Mapped(RestApiException),
    Unhandled(PortError),
}

/// `workspaceQueryRunnerRestApiExceptionHandler`. Only the Q-001 exception
/// families are dispatched; every other family falls through to
/// [`WorkspaceQueryRunnerRestError::Unhandled`] (upstream rethrows it).
pub fn workspace_query_runner_rest_api_exception_handler(
    error: PortError,
) -> WorkspaceQueryRunnerRestError {
    match error {
        PortError::CommonQueryRunner(exception) => WorkspaceQueryRunnerRestError::Mapped(
            common_query_runner_to_rest_api_exception_handler(&exception),
        ),
        // `case error instanceof RestInputRequestParserException: throw new
        // BadRequestException(error.message)`.
        PortError::RestInputRequestParser(exception) => {
            WorkspaceQueryRunnerRestError::Mapped(RestApiException::BadRequest(exception.message))
        }
        other => WorkspaceQueryRunnerRestError::Unhandled(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port_errors::{
        GraphqlDirectExecutionException, GraphqlDirectExecutionExceptionCode,
        GraphqlQueryRunnerException, GraphqlQueryRunnerExceptionCode,
        RestInputRequestParserException,
    };

    fn common_error(code: CommonQueryRunnerExceptionCode) -> CommonQueryRunnerException {
        CommonQueryRunnerException::new("the message", code, "Friendly.")
    }

    #[test]
    fn rest_maps_every_code_of_the_input_family_to_400_with_the_message() {
        for code in [
            CommonQueryRunnerExceptionCode::ArgsConflict,
            CommonQueryRunnerExceptionCode::InvalidArgsFirst,
            CommonQueryRunnerExceptionCode::InvalidArgsLast,
            CommonQueryRunnerExceptionCode::InvalidQueryInput,
            CommonQueryRunnerExceptionCode::InvalidArgsData,
            CommonQueryRunnerExceptionCode::InvalidArgsFilter,
            CommonQueryRunnerExceptionCode::UpsertMultipleMatchingRecordsConflict,
            CommonQueryRunnerExceptionCode::InvalidCursor,
            CommonQueryRunnerExceptionCode::TooManyRecordsToUpdate,
            CommonQueryRunnerExceptionCode::BadRequest,
            CommonQueryRunnerExceptionCode::TooComplexQuery,
            CommonQueryRunnerExceptionCode::MissingTimezoneForDateGroupBy,
            CommonQueryRunnerExceptionCode::InvalidTimezone,
        ] {
            let mapped = common_query_runner_to_rest_api_exception_handler(&common_error(code));
            assert_eq!(
                mapped,
                RestApiException::BadRequest("the message".to_string()),
                "code {}",
                code.as_str()
            );
        }
    }

    #[test]
    fn rest_maps_record_not_found_to_404_with_the_fixed_text() {
        let mapped = common_query_runner_to_rest_api_exception_handler(&common_error(
            CommonQueryRunnerExceptionCode::RecordNotFound,
        ));
        assert_eq!(
            mapped,
            RestApiException::NotFound("Record not found".to_string())
        );
        assert_eq!(mapped.status(), 404);
        assert_eq!(mapped.message(), "Record not found");
    }

    #[test]
    fn rest_maps_invalid_auth_context_to_401() {
        let mapped = common_query_runner_to_rest_api_exception_handler(&common_error(
            CommonQueryRunnerExceptionCode::InvalidAuthContext,
        ));
        assert_eq!(
            mapped,
            RestApiException::Unauthorized("the message".to_string())
        );
        assert_eq!(mapped.status(), 401);
    }

    #[test]
    fn rest_maps_the_server_codes_to_500() {
        for code in [
            CommonQueryRunnerExceptionCode::MissingFlatIndexMaps,
            CommonQueryRunnerExceptionCode::MissingSystemField,
            CommonQueryRunnerExceptionCode::InternalServerError,
        ] {
            let mapped = common_query_runner_to_rest_api_exception_handler(&common_error(code));
            assert_eq!(
                mapped,
                RestApiException::InternalServerError("the message".to_string()),
                "code {}",
                code.as_str()
            );
            assert_eq!(mapped.status(), 500);
        }
    }

    #[test]
    fn rest_statuses_are_the_nestjs_ones() {
        assert_eq!(RestApiException::BadRequest(String::new()).status(), 400);
        assert_eq!(RestApiException::Unauthorized(String::new()).status(), 401);
        assert_eq!(RestApiException::NotFound(String::new()).status(), 404);
        assert_eq!(
            RestApiException::InternalServerError(String::new()).status(),
            500
        );
    }

    #[test]
    fn graphql_maps_record_not_found_to_not_found_error() {
        let mapped = common_query_runner_to_graphql_api_exception_handler(&common_error(
            CommonQueryRunnerExceptionCode::RecordNotFound,
        ));
        assert_eq!(mapped.code, GraphqlErrorCode::NotFound);
        assert_eq!(mapped.code.as_str(), "NOT_FOUND");
        assert_eq!(mapped.message, "the message");
        assert_eq!(mapped.sub_code, "RECORD_NOT_FOUND");
        assert_eq!(mapped.user_friendly_message, "Friendly.");
    }

    #[test]
    fn graphql_maps_every_code_of_the_input_family_to_user_input_error() {
        for code in [
            CommonQueryRunnerExceptionCode::ArgsConflict,
            CommonQueryRunnerExceptionCode::InvalidArgsFirst,
            CommonQueryRunnerExceptionCode::InvalidArgsLast,
            CommonQueryRunnerExceptionCode::InvalidQueryInput,
            CommonQueryRunnerExceptionCode::InvalidArgsData,
            CommonQueryRunnerExceptionCode::InvalidArgsFilter,
            CommonQueryRunnerExceptionCode::UpsertMultipleMatchingRecordsConflict,
            CommonQueryRunnerExceptionCode::InvalidCursor,
            CommonQueryRunnerExceptionCode::TooManyRecordsToUpdate,
            CommonQueryRunnerExceptionCode::BadRequest,
            CommonQueryRunnerExceptionCode::TooComplexQuery,
            CommonQueryRunnerExceptionCode::MissingTimezoneForDateGroupBy,
            CommonQueryRunnerExceptionCode::InvalidTimezone,
        ] {
            let mapped = common_query_runner_to_graphql_api_exception_handler(&common_error(code));
            assert_eq!(
                mapped.code,
                GraphqlErrorCode::BadUserInput,
                "code {}",
                code.as_str()
            );
            assert_eq!(mapped.code.as_str(), "BAD_USER_INPUT");
            assert_eq!(mapped.sub_code, code.as_str());
            assert_eq!(mapped.message, "the message");
        }
    }

    #[test]
    fn graphql_maps_invalid_auth_context_to_authentication_error() {
        let mapped = common_query_runner_to_graphql_api_exception_handler(&common_error(
            CommonQueryRunnerExceptionCode::InvalidAuthContext,
        ));
        assert_eq!(mapped.code, GraphqlErrorCode::Unauthenticated);
        assert_eq!(mapped.code.as_str(), "UNAUTHENTICATED");
    }

    #[test]
    fn graphql_maps_the_server_codes_to_internal_server_error() {
        for code in [
            CommonQueryRunnerExceptionCode::MissingFlatIndexMaps,
            CommonQueryRunnerExceptionCode::MissingSystemField,
            CommonQueryRunnerExceptionCode::InternalServerError,
        ] {
            let mapped = common_query_runner_to_graphql_api_exception_handler(&common_error(code));
            assert_eq!(
                mapped.code,
                GraphqlErrorCode::InternalServerError,
                "code {}",
                code.as_str()
            );
            assert_eq!(mapped.code.as_str(), "INTERNAL_SERVER_ERROR");
        }
    }

    #[test]
    fn graphql_maps_every_record_filter_code_to_user_input_error() {
        for code in crate::port_errors::RecordFilterExceptionCode::ALL {
            let error =
                crate::port_errors::RecordFilterException::new("bad filter", *code, "Friendly.");
            let mapped = record_filter_graphql_api_exception_handler(&error);
            assert_eq!(
                mapped.code,
                GraphqlErrorCode::BadUserInput,
                "code {}",
                code.as_str()
            );
            assert_eq!(mapped.sub_code, code.as_str());
            assert_eq!(mapped.message, "bad filter");
            assert_eq!(mapped.user_friendly_message, "Friendly.");
        }
    }

    #[test]
    fn graphql_maps_every_record_transformer_code_to_user_input_error() {
        for code in crate::port_errors::RecordTransformerExceptionCode::ALL {
            let error = crate::port_errors::RecordTransformerException::new("bad value", *code);
            let mapped = record_transformer_graphql_api_exception_handler(&error);
            assert_eq!(
                mapped.code,
                GraphqlErrorCode::BadUserInput,
                "code {}",
                code.as_str()
            );
            assert_eq!(mapped.sub_code, code.as_str());
            assert_eq!(mapped.message, "bad value");
        }
    }

    #[test]
    fn select_fields_message_format_is_exact() {
        assert_eq!(
            format_common_select_fields_rest_error("nope"),
            "'fields' parameter invalid. nope"
        );
    }

    #[test]
    fn dispatcher_maps_the_common_runner_family() {
        let outcome =
            workspace_query_runner_rest_api_exception_handler(PortError::CommonQueryRunner(
                common_error(CommonQueryRunnerExceptionCode::RecordNotFound),
            ));
        assert_eq!(
            outcome,
            WorkspaceQueryRunnerRestError::Mapped(RestApiException::NotFound(
                "Record not found".to_string()
            ))
        );
    }

    #[test]
    fn dispatcher_maps_the_rest_parser_family_to_a_message_only_400() {
        let outcome = workspace_query_runner_rest_api_exception_handler(
            PortError::RestInputRequestParser(RestInputRequestParserException::new(
                "bad param",
                crate::port_errors::RestInputRequestParserExceptionCode::InvalidLimitQueryParam,
            )),
        );
        assert_eq!(
            outcome,
            WorkspaceQueryRunnerRestError::Mapped(RestApiException::BadRequest(
                "bad param".to_string()
            ))
        );
    }

    #[test]
    fn dispatcher_rethrows_every_other_family_unchanged() {
        let original = PortError::GraphqlQueryRunner(GraphqlQueryRunnerException::new(
            "boom",
            GraphqlQueryRunnerExceptionCode::FieldNotFound,
            "Friendly.",
        ));
        let outcome = workspace_query_runner_rest_api_exception_handler(original.clone());
        assert_eq!(outcome, WorkspaceQueryRunnerRestError::Unhandled(original));

        let original = PortError::GraphqlDirectExecution(GraphqlDirectExecutionException::new(
            "boom",
            GraphqlDirectExecutionExceptionCode::UnknownMethod,
            "Friendly.",
        ));
        let outcome = workspace_query_runner_rest_api_exception_handler(original.clone());
        assert_eq!(outcome, WorkspaceQueryRunnerRestError::Unhandled(original));

        let original = PortError::BadRequest("plain".to_string());
        let outcome = workspace_query_runner_rest_api_exception_handler(original.clone());
        assert_eq!(outcome, WorkspaceQueryRunnerRestError::Unhandled(original));
    }
}
