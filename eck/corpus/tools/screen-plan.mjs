// What `screen-walk.mjs` visits (WP-089): every route of `contract/<release>/frontend/routes.json` with a value for each of its parameters,
// taken from the recorded state of the reference's workspace (`contract/<release>/non-record-state/`), so that both servers are asked for
// the same things. A route is visited or left out with a reason; one that is neither stops the walk.
import fs from 'node:fs';
import path from 'node:path';
import { CONTRACT_DIR } from './lib.mjs';

const json = (file) => JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, file), 'utf8'));
const state = (name) => { const v = Object.values(json(`non-record-state/${name}.session.json`).data ?? {})[0]; return Array.isArray(v) ? v : v?.edges ? v.edges.map((e) => e.node) : v; };
const NOWHERE = '00000000-0000-4000-8000-000000000089'; // no server holds it: a link to something that is gone

/** The values of a parameter: [{ value, says }]. More than one where the page differs by what it is given. */
const parameters = () => {
  const applications = state('findManyApplications'); const of = (name) => applications.find((a) => a.name === name);
  const custom = of('Custom'), standard = of('Standard'), warehouse = of('Warehouse');
  const role = (label) => state('getRoles').find((r) => r.label === label);
  const layouts = state('getPageLayouts'); const views = state('getViews'); const objects = state('minimalMetadata').objectMetadataItems;
  const company = objects.find((o) => o.nameSingular === 'company');
  const one = (value, says) => [{ value, says }];
  const nothing = (what) => one(NOWHERE, `${what} gone`); // the link still leads there
  return {
    applicationId: [custom, standard, warehouse].map((a) => ({ value: a.id, says: a.name })),
    connectedAccountId: nothing('connected account'), messageChannelId: nothing('e-mail group'), usageLimitId: nothing('limit'),
    publicDomainId: nothing('public domain'), mcpServerId: nothing('MCP server'), webhookId: nothing('webhook'), logicFunctionId: nothing('logic function'),
    validationRuleId: nothing('validation rule'), coreWorkflowId: nothing('workflow'), threadId: nothing('conversation'), draftId: nothing('draft'),
    unsubscribeTopicId: one(state('unsubscribeTopics')[0].id, state('unsubscribeTopics')[0].name),
    skillId: one(state('skills')[0].id, state('skills')[0].label), toolIdentifier: one('http_request', 'HTTP Request'),
    agentId: one(state('findManyAgents')[0].id, state('findManyAgents')[0].label),
    apiKeyId: one(state('apiKeys')[0].id, state('apiKeys')[0].name),
    roleId: [role('Admin'), role('Object-restricted')].map((r) => ({ value: r.id, says: r.label })), objectMetadataId: one(company.id, 'company'),
    objectNamePlural: ['companies', 'pets'].map((value) => ({ value, says: value })), fieldName: one('name', 'name'), schema: ['core', 'metadata'].map((value) => ({ value, says: value })),
    workspaceMemberId: one('20202020-0687-4c41-b707-ed1bfca972a7', 'Tim'), userWorkspaceId: nothing('member'), userId: nothing('user'),
    workspaceId: one(state('currentWorkspace.part-scalars').id, 'the workspace'),
    contentType: ['objects', 'views'].map((value) => ({ value, says: value })), availableApplicationId: one(state('findManyMarketplaceApps')[0].id, state('findManyMarketplaceApps')[0].name),
    applicationRegistrationId: one(state('findManyApplicationRegistrations').find((r) => r.name === 'Warehouse').id, 'Warehouse'),
    frontComponentId: one(state('frontComponents')[0].id, state('frontComponents')[0].name),
    commandMenuItemId: one(state('commandMenuItems').find((c) => c.applicationId === custom.id)?.id ?? state('commandMenuItems')[0].id, 'a command'),
    timelineActivityTypeId: one(state('timelineActivityTypes')[0].id, state('timelineActivityTypes')[0].name),
    viewUniversalIdentifier: one(views.find((v) => v.key === 'INDEX' && v.applicationId === standard.id).universalIdentifier, 'a view'),
    pageLayoutUniversalIdentifier: one(layouts.find((l) => l.type === 'RECORD_PAGE' && l.applicationId === standard.id).universalIdentifier, 'a page layout'),
    pageLayoutId: layouts.filter((l) => l.type === 'STANDALONE_PAGE').map((l) => ({ value: l.id, says: l.name })),
    indicatorId: ['database', 'app'].map((value) => ({ value, says: value })), queueName: one('messaging-queue', 'messaging-queue'), variableName: one('SERVER_URL', 'SERVER_URL'), providerName: one('openai', 'openai'),
    connectionProviderName: one('none', 'no such provider'), twoFactorAuthenticationStrategy: one('TOTP', 'TOTP'),
    passwordResetToken: one('no-such-token', 'made up'), workspaceInviteHash: one('no-such-invitation', 'made up'),
  };
};
// which of the applications belongs with a part of one
const BELONGS = { frontComponentId: 'Custom', commandMenuItemId: 'Custom', timelineActivityTypeId: 'Standard', viewUniversalIdentifier: 'Standard', pageLayoutUniversalIdentifier: 'Standard', publicDomainId: 'Custom', logicFunctionId: 'Custom', connectedAccountId: 'Custom', connectionProviderName: 'Custom' };
const NOT_VISITED = {};
// asked before anybody is signed in; the other pages without the layout send a signed-in caller away, which is what is looked at
const SIGNED_OUT = new Set(['SignInUp', 'Invite', 'ResetPassword', 'VerifyEmail', 'Verify', 'Authorize']);

