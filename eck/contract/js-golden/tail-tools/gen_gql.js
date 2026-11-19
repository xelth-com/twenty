// Golden data for Q-044 (graphql_ast_helpers), Q-045 (resolver_selected_fields), Q-047 (graphql_selected_fields_parser)
// and Q-048 (query_complexity). Documents are GraphQL TEXT; the real graphql-js `parse` (the instance bundled with
// upstream's code) turns them into the AST upstream's functions receive.
//   BUNDLE_ENTRY=bundle_gql.ts UPSTREAM_CJS=<out>.cjs node build_gql.js
//   UPSTREAM_CJS=<out>.cjs node gen_gql.js
//     -> tail-gql-ast.json, tail-resolver-selected-fields.json, tail-selected-fields-parser.json, tail-query-cost.json
const { rng, row, run, writeGolden, enc, U, CH } = require('./lib.js');

// ---------------------------------------------------------------------------------------------------------------
// random GraphQL documents
// ---------------------------------------------------------------------------------------------------------------
const FIELD_NAMES = ['id', 'name', 'people', 'companies', 'edges', 'node', 'totalCount', 'city', 'domainName', 'primaryLinkUrl', 'firstName', 'createOneCompany', 'findManyPeople', '__typename', '__proto__', 'on', 'fragment', 'query', 'true', 'pageInfo', 'hasNextPage', 'cursor', '__arguments'];
const ARG_NAMES = ['first', 'last', 'filter', 'orderBy', 'data', 'id', 'after', 'before', 'offset', 'x', 'if'];
const VAR_NAMES = ['a', 'b', 'c', 'd', 'e', 't', 'f', 'filter', 'missing', 'n'];
const ENUMS = ['AscNullsLast', 'DescNullsFirst', 'ENUM', 'on', 'fragment', 'query', 'Foo_bar'];
const INTS = ['0', '1', '-1', '-0', '5', '25', '200', '201', '1000', '-25', '9007199254740991', '9007199254740993', '12345678901234567', '9223372036854775807', '2147483648'];
const FLOATS = ['1.5', '-0.0', '0.0', '1e3', '1E-2', '2.5e+2', '-3.25', '10.0', '1.0', '0.1', '1e21', '123456789012345678901234.5', '5e-324'];
const BS = CH.BS;
const STRINGS = ['""', '"abc"', '"Paris"', '"a b"', '"' + BS + 'n"', '"' + BS + 't' + BS + 'r"', '"' + BS + '"q' + BS + '""', '"' + BS + BS + '"', '"' + BS + '/"', '"' + BS + 'u00e9"', '"' + BS + 'u0041' + BS + 'u0042"', '"caf' + CH.E_ACUTE + '"', '"' + CH.CJK + '"', '"' + CH.EMOJI + '"', '"%a%"', '"company-id"'];
const BLOCKS = ['"""block"""', '"""\n  indented\n    more\n  back\n"""', '"""  lead"""', '"""\n\n  x\n\n"""', '"""a ' + BS + '""" b"""', '"""   """'];

function makeGen(r, opts = {}) {
  const value = (depth, constOnly) => {
    const roll = r.rnd();
    if (!constOnly && roll < 0.16) return '$' + r.pick(VAR_NAMES);
    if (roll < 0.3) return r.pick(INTS);
    if (roll < 0.4) return r.pick(FLOATS);
    if (roll < 0.52) return r.pick(r.rnd() < 0.85 ? STRINGS : BLOCKS);
    if (roll < 0.6) return r.pick(ENUMS);
    if (roll < 0.66) return r.pick(['true', 'false']);
    if (roll < 0.71) return 'null';
    if (depth > 2) return r.pick(INTS);
    if (roll < 0.83) { const n = r.int(4); const xs = []; for (let i = 0; i < n; i++) xs.push(value(depth + 1, constOnly)); return '[' + xs.join(r.pick([', ', ' ', ','])) + ']'; }
    const n = r.int(4); const xs = [];
    for (let i = 0; i < n; i++) xs.push(r.pick(['a', 'b', 'eq', 'city', 'name', 'z', 'id', 'and', 'in', 'first']) + ': ' + value(depth + 1, constOnly));
    return '{' + xs.join(', ') + '}';
  };
  const args = (constOnly = false) => {
    if (r.rnd() < 0.5) return '';
    const n = 1 + r.int(3); const xs = [];
    for (let i = 0; i < n; i++) xs.push(r.pick(ARG_NAMES) + ': ' + value(0, constOnly));
    return '(' + xs.join(', ') + ')';
  };
  const directives = () => {
    if (r.rnd() < (opts.directiveRate ?? 0.15)) {
      const d = r.pick(['skip', 'include', 'skip', 'include', 'other']);
      const cond = r.pick(['true', 'false', '$t', '$f', '$missing', '$c', '"true"', 'null', '1', '$a']);
      return r.rnd() < 0.9 ? ` @${d}(if: ${cond})` : ` @${d}`;
    }
    return '';
  };
  const fragmentNames = opts.fragmentNames || ['F1', 'F2', 'F3'];
  const selectionSet = (depth) => {
    const n = 1 + r.int(depth === 0 ? 3 : 4); const xs = [];
    for (let i = 0; i < n; i++) {
      const roll = r.rnd();
      if (roll < 0.1 && depth < 4) xs.push('...' + r.pick(fragmentNames) + directives());
      else if (roll < 0.17 && depth < 4) xs.push('... ' + (r.rnd() < 0.7 ? 'on ' + r.pick(['Company', 'Person', 'Query']) + ' ' : '') + directives().trim() + ' ' + selectionSet(depth + 1));
      else {
        const alias = r.rnd() < 0.15 ? r.pick(['first', 'second', 'x', 'alias1']) + ': ' : '';
        const sub = depth < 4 && r.rnd() < 0.4 ? ' ' + selectionSet(depth + 1) : '';
        xs.push(alias + r.pick(FIELD_NAMES) + args() + directives() + sub);
      }
    }
    return '{ ' + xs.join(r.pick([' ', ', ', '\n'])) + ' }';
  };
  const varDefs = () => {
    if (r.rnd() < 0.5) return '';
    const n = 1 + r.int(3); const xs = [];
    for (let i = 0; i < n; i++) xs.push('$' + r.pick(VAR_NAMES) + ': ' + r.pick(['Int', 'String', 'Boolean!', '[Int]', 'PersonFilterInput', 'Float']) + (r.rnd() < 0.6 ? ' = ' + value(0, true) : ''));
    return '(' + xs.join(', ') + ')';
  };
  const operation = () => {
    const kind = r.pick(['query', 'query', 'mutation', 'subscription', '']);
    if (kind === '') return selectionSet(0);
    const name = r.rnd() < 0.6 ? ' ' + r.pick(['Q', 'M', 'GetPeople', 'Second']) : '';
    return kind + name + varDefs() + directives() + ' ' + selectionSet(0);
  };
  const fragment = (name) => 'fragment ' + name + ' on ' + r.pick(['Company', 'Person', 'Query']) + directives() + ' ' + selectionSet(1);
  const document = () => {
    const parts = [];
    const nOps = r.rnd() < 0.75 ? 1 : 2 + r.int(2);
    for (let i = 0; i < nOps; i++) parts.push(operation());
    const nFr = r.int(3);
    for (let i = 0; i < nFr; i++) parts.splice(r.int(parts.length + 1), 0, fragment(r.pick(fragmentNames)));
    return parts.join('\n');
  };
  return { value, args, directives, selectionSet, varDefs, operation, fragment, document };
}

