// The questions asked of `/rest` (WP-081). Built from the import's definitions and from a few record ids a first run looked up
// (`contract/<version>/rest/ids.json`), so that the reference and our gateway are asked the same text.
//
// A case: { id, group, method, path, body?, callers }. `path` is what is sent, already encoded. Nothing here writes: the only POST is the
// duplicates route, which reads.
const enc = encodeURIComponent;
export const q = (params) => Object.entries(params).map(([k, v]) => `${k}=${enc(v)}`).join('&');

const EVERYBODY = ['key', 'admin', 'member', 'guest', 'demo', 'impersonate-only'];
const KEY = ['key'];
const COMPARATORS = ['eq', 'neq', 'in', 'containsAny', 'is', 'gt', 'gte', 'lt', 'lte', 'startsWith', 'endsWith', 'like', 'ilike'];

/** The columns of the probe object, one per field type and part, with a value that suits it. */
const PROBE = [
  ['fText', 'a'], ['name', 'w2'], ['fNumber', '5'], ['fBoolean', 'true'], ['fRating', 'RATING_3'], ['fSelect', 'ONE'], ['fMultiSelect', 'ONE'], ['fArray', 'a'],
  ['fUuid', '20202020-0000-4000-8000-000000000001'], ['fDate', '2026-01-05'], ['fDateTime', '2026-01-05T00:00:00.000Z'], ['createdAt', '2026-11-19T00:00:00.000Z'],
  ['fRelationId', '20202020-a000-4485-94de-70c2a98daef2'], ['fMorphRelationCompanyId', '20202020-a000-4485-94de-70c2a98daef2'], ['fRawJson', 'a'], ['fFiles', 'a'], ['position', '3'],
  ['fEmails.primaryEmail', 'a@b.c'], ['fPhones.primaryPhoneNumber', '1'], ['fLinks.primaryLinkUrl', 'a'], ['fCurrency.amountMicros', '1000000'], ['fCurrency.currencyCode', 'USD'],
  ['fAddress.addressCity', 'a'], ['fAddress.addressLat', '1.5'], ['fFullName.firstName', 'a'], ['fActor.source', 'MANUAL'], ['fActor.name', 'eck'], ['fRichText.markdown', 'a'], ['searchVector', 'a'],
  ['fEmails.additionalEmails', 'a'], ['id', '0031a6a9-739d-4eee-ae3d-c18bc070a9e3'],
];

const METADATA = ['objects', 'fields', 'views', 'viewFields', 'viewFilters', 'viewFilterGroups', 'viewGroups', 'viewSorts', 'pageLayouts', 'pageLayoutTabs', 'pageLayoutWidgets', 'webhooks', 'apiKeys'];

