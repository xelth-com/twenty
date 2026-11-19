// Entry point bundled by build.js for Q-050 (gen_record_connection.js): upstream's real
// ObjectRecordsToGraphqlConnectionHelper, getPageInfo and the composite type table.
//
// lingui: build.js aliases `@lingui/core/macro` to lingui-stub.js, whose `t` returns a message
// DESCRIPTOR. Real lingui's `t` macro returns the translated STRING (English source text here), and
// `FlatEntityMapsException` passes the result of `t` as the Error message, so with the stub every such
// message reads "[object Object]". `patchLinguiT()` replaces the stub's `t` by the string form before
// the generator runs (esbuild reads `import_macro.t` at call time, so the patch reaches every call site).
// eslint-disable-next-line @typescript-eslint/no-var-requires
const lingui = require('@lingui/core/macro');
import { compositeTypeDefinitions } from 'twenty-shared/types';
import { ObjectRecordsToGraphqlConnectionHelper } from 'src/engine/api/graphql/graphql-query-runner/helpers/object-records-to-graphql-connection.helper';
import { getPageInfo } from 'src/engine/api/common/utils/get-page-info.util';

export const patchLinguiT = () => {
  lingui.t = (s: TemplateStringsArray | string, ...v: unknown[]) =>
    Array.isArray(s) ? String.raw({ raw: s as unknown as string[] }, ...v) : String(s);
};

export { compositeTypeDefinitions, ObjectRecordsToGraphqlConnectionHelper, getPageInfo };
