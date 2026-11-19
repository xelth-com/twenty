// Entry point bundled by build.js for gen_gql.js (Q-044, Q-045, Q-047, Q-048): upstream's real functions plus the
// graphql-js functions the generator uses to parse documents (the same graphql-js instance upstream's code gets).
import { parse, visit, Kind, valueFromASTUntyped, version as graphqlVersion } from 'graphql';
import { findOperationDefinition } from 'src/engine/api/graphql/direct-execution/utils/find-operation-definition.util';
import { graphQLExtractTopLevelFields } from 'src/engine/api/graphql/direct-execution/utils/graphql-extract-top-level-fields.util';
import { graphQLBuildFragmentMap } from 'src/engine/api/graphql/direct-execution/utils/graphql-build-fragment-map.util';
import { applyGraphqlVariableDefaults } from 'src/engine/api/graphql/direct-execution/utils/apply-graphql-variable-defaults.util';
import { extractArgumentsFromAst } from 'src/engine/api/graphql/direct-execution/utils/extract-arguments-from-ast.util';
import { isSubscriptionOperation } from 'src/engine/api/graphql/direct-execution/utils/is-subscription-operation.util';
import { computeGraphQLDirectExecutionQueryCost } from 'src/engine/api/graphql/direct-execution/utils/compute-graphql-direct-execution-query-cost.util';
import { getResolverSelectedFields } from 'src/engine/api/graphql/workspace-resolver-builder/utils/get-resolver-selected-fields.util';
import { RESOLVER_METHOD_NAMES } from 'src/engine/api/graphql/workspace-resolver-builder/constants/resolver-method-names';
import { GraphqlQuerySelectedFieldsParser } from 'src/engine/api/graphql/graphql-query-runner/graphql-query-parsers/graphql-query-selected-fields/graphql-selected-fields.parser';
import { FilterArgProcessorService } from 'src/engine/api/common/common-args-processors/filter-arg-processor/filter-arg-processor.service';
import { extractNestedRelationQueryArgs } from 'src/engine/api/common/common-nested-relations-processor/utils/extract-nested-relation-query-args.util';
import { getAvailableAggregationsFromObjectFields } from 'src/engine/api/graphql/workspace-schema-builder/utils/get-available-aggregations-from-object-fields.util';
export {
  parse, visit, Kind, valueFromASTUntyped, graphqlVersion, findOperationDefinition, graphQLExtractTopLevelFields, graphQLBuildFragmentMap, applyGraphqlVariableDefaults,
  extractArgumentsFromAst, isSubscriptionOperation, computeGraphQLDirectExecutionQueryCost, getResolverSelectedFields, RESOLVER_METHOD_NAMES,
  GraphqlQuerySelectedFieldsParser, FilterArgProcessorService, extractNestedRelationQueryArgs, getAvailableAggregationsFromObjectFields,
};