const VARIABLE_POOL = { a: 1, b: 'x', c: null, d: [1, 2], e: { k: 'v', j: 2 }, t: true, f: false, filter: { city: { eq: 'Paris' } }, n: -0.5 };
function variablesFor(r) {
  const out = {};
  for (const k of Object.keys(VARIABLE_POOL)) if (r.rnd() < 0.6) out[k] = VARIABLE_POOL[k];
  return out;
}

const tryParse = (text) => { try { return U.parse(text); } catch { return undefined; } };

// ---- optional rows: documents on which the Rust parser (graphql-parser 0.4.1) is known to differ from graphql-js.
// Every class was found by replaying the rows and is named in the log; a row of such a document is still written.
const I64_MIN = -(2n ** 63n), I64_MAX = 2n ** 63n - 1n;
function parserDivergence(text) {
  if (/fragment\s+on\s+on\b/.test(text)) return 'graphql-parser 0.4.1 accepts `on` as a fragment name (graphql-js rejects it)';
  if (/\\u\{/.test(text) || /\\u[dD][89abAB][0-9a-fA-F]{2}/.test(text)) return 'graphql-parser 0.4.1 rejects surrogate-pair and \\u{...} escapes (graphql-js decodes them)';
  if (text.includes('"""') && /\r(?!\n)/.test(text)) return 'block string with a lone CR line terminator: graphql-parser 0.4.1 does not split lines on a lone CR';
  const doc = tryParse(text);
  if (!doc) return null;
  const executable = (d) => d.kind === 'OperationDefinition' || d.kind === 'FragmentDefinition';
  if (doc.definitions.some(executable) && !doc.definitions.every(executable)) return 'document mixing type-system and executable definitions: graphql-parser 0.4.1 parses one kind per document';
  let why = null;
  U.visit(doc, {
    VariableDefinition(n) { if (!why && n.directives && n.directives.length) why = 'directives on a variable definition: graphql-parser 0.4.1 rejects them'; },
    IntValue(n) { const v = BigInt(n.value); if (!why && (v < I64_MIN || v > I64_MAX)) why = 'Int literal outside i64: graphql-parser 0.4.1 rejects it (graphql-js parses it as a double)'; },
    FloatValue(n) { if (!why && !Number.isFinite(parseFloat(n.value))) why = 'Float literal that overflows to Infinity: graphql-parser 0.4.1 rejects it'; },
    StringValue(n) { if (!why && n.value.includes(String.fromCharCode(8))) why = 'string escape \\b: graphql-parser 0.4.1 decodes it as U+0010 instead of U+0008'; },
  });
  return why;
}
// Q-045 only: inputs whose result depends on JS values a JSON port does not hold
const PROTO_MEMBERS = ['__proto__', 'constructor', 'toString', 'hasOwnProperty', 'valueOf', 'isPrototypeOf', 'propertyIsEnumerable', 'toLocaleString'];
function selectedFieldsDivergence(text, variables, conflictField) {
  const doc = tryParse(text);
  if (!doc) return null;
  const fragments = Object.create(null);
  for (const d of doc.definitions) if (d.kind === 'FragmentDefinition') fragments[d.name.value] = d;
  // the names selected directly at one level (inline fragments and spreads flattened, as collectSelectedFields does)
  const levelNames = (ss, seen = new Set()) => ss.selections.flatMap((s) => s.kind === 'Field' ? [s.name.value] : s.kind === 'InlineFragment' ? levelNames(s.selectionSet, seen) : (fragments[s.name.value] && !seen.has(s.name.value) ? levelNames(fragments[s.name.value].selectionSet, new Set([...seen, s.name.value])) : []));
  let why = null;
  U.visit(doc, {
    Field(n) {
      if (!why && n.name.value === '__arguments' && n.selectionSet && levelNames(n.selectionSet).some((m) => PROTO_MEMBERS.includes(m))) why = 'a field named `__arguments` puts its sub-selections into the (plain, not null-prototype) arguments object: an Object.prototype member name selected there resolves to the prototype upstream';
    },
  });
  if (why || !conflictField) return why;
  const ancestorsHaveLiteral = (ancestors) => ancestors.some((a) => a && (a.kind === 'ListValue' || a.kind === 'ObjectValue'));
  U.visit(doc, {
    Directive() { return false; },
    Variable(n, _k, _p, _path, ancestors) {
      const owner = [...ancestors].reverse().find((a) => a && a.kind === 'Field');
      if (!why && owner && owner.name.value === conflictField && ancestorsHaveLiteral(ancestors) && (variables == null || variables[n.name.value] === undefined)) why = 'an absent variable inside a list or object literal is `undefined` upstream and lodash isEqual tells {a: undefined} from {} (the conflict thrown here); the JSON port leaves such a property out, so it sees no conflict';
    },
  });
  return why;
}
const markOptional = (rows, reasonOf) => rows.map((rw) => { if (rw.optional) return rw; const why = reasonOf(rw); return why ? { ...rw, optional: true, why } : rw; });
const operationsOf = (doc) => doc.definitions.filter((d) => d.kind === 'OperationDefinition');

// ---------------------------------------------------------------------------------------------------------------
// Q-044: tail-gql-ast.json
// ---------------------------------------------------------------------------------------------------------------
const SPEC_044_DOCS = [
  'query ($skip: Boolean = true, $first: Int = 5, $filter: PersonFilterInput) { people { totalCount } }',
  'query { findManyCompanies { id } }',
  '\n      query First { findManyCompanies { id } }\n      query Second { findManyPeople { id } }\n    ',
  'query MyQuery { findManyCompanies { id } }',
  'mutation CreateOne { createOnePerson(data: {}) { id } }',
  'type Query { dummy: String }',
  '\n      query {\n        findManyCompanies { id name }\n        findManyPeople { id email }\n      }\n    ',
  '\n      mutation {\n        createOnePerson(data: { name: "Test" }) { id }\n      }\n    ',
  '\n      query GetCompanies {\n        findManyCompanies { id }\n      }\n      query GetPeople {\n        findManyPeople { id }\n      }\n    ',
  '\n      query First {\n        findManyCompanies { id }\n      }\n      query Second {\n        findManyPeople { id }\n      }\n    ',
  '\n      query GetCompanies {\n        findManyCompanies { id }\n      }\n    ',
  '\n      query {\n        __schema { types { name } }\n        ...DataFragment\n      }\n      fragment DataFragment on Query {\n        companies { id }\n      }\n    ',
  '\n      query {\n        __schema { types { name } }\n        ... on Query {\n          companies { id }\n        }\n      }\n    ',
  'subscription { onCreateCompany { id } }',
  '\n      subscription OnCreate { onCreateCompany { id } }\n      query GetAll { findManyCompanies { id } }\n    ',
  'mutation { createOnePerson(data: {}) { id } }',
];
const HAND_044_DOCS = [
  '{ a }', 'query { a }', 'query Q { a }', '{ a } { b }', 'query A { a } { b }', 'query A { a } query A { b }', 'fragment F on Q { a } { ...F }',
  'type Query { x: Int } query { a }', 'schema { query: Q }', 'type A { b: Int } type C { d: String }', 'extend type A { b: Int }', 'directive @x on FIELD', 'scalar Date',
  'fragment F on Q { a }', 'fragment F on Q { a } fragment F on R { b c } query { ...F }', 'query { ...Missing ... on Q { x } ... { y } z }', '{ ...F @skip(if: true) } fragment F on Q { ...G a } fragment G on Q { b }',
  '{', '', '   ', 'query', '{ a(b: ) }', 'fragment on on X { a }', 'query ($a: Int = $b) { a }', 'query ($a: Int @dir) { a }', '{ a(b: 00) }', '{ a(b: 0x10) }', '{ a(b: 1.) }', '{ a(b: .5) }', '{ a(b: 1e) }',
  '{ a(b: 9223372036854775808) }', '{ a(b: -9223372036854775809) }', '{ a(b: 99999999999999999999999) }', '{ a(b: 1e999) }', '{ a(b: -1e999) }',
  '{ a(b: "' + BS + 'b") }', '{ a(b: "' + BS + 'f") }', '{ a(b: "' + BS + 'uD83D' + BS + 'uDE00") }', '{ a(b: "' + BS + 'u{1F600}") }', '{ a(b: "' + BS + 'uD800") }', '{ a(b: "' + BS + 'x") }', '{ a(b: "a' + CH.LF + 'b") }', '{ a(b: "a' + CH.TAB + 'b") }',
  '{ a(b: """' + CH.CR + CH.LF + '    x' + CH.CR + CH.LF + '      y' + CH.CR + CH.LF + '    """) }', '{ a(b: """' + CH.CR + '  x' + CH.CR + '  y""") }', '{ a(b: """' + CH.LF + CH.TAB + 'x' + CH.LF + CH.TAB + '  y""") }', '{ a(b: """  x' + CH.LF + '   ' + CH.LF + '  y""") }', '{ a(b: """x' + CH.LF + '  ' + CH.NBSP + 'y' + CH.LF + '  z""") }',
  '# comment\n{ a # trailing\n}', '{ a, b,, c }', CH.BOM + '{ a }', '{ a(o: {b: 1, a: 2}) }', '{ a(o: {a: 1, a: 2, b: 3}) }', '{ a(o: {z: {y: 1, x: 2}, a: [{d: 1, c: 2}]}) }', '{ a(b: true, c: false, d: null, e: ENUM, f: on) }',
  'query ($a: Int = 1, $b: String = "s", $c: [Int] = [1, 2], $d: In = {x: 1}, $e: Int = null, $f: E = AscNullsLast, $g: Float = 1.5) { a }', 'query ($a: Int, $a: Int = 3) { a }',
  '{ a(b: $v) }', '{ a(b: [$v, $w]) }', '{ a(b: {k: $v, l: $missing}) }', '{ a(first: -0) }', '{ a(first: -0.0) }', '{ a(b: 0.1, c: 1e21, d: 1.0e2) }', '{ alias: a(b: 1) { c(d: 2) { e(f: 3) } } }',
  '{ a(if: true) @include(if: $x) }', '{ a @skip @include }', 'query @dir { a }', 'mutation @x(y: 1) { a }', 'subscription S { a } subscription T { b }', '{ __typename }', '{ a(b: "' + CH.EMOJI + CH.CJK + '") }', '{ a(b: "' + CH.LS + '") }',
];

function q044() {
  const r = rng('tail-gql-ast');
  const g = makeGen(r);
  const docs = [...SPEC_044_DOCS, ...HAND_044_DOCS];
  for (let i = 0; i < 110; i++) docs.push(g.document());
  const rows = [];
  const NAMES = [undefined, 'Q', 'M', 'GetPeople', 'Second', 'First', 'GetCompanies', 'OnCreate', 'CreateOne', 'MyQuery', 'NonExistent', '', 'A'];
  for (const document of docs) {
    rows.push(row({ document }, () => { U.parse(document); return true; }, { function: 'parse' }));
    const doc = tryParse(document);
    if (!doc) continue;
    const names = new Set([undefined, ...operationsOf(doc).map((o) => o.name?.value).filter((x) => x !== undefined)]);
    if (r.rnd() < 0.3) names.add(r.pick(NAMES));
    for (const operationName of names) {
      rows.push(row({ document, operationName }, () => {
        const op = U.findOperationDefinition(U.parse(document), operationName);
        return op === undefined ? undefined : { operation: op.operation, name: op.name ? op.name.value : null, definitionIndex: doc.definitions.indexOf(doc.definitions.find((d) => d.loc.start === op.loc.start)) };
      }, { function: 'findOperationDefinition' }));
      rows.push(row({ document, operationName }, () => U.graphQLExtractTopLevelFields(U.parse(document), operationName).map((f) => ({ alias: f.alias ? f.alias.value : null, name: f.name.value })), { function: 'graphQLExtractTopLevelFields' }));
      rows.push(row({ document, operationName }, () => U.isSubscriptionOperation(U.parse(document), operationName), { function: 'isSubscriptionOperation' }));
    }
    rows.push(row({ document }, () => { const d = U.parse(document); return [...U.graphQLBuildFragmentMap(d).entries()].map(([k, v]) => [k, d.definitions.indexOf(v)]); }, { function: 'graphQLBuildFragmentMap' }));
    const nOps = operationsOf(doc).length;
    const hasVarDefs = operationsOf(doc).some((o) => (o.variableDefinitions || []).length > 0);
    for (let k = hasVarDefs ? -1 : 0; k < Math.min(nOps, hasVarDefs ? 2 : 1); k++) {
      for (const variables of hasVarDefs ? [{}, variablesFor(r)] : [variablesFor(r)]) {
        rows.push(row({ document, operationIndex: k < 0 ? null : k, variables }, () => U.applyGraphqlVariableDefaults(k < 0 ? undefined : operationsOf(U.parse(document))[k], variables), { function: 'applyGraphqlVariableDefaults' }));
      }
    }
    for (const variables of [undefined, variablesFor(r)]) {
      rows.push(row({ document, variables }, () => {
        const d = U.parse(document); const out = [];
        const walk = (ss) => { for (const s of ss.selections) { if (s.kind === 'Field') { out.push(U.extractArgumentsFromAst(s.arguments, variables)); if (s.selectionSet) walk(s.selectionSet); } else if (s.kind === 'InlineFragment') walk(s.selectionSet); } };
        for (const def of d.definitions) if (def.selectionSet) walk(def.selectionSet);
        return out;
      }, { function: 'extractArgumentsFromAst' }));
    }
  }
  // valueFromASTUntyped on single values (document `{ f(v: <value>) }`)
  const values = ['null', ...INTS, ...FLOATS, ...STRINGS, ...BLOCKS, ...ENUMS, 'true', 'false', '[]', '{}', '$a', '$missing', '$c', '[$a, $missing]', '{k: $missing}', '{b: 1, a: 2}', '{a: 1, a: {x: 2}}', '[[1, [2]], {x: [null]}]'];
  for (let i = 0; i < 300; i++) values.push(g.value(0, false));
  for (const v of values) {
    for (const variables of [undefined, VARIABLE_POOL, variablesFor(r)]) {
      const document = '{ f(v: ' + v + ') }';
      if (!tryParse(document)) continue;
      rows.push(row({ document, variables }, () => require_valueFromAST(U.parse(document).definitions[0].selectionSet.selections[0].arguments[0].value, variables), { function: 'valueFromASTUntyped' }));
    }
  }
  return writeGolden('tail-gql-ast', {
    source: 'packages/twenty-server/src/engine/api/graphql/direct-execution/utils/{find-operation-definition,graphql-extract-top-level-fields,graphql-build-fragment-map,apply-graphql-variable-defaults,extract-arguments-from-ast,is-subscription-operation}.util.ts + graphql-js parse/valueFromASTUntyped',
    function: 'parse | findOperationDefinition | graphQLExtractTopLevelFields | isSubscriptionOperation | graphQLBuildFragmentMap | applyGraphqlVariableDefaults | extractArgumentsFromAst | valueFromASTUntyped',
    extra: { notes: 'graphql-js ' + require_graphqlVersion() + ' (installed; upstream lock says 16.14.2). input.document is GraphQL text, parsed by graphql-js parse. parse: output true or throws (message is graphql-js wording). findOperationDefinition: {operation, name, definitionIndex} or undefined. graphQLExtractTopLevelFields: [{alias, name}]. graphQLBuildFragmentMap: [[name, definitionIndex]] in Map order. applyGraphqlVariableDefaults: operationIndex = index among OPERATION definitions (null = undefined operation). extractArgumentsFromAst: one result per Field, pre-order over the selection sets of all definitions (inline fragments entered, spreads not followed). valueFromASTUntyped: the value of argument v of `{ f(v: ...) }`.' },
  }, markOptional(rows, (rw) => parserDivergence(rw.input.document)));
}

// graphql-js's own valueFromASTUntyped (the bundled instance): extractArgumentsFromAst drops null/undefined results,
// so single values are run through the graphql-js function itself.
const require_valueFromAST = (node, variables) => U.valueFromASTUntyped(node, variables);
const require_graphqlVersion = () => U.graphqlVersion;

// ---------------------------------------------------------------------------------------------------------------
// Q-045: tail-resolver-selected-fields.json
// ---------------------------------------------------------------------------------------------------------------
const SPEC_045 = [
  ['\n        query {\n          companies {\n            edges {\n              node {\n                people(first: 1, orderBy: [{ name: AscNullsLast }]) {\n                  edges { node { id } }\n                }\n              }\n            }\n          }\n        }\n      ', {}],
  ['query ($filter: PersonFilterInput) {\n          companies { edges { node { people(filter: $filter) { totalCount } } } }\n        }', { filter: { city: { eq: 'Paris' } } }],
  ['\n        query {\n          companies {\n            edges {\n              node {\n                firstPerson: people(first: 1) { totalCount }\n                twoPeople: people(first: 2) { totalCount }\n              }\n            }\n          }\n        }\n      ', {}],
  ['\n        query {\n          companies {\n            edges {\n              node {\n                firstPerson: people(first: 1) { totalCount }\n                samePerson: people(first: 1) { edges { node { id } } }\n              }\n            }\n          }\n        }\n      ', {}],
  ['query ($withName: Boolean!) {\n          companies {\n            edges {\n              node {\n                ...CompanyFields\n                ... on Company { domainName { primaryLinkUrl } }\n                name @include(if: $withName)\n                employees @skip(if: true)\n              }\n            }\n          }\n        }\n        fragment CompanyFields on Company { id }', { withName: false }],
  ['\n      query {\n        companies {\n          edges {\n            node {\n              __proto__(first: 1) { id }\n            }\n          }\n        }\n      }\n    ', {}],
];
const HAND_045 = [
  ['{ a { b(x: 1) c(x: 1) b(x: 1) } }', {}], ['{ a { b(x: 1) b(x: 2) } }', {}], ['{ a { b b(x: 1) } }', {}], ['{ a { b(x: 1) b } }', {}], ['{ a { b(x: null) b } }', {}], ['{ a { b(x: $missing) b } }', {}],
  ['{ a { b(o: {p: 1, q: 2}) b(o: {q: 2, p: 1}) } }', {}], ['{ a { b(l: [1, 2]) b(l: [2, 1]) } }', {}], ['{ a { b(x: 1) b(x: 1.0) } }', {}], ['{ a { b(x: 0) b(x: -0) } }', {}], ['{ a { b(x: $v) b(x: 1) } }', { v: 1 }], ['{ a { b(x: $v) b(x: {k: 1}) } }', { v: { k: 1 } }],
  ['{ a { b(x: "1") b(x: 1) } }', {}], ['{ a { b(x: ENUM) b(x: "ENUM") } }', {}], ['{ a { x: b { c } y: b { d } } }', {}], ['{ a { b { c } ... on T { b { d } } ...F } } fragment F on T { b { e } }', {}],
  ['{ a { b @skip(if: $t) c @skip(if: $f) d @include(if: $t) e @include(if: $f) g @include(if: $missing) h @skip(if: $missing) } }', { t: true, f: false }],
  ['{ a { b @skip(if: "true") c @include(if: null) d @include(if: 0) e @skip(if: 1) f @other(if: false) g @skip h @include(x: false) } }', {}], ['{ a { b @skip(if: false) @include(if: false) c @skip(if: false) @include(if: true) } }', {}],
  ['{ a { ...F @skip(if: true) ... @include(if: false) { x } ... @include(if: true) { y } } } fragment F on T { z }', {}], ['{ a { ...Missing b } }', {}], ['{ a { ...F } } fragment F on T { ...G x } fragment G on T { y }', {}],
  ['{ a { ...F } } fragment F on T { b } fragment F on T { c }', {}], ['{ a { ...F } } fragment F on T { ...F }', {}], ['{ a { ...F } } fragment F on T { ...G } fragment G on T { ...F }', {}], ['{ a { b { ...F } } } fragment F on T { c { ...F } }', {}],
  ['{ a }', {}], ['{ a b { c } }', {}], ['{ a(x: 1) { b } a(x: 2) { c } }', {}], ['{ x: a { b } y: a { c(z: 1) } }', {}], ['{ a { __arguments b(x: 1) } }', {}], ['{ a { b(x: 1) { __arguments } } }', {}], ['{ a { b(x: 1) { __arguments { c } } } }', {}],
  ['{ a { constructor toString hasOwnProperty __proto__ { x } } }', {}], ['{ a { b(first: 1, first: 2) } }', {}], ['{ a { b(x: {k: $missing}) b(x: {}) } }', {}], ['{ a { b(x: [$missing]) } }', {}], ['{ a { b(x: 1e999) } }', {}],
  ['query ($a: Int = 3) { a { b(x: $a) } }', {}], ['{ a { b(x: 1) @skip(if: true) b(x: 2) } }', {}], ['{ a { b(o: {z: 1, a: 2}) { c } } }', {}],
];
function q045() {
  const r = rng('tail-resolver-selected-fields');
  const g = makeGen(r, { directiveRate: 0.2, fragmentNames: ['F1', 'F2', 'F3', 'F4'] });
  const cases = [...SPEC_045, ...HAND_045];
  // random documents: one operation (first), fragments that never form a cycle (Fk may only spread Fj with j > k)
  for (let i = 0; i < 700; i++) {
    const op = g.operation();
    const frs = [];
    for (let k = 1; k <= 4; k++) if (r.rnd() < 0.5) frs.push(makeGen(r, { directiveRate: 0.2, fragmentNames: ['F' + (k + 1), 'F' + (k + 2)].filter((n) => Number(n.slice(1)) <= 4).concat(k === 4 ? ['Missing'] : []) }).fragment('F' + k));
    cases.push([op + '\n' + frs.join('\n'), variablesFor(r)]);
  }
  const rows = [];
  for (const [document, variables] of cases) {
    const doc = tryParse(document);
    if (!doc) continue;
    const op = operationsOf(doc)[0];
    if (!op) continue;
    rows.push(row({ document, variables }, () => {
      const d = U.parse(document);
      const operation = operationsOf(d)[0];
      const fragments = Object.create(null);
      for (const def of d.definitions) if (def.kind === 'FragmentDefinition') fragments[def.name.value] = def;
      return U.getResolverSelectedFields({ fieldNodes: operation.selectionSet.selections.filter((s) => s.kind === 'Field'), fragments, variableValues: variables });
    }));
  }
  return writeGolden('tail-resolver-selected-fields', {
    source: 'packages/twenty-server/src/engine/api/graphql/workspace-resolver-builder/utils/get-resolver-selected-fields.util.ts',
    function: 'getResolverSelectedFields',
    extra: { notes: 'input.document is GraphQL text parsed by graphql-js. fieldNodes = the Field selections at the root of the FIRST operation definition; fragments = a null-prototype object of every fragment definition by name (a later definition of the same name wins), as graphql-js resolve info holds them; variableValues = input.variables as given (not coerced). Output: the selected-fields object (key order is insertion order) or the thrown error. A fragment cycle makes upstream recurse until RangeError.' },
  }, markOptional(rows, (rw) => parserDivergence(rw.input.document) || selectedFieldsDivergence(rw.input.document, rw.input.variables, rw.throws && rw.throws.message.startsWith('Conflicting') ? /"([^"]*)"/.exec(rw.throws.message)[1] : null)));
}

// ---------------------------------------------------------------------------------------------------------------
// Q-047: tail-selected-fields-parser.json
// ---------------------------------------------------------------------------------------------------------------
const mk = (id, name, type, objectId, o = {}) => ({
  id, universalIdentifier: o.uid ?? id, name, objectMetadataId: objectId, type, isNullable: o.isNullable ?? true, isSystem: o.isSystem ?? false, label: name,
  relationTargetObjectMetadataId: o.relationTarget ?? null, relationTargetFieldMetadataId: o.relationTargetField ?? null, morphId: o.morphId ?? null,
  settings: o.settings !== undefined ? o.settings : (o.relationType ? { relationType: o.relationType } : null), options: o.options ?? null, defaultValue: null,
});
const SELECT_OPTIONS = [{ id: 'o1', value: 'NEW', label: 'New', color: 'red', position: 0 }, { id: 'o2', value: 'DONE', label: 'Done', color: 'green', position: 1 }];
const F47 = [
  mk('p-id', 'id', 'UUID', 'person', { isNullable: false, isSystem: true }), mk('p-name', 'name', 'FULL_NAME', 'person'), mk('p-emails', 'emails', 'EMAILS', 'person'), mk('p-phones', 'phones', 'PHONES', 'person'),
  mk('p-city', 'city', 'TEXT', 'person'), mk('p-score', 'score', 'NUMBER', 'person'), mk('p-created', 'createdAt', 'DATE_TIME', 'person', { isSystem: true }), mk('p-active', 'isActive', 'BOOLEAN', 'person'),
  mk('p-stage', 'stage', 'SELECT', 'person', { options: SELECT_OPTIONS }), mk('p-tags', 'tags', 'MULTI_SELECT', 'person', { options: SELECT_OPTIONS }), mk('p-pos', 'position', 'POSITION', 'person', { isSystem: true }),
  mk('p-company', 'company', 'RELATION', 'person', { relationTarget: 'company', relationTargetField: 'c-people', relationType: 'MANY_TO_ONE' }),
  mk('p-tasks', 'assignedTasks', 'RELATION', 'person', { relationTarget: 'task', relationTargetField: 't-assignee', relationType: 'ONE_TO_MANY' }),
  mk('p-owner', 'owner', 'MORPH_RELATION', 'person', { relationTarget: 'company', relationType: 'MANY_TO_ONE', morphId: 'morph-1' }),
  mk('p-ownerhead', 'ownerHead', 'MORPH_RELATION', 'person', { uid: 'morph-2', morphId: 'morph-2', relationType: 'MANY_TO_ONE' }),
  mk('p-morphnotype', 'morphNoType', 'MORPH_RELATION', 'person', { relationTarget: 'company', morphId: 'morph-3', settings: {} }),
  mk('p-morphnotarget', 'morphNoTarget', 'MORPH_RELATION', 'person', { relationTarget: 'nowhere', relationType: 'MANY_TO_ONE', morphId: 'morph-4' }),
  mk('p-morphmany', 'morphMany', 'MORPH_RELATION', 'person', { relationTarget: 'task', relationType: 'ONE_TO_MANY', morphId: 'morph-5' }),
  mk('p-broken', 'brokenRel', 'RELATION', 'person', { relationType: 'MANY_TO_ONE' }), mk('p-ghost', 'ghostRel', 'RELATION', 'person', { relationTarget: 'nowhere', relationType: 'ONE_TO_MANY' }),
  mk('p-rich', 'bio', 'RICH_TEXT', 'person'), mk('p-actor', 'createdBy', 'ACTOR', 'person'), mk('p-amount', 'salary', 'CURRENCY', 'person'), mk('p-addr', 'address', 'ADDRESS', 'person'), mk('p-links', 'links', 'LINKS', 'person'),
  mk('p-json', 'data', 'RAW_JSON', 'person'),
  mk('c-id', 'id', 'UUID', 'company', { isNullable: false, isSystem: true }), mk('c-name', 'name', 'TEXT', 'company'), mk('c-domain', 'domainName', 'LINKS', 'company'), mk('c-emp', 'employees', 'NUMBER', 'company'),
  mk('c-people', 'people', 'RELATION', 'company', { relationTarget: 'person', relationTargetField: 'p-company', relationType: 'ONE_TO_MANY' }),
  mk('c-owner', 'accountOwner', 'RELATION', 'company', { relationTarget: 'person', relationType: 'MANY_TO_ONE' }), mk('c-arr', 'annualRecurringRevenue', 'CURRENCY', 'company'), mk('c-addr', 'address', 'ADDRESS', 'company'), mk('c-by', 'createdBy', 'ACTOR', 'company'),
  mk('t-id', 'id', 'UUID', 'task', { isNullable: false, isSystem: true }), mk('t-title', 'title', 'TEXT', 'task'), mk('t-due', 'dueAt', 'DATE_TIME', 'task'),
  mk('t-assignee', 'assignee', 'RELATION', 'task', { relationTarget: 'person', relationTargetField: 'p-tasks', relationType: 'MANY_TO_ONE' }),
  mk('t-sub', 'subTasks', 'RELATION', 'task', { relationTarget: 'task', relationType: 'ONE_TO_MANY' }), mk('t-companies', 'companies', 'RELATION', 'task', { relationTarget: 'company', relationType: 'ONE_TO_MANY' }),
  mk('b-id', 'id', 'UUID', 'broken', { isNullable: false }), mk('b-name', 'name', 'TEXT', 'broken'),
];
const O47 = [
  { id: 'person', universalIdentifier: 'person', nameSingular: 'person', namePlural: 'people' }, { id: 'company', universalIdentifier: 'company', nameSingular: 'company', namePlural: 'companies' },
  { id: 'task', universalIdentifier: 'task', nameSingular: 'task', namePlural: 'tasks' }, { id: 'broken', universalIdentifier: 'broken', nameSingular: 'broken', namePlural: 'brokens', extraFieldIds: ['missing-field'] },
].map((o) => { const fieldIds = F47.filter((f) => f.objectMetadataId === o.id).map((f) => f.id).concat(o.extraFieldIds || []); const x = { ...o, fieldIds }; delete x.extraFieldIds; return x; });
// the two objects of the spec, as their own fixture
const SPEC_F = [
  { id: 'lead-id-field', name: 'id', type: 'UUID' }, { id: 'fund-field', name: 'fund', type: 'RELATION', settings: { relationType: 'ONE_TO_MANY' }, relationTargetObjectMetadataId: 'company-object-id' },
  { id: 'company-id-field', name: 'id', type: 'UUID' }, { id: 'company-name-field', name: 'name', type: 'TEXT' },
].map((f) => ({ workspaceId: 'workspace-id', universalIdentifier: f.id, label: f.name, ...f }));
const SPEC_O = [
  { id: 'investor-lead-object-id', nameSingular: 'investorLead', fieldIds: ['lead-id-field', 'fund-field'] }, { id: 'company-object-id', nameSingular: 'company', fieldIds: ['company-id-field', 'company-name-field'] },
].map((o) => ({ workspaceId: 'workspace-id', universalIdentifier: o.id, ...o }));

const mapsOf = (objects, fields) => ({
  objectMaps: { byUniversalIdentifier: Object.fromEntries(objects.map((o) => [o.universalIdentifier, o])), universalIdentifierById: Object.fromEntries(objects.map((o) => [o.id, o.universalIdentifier])), universalIdentifiersByApplicationId: {} },
  fieldMaps: { byUniversalIdentifier: Object.fromEntries(fields.map((f) => [f.universalIdentifier, f])), universalIdentifierById: Object.fromEntries(fields.map((f) => [f.id, f.universalIdentifier])), universalIdentifiersByApplicationId: {} },
});
const isAggregationField = (v) => v !== null && typeof v === 'object' && 'aggregateOperation' in v;
const mapAggregate = (v) => {
  if (v === null || typeof v !== 'object') return v;
  if (isAggregationField(v)) return { ...v, type: v.type && v.type.name !== undefined ? v.type.name : v.type };
  const o = {};
  for (const [k, x] of Object.entries(v)) o[k] = mapAggregate(x);
  return o;
};

function q047() {
  const fixtures = {
    main: { flatObjectMetadatas: O47, flatFieldMetadatas: F47 },
    spec: { flatObjectMetadatas: SPEC_O, flatFieldMetadatas: SPEC_F },
  };
  const maps = { main: mapsOf(O47, F47), spec: mapsOf(SPEC_O, SPEC_F) };
  // Q-029 stand-in: the real getAvailableAggregationsFromObjectFields per object, recorded with each scalar type's name
  for (const [name, fx] of Object.entries(fixtures)) {
    fx.availableAggregations = {};
    for (const o of fx.flatObjectMetadatas) {
      const fields = o.fieldIds.map((id) => fx.flatFieldMetadatas.find((f) => f.id === id)).filter((f) => f !== undefined);
      fx.availableAggregations[o.id] = mapAggregate(U.getAvailableAggregationsFromObjectFields(fields));
    }
    void name;
  }
  const r = rng('tail-selected-fields-parser');
  const objFields = (oid) => F47.filter((f) => f.objectMetadataId === oid);
  const subKeys = { FULL_NAME: ['firstName', 'lastName'], EMAILS: ['primaryEmail', 'additionalEmails'], PHONES: ['primaryPhoneNumber', 'primaryPhoneCountryCode', 'primaryPhoneCallingCode', 'additionalPhones'], RICH_TEXT: ['blocknote', 'markdown'], ACTOR: ['source', 'workspaceMemberId', 'name', 'context'], CURRENCY: ['amountMicros', 'currencyCode'], ADDRESS: ['addressStreet1', 'addressCity', 'addressPostcode', 'addressLat'], LINKS: ['primaryLinkUrl', 'primaryLinkLabel', 'secondaryLinks'] };
  const FILTERS = [{ name: { eq: 'x' } }, { city: { like: '%a%' } }, { score: { gt: 5 } }, { and: [{ city: { eq: 'Paris' } }, { score: { lte: 3 } }] }, { unknownField: { eq: 1 } }, { company: { eq: 1 } }, { companyId: { eq: '20202020-0000-4000-8000-000000000001' } }, { name: { foo: 1 } }, { title: { ilike: '%t%' } }, { id: { in: ['20202020-0000-4000-8000-000000000002'] } }, { employees: { gte: 10 } }, 'notAnObject', [], { not: { name: { eq: 'a' } } }, { or: [] }];
  const ORDERS = [[{ name: 'AscNullsFirst' }], { score: 'DescNullsLast' }, 'bad', [{ id: 'AscNullsLast' }], [{ title: 'DescNullsFirst' }, { dueAt: 'AscNullsLast' }], [{ nope: 'AscNullsFirst' }], [{ name: 'sideways' }], null];
  const FIRSTS = [1, 0, -1, 1.5, '2', 10, null, 60, 1000];
  const genArgs = () => {
    const a = {};
    if (r.rnd() < 0.5) a.filter = r.pick(FILTERS);
    if (r.rnd() < 0.4) a.orderBy = r.pick(ORDERS);
    if (r.rnd() < 0.4) a.first = r.pick(FIRSTS);
    if (r.rnd() < 0.08) a[r.pick(['last', 'after', 'offset', 'limit', 'bogus'])] = r.pick([1, 'c']);
    return a;
  };
  const genSel = (oid, depth) => {
    const out = {};
    const fs = objFields(oid);
    const n = 1 + r.int(5);
    for (let i = 0; i < n; i++) {
      const roll = r.rnd();
      if (roll < 0.06) { out[r.pick(['totalCount', 'countEmptyCity', 'sumScore', 'avgEmployees', 'minCreatedAt', 'percentageEmptyName', 'countUniqueValuesTitle', 'maxDueAt', 'countNotEmptyId', 'unknownAgg', 'countTrueIsActive'])] = {}; continue; }
      if (roll < 0.1) { out[r.pick(['companyId', 'ownerId', 'accountOwnerId', 'assigneeId', 'ownerHeadId', 'morphNoTypeId', 'brokenRelId', 'unknownId'])] = r.pick([{}, true]); continue; }
      if (roll < 0.13) { out[r.pick(['unknown', '__typename', 'cursor'])] = {}; continue; }
      const f = r.pick(fs);
      if (f.type === 'RELATION' || f.type === 'MORPH_RELATION') {
        if (depth > 2 || r.rnd() < 0.1) { out[f.name] = r.pick([true, null, 'x', {}]); continue; }
        const target = f.relationTargetObjectMetadataId && objFields(f.relationTargetObjectMetadataId).length ? f.relationTargetObjectMetadataId : 'company';
        let sub = genSel(target, depth + 1);
        if (r.rnd() < 0.35) sub = { edges: { node: sub }, ...(r.rnd() < 0.4 ? { totalCount: {} } : {}) };
        if (r.rnd() < 0.45) sub = { __arguments: genArgs(), ...sub };
        out[f.name] = sub;
      } else if (subKeys[f.type]) {
        const o = {};
        for (let j = 0; j < 1 + r.int(3); j++) o[r.rnd() < 0.08 ? r.pick(['bogus', 'primaryPhoneNumberX']) : r.rnd() < 0.1 ? '__typename' : r.pick(subKeys[f.type])] = {};
        out[f.name] = r.rnd() < 0.05 ? {} : o;
      } else out[f.name] = r.pick([{}, {}, true]);
    }
    return out;
  };
  const cases = [
    // the spec's two cases
    { fixture: 'spec', objectId: 'investor-lead-object-id', selectedFields: { id: true, fund: true } },
    { fixture: 'spec', objectId: 'investor-lead-object-id', selectedFields: { id: true, fund: { id: true, name: true } } },
    { fixture: 'spec', objectId: 'investor-lead-object-id', selectedFields: { fund: { edges: { node: { name: {} } } } } },
    { fixture: 'spec', objectId: 'investor-lead-object-id', selectedFields: { fund: { __arguments: { first: 2 }, name: {} } } },
    { fixture: 'spec', objectId: 'investor-lead-object-id', selectedFields: { edges: { node: { id: {}, fund: { id: {} } } }, totalCount: {} } },
    { fixture: 'main', objectId: 'person', selectedFields: { edges: true } },
    { fixture: 'main', objectId: 'person', selectedFields: { edges: {} } },
    { fixture: 'main', objectId: 'person', selectedFields: { edges: null } },
    { fixture: 'main', objectId: 'person', selectedFields: { edges: { node: null } } },
    { fixture: 'main', objectId: 'broken', selectedFields: { name: {} } },
    { fixture: 'main', objectId: 'broken', selectedFields: { edges: { node: { id: {} } } } },
    { fixture: 'main', objectId: 'person', selectedFields: { brokenRel: { id: {} } } },
    { fixture: 'main', objectId: 'person', selectedFields: { ghostRel: { id: {} } } },
    { fixture: 'main', objectId: 'person', selectedFields: { name: { firstName: {}, bogus: {} } } },
    { fixture: 'main', objectId: 'person', selectedFields: { name: { __typename: {}, lastName: {} } } },
    { fixture: 'main', objectId: 'person', selectedFields: { name: true } },
    { fixture: 'main', objectId: 'person', selectedFields: { name: 'abc' } },
    { fixture: 'main', objectId: 'person', selectedFields: { name: [] } },
    { fixture: 'main', objectId: 'person', selectedFields: { city: null, score: false, isActive: 0, stage: '' } },
    { fixture: 'main', objectId: 'person', selectedFields: { company: { id: {}, people: { id: {} } }, assignedTasks: { subTasks: { id: {} } } } },
    { fixture: 'main', objectId: 'person', selectedFields: { assignedTasks: { subTasks: { id: {} }, companies: { people: { id: {} } } } }, isFromOneToManyRelation: true },
    { fixture: 'main', objectId: 'company', selectedFields: { people: { __arguments: { filter: { city: { eq: 'Paris' } }, orderBy: [{ name: 'AscNullsFirst' }], first: 3 }, edges: { node: { id: {} } } } } },
    { fixture: 'main', objectId: 'company', selectedFields: { people: { __arguments: { first: 1 }, assignedTasks: { __arguments: { filter: { title: { eq: 'x' } } }, id: {} } } } },
    { fixture: 'main', objectId: 'company', selectedFields: { people: { __arguments: { filter: { bogus: { eq: 1 } } }, assignedTasks: { __arguments: { filter: { title: { eq: 'x' } } }, id: {} } } } },
    { fixture: 'main', objectId: 'company', selectedFields: { people: { __arguments: [] , id: {} } } },
    { fixture: 'main', objectId: 'company', selectedFields: { accountOwner: { __arguments: { first: 'bad' }, id: {} } } },
    { fixture: 'main', objectId: 'person', selectedFields: { owner: { id: {} }, ownerId: {}, ownerHead: { id: {} }, ownerHeadId: {}, morphNoType: { id: {} }, morphNoTypeId: {}, morphNoTarget: { id: {} }, morphMany: { __arguments: { first: 2 }, id: {} } } },
    { fixture: 'main', objectId: 'person', selectedFields: { totalCount: {}, countEmptyCity: {}, sumScore: true, unknownAgg: {}, edges: { node: { id: {} } } } },
    { fixture: 'main', objectId: 'person', selectedFields: {} },
    { fixture: 'main', objectId: 'task', selectedFields: { subTasks: { subTasks: { subTasks: { id: {} } } } }, isFromOneToManyRelation: false },
  ];
  for (let i = 0; i < 520; i++) {
    const objectId = r.pick(['person', 'company', 'task']);
    let selectedFields = genSel(objectId, 0);
    if (r.rnd() < 0.35) selectedFields = { edges: { node: selectedFields }, ...(r.rnd() < 0.5 ? { totalCount: {}, pageInfo: { hasNextPage: {} } } : {}) };
    cases.push({ fixture: 'main', objectId, selectedFields, isFromOneToManyRelation: r.pick([undefined, undefined, true, false]) });
  }
  // selected fields produced by the real getResolverSelectedFields from documents
  for (const document of [
    '{ people { edges { node { id name { firstName } company { id name } assignedTasks(first: 2, orderBy: [{ title: AscNullsFirst }]) { edges { node { title } } } } } totalCount } }',
    '{ companies { edges { node { people(filter: { city: { eq: "Paris" } }) { totalCount edges { node { id } } } } } } }',
    '{ tasks { edges { node { subTasks(first: 0) { subTasks { id } } } } } }',
  ]) {
    const d = U.parse(document);
    const sel = U.getResolverSelectedFields({ fieldNodes: [operationsOf(d)[0].selectionSet.selections[0]], fragments: Object.create(null), variableValues: {} });
    cases.push({ fixture: 'main', objectId: document.includes('people {') ? 'person' : document.includes('companies') ? 'company' : 'task', selectedFields: sel });
  }

  const realProcess = U.FilterArgProcessorService.prototype.process;
  const rows = [];
  for (const c of cases) {
    const fx = fixtures[c.fixture]; const m = maps[c.fixture];
    // Q-027 stand-in: the real extractNestedRelationQueryArgs of every `__arguments` object in the input
    const extractCalls = [];
    const seen = new Set();
    const walk = (v) => {
      if (v === null || typeof v !== 'object' || Array.isArray(v)) return;
      if (v.__arguments !== null && typeof v.__arguments === 'object' && !Array.isArray(v.__arguments)) {
        const k = JSON.stringify(v.__arguments);
        if (!seen.has(k)) { seen.add(k); const res = run(() => U.extractNestedRelationQueryArgs(v.__arguments)); extractCalls.push({ args: enc(v.__arguments), ...(res.output !== undefined ? { output: res.output } : { throws: res.throws }) }); }
      }
      for (const x of Object.values(v)) walk(x);
    };
    walk(c.selectedFields);
    // Q-035 stand-in: every call of FilterArgProcessorService.process, in call order, with what the real one returned
    const filterCalls = [];
    U.FilterArgProcessorService.prototype.process = function (args) {
      const call = { filter: enc(args.filter), objectId: args.flatObjectMetadata.id };
      try { const out = realProcess.call(this, args); filterCalls.push({ ...call, output: enc(out) }); return out; } catch (e) { filterCalls.push({ ...call, throws: run(() => { throw e; }).throws }); throw e; }
    };
    const rw = row({ objectId: c.objectId, selectedFields: c.selectedFields, isFromOneToManyRelation: c.isFromOneToManyRelation }, () => {
      const parser = new U.GraphqlQuerySelectedFieldsParser(m.objectMaps, m.fieldMaps);
      const object = fx.flatObjectMetadatas.find((o) => o.id === c.objectId);
      const res = parser.parse(c.selectedFields, object, c.isFromOneToManyRelation);
      return { ...res, aggregate: mapAggregate(res.aggregate) };
    }, { fixture: c.fixture });
    U.FilterArgProcessorService.prototype.process = realProcess;
    rw.hooks = { extractNestedRelationQueryArgs: extractCalls, filterArgProcessor: filterCalls };
    rows.push(rw);
  }
  return writeGolden('tail-selected-fields-parser', {
    source: 'packages/twenty-server/src/engine/api/graphql/graphql-query-runner/graphql-query-parsers/graphql-query-selected-fields/{graphql-selected-fields.parser,graphql-selected-fields-relation.parser,graphql-selected-fields-aggregate.parser}.ts',
    function: 'GraphqlQuerySelectedFieldsParser.parse',
    extra: {
      fixtures,
      notes: 'row.fixture names an entry of "fixtures" (FLAT metadata; maps built as byUniversalIdentifier/universalIdentifierById). input = parse(selectedFields, object with id objectId, isFromOneToManyRelation). Output: the accumulator; every AggregationField in "aggregate" has its GraphQL scalar `type` replaced by the scalar\'s name. Three collaborators that are NOT ported by Q-047 ran for real and are recorded so a port can replay them: fixtures.<f>.availableAggregations[objectId] = getAvailableAggregationsFromObjectFields(fields of the object) (Q-029, types by name); row.hooks.extractNestedRelationQueryArgs = the real result for every `__arguments` plain object found in the input (Q-027, looked up by args); row.hooks.filterArgProcessor = every FilterArgProcessorService.process call in call order with its result (Q-035).',
    },
  }, rows);
}

// ---------------------------------------------------------------------------------------------------------------
// Q-048: tail-query-cost.json
// ---------------------------------------------------------------------------------------------------------------
function q048() {
  const r = rng('tail-query-cost');
  const M = U.RESOLVER_METHOD_NAMES;
  const METHODS = Object.values(M);
  const shared = (count) => Array.from({ length: count }, (_, index) => (index === count - 1 ? `fragment SharedFragment${index} on Person { id }` : `fragment SharedFragment${index} on Person {\n              ...SharedFragment${index + 1}\n              ...SharedFragment${index + 1}\n            }`)).join('\n');
  const cases = [
    { document: '\n      query FindPeople($first: Int!) {\n        people(first: $first) {\n          edges {\n            node {\n              id\n              name {\n                firstName\n                lastName\n              }\n            }\n            cursor\n          }\n          pageInfo {\n            hasNextPage\n          }\n        }\n      }\n    ', operationName: 'FindPeople', variables: { first: 25 }, methods: [M.FIND_MANY] },
    { document: '\n      query FindPeople {\n        people {\n          edges {\n            node {\n              id\n              name {\n                firstName\n              }\n            }\n          }\n        }\n      }\n    ', operationName: 'FindPeople', methods: [M.FIND_MANY], args: [{}] },
    { document: '\n      query FindRecords {\n        people(first: 10) {\n          edges {\n            node {\n              ...PersonFields\n            }\n          }\n        }\n        findOneCompany(filter: { id: { eq: "company-id" } }) {\n          id\n          name\n        }\n      }\n\n      fragment PersonFields on Person {\n        id\n        jobTitle\n      }\n    ', operationName: 'FindRecords', variables: {}, methods: [M.FIND_MANY, M.FIND_ONE] },
    { document: '\n      query FindPeople {\n        people(first: "abc") {\n          edges {\n            node {\n              id\n            }\n          }\n        }\n      }\n    ', operationName: 'FindPeople', methods: [M.FIND_MANY], args: [{ first: 'abc' }] },
    { document: `\n      query FindPeople {\n        people(first: 1) {\n          edges {\n            node {\n              ...SharedFragment0\n            }\n          }\n        }\n      }\n\n      ${shared(60)}\n    `, operationName: 'FindPeople', methods: [M.FIND_MANY], args: [{ first: 1 }] },
    { document: `{ people(first: 3) { ...SharedFragment0 } }\n${shared(52)}`, methods: [M.FIND_MANY] },
    { document: `{ people(first: 3) { ...SharedFragment0 } }\n${shared(53)}`, methods: [M.FIND_MANY] },
    { document: `{ people(first: 200) { ...SharedFragment0 } }\n${shared(46)}`, methods: [M.FIND_MANY] },
    { document: `{ a: people(first: 200) { ...SharedFragment0 } b: people(first: 200) { ...SharedFragment0 } }\n${shared(52)}`, methods: [M.FIND_MANY, M.FIND_MANY] },
    { document: `{ a { ...SharedFragment0 } b { ...SharedFragment0 } c { ...SharedFragment0 } }\n${shared(53)}`, methods: [M.FIND_ONE, M.FIND_ONE, M.FIND_ONE] },
    { document: '{ a { ...A } } fragment A on T { x ...B } fragment B on T { y ...A }', methods: [M.FIND_MANY] },
    { document: '{ a { ...A ...A ...Missing } } fragment A on T { x ...A }', methods: [M.FIND_MANY] },
    { document: '{ a b c }', methods: [M.FIND_MANY, M.FIND_ONE, M.CREATE_MANY] },
    { document: '{ a(first: 0) { x } b(first: -5) { x } c(last: 7) { x } d(first: 1e999) { x } e(first: 1.5) { x } f(first: null, last: 3) { x } g(first: 201) { x } h(first: true) { x } }', methods: Array(8).fill(M.FIND_MANY) },
    { document: '{ a(first: 1e999) { x } }', methods: [M.FIND_MANY] },
    { document: '{ a(first: $v) { x } b(last: $w) { x } }', variables: { v: 12, w: 'x' }, methods: [M.FIND_MANY, M.FIND_MANY] },
    { document: '{ a { ... on T { x y } ... { z ... on U { w } } } }', methods: [M.FIND_MANY] },
    { document: '{ a }', methods: [M.FIND_MANY], args: [{ first: 9007199254740991 }] },
    { document: '{ a }', methods: [M.FIND_MANY], args: [{ first: -0 }] },
    { document: '{ a }', methods: [M.FIND_MANY], args: [{ first: null, last: 5 }] },
    { document: '{ a }', methods: [M.FIND_MANY], args: [{ first: '5', last: 5 }] },
    { document: '{ a }', methods: [M.FIND_MANY], args: [{ last: 0.5 }] },
    { document: '{ a }', methods: [M.GROUP_BY], args: [{ first: 5 }] },
    { document: 'query A { a { x } } query B { b { y z } }', operationName: 'B', methods: [M.FIND_MANY] },
    { document: 'query A { a { x } }', operationName: 'Nope', methods: [] },
  ];
  const g = makeGen(r, { fragmentNames: ['F1', 'F2', 'F3'] });
  for (let i = 0; i < 450; i++) {
    const frs = [];
    for (let k = 1; k <= 3; k++) if (r.rnd() < 0.5) frs.push(g.fragment('F' + k)); // cycles allowed: the function skips them
    const document = g.selectionSet(0) + '\n' + frs.join('\n');
    const doc = tryParse(document);
    if (!doc) continue;
    const n = U.graphQLExtractTopLevelFields(doc, undefined).length;
    cases.push({ document, variables: variablesFor(r), methods: Array.from({ length: n }, () => (r.rnd() < 0.6 ? M.FIND_MANY : r.pick(METHODS))) });
  }
  const rows = [];
  for (const c of cases) {
    const doc = tryParse(c.document);
    if (!doc) continue;
    const input = { document: c.document, operationName: c.operationName, variables: c.variables, methods: c.methods, args: c.args };
    rows.push(row(input, () => {
      const d = U.parse(c.document);
      const fields = U.graphQLExtractTopLevelFields(d, c.operationName);
      const fragmentMap = U.graphQLBuildFragmentMap(d);
      let lookups = 0;
      const realGet = fragmentMap.get.bind(fragmentMap);
      fragmentMap.get = (k) => { lookups++; return realGet(k); };
      const cost = U.computeGraphQLDirectExecutionQueryCost({ rootFields: fields.map((field, i) => ({ field, method: c.methods[i], args: c.args ? c.args[i] : U.extractArgumentsFromAst(field.arguments, c.variables) })), fragmentMap });
      return { ...cost, fragmentLookups: lookups };
    }));
  }
  return writeGolden('tail-query-cost', {
    source: 'packages/twenty-server/src/engine/api/graphql/direct-execution/utils/compute-graphql-direct-execution-query-cost.util.ts',
    function: 'computeGraphQLDirectExecutionQueryCost',
    extra: { notes: 'rootFields = graphQLExtractTopLevelFields(parse(document), operationName); root field i gets method methods[i] and args = input.args[i] when input.args is given, else extractArgumentsFromAst(field.arguments, variables); fragmentMap = graphQLBuildFragmentMap(document). Output: the cost plus fragmentLookups = how many times fragmentMap.get was called (the spy of the spec).' },
  }, markOptional(rows, (rw) => parserDivergence(rw.input.document)));
}

const only = process.argv[2];
if (!only || only === '044') q044();
if (!only || only === '045') q045();
if (!only || only === '047') q047();
if (!only || only === '048') q048();
