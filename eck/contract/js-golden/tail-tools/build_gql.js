// Runs build.js UNCHANGED (its Enterprise guard included) with three extra aliases that bundle_gql.ts needs and build.js
// does not have (build.js may not be edited by this item):
//  - '@nestjs/graphql' -> stub_gql_nestjs_graphql.ts. getAvailableAggregationsFromObjectFields (pulled in by the
//    selected-fields parser of Q-047) imports only `GraphQLISODateTime` from '@nestjs/graphql', whose real package drags
//    the whole Nest core (websockets, microservices, apollo federation) into the bundle and fails to resolve. The stub
//    re-creates that one scalar (name 'DateTime', as node_modules/@nestjs/graphql/dist/scalars/iso-date.scalar.js lines
//    5-6 define it); the generator only ever records the scalar's name.
//  - 'twenty-shared/workflow' -> upstream's source (the installed twenty-shared has no dist/workflow), like the other
//    twenty-shared entry points of build.js.
//  - '@lingui/core/macro' -> stub_gql_lingui.js: like lingui-stub.js, but `t` returns a string as the real `t` does.
// esbuild's `build` export is a non-configurable getter, so the wrapper is put into require's cache under esbuild's
// resolved path before build.js requires it.
//   BUNDLE_ENTRY=bundle_gql.ts UPSTREAM_CJS=<out>.cjs node build_gql.js
const path = require('path');
const UPSTREAM = process.env.UPSTREAM || 'C:/Users/Dmytro/twenty-crm-port-tail';
const NODE_MODULES = process.env.NODE_MODULES || 'C:/Users/Dmytro/twenty-crm/node_modules';
const esbuildPath = require.resolve(path.join(NODE_MODULES, 'esbuild'));
const esbuild = require(esbuildPath);
const extraAlias = {
  '@nestjs/graphql': path.join(__dirname, 'stub_gql_nestjs_graphql.ts'),
  'twenty-shared/workflow': path.join(UPSTREAM, 'packages/twenty-shared/src/workflow/index.ts'),
  '@lingui/core/macro': path.join(__dirname, 'stub_gql_lingui.js'),
};
const wrapped = { ...esbuild, build: (options) => esbuild.build({ ...options, alias: { ...options.alias, ...extraAlias } }) };
require.cache[esbuildPath] = { id: esbuildPath, filename: esbuildPath, loaded: true, exports: wrapped, children: [], paths: [] };
require('./build.js');