export const buildCases = ({ definitions, ids }) => {
  const cases = [];
  const seen = new Set();
  const add = (id, group, path, more = {}) => {
    if (seen.has(id)) throw new Error(`the case ${id} twice`);
    seen.add(id);
    cases.push({ id, group, method: 'GET', path: `/rest${path}`, callers: KEY, ...more });
  };
  const missing = '20202020-0000-4000-8000-0000000000ff';

  // every object: a list, one record, the same with its relations, a grouping, the duplicates
  for (const o of definitions.objects) {
    const p = o.namePlural;
    const [first, second] = ids.records[p] ?? [];
    add(`list.${p}`, 'list', `/${p}?limit=2`, { callers: EVERYBODY });
    add(`list-id.${p}`, 'list-fields', `/${p}?limit=5&fields=id,createdAt&order_by=${enc('createdAt[DescNullsLast]')}`, { callers: EVERYBODY });
    add(`one.${p}`, 'one', `/${p}/${first ?? missing}`, { callers: EVERYBODY });
    add(`one-missing.${p}`, 'one', `/${p}/${missing}`, { callers: ['key', 'guest', 'demo'] });
    add(`one-depth1.${p}`, 'one-depth1', `/${p}/${second ?? first ?? missing}?depth=1`, { callers: ['key', 'demo'] });
    add(`list-depth1.${p}`, 'list-depth1', `/${p}?limit=1&depth=1`, { callers: ['key', 'guest'] });
    for (const f of definitions.fields.filter((x) => x.objectMetadataId === o.id && ['RELATION', 'MORPH_RELATION'].includes(x.type) && x.settings?.relationType === 'MANY_TO_ONE').slice(0, 3)) add(`to-one.${p}.${f.name}`, 'to-one', `/${p}?limit=3&depth=1&fields=id,${f.name}`, { callers: ['key', 'demo'] });
    add(`group.${p}`, 'group-by', `/${p}/groupBy?${q({ group_by: '[{"createdAt":{"granularity":"DAY"}}]', limit: '3' })}`, { callers: EVERYBODY });
    if (first) add(`duplicates.${p}`, 'duplicates', `/${p}/duplicates`, { method: 'POST', body: { ids: [first] }, callers: ['key', 'guest'] });
  }

  // the filter operators, on every kind of column
  for (const [column, value] of PROBE) {
    for (const c of COMPARATORS) {
      const v = c === 'in' || c === 'containsAny' ? `[${value}]` : c === 'is' ? 'NOT_NULL' : c === 'like' || c === 'ilike' ? `%${value}%` : value;
      add(`filter.${column}.${c}`, 'filter-operators', `/eckProbes?${q({ limit: 3, fields: 'id', filter: `${column}[${c}]:${v}` })}`);
    }
    add(`filter.${column}.is-null`, 'filter-operators', `/eckProbes?${q({ limit: 3, fields: 'id', filter: `${column}[is]:NULL` })}`);
    add(`filter.${column}.empty`, 'filter-operators', `/eckProbes?${q({ limit: 3, fields: 'id', filter: `${column}[eq]:""` })}`);
    add(`filter.${column}.quoted`, 'filter-operators', `/eckProbes?${q({ limit: 3, fields: 'id', filter: `${column}[eq]:"${value}"` })}`);
  }

  // the filter's grammar
  const c1 = (id, filter, more = {}) => add(`grammar.${id}`, 'filter-grammar', `/companies?${q({ limit: 3, fields: 'name', filter, ...more })}`);
  c1('and', 'and(name[ilike]:"%a%",employees[is]:NULL)');
  c1('or', 'or(name[eq]:"Odessa",name[eq]:"WebPT")');
  c1('not', 'not(name[ilike]:"%a%")');
  c1('not-two', 'not(name[ilike]:"%a%",name[ilike]:"%b%")');
  c1('nested', 'and(or(name[eq]:"Odessa",name[eq]:"WebPT"),not(name[eq]:"WebPT"))');
  c1('nested-deep', 'or(and(name[ilike]:"%a%",name[ilike]:"%b%"),and(name[ilike]:"%c%",not(or(name[ilike]:"%d%",name[ilike]:"%e%"))))');
  c1('implicit-and', 'name[ilike]:"%a%",name[ilike]:"%b%"');
  c1('siblings', 'or(name[eq]:"Odessa"),not(name[eq]:"WebPT")');
  c1('comma-in-quotes', 'name[eq]:"a,b"');
  c1('paren-in-quotes', 'name[eq]:"a(b"');
  c1('in-quoted', 'name[in]:["Odessa","WebPT"]');
  c1('in-bare', 'name[in]:[Odessa,WebPT]');
  c1('in-single-quotes', "name[in]:['Odessa','WebPT']");
  c1('in-empty', 'name[in]:[]');
  c1('in-no-brackets', 'name[in]:Odessa');
  c1('single-quotes', "name[eq]:'Odessa'");
  c1('bare', 'name[eq]:Odessa');
  c1('colon-in-value', 'name[eq]:a:b');
  c1('open-missing', 'name[eq]:"a")');
  c1('close-missing', 'and(name[eq]:"a"');
  c1('close-missing-2', 'and(or(name[eq]:"a"');
  c1('no-comparator', 'name:a');
  c1('no-value', 'name[eq]:');
  c1('bad-comparator', 'name[equals]:a');
  c1('bad-comparator-proto', 'name[toString]:a');
  c1('unknown-field', 'nope[eq]:a');
  c1('unknown-part', 'domainName.nope[eq]:a');
  c1('composite-whole', 'domainName[eq]:a');
  c1('composite-is', 'domainName[is]:NULL');
  c1('part', 'domainName.primaryLinkUrl[ilike]:"%.com%"');
  c1('part-of-text', 'name.nope[eq]:a');
  c1('empty', '');
  c1('only-and', 'and()');
  c1('spaces', ' name[eq]:"Odessa"');
  c1('is-lower', 'name[is]:null');
  c1('is-bad', 'name[is]:MAYBE');
  c1('is-quoted', 'name[is]:"NULL"');
  c1('bad-uuid', 'id[eq]:abc');
  c1('bad-uuid-in', 'id[in]:[abc]');
  c1('bad-date', 'createdAt[gte]:abc');
  c1('date-only', 'createdAt[gte]:2026-11-01');
  c1('date-offset', 'createdAt[gte]:"2026-11-01T00:00:00+02:00"');
  c1('number-text', 'employees[gt]:"10"');
  c1('number-bad', 'employees[gt]:ten');
  c1('number-exp', 'employees[gt]:1e1');
  c1('boolean-upper', 'visaSponsorship[eq]:TRUE');
  c1('boolean', 'visaSponsorship[eq]:true');
  c1('select-many', 'workPolicy[containsAny]:[ON_SITE,HYBRID]');
  c1('select-bad', 'workPolicy[containsAny]:[NOPE]');
  c1('relation-id', 'accountOwnerId[eq]:20202020-1553-45c6-a028-5a9064cce07f');
  c1('relation-id-null', 'accountOwnerId[is]:NULL');
  c1('relation-field', 'accountOwner.locale[eq]:en');
  c1('relation-bare', 'accountOwner[is]:NULL');
  c1('relation-eq', 'accountOwner[eq]:20202020-1553-45c6-a028-5a9064cce07f');
  c1('relation-composite', 'accountOwner.name.firstName[eq]:Phil');
  c1('to-many', 'people.name.firstName[eq]:Phil');
  c1('deleted-null', 'deletedAt[is]:NULL');
  c1('deleted', 'deletedAt[is]:NOT_NULL');
  c1('deleted-or', 'or(deletedAt[is]:NOT_NULL,deletedAt[is]:NULL)');
  c1('unicode', 'name[ilike]:"%é%"');
  c1('percent', 'name[like]:"%"');
  c1('starts', 'name[startsWith]:"We"');
  c1('ends', 'name[endsWith]:"PT"');
  c1('currency', 'annualRevenue.amountMicros[gte]:1000000');
  c1('repeated', 'name[ilike]:"%a%"', {});
  add('grammar.repeated-parameter', 'filter-grammar', '/companies?limit=1&fields=name&filter=name%5Beq%5D%3Aa&filter=name%5Beq%5D%3Ab');
  add('grammar.deleted-probes', 'filter-grammar', `/eckProbes?${q({ limit: 5, fields: 'id,deletedAt', filter: 'deletedAt[is]:NOT_NULL' })}`);
  add('grammar.deleted-probe-one', 'one', `/eckProbes/${ids.deletedProbe ?? missing}`);

  // the ordering
  for (const [column] of PROBE) for (const d of ['AscNullsFirst', 'DescNullsLast']) add(`order.${column}.${d}`, 'order-by', `/eckProbes?${q({ limit: 4, fields: 'id', order_by: `${column}[${d}]` })}`);
  const ord = (id, order_by, more = {}) => add(`order.${id}`, 'order-by', `/companies?${q({ limit: 3, fields: 'name', order_by, ...more })}`);
  ord('plain', 'name');
  ord('asc-last', 'employees[AscNullsLast]');
  ord('desc-first', 'employees[DescNullsFirst]');
  ord('two', 'address.addressCity[DescNullsLast],name');
  ord('three', 'employees[DescNullsLast],address.addressState,name[DescNullsFirst]');
  ord('id-desc', 'id[DescNullsLast]');
  ord('id-first', 'id[DescNullsLast],name');
  ord('part', 'domainName.primaryLinkUrl');
  ord('relation', 'accountOwner.locale[DescNullsLast],name');
  ord('relation-composite', 'accountOwner.name.firstName,name');
  ord('relation-id', 'accountOwnerId,name');
  ord('bad-direction', 'name[Up]');
  ord('lower-direction', 'name[asc]');
  ord('unknown', 'nope');
  ord('composite', 'domainName');
  ord('unknown-part', 'domainName.nope');
  ord('to-many', 'people.position');
  ord('empty', '');
  ord('trailing-comma', 'name,');
  ord('spaces', 'name, position');
  ord('same-twice', 'name,name[DescNullsLast]');
  ord('position-desc', 'position[DescNullsLast]');
  add('order.repeated-parameter', 'order-by', '/companies?limit=2&fields=name&order_by=name&order_by=position');

  // the size of a page, the depth, the fields
  const lim = (id, params) => add(`limit.${id}`, 'limit', `/companies?${params}`);
  lim('none', 'fields=id'); lim('0', 'limit=0&fields=id'); lim('0-default', 'limit=0'); lim('1', 'limit=1&fields=id'); lim('60', 'limit=60&fields=id'); lim('200', 'limit=200&fields=id'); lim('201', 'limit=201&fields=id');
  lim('negative', 'limit=-1'); lim('fraction', 'limit=2.5'); lim('text', 'limit=abc'); lim('empty', 'limit=&fields=id&order_by=name'); lim('hex', 'limit=0x2&fields=id'); lim('exp', 'limit=2e0&fields=id'); lim('spaces', 'limit=%202%20&fields=id');
  lim('twice', 'limit=1&limit=2'); lim('brackets', 'limit%5B%5D=1&fields=id'); lim('infinity', 'limit=Infinity'); lim('plus', 'limit=+2&fields=id'); lim('minus-zero', 'limit=-0&fields=id');
  const dep = (id, params, more) => add(`depth.${id}`, 'depth', `/companies?${params}`, more);
  dep('0', 'limit=1&depth=0'); dep('1', 'limit=1&depth=1'); dep('2', 'limit=1&depth=2'); dep('3', 'limit=1&depth=3'); dep('negative', 'limit=1&depth=-1'); dep('text', 'limit=1&depth=abc'); dep('empty', 'limit=1&depth=&fields=id');
  dep('fraction', 'limit=1&depth=0.5'); dep('one-point-zero', 'limit=1&depth=1.0&fields=name'); dep('no-children', 'limit=1&depth=1&fields=name,accountOwner,noteTargets', {}); dep('people-one', 'limit=1&depth=1&fields=id,people');
  const fld = (id, fields, more = '', extra = {}) => add(`fields.${id}`, 'fields', `/companies?limit=2${more}&fields=${enc(fields)}`, extra);
  fld('name', 'name'); fld('two', 'name,position'); fld('spaces', ' name , position '); fld('twice', 'name,name'); fld('empty', ''); fld('commas', ',,'); fld('unknown', 'name,nope,zzz'); fld('join-column', 'accountOwnerId');
  fld('to-one', 'accountOwner'); fld('to-one-depth1', 'accountOwner', '&depth=1'); fld('to-many', 'name,people'); fld('to-many-and-unknown', 'people,nope'); fld('search-vector', 'searchVector'); fld('composite', 'domainName,address'); fld('part', 'domainName.primaryLinkUrl');
  fld('restricted', 'id,name,linkedinLink', '', { callers: EVERYBODY }); fld('timeline', 'timelineActivities', '&depth=1');
  add('fields.repeated-parameter', 'fields', '/companies?limit=1&fields=name&fields=position');
  add('fields.brackets', 'fields', '/companies?limit=1&fields%5B%5D=name');
  add('fields.one', 'fields', `/companies/${ids.records.companies?.[0]}?fields=name`, { callers: EVERYBODY });
  add('fields.one-unknown', 'fields', `/companies/${ids.records.companies?.[0]}?fields=nope`);
  add('fields.filter-restricted', 'fields', `/companies?limit=1&fields=id&filter=${enc('linkedinLink.primaryLinkUrl[ilike]:"%a%"')}`, { callers: EVERYBODY });
  add('fields.order-restricted', 'fields', `/companies?limit=1&fields=id&order_by=${enc('linkedinLink.primaryLinkUrl')}`, { callers: EVERYBODY });

  // the errors, one after another: which is told first
  add('order-of-errors.limit-depth', 'errors', '/companies?limit=x&depth=9');
  add('order-of-errors.limit-order', 'errors', '/companies?limit=x&order_by=a%5BUp%5D');
  add('order-of-errors.order-filter', 'errors', '/companies?order_by=a%5BUp%5D&filter=x');
  add('order-of-errors.filter-fields', 'errors', '/companies?filter=x&fields=');
  add('order-of-errors.fields-object', 'errors', '/nothing?fields=');
  add('order-of-errors.object-unknown-field', 'errors', '/nothing?fields=nope');
  add('order-of-errors.fields-filter-field', 'errors', '/companies?fields=nope&filter=nope%5Beq%5D%3Aa');
  add('order-of-errors.filter-order-field', 'errors', '/companies?limit=1&filter=nope%5Beq%5D%3Aa&order_by=nada');
  add('order-of-errors.denied-filter-field', 'errors', '/rockets?limit=1&filter=nope%5Beq%5D%3Aa', { callers: ['key', 'demo'] });
  add('order-of-errors.denied-fields', 'errors', '/rockets?limit=1&fields=nope', { callers: ['key', 'demo'] });
  add('order-of-errors.denied-order-field', 'errors', '/rockets?limit=1&order_by=nope', { callers: ['key', 'demo'] });

  // the cursors
  const cur = (o) => Buffer.from(JSON.stringify(o)).toString('base64url');
  const companies = ids.records.companies ?? [];
  const cs = (id, params) => add(`cursor.${id}`, 'cursor', `/companies?fields=name&limit=2&${params}`);
  cs('after', q({ starting_after: cur({ id: companies[0] }) })); cs('before', q({ ending_before: cur({ id: companies[1] }) })); cs('after-ordered', q({ starting_after: cur({ name: 'Odessa', id: companies[1] }), order_by: 'name' }));
  cs('both', q({ starting_after: cur({ id: companies[0] }), ending_before: cur({ id: companies[0] }) })); cs('bad', 'starting_after=abc'); cs('bad-before', 'ending_before=abc'); cs('empty', 'starting_after='); cs('empty-before', 'ending_before=');

  // views
  for (const [i, v] of (ids.views ?? []).entries()) add(`view.${i}`, 'view-id', `/${v.plural}?limit=3&fields=id&view_id=${v.id}`);
  add('view.unknown', 'view-id', `/companies?limit=1&view_id=${missing}`); add('view.not-uuid', 'view-id', '/companies?limit=1&view_id=x');
  add('view.empty', 'view-id', '/companies?limit=1&view_id=');

  // the groupings
  const grp = (id, params, p = 'companies', more = {}) => add(`groupby.${id}`, 'group-by', `/${p}/groupBy?${q(params)}`, more);
  const name = '[{"name":true}]';
  grp('none', {}); grp('bad-json', { group_by: '[' }); grp('empty', { group_by: '[]' }); grp('object', { group_by: '{"name":true}' }); grp('unknown', { group_by: '[{"nope":true}]' }); grp('id', { group_by: '[{"id":true}]' });
  grp('plain', { group_by: name, limit: 3 }); grp('ordered', { group_by: name, limit: 3, order_by: '[{"name":"AscNullsFirst"}]' }); grp('ordered-desc', { group_by: name, limit: 3, order_by: '[{"name":"DescNullsLast"}]' });
  grp('city', { group_by: '[{"address":{"addressCity":true}}]', order_by: '[{"address":{"addressCity":"AscNullsFirst"}}]', limit: 5 });
  grp('count', { group_by: '[{"address":{"addressCity":true}}]', aggregate: '["totalCount"]', order_by: '[{"aggregate":{"totalCount":"DescNullsLast"}},{"address":{"addressCity":"AscNullsFirst"}}]', limit: 5 });
  grp('two', { group_by: '[{"address":{"addressState":true}},{"visaSponsorship":true}]', aggregate: '["countNotEmptyId"]', order_by: '[{"address":{"addressState":"AscNullsFirst"}}]', limit: 5 });
  grp('aggregates', { group_by: '[{"visaSponsorship":true}]', aggregate: '["totalCount","countUniqueValuesName","minEmployees","maxEmployees","avgEmployees","sumEmployees","percentageEmptyName","countEmptyName"]' });
  grp('aggregate-unknown', { group_by: name, aggregate: '["nope"]', limit: 1 }); grp('aggregate-bad', { group_by: name, aggregate: 'nope' }); grp('aggregate-not-text', { group_by: name, aggregate: '[1]' });
  grp('filter', { group_by: name, filter: 'name[ilike]:"%web%"', order_by: '[{"name":"AscNullsFirst"}]', aggregate: '["totalCount"]' }); grp('filter-bad', { group_by: name, filter: 'nope[eq]:1' });
  grp('order-bad', { group_by: name, order_by: 'name' }); grp('order-unknown', { group_by: name, order_by: '[{"nope":"AscNullsFirst"}]' });
  grp('limit-0', { group_by: name, limit: 0 }); grp('limit-many', { group_by: name, limit: 500, order_by: '[{"name":"AscNullsFirst"}]' }); grp('limit-bad', { group_by: name, limit: 'x' }); grp('limit-none', { group_by: name, order_by: '[{"name":"AscNullsFirst"}]' });
  grp('relation', { group_by: '[{"accountOwner":{"name":{"firstName":true}}}]', order_by: '[{"accountOwner":{"name":{"firstName":"AscNullsFirst"}}}]' }); grp('relation-id', { group_by: '[{"accountOwnerId":true}]', limit: 5 });
  grp('month', { group_by: '[{"createdAt":{"granularity":"MONTH"}}]', aggregate: '["totalCount"]' }); grp('day-zone', { group_by: '[{"createdAt":{"granularity":"DAY","timeZone":"Europe/Paris"}}]', aggregate: '["totalCount"]' });
  grp('sample', { group_by: name, limit: 1, include_records_sample: 'true', order_by: '[{"name":"AscNullsFirst"}]' }); grp('sample-off', { group_by: name, limit: 1, include_records_sample: 'false', order_by: '[{"name":"AscNullsFirst"}]' });
  grp('sample-restricted', { group_by: name, limit: 1, include_records_sample: 'true', order_by: '[{"name":"AscNullsFirst"}]' }, 'companies', { callers: ['demo', 'guest'] });
  grp('stage', { group_by: '[{"stage":true}]', aggregate: '["totalCount","sumAmountAmountMicros"]', order_by: '[{"stage":"AscNullsFirst"}]' }, 'opportunities', { callers: EVERYBODY });
  grp('restricted', { group_by: '[{"linkedinLink":{"primaryLinkUrl":true}}]', limit: 1 }, 'companies', { callers: EVERYBODY });

  // the duplicates route (it reads; nothing is written)
  const dup = (id, p, body) => add(`dup.${id}`, 'duplicates', `/${p}/duplicates`, { method: 'POST', body });
  dup('data', 'companies', { data: [{ name: 'Odessa' }] }); dup('link', 'companies', { data: [{ domainName: { primaryLinkUrl: 'odessainc.com' } }] }); dup('two-ids', 'companies', { ids: companies.slice(0, 2) });
  dup('both', 'companies', { ids: companies.slice(0, 1), data: [{ name: 'Odessa' }] }); dup('neither', 'companies', {}); dup('empty', 'companies', { ids: [] }); dup('missing', 'companies', { ids: [missing] }); dup('bad-id', 'companies', { ids: ['x'] }); dup('unknown', 'nothing', { ids: [missing] });

  // the paths
  const pth = (id, path, more) => add(`path.${id}`, 'path', path, more);
  pth('root', ''); pth('root-slash', '/'); pth('singular', '/company'); pth('unknown', '/nothing'); pth('case', '/Companies?limit=1'); pth('three', '/companies/a/b'); pth('bad-id', '/companies/abc'); pth('bad-id-unknown-object', '/nothing/abc');
  pth('id-unknown-object', `/nothing/${missing}`); pth('id-upper', `/companies/${(companies[0] ?? missing).toUpperCase()}?fields=name`); pth('batch', '/batch/companies?limit=1&fields=id'); pth('batch-alone', '/batch'); pth('get-duplicates', '/companies/duplicates?limit=1&fields=id');
  pth('get-merge', '/companies/merge?limit=1&fields=id'); pth('get-restore', '/companies/restore'); pth('trailing-slash', '/companies/?limit=1&fields=id'); pth('double-slash', '//companies?limit=1&fields=id'); pth('groupby-slash', '/companies/groupBy/?group_by=x');
  pth('core-prefix', '/core/companies?limit=1'); pth('unknown-group', '/nothing/groupBy?group_by=x'); pth('encoded', '/comp%61nies?limit=1&fields=id'); pth('nil-id', '/companies/00000000-0000-0000-0000-000000000000'); pth('v1-id', '/companies/11111111-1111-1111-1111-111111111111');
  pth('unknown-parameter', '/companies?limit=1&fields=id&nope=1'); pth('unicode', '/comp%C3%A9'); pth('restore-three', `/companies/${missing}/restore`);

  // no credential, a bad one, and what else the router has
  for (const [id, p] of [['list', '/companies?limit=1'], ['unknown', '/nothing'], ['one', `/companies/${missing}`], ['bad-id', '/companies/abc'], ['group', '/companies/groupBy'], ['metadata', '/metadata/objects?limit=1'], ['views', '/metadata/views?limit=1'], ['metadata-unknown', '/metadata/nope'], ['root', ''], ['webhooks', '/webhooks'], ['api-keys', '/apiKeys']]) add(`credential.${id}`, 'credential', p, { callers: ['none', 'bad'] });
  add('credential.open-api-core', 'open-api', '/open-api/core', { callers: ['none', 'bad', 'key', 'guest'], digestOnly: true });
  add('credential.open-api-metadata', 'open-api', '/open-api/metadata', { callers: ['none', 'bad', 'key', 'guest'], digestOnly: true });
  add('other.open-api', 'open-api', '/open-api'); add('other.open-api-unknown', 'open-api', '/open-api/nope');

  // the metadata routes
  for (const m of METADATA) {
    const one = ids.metadata?.[m]?.[0];
    const mm = (id, path, callers = KEY) => add(`metadata.${m}.${id}`, `metadata.${m}`, `/metadata/${m}${path}`, { callers });
    mm('list', '?limit=2', EVERYBODY);
    mm('list-3', '?limit=3');
    mm('one-missing', `/${missing}`);
    mm('bad-id', '/abc');
    mm('limit-0', '?limit=0'); mm('limit-bad', '?limit=2.5'); mm('limit-text', '?limit=x');
    mm('after-bad', '?starting_after=abc'); mm('after-missing', `?limit=1&starting_after=${missing}`); mm('both', `?starting_after=${missing}&ending_before=${missing}`);
    if (one) { mm('one', `/${one}`, EVERYBODY); mm('after', `?limit=1&starting_after=${one}`); mm('before', `?limit=1&ending_before=${ids.metadata[m][2] ?? one}`); }
  }
  add('metadata.root', 'metadata', '/metadata'); add('metadata.unknown', 'metadata', '/metadata/nope'); add('metadata.unknown-id', 'metadata', `/metadata/${missing}`); add('metadata.three', 'metadata', '/metadata/nope/nope');
  for (const [m, param, value] of [['views', 'objectMetadataId', ids.companyObject], ['pageLayouts', 'objectMetadataId', ids.companyObject], ['pageLayouts', 'pageLayoutType', 'RECORD_PAGE'], ['viewFields', 'viewId', ids.metadata?.views?.[0]], ['viewFilters', 'viewId', ids.metadata?.views?.[0]], ['viewFilterGroups', 'viewId', ids.metadata?.views?.[0]], ['viewGroups', 'viewId', ids.metadata?.views?.[0]], ['viewSorts', 'viewId', ids.metadata?.views?.[0]], ['pageLayoutTabs', 'pageLayoutId', ids.metadata?.pageLayouts?.[0]], ['pageLayoutWidgets', 'pageLayoutTabId', ids.metadata?.pageLayoutTabs?.[0]]]) if (value) add(`metadata.${m}.by-${param}`, `metadata.${m}`, `/metadata/${m}?limit=3&${param}=${value}`);
  add('metadata.pageLayoutTabs.no-parent', 'metadata.pageLayoutTabs', '/metadata/pageLayoutTabs'); add('metadata.pageLayoutWidgets.no-parent', 'metadata.pageLayoutWidgets', '/metadata/pageLayoutWidgets');

  // the other controllers under /rest
  add('other.webhooks', 'other', '/webhooks', { callers: EVERYBODY }); add('other.api-keys', 'other', '/apiKeys', { callers: EVERYBODY }); add('other.webhook-missing', 'other', `/webhooks/${missing}`); add('other.api-key-missing', 'other', `/apiKeys/${missing}`);
  add('other.front-component-missing', 'other', `/front-components/${missing}`); add('other.sdk-client-metadata-bad', 'other', '/sdk-client/metadata/nope'); add('other.sdk-client-bad', 'other', '/sdk-client/nope/nope'); add('other.ai-draft', 'other', `/ai-front-components/drafts/${missing}`);
  add('other.shared-dependencies', 'other', `/front-component-shared-dependencies/${missing}`); add('other.dashboards', 'other', '/dashboards?limit=1&fields=title');
  return cases;
};
