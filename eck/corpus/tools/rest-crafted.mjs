// The crafted cases of the REST twin (WP-081): not recorded, asked of both sides when the twin runs. Deterministic: the values come from
// the definitions and from a fixed seed. Same shape as the cases of `rest-cases.mjs`.
import { q } from './rest-cases.mjs';

const ALL = ['key', 'admin', 'member', 'guest', 'demo', 'impersonate-only'];

export const craftedCases = ({ definitions, ids }) => {
  let seed = 81;
  const rnd = (n) => { seed = (Math.imul(seed, 1103515245) + 12345) >>> 0; return (seed >>> 8) % n; };
  const pick = (list) => list[rnd(list.length)];
  const cases = [];
  const add = (id, group, path, callers = ALL) => cases.push({ id: `crafted.${id}`, group: `crafted-${group}`, method: 'GET', path: `/rest${path}`, callers });

  // whole pages: every record of the objects people work with, with the default fields and the search vector
  for (const p of ['companies', 'people', 'opportunities', 'tasks', 'notes', 'eckProbes', 'pets', 'rockets', 'surveyResults', 'workspaceMembers', 'dashboards', 'petCareAgreements', 'employmentHistories', 'workflowRuns', 'devices']) {
    for (const order of ['id[AscNullsFirst]', 'id[DescNullsLast]', 'createdAt[DescNullsLast],id[AscNullsFirst]', 'position[AscNullsLast],id[AscNullsFirst]']) add(`page.${p}.${order}`, 'pages', `/${p}?${q({ limit: 200, order_by: order })}`, order.startsWith('id[Asc') ? ALL : ['key', 'demo']);
    add(`total.${p}`, 'pages', `/${p}?limit=0`);
    for (const id of ids.records[p] ?? []) add(`one.${p}.${id}`, 'one', `/${p}/${id}`);
  }

  // a filter of one to three conditions, an ordering, a limit and a few fields, on the plain columns of an object
  const columns = {
    companies: { text: ['name', 'domainName.primaryLinkUrl', 'address.addressCity', 'address.addressState', 'createdBy.name'], number: ['employees', 'position'], date: ['createdAt', 'updatedAt'], fields: ['name', 'address', 'employees', 'domainName', 'accountOwner', 'createdBy', 'position', 'visaSponsorship'] },
    people: { text: ['name.firstName', 'name.lastName', 'emails.primaryEmail', 'jobTitle', 'city'], number: ['position'], date: ['createdAt'], fields: ['name', 'emails', 'phones', 'jobTitle', 'company', 'position'] },
    opportunities: { text: ['name', 'amount.currencyCode'], number: ['amount.amountMicros', 'position'], date: ['closeDate', 'createdAt'], fields: ['name', 'amount', 'stage', 'closeDate', 'company', 'pointOfContact'] },
    tasks: { text: ['title', 'createdBy.name'], number: ['position'], date: ['dueAt', 'createdAt'], fields: ['title', 'status', 'dueAt', 'assignee', 'bodyV2'] },
  };
  const texts = ['a', 'e', 'co', 'San', 'Air', 'x', 'an', 'New', '.com', 'USD'];
  for (let i = 0; i < 240; i += 1) {
    const object = pick(Object.keys(columns));
    const c = columns[object];
    const known = (name) => definitions.fields.some((f) => f.name === name.split('.')[0] && f.objectMetadataId === definitions.objects.find((o) => o.namePlural === object).id);
    const condition = () => {
      const k = rnd(10);
      if (k < 5) { const column = pick(c.text.filter(known)); const t = pick(texts); return pick([`${column}[ilike]:"%${t}%"`, `${column}[like]:"${t}%"`, `${column}[startsWith]:${t}`, `${column}[neq]:"${t}"`, `${column}[eq]:${t}`, `${column}[in]:[${t},Austin,Odessa]`, `${column}[is]:NOT_NULL`]); }
      if (k < 7) return `${pick(c.number.filter(known))}[${pick(['gt', 'gte', 'lt', 'lte', 'neq'])}]:${rnd(600)}`;
      if (k < 9) return `${pick(c.date.filter(known))}[${pick(['gt', 'gte', 'lt', 'lte'])}]:"2026-${10 + rnd(3)}-${10 + rnd(18)}T00:00:00.000Z"`;
      return `${pick(c.date.filter(known))}[is]:${pick(['NULL', 'NOT_NULL'])}`;
    };
    const shape = rnd(4);
    const filter = shape === 0 ? condition() : shape === 1 ? `${condition()},${condition()}` : shape === 2 ? `or(${condition()},${condition()})` : `and(${condition()},or(${condition()},not(${condition()})))`;
    const order = `${pick([...c.text, ...c.number, ...c.date].filter(known))}[${pick(['AscNullsFirst', 'AscNullsLast', 'DescNullsFirst', 'DescNullsLast'])}],id[AscNullsFirst]`;
    const params = { filter, limit: 1 + rnd(30) };
    if (rnd(3) > 0) params.order_by = order;
    if (rnd(3) > 0) params.fields = [...new Set([pick(c.fields.filter(known)), pick(c.fields.filter(known))])].join(',');
    if (rnd(5) === 0 && params.fields) params.depth = 1;
    add(`mix.${i}`, 'mix', `/${object}?${q(params)}`, i % 3 === 0 ? ALL : ['key', 'demo']);
  }
  // groups: a dimension or two, counts and sums, always ordered by every dimension
  const dimensions = { companies: ['name', 'address.addressCity', 'address.addressState', 'accountOwnerId', 'createdBy.source'], people: ['jobTitle', 'companyId', 'name.lastName'], opportunities: ['stage', 'amount.currencyCode', 'companyId'], tasks: ['status', 'assigneeId'] };
  const nested = (path, value) => path.split('.').reduceRight((inner, part) => ({ [part]: inner }), value);
  for (let i = 0; i < 60; i += 1) {
    const object = pick(Object.keys(dimensions));
    const by = [...new Set([pick(dimensions[object]), pick(dimensions[object])])];
    const aggregate = [...new Set([pick(['totalCount', 'countNotEmptyId', 'countNotEmptyCreatedAt']), object === 'opportunities' ? pick(['sumAmountAmountMicros', 'avgAmountAmountMicros']) : 'totalCount'])];
    const params = { group_by: JSON.stringify(by.map((d) => nested(d, true))), aggregate: JSON.stringify(aggregate), order_by: JSON.stringify(by.map((d) => nested(d, pick(['AscNullsFirst', 'DescNullsLast'])))) };
    if (rnd(2) === 0) params.limit = 1 + rnd(20);
    if (rnd(3) === 0) params.filter = `createdAt[gte]:"2026-11-${10 + rnd(18)}T00:00:00.000Z"`;
    add(`group.${i}`, 'group-by', `/${object}/groupBy?${q(params)}`, i % 3 === 0 ? ALL : ['key', 'demo']);
  }
  // every field of every object as the one dimension, in the forms its type takes; no `limit`, so that the groups compare as a set
  const parts = { FULL_NAME: ['firstName', 'lastName'], CURRENCY: ['amountMicros', 'currencyCode'], LINKS: ['primaryLinkLabel', 'primaryLinkUrl', 'secondaryLinks'], EMAILS: ['primaryEmail', 'additionalEmails'], PHONES: ['primaryPhoneNumber', 'primaryPhoneCountryCode', 'primaryPhoneCallingCode', 'additionalPhones'], ADDRESS: ['addressStreet1', 'addressCity', 'addressState', 'addressCountry', 'addressPostcode', 'addressLat'], ACTOR: ['source', 'name', 'workspaceMemberId', 'context'], RICH_TEXT: ['markdown', 'blocknote'] };
  const plural = new Map(definitions.objects.map((o) => [o.id, o.namePlural]));
  for (const field of definitions.fields) {
    const object = plural.get(field.objectMetadataId);
    const relation = /RELATION/.test(field.type);
    const forms = [[field.name, true]];
    if (relation && field.settings?.relationType === 'MANY_TO_ONE') forms.push([`${field.name}Id`, true], [field.name, { id: true }]);
    if (/^DATE/.test(field.type)) forms.push([field.name, { granularity: 'MONTH_OF_THE_YEAR' }], [field.name, { granularity: 'MONTH', timeZone: 'UTC' }]);
    for (const part of parts[field.type] ?? []) forms.push([field.name, { [part]: true }]);
    for (const [name, definition] of forms) add(`dimension.${object}.${name}.${definition === true ? 'true' : Object.values(definition)[0] === true ? Object.keys(definition)[0] : definition.granularity}`, 'dimensions', `/${object}/groupBy?${q({ group_by: JSON.stringify([{ [name]: definition }]), aggregate: '["totalCount"]' })}`);
  }
  add('root.query', 'root', '/?x=1', [...ALL, 'none', 'bad']);
  for (const kind of ['views', 'viewFields', 'viewFilters', 'viewFilterGroups', 'viewGroups', 'viewSorts']) add(`metadata.${kind}`, 'metadata', `/metadata/${kind}?limit=200`);
  return cases;
};