/** `records`: { objectNameSingular: [{ id, says }] }, read from the reference by the walk; without them no record page is planned. */
export const buildPlan = (records = {}) => {
  const { release, routes } = json('frontend/routes.json'); const values = parameters();
  const objects = state('minimalMetadata').objectMetadataItems.filter((o) => o.isActive !== false);
  const views = state('getViews');
  const visits = [], skipped = [];
  const visit = (v) => { if (visits.some((x) => x.id === v.id)) throw new Error(`${v.id} is planned twice`); visits.push(v); };
  const slug = (t) => t.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 70);
  for (const r of routes) {
    if (NOT_VISITED[r.name]) { skipped.push({ route: r.path, reason: NOT_VISITED[r.name] }); continue; }
    if (r.name === 'RecordIndexPage') {
      for (const o of objects) visit({ id: `table-${slug(o.namePlural)}`, group: 'tables', route: r.path, path: `/objects/${o.namePlural}`, says: o.namePlural, system: !!o.isSystem });
      for (const v of views.filter((x) => x.type === 'KANBAN')) { const o = objects.find((x) => x.id === v.objectMetadataId); visit({ id: `view-${slug(o.namePlural)}-${slug(v.name)}`, group: 'tables', route: r.path, path: `/objects/${o.namePlural}?viewId=${v.id}`, says: `${o.namePlural}, ${v.name} (board)` }); }
      continue;
    }
    if (r.name === 'RecordShowPage') {
      for (const o of objects) {
        if (!records[o.nameSingular]?.length) { skipped.push({ route: `${r.path} (${o.nameSingular})`, reason: 'the reference shows no record of it to its administrator' }); continue; }
        records[o.nameSingular].forEach(({ id, says }, i) => visit({ id: `record-${slug(o.nameSingular)}${i ? `-${i + 1}` : ''}`, group: 'records', route: r.path, path: `/object/${o.nameSingular}/${id}`, says: says ?? o.nameSingular, system: !!o.isSystem }));
      }
      continue;
    }
    const optional = /\/:(\w+)\?$/.exec(r.path);
    const paths = optional ? [r.path.replace(/\/:\w+\?$/, ''), r.path.replace('?', '')] : [r.path.replace(/\/\*$/, '')];
    for (const p of paths) {
      const names = [...p.matchAll(/:(\w+)/g)].map((m) => m[1]);
      let list = [{ path: p, says: [] }];
      for (const n of names) {
        if (!values[n]) throw new Error(`no value for :${n} of ${r.path}`);
        const belongs = n === 'applicationId' && names.map((x) => BELONGS[x]).find(Boolean);
        const use = belongs ? values[n].filter((v) => v.says === belongs) : values[n];
        list = list.flatMap((x) => use.map((v) => ({ path: x.path.replace(`:${n}`, encodeURIComponent(v.value)), says: [...x.says, v.says] })));
      }
      for (const x of list) {
        const group = r.part === 'outside' ? (SIGNED_OUT.has(r.name) ? 'signed-out' : 'outside') : r.redirect ? 'redirects' : r.part === 'settings' ? (r.admin ? 'admin' : 'settings') : 'pages';
        visit({ id: `${group}-${slug(r.name.replace(/([a-z])([A-Z])/g, '$1-$2'))}${optional && names.length ? '-one' : ''}${list.length > 1 ? `-${slug(x.says.join(' '))}` : ''}`, group, route: r.path, path: r.path === '*' ? '/no-such-page' : x.path, says: [r.name, ...x.says].join(', ') });
      }
    }
  }
  const GESTURES = [
    ['command-menu', 'Ctrl+K over the table of companies: the command menu'],
    ['search', '"/" and a word: the search in the side panel'],
    ['side-panel-record', 'the first person of the table, opened in the side panel'],
    ['ask-ai', '"@": the assistant in the side panel'],
    ['view-picker', 'the list of views of the table'], ['filter', 'the filter menu'], ['sort', 'the sort menu'], ['options', 'the options menu'],
    ['workspace-menu', "the menu behind the workspace's name"],
  ];
  for (const [id, says] of GESTURES) visit({ id: `gesture-${id}`, group: 'gestures', gesture: id, path: '/objects/people', route: 'a gesture', says });
  return { release, visits, skipped };
};
// in the round: every kind of table and of record page that is shown by other code or refused for another reason
const OF_THE_ROUND = {
  '/objects/:objectNamePlural': ['table-companies', 'table-rockets', 'table-eckprobes', 'table-attachments', 'table-calendarevents', 'table-workflowruns', 'view-opportunities-by-stage', 'view-tasks-by-status'],
  '/object/:objectNameSingular/:objectRecordId': ['record-company', 'record-company-2', 'record-person', 'record-person-2', 'record-opportunity', 'record-dashboard', 'record-note', 'record-task', 'record-messagelist', 'record-calendarevent', 'record-attachment', 'record-workflowrun', 'record-rocket', 'record-pet'],
  'a gesture': null,
};
/** The visits of the walk in the round: every route once, and all gestures. */
export const roundVisits = (visits) => {
  const ids = Object.values(OF_THE_ROUND).flat().filter(Boolean); const unknown = ids.filter((id) => !visits.some((v) => v.id === id)); if (unknown.length) throw new Error(`not in the plan: ${unknown}`);
  const first = new Set(); return visits.filter((v) => { if (v.route in OF_THE_ROUND) return !OF_THE_ROUND[v.route] || ids.includes(v.id); const is = !first.has(v.route); first.add(v.route); return is; });
};
/** The objects whose records the walk has to look up, for `buildPlan`. */
export const planObjects = () => state('minimalMetadata').objectMetadataItems.filter((o) => o.isActive !== false).map((o) => ({ singular: o.nameSingular, plural: o.namePlural }));
