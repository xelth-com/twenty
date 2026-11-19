// Entry point bundled by build.js for Q-049 (gen_format_result.js): upstream's real
// graphQLFormatResultFromSelectedFields, the resolver-output type guards, getCompositeSubFieldObjectTypeName (with the
// real graphql-js getNamedType / isObjectType over the real ActorContext / AdditionalPhones / SecondaryLinks object
// types) and the typename helpers of twenty-shared.
import { graphQLFormatResultFromSelectedFields } from 'src/engine/api/graphql/direct-execution/utils/graphql-format-result-from-selected-fields.util';
import {
  isConnection,
  isConnectionArray,
  isGroupByConnection,
  isObjectRecord,
  isObjectRecordArray,
} from 'src/engine/api/graphql/direct-execution/utils/graphql-is-resolver-output-type.util';
import { getCompositeSubFieldObjectTypeName } from 'src/engine/api/graphql/workspace-schema-builder/utils/get-composite-sub-field-gql-types.util';
import {
  getConnectionTypename,
  getEdgeTypename,
  getGroupByConnectionTypename,
  getNodeTypename,
  pascalCase,
} from 'twenty-shared/utils';
import { version as graphqlVersion } from 'graphql';

export {
  graphQLFormatResultFromSelectedFields, isConnection, isConnectionArray, isGroupByConnection, isObjectRecord,
  isObjectRecordArray, getCompositeSubFieldObjectTypeName, getConnectionTypename, getEdgeTypename,
  getGroupByConnectionTypename, getNodeTypename, pascalCase, graphqlVersion,
};
