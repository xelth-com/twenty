// WP-077a: the cases of `identity-observe.mjs`, phase by phase, in the order they must run in: the last ones delete the workspaces.
import crypto from 'node:crypto';
import { Client, ORIGIN, secret, sql } from './identity-lib.mjs';

const APPLE = '20202020-1c25-4d02-bf25-6aeccf7ea419';
const JONY = '20202020-77d5-4cb6-b60a-f4a835a85d61';
const PHIL = '20202020-1553-45c6-a028-5a9064cce07f';
const TIM = '20202020-0687-4c41-b707-ed1bfca972a7';
const JANE = '20202020-463f-435b-828c-107e007a2711';
const SCOTT = '20202020-1111-4a01-8001-000000000003';
const HEATHER = { user: '30303030-0076-4000-8000-000000000000', member: '32323232-0076-4000-8000-000000000000' };
const USER = { jony: '20202020-3957-4908-9c36-2929a23f8357', phil: '20202020-7169-42cf-bc47-1cfef15264b8', jane: '20202020-e6b5-4680-8a32-b8209737156b', tim: '20202020-9e3b-46d4-a556-88b9ddc2b034' };
const ROLE = { admin: '3e5532cc-55e1-4040-88b7-40980616bd60', member: 'a2f71f07-557f-4543-94e5-eb9832094e47', guest: '47a7270a-fda0-46ee-9f6c-556b771a39e7', restricted: 'e95e4961-c813-43b3-86c0-9c9993484924' };
const DEMO_KEY = '20202020-f401-4d8a-a731-64d007c27bad';
const COMPANY = 'f12ef4cf-b267-4d1f-b833-3f9932b0ac0f';
const PERSON = '2ab92952-e431-4607-ae85-0cee76f46de2';
const FIELD = { name: 'd21af17c-3ba3-4892-8cc3-3cdcbd36048d', employees: 'e1171791-2207-4595-b496-4a4bb19dd8d9' };
const A_COMPANY = '20202020-a000-4485-94de-70c2a98daef2';
const NONE = '20202020-0000-4000-8000-00000000dead';

const me = (client, label = 'currentUser') => [label, client, 'GetCurrentUser'];
const newPassword = () => secret(`pw-${crypto.randomUUID()}`, 'password of the run');
// The worker writes the new address of a user into its member.
const hasAddress = (email) => async () => {
  const [w] = await sql('select "databaseSchema" as s from core.workspace where id = $1', [APPLE]);
  return (await sql(`select 1 from "${w.s}"."workspaceMember" where "userEmail" = $1`, [email])).length > 0;
};
const linkToken = (mail, parameter) => new RegExp(`[?&;]${parameter}=([\\w.%-]+)`).exec(mail?.html ?? '')?.[1];

// ---- 1. profile and preferences ----------------------------------------------------------------------------------------------------

const profile = async (o) => {
  const member = await o.client('member');
  const admin = await o.client('admin');
  await o.watch('the same user, second session', await o.another('member'));
  await o.watch('an administrator', await o.another('admin'));
  const own = (update, id = JONY) => ({ input: { workspaceMemberId: id, update } });
  const S = (id, title, client, variables, more) => o.step(id, title, client, 'UpdateWorkspaceMemberSettings', variables, { reads: [me(client)], ...more });
  await S('name', 'own name, as the profile screen sends it', member, own({ name: { firstName: 'Jonathan', lastName: 'Ive' } }));
  await S('name-spaces', 'a name with spaces around it', member, own({ name: { firstName: '  Jony ', lastName: ' Ive  ' } }));
  await S('name-half', 'only the first name', member, own({ name: { firstName: 'Jony' } }));
  await S('name-back', 'the name put back', member, own({ name: { firstName: 'Jony', lastName: 'Ive' } }));
  await S('name-same', 'the value it already has', member, own({ name: { firstName: 'Jony', lastName: 'Ive' } }));
  await S('name-long', 'a first name of 1000 characters', member, own({ name: { firstName: 'x'.repeat(1000), lastName: 'Ive' } }));
  await S('name-empty', 'empty names', member, own({ name: { firstName: '', lastName: '' } }));
  await S('name-null', 'name null', member, own({ name: null }));
  await S('name-text', 'a name that is a text', member, own({ name: 'Jony Ive' }));
  await S('job-title', 'job title', member, own({ jobTitle: 'Designer' }));
  await S('color-scheme', 'colour scheme, as the appearance screen sends it', member, own({ colorScheme: 'Dark' }));
  await S('color-scheme-bad', 'a colour scheme that does not exist', member, own({ colorScheme: 'Purple' }));
  await S('color-scheme-back', 'colour scheme back', member, own({ colorScheme: 'System' }));
  await S('ui-scale', 'interface scale', member, own({ uiScale: 'Large' }));
  await S('ui-scale-null', 'interface scale null (follow the workspace)', member, own({ uiScale: null }));
  await S('ui-scale-bad', 'an interface scale that does not exist', member, own({ uiScale: 'Huge' }));
  await S('open-record-in', 'where a record opens', member, own({ openRecordIn: 'RECORD_PAGE' }));
  await S('open-record-in-bad', 'a value of it that does not exist', member, own({ openRecordIn: 'ELSEWHERE' }), { reads: [me(member), me(admin, "an administrator's currentUser")] });
  await S('open-record-in-back', 'back', member, own({ openRecordIn: 'SIDE_PANEL' }), { reads: [me(member), me(admin, "an administrator's currentUser")] });
  await S('locale', 'language', member, own({ locale: 'de-DE' }));
  await S('locale-bad', 'a language that does not exist', member, own({ locale: 'xx-XX' }));
  await S('locale-bad-refused', 'a refusal while the language is one that does not exist', member, own({}));
  await S('locale-back', 'language back', member, own({ locale: 'en' }));
  await S('time-zone', 'time zone', member, own({ timeZone: 'Europe/Paris' }));
  await S('time-zone-bad', 'a time zone that does not exist', member, own({ timeZone: 'Mars/Base' }));
  await S('date-format', 'date format', member, own({ dateFormat: 'DAY_FIRST' }));
  await S('date-format-bad', 'a date format that does not exist', member, own({ dateFormat: 'BACKWARDS' }));
  await S('time-format', 'time format', member, own({ timeFormat: 'HOUR_24' }));
  await S('number-format', 'number format', member, own({ numberFormat: 'DOTS_AND_COMMA' }));
  await S('calendar-start-day', 'first day of the week', member, own({ calendarStartDay: 1 }));
  await S('calendar-start-day-bad', 'day 9 of the week', member, own({ calendarStartDay: 9 }));
  await S('several', 'several settings at once', member, own({ timeZone: 'system', dateFormat: 'SYSTEM', timeFormat: 'SYSTEM', numberFormat: 'SYSTEM', calendarStartDay: 7, colorScheme: 'System' }));
  await S('avatar-null', 'picture taken away', member, own({ avatarUrl: null }));
  await S('empty', 'nothing to change', member, own({}));
  await S('custom-field', 'a field that is not one of the settings', member, own({ favouriteColour: 'blue' }));
  await S('user-email', 'the address of the member, by this way', member, own({ userEmail: 'someone.else@apple.dev' }));
  await S('mixed', 'one allowed and one not allowed', member, own({ jobTitle: 'Chief', userId: USER.jane }));
  await S('other-by-member', 'the name of another member, by a member', member, own({ name: { firstName: 'Tim', lastName: 'Apple' } }, TIM));
  await S('other-by-admin', 'the name of another member, by an administrator', admin, own({ name: { firstName: 'Philip', lastName: 'Schiler' } }, PHIL));
  await S('other-by-admin-back', 'the same put back', admin, own({ name: { firstName: 'Phil', lastName: 'Schiler' } }, PHIL));
  await S('unknown-member', 'a member that does not exist, by an administrator', admin, own({ jobTitle: 'Ghost' }, NONE));

  const query = 'mutation UpdateOneWorkspaceMember($idToUpdate: UUID!, $input: WorkspaceMemberUpdateInput!) {\n  updateWorkspaceMember(id: $idToUpdate, data: $input) {\n    __typename\n    id\n    name {\n      firstName\n      lastName\n      __typename\n    }\n    colorScheme\n    userEmail\n    jobTitle\n  }\n}';
  const R = (id, title, client, idToUpdate, input) => o.step(id, title, client, 'UpdateOneWorkspaceMember', { idToUpdate, input }, { query, route: '/graphql', documentName: 'the record mutation of the record screens, with a shorter selection', reads: [me(client)] });
  await R('record-name-admin', 'the record write of the member screen, by an administrator', admin, JONY, { name: { firstName: 'Sir Jony', lastName: 'Ive' } });
  await R('record-name-back', 'the same put back', admin, JONY, { name: { firstName: 'Jony', lastName: 'Ive' } });
  await R('record-own', 'the record write of the own row, by a member', member, JONY, { name: { firstName: 'Jonny', lastName: 'Ive' } });
  await R('record-other', 'the record write of another row, by a member', member, TIM, { name: { firstName: 'Timothy', lastName: 'Apple' } });
  await R('record-setting', 'a setting through the record write', member, JONY, { colorScheme: 'Light' });
  await R('record-email', 'the address through the record write, by an administrator', admin, JONY, { userEmail: 'someone.else@apple.dev' });

  await o.whoMay('who-own', 'who may change settings of its own member', 'UpdateWorkspaceMemberSettings', (c) => own({ colorScheme: 'System' }, { admin: JANE, member: JONY, guest: PHIL, demo: TIM, 'impersonate-only': SCOTT, 'api key': JONY, nobody: JONY }[c]));
  await o.whoMay('who-other', "who may change another member's settings", 'UpdateWorkspaceMemberSettings', (c) => own({ colorScheme: 'System' }, c === 'member' ? PHIL : JONY));

  // An address: the seeded callers are in two workspaces, so a member of one only (oliver) shows the good path.
  o.unwatch();
  const oliver = new Client('a member of one workspace');
  await oliver.signIn('oliver.cole61@apple.dev', o.demoPassword);
  const E = (id, title, client, variables, more) => o.step(id, title, client, 'UpdateUserEmail', { verifyEmailRedirectPath: '/settings/profile', ...variables }, { reads: [me(client)], ...more });
  await E('email-same', 'the address it already has', oliver, { newEmail: 'oliver.cole61@apple.dev' });
  await E('email-bad', 'not an address', oliver, { newEmail: 'not-an-address' }, { until: hasAddress('not-an-address') });
  await E('email-taken', 'the address of another user', oliver, { newEmail: 'jane.austen@apple.dev' });
  await E('email-two-workspaces', 'by a member of two workspaces', member, { newEmail: 'jony.new@example.com' });
  await E('email', 'a new address, with upper case letters', oliver, { newEmail: 'Oliver.New@example.com' }, { until: hasAddress('oliver.new@example.com') });
  await o.step('email-sign-in-old', 'signing in with the old address', new Client('a new browser'), 'GetLoginTokenFromCredentials', { email: 'oliver.cole61@apple.dev', password: o.demoPassword, origin: ORIGIN });
  await o.step('email-sign-in-new', 'signing in with the new address', new Client('a new browser'), 'GetLoginTokenFromCredentials', { email: 'oliver.new@example.com', password: o.demoPassword, origin: ORIGIN });
  await E('email-not-editable-before', 'back to the old address', oliver, { newEmail: 'oliver.cole61@apple.dev' }, { until: hasAddress('oliver.cole61@apple.dev') });
  await o.whoMay('who-email', 'who may ask for a new address (the same one, so nothing changes)', 'UpdateUserEmail', (c) => ({ newEmail: { admin: 'jane.austen@apple.dev', member: 'jony.ive@apple.dev', guest: 'phil.schiler@apple.dev', demo: 'tim@apple.dev', 'impersonate-only': 'scott.forstall@apple.dev' }[c] ?? 'nobody@example.com' }));
};

// ---- 2. the workspace ----------------------------------------------------------------------------------------------------------------

const workspace = async (o) => {
  const admin = await o.client('admin');
  const member = await o.client('member');
  const nobody = await o.client('nobody');
  await o.watch('the same user, second session', await o.another('admin'));
  await o.watch('a member', await o.another('member'));
  const pub = ['getPublicWorkspaceDataByDomain', nobody, 'GetPublicWorkspaceDataByDomain', { origin: ORIGIN }];
  const W = (id, title, input, client = admin, more) => o.step(id, title, client, 'UpdateWorkspace', { input }, { reads: [me(client), pub], ...more });
  await W('display-name', 'the name, as the general screen sends it', { displayName: 'Apple Orchard' });
  await W('display-name-spaces', 'a name with spaces around it', { displayName: '  Apple  ' });
  await W('display-name-empty', 'an empty name', { displayName: '' });
  await W('display-name-long', 'a name of 1000 characters', { displayName: 'x'.repeat(1000) });
  await W('display-name-null', 'name null', { displayName: null });
  await W('display-name-back', 'the name put back', { displayName: 'Apple' });
  await W('logo-null', 'the picture taken away, as the general screen sends it', { logo: null });
  await W('accent-color', 'accent colour', { accentColor: 'jade' });
  await W('accent-color-bad', 'an accent colour that does not exist', { accentColor: 'mud' });
  await W('accent-color-back', 'accent colour back', { accentColor: 'blue' });
  await W('ui-scale', 'interface scale of the workspace', { uiScale: 'Large' });
  await W('ui-scale-bad', 'one that does not exist', { uiScale: 'Huge' });
  await W('ui-scale-back', 'back', { uiScale: 'Normal' });
  await W('campaign-click', 'click tracking of campaigns', { isCampaignClickTrackingEnabled: true });
  await W('campaign-open', 'open tracking of campaigns', { isCampaignOpenTrackingEnabled: true });
  await W('campaign-back', 'both back', { isCampaignClickTrackingEnabled: false, isCampaignOpenTrackingEnabled: false });
  await W('internal-import', 'import of internal messages', { isInternalImportEnabled: true });
  await W('internal-import-back', 'back', { isInternalImportEnabled: false });
  await W('trash', 'days before deleted records are destroyed', { trashRetentionDays: 30 });
  await W('trash-negative', 'minus one day', { trashRetentionDays: -1 });
  await W('trash-fraction', 'one and a half days', { trashRetentionDays: 1.5 });
  await W('trash-back', 'back', { trashRetentionDays: 14 });
  await W('event-logs', 'days the event logs are kept', { eventLogRetentionDays: 60 });
  await W('event-logs-zero', 'none', { eventLogRetentionDays: 0 });

  const A = (id, title, subdomain, client = admin) => o.step(id, title, client, 'CheckWorkspaceSubdomainAvailability', { subdomain }, { rows: false });
  await A('subdomain-free', 'is a name free: a free one', 'apple-two');
  await A('subdomain-own', 'its own', 'apple');
  await A('subdomain-taken', "another workspace's", 'yc');
  await A('subdomain-reserved', 'a reserved one', 'admin');
  await A('subdomain-short', 'too short', 'ab');
  await A('subdomain-upper', 'upper case', 'APPLE-TWO');
  await A('subdomain-bad', 'with characters that may not be', 'apple_two!');
  await A('subdomain-empty', 'empty', '');
  await W('subdomain', 'a new subdomain, as the domain screen sends it', { subdomain: 'apple-two' });
  await W('subdomain-same', 'the one it has', { subdomain: 'apple-two' });
  await W('subdomain-write-taken', 'one that is taken', { subdomain: 'yc' });
  await W('subdomain-write-reserved', 'one that is reserved', { subdomain: 'admin' });
  await W('subdomain-write-bad', 'one that may not be', { subdomain: 'Ab' });
  await W('subdomain-back', 'back', { subdomain: 'apple' });
  await W('custom-domain', 'a domain of its own', { customDomain: 'crm.example.com' });
  await W('custom-domain-bad', 'not a domain', { customDomain: 'not a domain' });
  await W('custom-domain-null', 'none', { customDomain: null });
  await o.step('custom-domain-check', 'the check of the domain records', admin, 'CheckCustomDomainValidRecords', {});

  await W('impersonation', 'impersonation forbidden, as the security screen sends it', { allowImpersonation: false });
  await W('impersonation-back', 'and allowed again', { allowImpersonation: true });
  await W('discoverability', 'who finds the workspace', { workspaceDiscoverability: 'HIDDEN' });
  await o.step('discoverability-exists', 'the sign-in screen asks for a member of two workspaces, one of them hidden', new Client('a new browser'), 'CheckUserExists', { email: 'jony.ive@apple.dev' }, { rows: false });
  await W('discoverability-bad', 'a value that does not exist', { workspaceDiscoverability: 'SOMEWHERE' });
  await W('discoverability-null', 'null', { workspaceDiscoverability: null });
  await W('discoverability-back', 'back', { workspaceDiscoverability: 'PUBLIC' });
  await W('editable-profile', 'which fields of the profile members may change', { editableProfileFields: ['firstName', 'lastName'] });
  await o.step('editable-profile-name', 'a member changes the name while the picture and address are closed', member, 'UpdateWorkspaceMemberSettings', { input: { workspaceMemberId: JONY, update: { name: { firstName: 'Jony', lastName: 'Ive' } } } });
  await W('editable-profile-none', 'none of them', { editableProfileFields: [] });
  await o.step('editable-profile-none-name', 'a member changes the name while it is closed', member, 'UpdateWorkspaceMemberSettings', { input: { workspaceMemberId: JONY, update: { name: { firstName: 'Closed', lastName: 'Ive' } } } });
  await o.step('editable-profile-none-name-back', 'the name put back', member, 'UpdateWorkspaceMemberSettings', { input: { workspaceMemberId: JONY, update: { name: { firstName: 'Jony', lastName: 'Ive' } } } });
  await o.step('editable-profile-none-email', 'a member changes the address while it is closed', member, 'UpdateUserEmail', { newEmail: 'jony.new@example.com' });
  await o.step('editable-profile-none-admin', 'an administrator changes the own name while it is closed', admin, 'UpdateWorkspaceMemberSettings', { input: { workspaceMemberId: JANE, update: { name: { firstName: 'Jane', lastName: 'Austen' } } } });
  await W('editable-profile-odd', 'a field that does not exist', { editableProfileFields: ['shoeSize'] });
  await W('editable-profile-back', 'back', { editableProfileFields: ['email', 'profilePicture', 'firstName', 'lastName'] });
  await W('google', 'sign-in with Google, which this installation has not', { isGoogleAuthEnabled: true });
  await W('microsoft', 'sign-in with Microsoft, which this installation has not', { isMicrosoftAuthEnabled: true });
  await W('google-off', 'Google off', { isGoogleAuthEnabled: false });
  await W('microsoft-off', 'Microsoft off', { isMicrosoftAuthEnabled: false });
  await W('password-bypass', 'sign-in by password past a closed one', { isPasswordAuthBypassEnabled: true });
  await W('password-off', 'sign-in by password off', { isPasswordAuthEnabled: false });
  await o.step('password-off-sign-in', 'a member signs in while it is off', new Client('a new browser'), 'GetLoginTokenFromCredentials', { email: 'jony.ive@apple.dev', password: o.demoPassword, origin: ORIGIN });
  await o.step('password-off-session', 'a session that was open before', member, 'CurrentUserSessions', {}, { rows: false, answer: (b) => ({ sessions: b?.data?.currentUserSessions?.length > 0 ? 'given' : b }) });
  await W('password-on', 'and on again', { isPasswordAuthEnabled: true });
  await W('password-bypass-back', 'back', { isPasswordAuthBypassEnabled: false });
  await W('two-factor', 'two-factor sign-in required of everybody', { isTwoFactorAuthenticationEnforced: true });
  await W('two-factor-back', 'back', { isTwoFactorAuthenticationEnforced: false });
  await W('default-role', 'the role of new members', { defaultRoleId: ROLE.guest });
  await W('default-role-unknown', 'a role that does not exist', { defaultRoleId: NONE });
  await W('default-role-back', 'back', { defaultRoleId: ROLE.member });
  await W('invite-link-off', 'the public invite link off, as the members screen sends it', { isPublicInviteLinkEnabled: false });
  await W('invite-link-on', 'on again', { isPublicInviteLinkEnabled: true });
  await W('invite-hash', 'a new hash of the link', { inviteHash: 'a-hash-of-the-observation' });
  await W('ai-profile', 'the look of the assistant', { aiChatAssistantProfile: { displayName: 'Eve', avatarShape: 'circle', avatarColor: 'blue' } });
  await W('ai-instructions', 'additional instructions', { aiAdditionalInstructions: 'Answer briefly.' });
  await W('ai-policy', 'where the assistant may keep data', { aiDataPolicy: { requiredDataResidencyRegion: null, isZeroDataRetentionRequired: false, isProductImprovementDataSharingEnabled: false } });
  await W('ai-auto', 'automatic choice of the model', { isAutoModelSelectionEnabled: false });
  await W('ai-mode', 'when the assistant answers', { aiChatInboxAssistantMode: 'MENTION_ONLY' });
  await W('empty', 'nothing to change', {});
  await W('unknown-field', 'a field that is not of the input', { shoeSize: 44 });
  await W('several', 'two settings at once', { displayName: 'Apple', trashRetentionDays: 14 });
  await W('by-member', 'by a member', { displayName: 'Mine' }, member);
  await W('by-member-two', 'two settings of two permissions, by a member', { displayName: 'Mine', allowImpersonation: false }, member);
  await o.step('embedding', 'an origin that may embed the workspace', admin, 'UpdateWorkspaceAllowedEmbeddingOrigins', { input: { operation: 'add', origin: 'https://portal.example.com' } }, { reads: [['getWorkspaceAllowedEmbeddingOrigins', admin, 'GetWorkspaceAllowedEmbeddingOrigins']] });

  await o.step('lab-off', 'a public flag of the lab off', admin, 'UpdateLabPublicFeatureFlag', { input: { publicFeatureFlag: 'IS_MCP_SERVERS_ENABLED', value: false } }, { reads: [me(admin)] });
  await o.step('lab', 'and on again', admin, 'UpdateLabPublicFeatureFlag', { input: { publicFeatureFlag: 'IS_MCP_SERVERS_ENABLED', value: true } }, { reads: [me(admin)] });
  await o.step('lab-unknown', 'a flag that does not exist', admin, 'UpdateLabPublicFeatureFlag', { input: { publicFeatureFlag: 'IS_ANYTHING_ENABLED', value: true } });

  o.unwatch();
  await o.whoMay('who-general', 'who may change the name', 'UpdateWorkspace', { input: { displayName: 'Apple' } });
  await o.whoMay('who-security', 'who may change a setting of security', 'UpdateWorkspace', { input: { allowImpersonation: true } });
  await o.whoMay('who-role', 'who may choose the role of new members', 'UpdateWorkspace', { input: { defaultRoleId: ROLE.member } });
  await o.whoMay('who-ai', 'who may change a setting of the assistant', 'UpdateWorkspace', { input: { isAutoModelSelectionEnabled: true } });
  await o.whoMay('who-subdomain', 'who may ask for a free subdomain', 'CheckWorkspaceSubdomainAvailability', { subdomain: 'apple-two' });
  await o.whoMay('who-lab', 'who may switch a flag of the lab', 'UpdateLabPublicFeatureFlag', { input: { publicFeatureFlag: 'IS_MCP_SERVERS_ENABLED', value: true } });
  await o.whoMay('who-delete', 'who may not delete the workspace (administrator, demo user and key have the right and are not asked here)', 'DeleteCurrentWorkspace', {}, { callers: ['member', 'guest', 'impersonate-only', 'nobody'] });
};

// ---- 3. members and invitations ------------------------------------------------------------------------------------------------------

const people = {}; // the persons this run made, by first name: { client, email, password, userWorkspaceId, memberId, userId }
const member = async (o, person) => {
  const [row] = await sql('select u.id as "userId", uw.id as "userWorkspaceId", w."databaseSchema" as s from core."user" u join core."userWorkspace" uw on uw."userId" = u.id join core.workspace w on w.id = uw."workspaceId" where u.email = $1 and uw."deletedAt" is null', [person.email]);
  Object.assign(person, row);
  const [m] = await sql(`select id from "${row.s}"."workspaceMember" where "userId" = $1`, [row.userId]);
  person.memberId = m?.id;
  o.name(person.userId, `user of ${person.label}`); o.name(person.userWorkspaceId, `membership of ${person.label}`); o.name(person.memberId, `member of ${person.label}`);
  return person;
};
const person = (label) => ({ label, email: `${label}@example.com`, password: newPassword(), client: new Client(label) });
const exchange = (o, id, who, loginToken, more) => o.step(id, `${who.label}: the login token becomes a session`, who.client, 'getAuthTokensFromLoginToken', { loginToken, origin: ORIGIN }, more);

const invitations = async (o) => {
  const admin = await o.client('admin');
  const nobody = await o.client('nobody');
  await o.watch('the same user, second session', await o.another('admin'));
  await o.watch('a member', await o.another('member'));
  const list = ['findWorkspaceInvitations', admin, 'GetWorkspaceInvitations'];
  // The list has no order of its own.
  const byAddress = (body) => ({ ...body, data: { findWorkspaceInvitations: [...body.data.findWorkspaceInvitations].sort((a, b) => a.email.localeCompare(b.email)) } });
  let last = {};
  const I = async (id, title, variables, more = {}) => o.step(id, title, admin, 'SendInvitations', variables, { reads: [list], mails: 0, names: (data, changed) => {
    for (const x of changed['core.appToken']?.inserted ?? []) { const to = x.context?.email?.split('@')[0].toLowerCase(); last[to] = x; o.name(x.id, `invitation of ${to}`); secret(x.value, 'invitation token'); }
  }, ...more });
  await o.step('list-empty', 'the list before any', admin, 'GetWorkspaceInvitations', {}, { rows: false });
  await o.step('suggestions', 'whom the first-steps screen suggests', admin, 'GetInviteSuggestions', {}, { rows: false });
  await I('one', 'one address, as the members screen sends it', { emails: ['ada@example.com'] }, { mails: 1 });
  await I('one-again', 'the same address again', { emails: ['ada@example.com'] });
  await I('duplicate', 'one address twice in the list', { emails: ['ben@example.com', 'ben@example.com'] });
  await I('several', 'a new one, one with upper case, a member, one invited already', { emails: ['ben@example.com', 'Cora@Example.com', 'jony.ive@apple.dev', 'ada@example.com'] }, { mails: 2 });
  await I('malformed', 'one that is not an address among good ones', { emails: ['dora@example.com', 'not-an-address'] });
  await I('none', 'an empty list', { emails: [] });
  await I('with-role', 'with a role chosen', { emails: ['dora@example.com'], roleId: ROLE.guest }, { mails: 1 });
  await I('with-role-admin', 'with the role of administrators', { emails: ['emil@example.com'], roleId: ROLE.admin }, { mails: 1 });
  await I('with-role-unknown', 'with a role that does not exist', { emails: ['fred@example.com'], roleId: NONE });
  await o.step('resend', 'sent again', admin, 'ResendWorkspaceInvitation', { appTokenId: last.ada.id }, { reads: [list], mails: 1, names: (d, c) => { for (const x of c['core.appToken']?.inserted ?? []) { last.ada = { ...x, was: last.ada }; o.name(x.id, 'second invitation of ada'); secret(x.value, 'invitation token'); } } });
  await o.step('resend-unknown', 'one that does not exist', admin, 'ResendWorkspaceInvitation', { appTokenId: NONE });
  await o.step('resend-malformed', 'an id that is none', admin, 'ResendWorkspaceInvitation', { appTokenId: 'x' });
  await o.step('delete', 'taken back', admin, 'DeleteWorkspaceInvitation', { appTokenId: last.emil.id }, { reads: [list] });
  await o.step('delete-again', 'taken back twice', admin, 'DeleteWorkspaceInvitation', { appTokenId: last.emil.id });

  const [{ hash }] = await sql('select "inviteHash" as hash from core.workspace where id = $1', [APPLE]);
  secret(hash, 'inviteHash');
  await o.step('link', 'the workspace of the public link', nobody, 'GetWorkspaceFromInviteHash', { inviteHash: hash }, { rows: false });
  await o.step('link-wrong', 'a link that does not exist', nobody, 'GetWorkspaceFromInviteHash', { inviteHash: 'no-such-workspace-hash' }, { rows: false });
  await o.step('link-short', 'one of three letters', nobody, 'GetWorkspaceFromInviteHash', { inviteHash: 'abc' }, { rows: false });
  await o.step('public-by-id', 'the public data of a workspace by its id', nobody, 'GetPublicWorkspaceDataById', { id: APPLE }, { rows: false });

  // the whole path of an invited person
  const signUp = (id, title, who, variables, more) => o.step(id, title, who.client, 'SignUpInWorkspace', { email: who.email, password: who.password, locale: 'en', workspaceId: APPLE, ...variables }, more);
  const ada = people.ada = person('ada');
  await o.step('ada-exists', 'the sign-in screen asks whether the address is known', ada.client, 'CheckUserExists', { email: ada.email }, { rows: false });
  await signUp('ada-no-token', 'sign-up into the workspace without an invitation', ada, {});
  await signUp('ada-wrong-token', 'with a token that does not exist', ada, { workspacePersonalInviteToken: 'f'.repeat(64) });
  await signUp('ada-old-token', 'with the token of the first mail, replaced since', ada, { workspacePersonalInviteToken: last.ada.was.value });
  await signUp('ada-other-token', "with another person's token", ada, { workspacePersonalInviteToken: last.ben.value });
  await signUp('ada-weak', 'with a password of five characters', ada, { password: 'short', workspacePersonalInviteToken: last.ada.value });
  await signUp('ada-token-and-hash', 'with the hash of another link beside no token', ada, { workspaceInviteHash: 'no-such-workspace-hash' });
  const joined = await signUp('ada-join', 'with the token of the mail', ada, { workspacePersonalInviteToken: last.ada.value }, { reads: [list], names: () => member(o, ada) });
  await exchange(o, 'ada-session', ada, joined.data?.loginToken?.token);
  await o.step('ada-first-read', 'the first read of the new member', ada.client, 'GetCurrentUser', {}, { rows: false });
  await signUp('ada-spent-token', 'the token a second time, by another person', person('lena'), { workspacePersonalInviteToken: last.ada.value });
  await signUp('ada-known-right', 'sign-up of a known member with the right password and no token', { ...ada, client: new Client('ada, a new browser') }, {});
  await signUp('ada-known-wrong', 'the same with a wrong password', { ...ada, client: new Client('ada, a new browser') }, { password: newPassword() });
  await o.step('ada-exists-now', 'is the address known now', nobody, 'CheckUserExists', { email: ada.email }, { rows: false });

  const dora = people.dora = person('dora');
  const doraJoined = await signUp('dora-join', 'a person invited with a role', dora, { workspacePersonalInviteToken: last.dora.value }, { names: () => member(o, dora) });
  await exchange(o, 'dora-session', dora, doraJoined.data?.loginToken?.token);

  // an invitation that has run out: its time is set back in the database of this disposable stack
  await sql('update core."appToken" set "expiresAt" = now() - interval \'1 minute\' where id = $1', [last.ben.id]);
  const ben = people.ben = person('ben');
  await signUp('ben-run-out', 'with an invitation that has run out (its time was set back in the database)', ben, { workspacePersonalInviteToken: last.ben.value });
  await o.step('list-run-out', 'the list with one that has run out', admin, 'GetWorkspaceInvitations', {}, { rows: false, answer: byAddress });
  const benJoined = await signUp('ben-link', 'by the public link', ben, { workspaceInviteHash: hash }, { names: () => member(o, ben), reads: [list] });
  await exchange(o, 'ben-session', ben, benJoined.data?.loginToken?.token);

  const gina = people.gina = person('gina');
  await o.step('link-close', 'the public link is closed', admin, 'UpdateWorkspace', { input: { isPublicInviteLinkEnabled: false } });
  await o.step('link-closed-read', 'the workspace of a closed link', nobody, 'GetWorkspaceFromInviteHash', { inviteHash: hash }, { rows: false });
  await signUp('gina-closed-link', 'sign-up by a closed link', gina, { workspaceInviteHash: hash });
  await o.step('link-open', 'and opened again', admin, 'UpdateWorkspace', { input: { isPublicInviteLinkEnabled: true } });

  // the role of a member
  const M = (id, title, variables, client = admin, more) => o.step(id, title, client, 'UpdateWorkspaceMemberRole', variables, { reads: [me(ada.client, "ada's currentUser")], ...more });
  await M('role', 'the role of a member changed', { workspaceMemberId: ada.memberId, roleId: ROLE.guest });
  await M('role-same', 'to the one it has', { workspaceMemberId: ada.memberId, roleId: ROLE.guest });
  await M('role-back', 'and back', { workspaceMemberId: ada.memberId, roleId: ROLE.member });
  await M('role-own', 'its own', { workspaceMemberId: JANE, roleId: ROLE.member });
  await M('role-unknown', 'a role that does not exist', { workspaceMemberId: ada.memberId, roleId: NONE });
  await M('role-unknown-member', 'a member that does not exist', { workspaceMemberId: NONE, roleId: ROLE.member });
  await M('role-by-member', 'by a member', { workspaceMemberId: ada.memberId, roleId: ROLE.admin }, await o.client('member'));

  // a member is taken away
  const D = (id, title, who, client = admin, more) => o.step(id, title, client, 'DeleteUserWorkspace', { workspaceMemberIdToDelete: who }, more);
  await D('remove-by-member', 'a member takes another away', ben.memberId, await o.client('member'));
  await D('remove-unknown', 'a member that does not exist', NONE);
  await D('remove-last-admin', 'the only administrator takes itself away', JANE);
  await D('remove', 'a member is taken away', ben.memberId, admin, { settle: 3000 });
  // The server keeps a session a minute in its cache: within it the browser reads "User or user workspace not found".
  await o.pause(65000);
  await o.step('removed-read', 'the open browser of the one taken away, a minute later', ben.client, 'GetCurrentUser', {}, { rows: false });
  await o.step('removed-exists', 'is the address known afterwards', nobody, 'CheckUserExists', { email: ben.email }, { rows: false });
  await o.step('removed-sign-in', 'the person signs in again', new Client('ben, a new browser'), 'GetLoginTokenFromCredentials', { email: ben.email, password: ben.password, origin: ORIGIN });
  ben.client = new Client('ben');
  const back = await signUp('removed-returns', 'the person comes back by the public link with the old password', ben, { workspaceInviteHash: hash }, { names: async (d) => { if (d) await member(o, ben); } });
  if (back.data?.loginToken) await exchange(o, 'removed-returns-session', ben, back.data.loginToken.token);
  else {
    ben.password = newPassword(); ben.fresh = true;
  }
  await D('remove-self', 'a member takes itself away', dora.memberId, dora.client, { settle: 3000 });

  o.unwatch();
  await o.whoMay('who-list', 'who may read the invitations', 'GetWorkspaceInvitations', {});
  await o.whoMay('who-send', 'who may invite (an empty list, so nothing is sent)', 'SendInvitations', { emails: [] });
  await o.whoMay('who-send-role', 'who may invite with a role (an empty list)', 'SendInvitations', { emails: [], roleId: ROLE.member });
  await o.whoMay('who-resend', 'who may send again (one that does not exist)', 'ResendWorkspaceInvitation', { appTokenId: NONE });
  await o.whoMay('who-delete', 'who may take back (one that does not exist)', 'DeleteWorkspaceInvitation', { appTokenId: NONE });
  await o.whoMay('who-suggestions', 'who gets suggestions', 'GetInviteSuggestions', {});
  await o.whoMay('who-role', 'who may change the role of a member (to the one it has)', 'UpdateWorkspaceMemberRole', { workspaceMemberId: ada.memberId, roleId: ROLE.member });
  await o.whoMay('who-remove', 'who may take a member away (one that does not exist)', 'DeleteUserWorkspace', { workspaceMemberIdToDelete: NONE });
};

// ---- 4. roles ------------------------------------------------------------------------------------------------------------------------

const probeRead = 'query Probe($id: UUID!) { companies(filter: { id: { eq: $id } }) { edges { node { id name employees } } } }';
const probeName = 'query Probe($id: UUID!) { companies(filter: { id: { eq: $id } }) { edges { node { id name } } } }';
const probeWrite = 'mutation Probe($id: UUID!, $data: CompanyUpdateInput!) { updateCompany(id: $id, data: $data) { id name } }';
const answerOf = (r) => { const e = r.body?.errors?.[0]; return e ? { status: r.status, message: e.message, code: e.extensions?.code, subCode: e.extensions?.subCode } : r.body?.data ?? { status: r.status, body: r.body }; };
const probes = (client) => async () => ({
  'read of a company': answerOf(await client.post('Probe', { id: A_COMPANY }, { query: probeRead, route: '/graphql' })),
  'the same without employees': answerOf(await client.post('Probe', { id: A_COMPANY }, { query: probeName, route: '/graphql' })),
  'write of its name': answerOf(await client.post('Probe', { id: A_COMPANY, data: { name: 'Housecall Pro' } }, { query: probeWrite, route: '/graphql' })),
  'write of its employees': answerOf(await client.post('Probe', { id: A_COMPANY, data: { employees: null } }, { query: probeWrite, route: '/graphql' })),
  'read of the API keys': ((x) => (x?.apiKeys ? 'given' : x))(answerOf(await client.post('GetApiKeys'))),
});

const roles = async (o) => {
  const admin = await o.client('admin');
  const ada = people.ada ?? await adaAgain(o);
  await o.watch('the same user, second session', await o.another('admin'));
  await o.watch('the member that has the role', ada.client);
  const list = ['getRoles', admin, 'GetRoles'];
  const values = { label: 'Observers', description: 'Made by the observation', icon: 'IconEye', canUpdateAllSettings: false, canAccessAllTools: false, canAccessAllInboxChannels: false, canReadAllObjectRecords: true, canUpdateAllObjectRecords: false, canSoftDeleteAllObjectRecords: false,
    canDestroyAllObjectRecords: false, canBeAssignedToUsers: true, canBeAssignedToAgents: true, canBeAssignedToApiKeys: true };
  const id = crypto.randomUUID();
  o.name(id, 'role Observers');
  const X = (name, title, operation, variables, more = {}) => o.step(name, title, admin, operation, variables, { reads: [list, me(ada.client, "ada's currentUser")], probes: probes(ada.client), ...more });
  await o.step('list', 'the roles', admin, 'GetRoles', {}, { rows: false, answer: (b) => ({ data: { getRoles: b.data.getRoles.map((r) => ({ ...r, workspaceMembers: `${r.workspaceMembers?.length} members`, objectPermissions: r.objectPermissions?.slice(0, 3), fieldPermissions: r.fieldPermissions?.slice(0, 3), permissionFlags: r.permissionFlags?.slice(0, 3) })) } }) });
  await o.step('get', 'one role', admin, 'GetRole', { id: ROLE.guest }, { rows: false });
  await o.step('get-unknown', 'a role that does not exist', admin, 'GetRole', { id: NONE }, { rows: false });
  await X('create', 'a role, as the role editor sends it', 'CreateOneRole', { createRoleInput: { id, ...values, canAccessAllAgentChatChannels: false } }, { probes: undefined, names: (d, c) => { for (const x of c['core.role']?.inserted ?? []) o.name(x.universalIdentifier, 'universal identifier of Observers'); } });
  await X('create-same-id', 'the same id a second time', 'CreateOneRole', { createRoleInput: { id, ...values, label: 'Observers 2' } }, { probes: undefined });
  await X('create-same-label', 'a label that is taken', 'CreateOneRole', { createRoleInput: { ...values } }, { probes: undefined });
  await X('create-empty-label', 'an empty label', 'CreateOneRole', { createRoleInput: { ...values, label: '' } }, { probes: undefined });
  await X('create-label-only', 'a label and nothing else', 'CreateOneRole', { createRoleInput: { label: 'Bare' } }, { probes: undefined, names: (d) => { o.bare = d?.id; o.name(d?.id, 'role Bare'); } });
  await X('create-write-without-read', 'may write and not read', 'CreateOneRole', { createRoleInput: { ...values, label: 'Writers', canReadAllObjectRecords: false, canUpdateAllObjectRecords: true } }, { probes: undefined });
  await X('assign', 'the member gets the role', 'UpdateWorkspaceMemberRole', { workspaceMemberId: ada.memberId, roleId: id });
  const update = (more) => ({ updateRoleInput: { id, update: { ...values, canAccessAllAgentChatChannels: false, ...more } } });
  await X('update-label', 'a new label (the editor sends every value)', 'UpdateOneRole', update({ label: 'Watchers' }));
  await X('update-write', 'may write every record', 'UpdateOneRole', update({ label: 'Watchers', canUpdateAllObjectRecords: true }));
  await X('update-no-read', 'write kept and reading taken', 'UpdateOneRole', update({ label: 'Watchers', canReadAllObjectRecords: false, canUpdateAllObjectRecords: true }));
  await X('update-nothing', 'neither read nor write', 'UpdateOneRole', update({ label: 'Watchers', canReadAllObjectRecords: false }));
  await X('update-settings', 'may change all settings', 'UpdateOneRole', update({ label: 'Watchers', canUpdateAllSettings: true }));
  await X('update-back', 'back to reading only', 'UpdateOneRole', update({ label: 'Watchers' }));
  await X('update-one-value', 'one value only', 'UpdateOneRole', { updateRoleInput: { id, update: { description: null } } });
  await X('update-empty', 'nothing to change', 'UpdateOneRole', { updateRoleInput: { id, update: {} } });
  await X('update-unknown', 'a role that does not exist', 'UpdateOneRole', { updateRoleInput: { id: NONE, update: { label: 'x' } } });
  await X('update-standard', 'the role of administrators', 'UpdateOneRole', { updateRoleInput: { id: ROLE.admin, update: { label: 'Bosses' } } });

  const flags = (keys, roleId = id) => ({ upsertPermissionFlagsInput: { roleId, permissionFlagKeys: keys } });
  await X('flags', 'one setting flag: API keys and webhooks', 'UpsertPermissionFlags', flags(['API_KEYS_AND_WEBHOOKS']));
  await X('flags-other', 'the list replaced by two others', 'UpsertPermissionFlags', flags(['ROLES', 'IMPORT_CSV']));
  await X('flags-unknown', 'a flag that does not exist', 'UpsertPermissionFlags', flags(['SHOE_SIZE']));
  await X('flags-twice', 'the same flag twice', 'UpsertPermissionFlags', flags(['ROLES', 'ROLES']));
  await X('flags-none', 'an empty list', 'UpsertPermissionFlags', flags([]));
  await X('flags-standard', 'on the role of administrators', 'UpsertPermissionFlags', flags(['ROLES'], ROLE.admin));

  const objects = (objectPermissions, roleId = id) => ({ upsertObjectPermissionsInput: { roleId, objectPermissions } });
  const company = (r, u, s, d) => ({ objectMetadataId: COMPANY, canReadObjectRecords: r, canUpdateObjectRecords: u, canSoftDeleteObjectRecords: s, canDestroyObjectRecords: d });
  await X('object-write', 'companies may be written', 'UpsertObjectPermissions', objects([company(true, true, false, false)]));
  await X('object-hidden', 'companies may not be read', 'UpsertObjectPermissions', objects([company(false, false, false, false)]));
  await X('object-write-only', 'companies may be written and not read', 'UpsertObjectPermissions', objects([company(false, true, false, false)]));
  await X('object-other', 'the list replaced by one of people', 'UpsertObjectPermissions', objects([{ ...company(false, false, false, false), objectMetadataId: PERSON }]));
  await X('object-null', 'companies with null: as the role says', 'UpsertObjectPermissions', objects([company(null, null, null, null)]));
  await X('object-unknown', 'an object that does not exist', 'UpsertObjectPermissions', objects([{ ...company(true, true, false, false), objectMetadataId: NONE }]));
  await X('object-none', 'an empty list', 'UpsertObjectPermissions', objects([]));
  await X('object-standard', 'on the role of administrators', 'UpsertObjectPermissions', objects([company(true, false, false, false)], ROLE.admin), { probes: probes(admin) });
  await X('object-standard-back', 'and taken back with null', 'UpsertObjectPermissions', objects([company(null, null, null, null)], ROLE.admin), { probes: probes(admin) });
  await X('object-ready', 'companies may be written again, for the fields', 'UpsertObjectPermissions', objects([company(true, true, false, false)]));

  const fields = (list_, roleId = id) => ({ upsertFieldPermissionsInput: { roleId, fieldPermissions: list_.map((f) => ({ objectMetadataId: COMPANY, rowLevelPermissionPredicateGroupId: null, ...f })) } });
  await X('field-hidden', 'employees may not be read', 'UpsertFieldPermissions', fields([{ fieldMetadataId: FIELD.employees, canReadFieldValue: false, canUpdateFieldValue: false }]));
  await X('field-read-only', 'employees may be read and not written', 'UpsertFieldPermissions', fields([{ fieldMetadataId: FIELD.employees, canReadFieldValue: null, canUpdateFieldValue: false }]));
  await X('field-second', 'a second field beside it', 'UpsertFieldPermissions', fields([{ fieldMetadataId: FIELD.name, canReadFieldValue: null, canUpdateFieldValue: false }]));
  await X('field-allow', 'a field allowed, not restricted', 'UpsertFieldPermissions', fields([{ fieldMetadataId: FIELD.employees, canReadFieldValue: true, canUpdateFieldValue: true }]));
  await X('field-clear', 'the restrictions taken away', 'UpsertFieldPermissions', fields([{ fieldMetadataId: FIELD.employees, canReadFieldValue: null, canUpdateFieldValue: null }, { fieldMetadataId: FIELD.name, canReadFieldValue: null, canUpdateFieldValue: null }]));
  await X('field-unknown', 'a field that does not exist', 'UpsertFieldPermissions', fields([{ fieldMetadataId: NONE, canReadFieldValue: false, canUpdateFieldValue: false }]));
  await X('field-twice', 'the same field twice', 'UpsertFieldPermissions', fields([{ fieldMetadataId: FIELD.employees, canReadFieldValue: false }, { fieldMetadataId: FIELD.employees, canReadFieldValue: null }]));
  await X('field-standard', 'on the role of administrators', 'UpsertFieldPermissions', fields([{ fieldMetadataId: FIELD.employees, canReadFieldValue: false }], ROLE.admin), { probes: probes(admin) });
  await X('field-standard-back', 'and taken back with null', 'UpsertFieldPermissions', fields([{ fieldMetadataId: FIELD.employees, canReadFieldValue: null, canUpdateFieldValue: null }], ROLE.admin), { probes: probes(admin) });
  await X('row-rules', 'a rule for rows', 'UpsertRowLevelPermissionRules', { input: { roleId: id, objectMetadataId: COMPANY, rules: [] } });

  await X('key-role', 'the role given to an API key', 'AssignRoleToApiKey', { apiKeyId: DEMO_KEY, roleId: id }, { reads: [list, ['apiKeys', admin, 'GetApiKeys']], probes: probes(await o.client('api key')) });
  await X('key-role-back', 'and its old one', 'AssignRoleToApiKey', { apiKeyId: DEMO_KEY, roleId: ROLE.admin }, { reads: [list, ['apiKeys', admin, 'GetApiKeys']], probes: probes(await o.client('api key')) });
  await X('key-role-unknown', 'a key that does not exist', 'AssignRoleToApiKey', { apiKeyId: NONE, roleId: id }, { probes: undefined });
  await X('key-role-unknown-role', 'a role that does not exist', 'AssignRoleToApiKey', { apiKeyId: DEMO_KEY, roleId: NONE }, { probes: undefined });
  await X('update-not-for-users', 'no longer for users, while a member has it', 'UpdateOneRole', { updateRoleInput: { id, update: { canBeAssignedToUsers: false } } });
  await X('assign-bare', 'the role Bare, made of a label only, is given to the member', 'UpdateWorkspaceMemberRole', { workspaceMemberId: ada.memberId, roleId: o.bare });
  await X('assign-refused', 'the member gets a role that is not for users', 'UpdateWorkspaceMemberRole', { workspaceMemberId: ada.memberId, roleId: id });
  await X('update-for-users', 'for users again', 'UpdateOneRole', { updateRoleInput: { id, update: { canBeAssignedToUsers: true } } });
  await X('assign-back', 'the member has the role again', 'UpdateWorkspaceMemberRole', { workspaceMemberId: ada.memberId, roleId: id });
  await X('delete', 'the role is deleted while a member has it', 'DeleteOneRole', { roleId: id });
  await X('delete-again', 'a second time', 'DeleteOneRole', { roleId: id }, { probes: undefined });
  await X('delete-default', 'the role of new members', 'DeleteOneRole', { roleId: ROLE.member }, { probes: undefined });
  await X('delete-own', 'its own', 'DeleteOneRole', { roleId: ROLE.admin }, { probes: undefined });
  if (o.bare) await X('delete-bare', 'a role nobody has', 'DeleteOneRole', { roleId: o.bare }, { probes: undefined });

  o.unwatch();
  await o.whoMay('who-list', 'who may read the roles', 'GetRoles', {});
  await o.whoMay('who-create', 'who may make a role', 'CreateOneRole', (c) => ({ createRoleInput: { ...values, label: `Role of ${c}` } }), { undo: async (c, body) => { await admin.post('DeleteOneRole', { roleId: body.data.createOneRole.id }); } });
  await o.whoMay('who-update', 'who may change a role (one that does not exist)', 'UpdateOneRole', { updateRoleInput: { id: NONE, update: { label: 'x' } } });
  await o.whoMay('who-delete', 'who may delete a role (one that does not exist)', 'DeleteOneRole', { roleId: NONE });
  await o.whoMay('who-flags', 'who may set flags (no such role)', 'UpsertPermissionFlags', flags([], NONE));
  await o.whoMay('who-objects', 'who may set object permissions (no such role)', 'UpsertObjectPermissions', objects([], NONE));
  await o.whoMay('who-fields', 'who may set field permissions (no such role)', 'UpsertFieldPermissions', fields([], NONE));
  await o.whoMay('who-key-role', 'who may give a key a role (no such key)', 'AssignRoleToApiKey', { apiKeyId: NONE, roleId: ROLE.member });
};
/** Only when a phase is run alone: a member of the seed stands for the invited person. */
const adaAgain = async (o) => {
  const ada = people.ada = { label: 'ada', email: 'oliver.cole61@apple.dev', password: o.demoPassword, client: new Client('ada') };
  await ada.client.signIn(ada.email, ada.password);
  return member(o, ada);
};

// ---- 5. API keys and webhooks ----------------------------------------------------------------------------------------------------------

const inDays = (n) => new Date(Date.now() + n * 86400000).toISOString();
const keys = async (o) => {
  const admin = await o.client('admin');
  await o.watch('the same user, second session', await o.another('admin'));
  await o.watch('a member', await o.another('member'));
  const list = ['apiKeys', admin, 'GetApiKeys'];
  await o.step('list', 'the keys', admin, 'GetApiKeys', {}, { rows: false });
  await o.step('roles', 'the roles a key may have', admin, 'GetApiKeyRoles', {}, { rows: false });
  await o.step('get', 'one key', admin, 'GetApiKey', { input: { id: DEMO_KEY } }, { rows: false });
  await o.step('get-unknown', 'a key that does not exist', admin, 'GetApiKey', { input: { id: NONE } }, { rows: false });
  const keyRole = crypto.randomUUID(); const otherRole = crypto.randomUUID();
  o.name(keyRole, 'role Readers'); o.name(otherRole, 'role Writers');
  const plain = { icon: 'IconKey', canUpdateAllSettings: false, canAccessAllTools: false, canReadAllObjectRecords: true, canUpdateAllObjectRecords: false, canSoftDeleteAllObjectRecords: false, canDestroyAllObjectRecords: false, canBeAssignedToUsers: false, canBeAssignedToAgents: false, canBeAssignedToApiKeys: true };
  await o.step('role-for-keys', 'a role for keys, that reads', admin, 'CreateOneRole', { createRoleInput: { id: keyRole, label: 'Readers', ...plain } }, { reads: [['getApiKeyRoles', admin, 'GetApiKeyRoles']] });
  await o.step('role-for-keys-2', 'another, that writes too', admin, 'CreateOneRole', { createRoleInput: { id: otherRole, label: 'Writers of keys', ...plain, canUpdateAllObjectRecords: true } }, { reads: [['getApiKeyRoles', admin, 'GetApiKeyRoles']] });
  let id;
  const C = (name, title, input, more) => o.step(name, title, admin, 'CreateApiKey', { input }, { reads: [list], names: (d) => { if (d?.id) { id ??= d.id; o.name(d.id, `key of the case ${name}`); } }, ...more });
  await C('create', 'a key, as the screen sends it', { name: 'Observation', expiresAt: inDays(30), roleId: keyRole });
  await C('create-far', 'one that never ends (the screen sends 100 years)', { name: 'For ever', expiresAt: inDays(36500), roleId: ROLE.admin });
  await C('create-no-name', 'an empty name', { name: '', expiresAt: inDays(30), roleId: keyRole });
  const past = await C('create-past', 'already run out', { name: 'Past', expiresAt: '2026-01-01T00:00:00.000Z', roleId: keyRole });
  await C('create-bad-date', 'not a date', { name: 'Bad', expiresAt: 'soon', roleId: keyRole });
  await C('create-no-role', 'a role that does not exist', { name: 'No role', expiresAt: inDays(30), roleId: NONE });
  await C('create-role-not-for-keys', 'a role that is not for keys', { name: 'Not for keys', expiresAt: inDays(30), roleId: ROLE.guest });
  let token;
  await o.step('token', 'its token', admin, 'GenerateApiKeyToken', { apiKeyId: id, expiresAt: inDays(30) }, { reads: [list], names: (d) => { token = d?.token; } });
  await o.note('token-claims', 'what the token says', claimsOf(token));
  await o.step('token-unknown', 'the token of a key that does not exist', admin, 'GenerateApiKeyToken', { apiKeyId: NONE, expiresAt: inDays(30) });
  await o.step('token-bad-date', 'with a date that is none', admin, 'GenerateApiKeyToken', { apiKeyId: id, expiresAt: 'soon' });
  if (past.data?.id) await o.step('token-past', 'the token of the key that has run out', admin, 'GenerateApiKeyToken', { apiKeyId: past.data.id, expiresAt: inDays(30) });
  const program = new Client('the new key', { bearer: token });
  await o.step('use', 'the key reads a company', program, 'Probe', { id: A_COMPANY }, { query: probeRead, route: '/graphql' });
  await o.step('use-write', 'the key, whose role only reads, writes one', program, 'Probe', { id: A_COMPANY, data: { name: 'Housecall Pro' } }, { query: probeWrite, route: '/graphql' });
  const U = (name, title, input) => o.step(name, title, admin, 'UpdateApiKey', { input }, { reads: [list, ['apiKey', admin, 'GetApiKey', { input: { id } }]] });
  await U('update-name', 'another name', { id, name: 'Observation, renamed' });
  await U('update-expiry', 'another end', { id, expiresAt: inDays(60) });
  await U('update-empty-name', 'an empty name', { id, name: '' });
  await U('update-nothing', 'nothing', { id });
  await U('update-unknown', 'a key that does not exist', { id: NONE, name: 'x' });
  await o.step('role', 'another role for the key', admin, 'AssignRoleToApiKey', { apiKeyId: id, roleId: otherRole }, { reads: [list] });
  await o.step('role-use-write', 'the same token writes with the new role', program, 'Probe', { id: A_COMPANY, data: { name: 'Housecall Pro' } }, { query: probeWrite, route: '/graphql' });
  await o.step('revoke', 'the key is revoked', admin, 'RevokeApiKey', { input: { id } }, { reads: [list, ['apiKey', admin, 'GetApiKey', { input: { id } }]] });
  await o.step('revoke-again', 'a second time', admin, 'RevokeApiKey', { input: { id } });
  await o.step('revoke-unknown', 'a key that does not exist', admin, 'RevokeApiKey', { input: { id: NONE } });
  await o.step('revoked-use', 'the revoked key reads', program, 'Probe', { id: A_COMPANY }, { query: probeRead, route: '/graphql' });
  await o.step('revoked-token', 'a new token for the revoked key', admin, 'GenerateApiKeyToken', { apiKeyId: id, expiresAt: inDays(30) });
  await U('revoked-update', 'the revoked key made alive again', { id, revokedAt: null });
  let playground;
  await o.step('playground', 'the token of the playground', admin, 'GeneratePlaygroundToken', {}, { names: (d) => { playground = d?.token; } });
  await o.note('playground-claims', 'what that token says', claimsOf(playground));
  const playing = new Client('the playground token', { bearer: playground });
  await o.step('playground-read', 'it reads a company', playing, 'Probe', { id: A_COMPANY }, { query: probeRead, route: '/graphql' });
  await o.step('playground-key', 'it makes a key', playing, 'CreateApiKey', { input: { name: 'By the playground', expiresAt: inDays(30), roleId: keyRole } });

  const hooks = ['webhooks', admin, 'GetWebhooks'];
  await o.step('webhook-list', 'the webhooks', admin, 'GetWebhooks', {}, { rows: false });
  let hook;
  const form = { targetUrl: 'https://hooks.example.com/in', operations: ['company.created', '*.updated'], description: 'Made by the observation', secret: secret(`hook-${crypto.randomUUID()}`, 'webhook secret'), roleId: ROLE.admin };
  const H = (name, title, input, more) => o.step(name, title, admin, 'CreateWebhook', { input }, { reads: [hooks], names: (d) => { if (d?.id) { hook ??= d.id; o.name(d.id, `webhook of the case ${name}`); } }, ...more });
  await H('webhook-create', 'a webhook, as the screen sends it', form);
  await H('webhook-create-same', 'the same address again', form);
  await H('webhook-create-bad-url', 'not an address', { ...form, targetUrl: 'not a url' });
  await H('webhook-create-host-only', 'an address without a scheme', { ...form, targetUrl: 'hooks.example.com/x' });
  await H('webhook-create-ftp', 'an address of another scheme', { ...form, targetUrl: 'ftp://hooks.example.com/x' });
  await H('webhook-create-private', 'an address of this machine', { ...form, targetUrl: 'http://127.0.0.1:9/x' });
  await H('webhook-create-no-operations', 'no operations', { ...form, operations: [] });
  await H('webhook-create-odd-operation', 'an operation that does not exist', { ...form, operations: ['company.painted'] });
  await H('webhook-create-no-secret', 'no secret and no description', { targetUrl: form.targetUrl, operations: ['*.*'], roleId: ROLE.admin });
  await H('webhook-create-no-role', 'a role that does not exist', { ...form, roleId: NONE });
  await o.step('webhook-get', 'one webhook', admin, 'GetWebhook', { id: hook }, { rows: false });
  await o.step('webhook-get-unknown', 'one that does not exist', admin, 'GetWebhook', { id: NONE }, { rows: false });
  const V = (name, title, update, id_ = hook) => o.step(name, title, admin, 'UpdateWebhook', { input: { id: id_, update } }, { reads: [hooks] });
  await V('webhook-update', 'changed, as the screen sends it (every value)', { ...form, targetUrl: 'https://hooks.example.com/other', operations: ['*.*'] });
  await V('webhook-update-one', 'one value', { description: null });
  await V('webhook-update-bad-url', 'not an address', { targetUrl: 'not a url' });
  await V('webhook-update-nothing', 'nothing', {});
  await V('webhook-update-unknown', 'one that does not exist', { description: 'x' }, NONE);
  await o.step('webhook-delete', 'deleted', admin, 'DeleteWebhook', { id: hook }, { reads: [hooks] });
  await o.step('webhook-delete-again', 'a second time', admin, 'DeleteWebhook', { id: hook });

  o.unwatch();
  await o.whoMay('who-list', 'who may read the keys', 'GetApiKeys', {});
  await o.whoMay('who-get', 'who may read one key', 'GetApiKey', { input: { id: DEMO_KEY } });
  await o.whoMay('who-roles', 'who may read the roles for keys', 'GetApiKeyRoles', {});
  await o.whoMay('who-create', 'who may make a key', 'CreateApiKey', (c) => ({ input: { name: `Key of ${c}`, expiresAt: inDays(1), roleId: keyRole } }), { undo: async (c, body) => { await admin.post('RevokeApiKey', { input: { id: body.data.createApiKey.id } }); } });
  await o.whoMay('who-token', 'who may make a token (no such key)', 'GenerateApiKeyToken', { apiKeyId: NONE, expiresAt: inDays(1) });
  await o.whoMay('who-update', 'who may change a key (no such key)', 'UpdateApiKey', { input: { id: NONE, name: 'x' } });
  await o.whoMay('who-revoke', 'who may revoke a key (no such key)', 'RevokeApiKey', { input: { id: NONE } });
  await o.whoMay('who-playground', 'who may have a playground token', 'GeneratePlaygroundToken', {});
  await o.whoMay('who-webhooks', 'who may read the webhooks', 'GetWebhooks', {});
  await o.whoMay('who-webhook-create', 'who may make a webhook', 'CreateWebhook', { input: { targetUrl: 'https://hooks.example.com/who', operations: ['*.*'], roleId: keyRole } }, { undo: async (c, body) => { await admin.post('DeleteWebhook', { id: body.data.createWebhook.id }); } });
  await o.whoMay('who-webhook-update', 'who may change a webhook (none such)', 'UpdateWebhook', { input: { id: NONE, update: { description: 'x' } } });
  await o.whoMay('who-webhook-delete', 'who may delete a webhook (none such)', 'DeleteWebhook', { id: NONE });
};
const jwtPart = (token, i) => { try { return JSON.parse(Buffer.from(token.split('.')[i], 'base64url').toString('utf8')); } catch { return null; } };
// The times of a token as lengths: the end is counted from the start, to five minutes.
const claimsOf = (token) => {
  const { iat, exp, ...payload } = jwtPart(token, 1);
  return { claims: { header: jwtPart(token, 0), payload: { ...payload, iat: '<now>', exp: `<iat + ${Math.round((exp - iat) / 300) * 5} minutes>` } } };
};

// ---- 6. sessions, passwords, impersonation ----------------------------------------------------------------------------------------------

const sessions = async (o) => {
  const ada = people.ada ?? await adaAgain(o);
  const admin = await o.client('admin');
  const nobody = await o.client('nobody');
  const browser = async (label) => { const c = new Client(label); const r = await c.signIn(ada.email, ada.password); if (!r.exchange?.body?.data) throw new Error(`${label}: no session`); return c; };
  ada.client = await browser('ada, first browser');
  const second = await browser('ada, second browser');
  const third = await browser('ada, third browser');
  await o.watch('the second browser', second);
  await o.watch('the third browser', third);
  const list = ['currentUserSessions', ada.client, 'CurrentUserSessions'];
  const { r } = await o.step('list', 'the sessions of the user', ada.client, 'CurrentUserSessions', {}, { rows: false, names: (d) => { (d ?? []).filter((s) => !s.isCurrentSession).forEach((s, i) => o.name(s.id, `other session ${i + 1}`)); (d ?? []).filter((s) => s.isCurrentSession).forEach((s) => o.name(s.id, 'this session')); } });
  const others = r.body.data.currentUserSessions.filter((s) => !s.isCurrentSession);
  // the third browser signed in last
  const [{ id: thirdId }] = await sql('select id from core."userSession" where "userId" = $1 and "revokedAt" is null order by "createdAt" desc limit 1', [ada.userId]);
  await o.step('revoke', 'the third browser is signed out', ada.client, 'RevokeUserSession', { userSessionId: thirdId }, { reads: [list] });
  await o.step('revoke-again', 'a second time', ada.client, 'RevokeUserSession', { userSessionId: thirdId });
  await o.step('revoke-unknown', 'one that does not exist', ada.client, 'RevokeUserSession', { userSessionId: NONE });
  await o.step('revoke-foreign', "another user's", admin, 'RevokeUserSession', { userSessionId: others[0].id });
  await o.step('revoked-read', 'the revoked browser reads', third, 'GetCurrentUser', {});
  await o.step('revoked-records', 'the revoked browser reads a company', third, 'Probe', { id: A_COMPANY }, { query: probeRead, route: '/graphql' });
  await o.step('revoke-others', 'every other browser is signed out', ada.client, 'RevokeAllOtherUserSessions', {}, { reads: [list] });
  await o.step('revoke-others-none', 'when there is no other', ada.client, 'RevokeAllOtherUserSessions', {});
  await o.step('revoked-second', 'the second browser reads', second, 'GetCurrentUser', {});
  const [{ id: own }] = await sql('select id from core."userSession" where "userId" = $1 and "revokedAt" is null order by "createdAt" desc limit 1', [ada.userId]);
  o.unwatch();
  await o.step('revoke-own', 'its own session', ada.client, 'RevokeUserSession', { userSessionId: own });
  await o.step('revoke-own-read', 'and the read after it', ada.client, 'GetCurrentUser', {});

  // the password
  const P = (id, title, variables, more) => o.step(id, title, nobody, 'EmailPasswordResetLink', variables, { mails: 0, ...more });
  ada.client = await browser('ada, first browser');
  let token; const grab = (m) => { token = /\/reset-password\/([\w-]+)/.exec(m?.html ?? '')?.[1]; };
  let sent = await P('reset-link', 'the sign-in screen asks for a reset link', { email: ada.email, workspaceId: APPLE }, { mails: 1 });
  grab(sent.mail[0]); const first = token;
  await P('reset-link-unknown', 'for an address nobody has', { email: 'nobody.at.all@example.com', workspaceId: APPLE });
  await P('reset-link-no-workspace', 'without a workspace', { email: ada.email }, { mails: 1 }).then((s) => { if (s.mail[0]) { grab(s.mail[0]); } });
  await P('reset-link-other-workspace', 'for a workspace that does not exist', { email: ada.email, workspaceId: NONE }, { mails: 1 }).then((s) => grab(s.mail[0]));
  await P('reset-link-bad', 'for something that is not an address', { email: 'not-an-address', workspaceId: APPLE });
  await o.step('reset-first', 'the first token, after a second was sent', nobody, 'ValidatePasswordResetToken', { token: first }, { rows: false });
  await o.step('reset-valid', 'the last token', nobody, 'ValidatePasswordResetToken', { token }, { rows: false });
  await o.step('reset-invalid', 'a token that does not exist', nobody, 'ValidatePasswordResetToken', { token: 'f'.repeat(64) }, { rows: false });
  await o.step('reset-weak', 'a password of five characters', nobody, 'UpdatePasswordViaResetToken', { token, newPassword: 'short' });
  const old = ada.password; ada.password = newPassword();
  await o.step('reset', 'the new password', nobody, 'UpdatePasswordViaResetToken', { token, newPassword: ada.password }, { mails: 1 });
  await o.step('reset-again', 'the token a second time', nobody, 'UpdatePasswordViaResetToken', { token, newPassword: newPassword() });
  await o.step('reset-session', 'a session that was open before', ada.client, 'GetCurrentUser', {}, { rows: false, answer: (b) => (b?.data ? { data: 'given' } : b) });
  await o.step('reset-sign-in-old', 'signing in with the old password', new Client('a new browser'), 'GetLoginTokenFromCredentials', { email: ada.email, password: old, origin: ORIGIN });
  await o.step('reset-sign-in-new', 'signing in with the new one', new Client('a new browser'), 'GetLoginTokenFromCredentials', { email: ada.email, password: ada.password, origin: ORIGIN });
  ada.client = await browser('ada');
  await o.step('reset-from-profile', 'the profile screen asks for the own link', admin, 'EmailPasswordResetLink', { email: 'jane.austen@apple.dev', workspaceId: APPLE }, { mails: 1 }).then((s) => grab(s.mail[0]));
  await sql('update core."appToken" set "expiresAt" = now() - interval \'1 minute\' where "userId" = $1 and type = \'PASSWORD_RESET_TOKEN\' and "revokedAt" is null', [USER.jane]);
  await o.step('reset-run-out', 'a token that has run out (its time was set back in the database)', nobody, 'ValidatePasswordResetToken', { token }, { rows: false });

  // impersonation
  const scott = await o.client('impersonate-only');
  const asked = (id, title, client, userId, more) => o.step(id, title, client, 'Impersonate', { userId, workspaceId: APPLE }, more);
  await asked('impersonate-admin', 'a member with that right only asks to be the administrator', scott, USER.jane);
  await asked('impersonate-self', 'to be itself', scott, '20202020-1111-4a01-8001-000000000001');
  await asked('impersonate-unknown', 'to be a user that does not exist', scott, NONE);
  await asked('impersonate-server-admin', 'to be a member who is an administrator of the server', scott, USER.jony);
  const got = await asked('impersonate', 'to be a member', scott, HEATHER.user);
  if (got.data?.loginToken?.token) {
    await o.step('impersonate-session', 'the login token becomes the session of the same browser', scott, 'getAuthTokensFromLoginToken', { loginToken: got.data.loginToken.token, origin: ORIGIN });
    await o.step('impersonated-read', 'who it is now', scott, 'GetCurrentUser', {}, { rows: false });
    await o.step('impersonated-sessions', 'the sessions it sees', scott, 'CurrentUserSessions', {}, { rows: false });
    await o.step('impersonated-settings', 'a setting of the member', scott, 'UpdateWorkspaceMemberSettings', { input: { workspaceMemberId: HEATHER.member, update: { jobTitle: 'Impersonated' } } });
    await o.step('impersonated-email', 'the address of the member', scott, 'UpdateUserEmail', { newEmail: 'x@example.com' });
    await o.step('impersonated-delete', 'the account of the member', scott, 'DeleteUserAccount', {});
    await o.step('impersonated-playground', 'a playground token', scott, 'GeneratePlaygroundToken', {});
    await o.step('impersonated-again', 'a further impersonation', scott, 'Impersonate', { userId: USER.phil, workspaceId: APPLE });
    await o.step('impersonate-stop', 'and back', scott, 'StopImpersonation', {});
    await o.step('impersonate-stopped-read', 'who it is then', scott, 'GetCurrentUser', {}, { rows: false, answer: (b) => ({ email: b?.data?.currentUser?.email, errors: b?.errors }) });
  }
  await o.step('impersonate-stop-none', 'back when there is none', scott, 'StopImpersonation', {});
  await asked('impersonate-by-admin', 'the administrator asks to be a member', admin, USER.jony);
  await o.step('impersonate-forbid', 'the workspace forbids it', admin, 'UpdateWorkspace', { input: { allowImpersonation: false } });
  await asked('impersonate-forbidden', 'and it is asked again', scott, HEATHER.user);
  await o.step('impersonate-allow', 'allowed again', admin, 'UpdateWorkspace', { input: { allowImpersonation: true } });
  await o.whoMay('who-impersonate', 'who may (a user that does not exist)', 'Impersonate', { userId: NONE, workspaceId: APPLE });
  await o.whoMay('who-sessions', 'who may read its sessions', 'CurrentUserSessions', {});
  await o.whoMay('who-revoke', 'who may sign a session out (none such)', 'RevokeUserSession', { userSessionId: NONE });
  await o.whoMay('who-revoke-others', 'who may sign the others out', 'RevokeAllOtherUserSessions', {});
  await o.whoMay('who-stop', 'who may stop an impersonation (there is none)', 'StopImpersonation', {});
};

// ---- 7. sign-up, verification, first steps, and one call of each thing that is not of this package -----------------------------------------

const setConfig = async (o, key, value) => {
  const admin = await o.client('admin');
  const query = value === undefined ? 'mutation D($key: String!) { deleteDatabaseConfigVariable(key: $key) }' : 'mutation C($key: String!, $value: JSON!) { createDatabaseConfigVariable(key: $key, value: $value) }';
  const r = await admin.post(value === undefined ? 'D' : 'C', { key, value }, { query, route: '/admin-panel' });
  if (r.body?.errors || !r.body?.data) throw new Error(`setting ${key}: ${JSON.stringify(r.body).slice(0, 300)}`);
  await o.pause(20000); // both processes read these settings again every 15 seconds
};
const signUp = async (o) => {
  const admin = await o.client('admin');
  const nobody = await o.client('nobody');
  const hugo = person('hugo');
  await o.note('settings', 'how this installation is set (its own environment and defaults)', { settings: { IS_MULTIWORKSPACE_ENABLED: 'false (default)', IS_WORKSPACE_CREATION_LIMITED_TO_SERVER_ADMINS: 'true (default)', IS_EMAIL_VERIFICATION_REQUIRED: 'false (default)', EMAIL_DRIVER: 'LOGGER (default)' } });
  await o.step('closed', 'sign-up without a workspace while one exists', hugo.client, 'SignUp', { email: hugo.email, password: hugo.password, locale: 'en' });
  await o.step('closed-known', 'the same for a known address', new Client('a new browser'), 'SignUp', { email: 'jony.ive@apple.dev', password: o.demoPassword, locale: 'en' });
  await o.step('closed-new-workspace', 'a new workspace asked by an administrator of the server', admin, 'SignUpInNewWorkspace', { input: { displayName: 'Second', subdomain: 'second' } });
  await o.step('closed-new-workspace-member', 'the same by a member of one workspace', (people.ada ?? await adaAgain(o)).client, 'SignUpInNewWorkspace', { input: { displayName: 'Second', subdomain: 'second' } });
  await o.step('closed-defaults', 'the proposed name of a new workspace', admin, 'GetWorkspaceCreationDefaults', {}, { rows: false });
  await o.step('activate-active', 'activation of a workspace that is active', admin, 'ActivateWorkspace', { input: {} });
  await o.step('resend-not-needed', 'the verification mail while none is needed', nobody, 'ResendEmailVerificationToken', { email: 'jony.ive@apple.dev', origin: ORIGIN });
  await o.step('exists-unknown', 'an address nobody has', nobody, 'CheckUserExists', { email: 'nobody.at.all@example.com' }, { rows: false });
  await o.step('exists-known', 'a known one', nobody, 'CheckUserExists', { email: 'jony.ive@apple.dev' }, { rows: false });
  await o.step('exists-upper', 'the same in upper case', nobody, 'CheckUserExists', { email: 'JONY.IVE@APPLE.DEV' }, { rows: false });
  await o.step('exists-malformed', 'something that is no address', nobody, 'CheckUserExists', { email: 'x' }, { rows: false });

  // the same installation with verified addresses required
  await setConfig(o, 'IS_EMAIL_VERIFICATION_REQUIRED', true);
  const [{ hash }] = await sql('select "inviteHash" as hash from core.workspace where id = $1', [APPLE]); secret(hash, 'inviteHash');
  const joined = await o.step('verify-sign-up', 'with verification on: sign-up by the public link', hugo.client, 'SignUpInWorkspace', { email: hugo.email, password: hugo.password, workspaceInviteHash: hash, workspaceId: APPLE, locale: 'en' }, { mails: 1, names: () => member(o, hugo).catch(() => {}) });
  let token = linkToken(joined.mail[0], 'emailVerificationToken');
  if (joined.data?.loginToken?.token) await exchange(o, 'verify-early-session', hugo, joined.data.loginToken.token);
  await o.step('verify-early-sign-in', 'signing in before it is verified', new Client('hugo, a new browser'), 'GetLoginTokenFromCredentials', { email: hugo.email, password: hugo.password, origin: ORIGIN });
  await o.step('verify-resend', 'the mail asked again at once', nobody, 'ResendEmailVerificationToken', { email: hugo.email, origin: ORIGIN });
  await sql('update core."appToken" set "createdAt" = now() - interval \'5 minutes\', "expiresAt" = now() + interval \'55 minutes\' where type = \'EMAIL_VERIFICATION_TOKEN\' and "revokedAt" is null and "deletedAt" is null and "userId" = $1', [hugo.userId]);
  await o.step('verify-resend-later', 'the mail asked again five minutes later (the time was set back in the database)', nobody, 'ResendEmailVerificationToken', { email: hugo.email, origin: ORIGIN }, { mails: 1 }).then((s) => { token = linkToken(s.mail[0], 'emailVerificationToken') ?? token; });
  await o.step('verify-resend-verified', 'for an address that is verified', nobody, 'ResendEmailVerificationToken', { email: 'jony.ive@apple.dev', origin: ORIGIN });
  await o.step('verify-resend-unknown', 'for an address nobody has', nobody, 'ResendEmailVerificationToken', { email: 'nobody.at.all@example.com', origin: ORIGIN });
  const V = (id, title, variables, client = hugo.client) => o.step(id, title, client, 'VerifyEmailAndGetLoginToken', { emailVerificationToken: token, email: hugo.email, origin: ORIGIN, ...variables });
  await V('verify-wrong', 'a token that does not exist', { emailVerificationToken: 'f'.repeat(64) });
  await V('verify-wrong-email', 'the token with another address', { email: 'jony.ive@apple.dev' });
  const verified = await V('verify', 'the token of the mail', {});
  if (verified.data?.loginToken?.token) await exchange(o, 'verify-session', hugo, verified.data.loginToken.token);
  await V('verify-again', 'the same a second time', {}, new Client('hugo, a new browser'));
  await o.step('verify-agnostic', 'the same without a workspace', new Client('hugo, a new browser'), 'VerifyEmailAndGetWorkspaceAgnosticToken', { emailVerificationToken: token, email: hugo.email });
  const changed = await o.step('verify-email-change', 'with verification on: the member changes its address', hugo.client, 'UpdateUserEmail', { newEmail: 'hugo.new@example.com', verifyEmailRedirectPath: '/settings/profile' }, { mails: 1, settle: 3000, reads: [me(hugo.client)] });
  const changeToken = linkToken(changed.mail[0], 'emailVerificationToken');
  if (changeToken) await o.step('verify-email-change-done', 'and follows the mail', hugo.client, 'VerifyEmailAndGetLoginToken', { emailVerificationToken: changeToken, email: 'hugo.new@example.com', origin: ORIGIN }, { until: hasAddress('hugo.new@example.com'), reads: [me(hugo.client)] });
  await setConfig(o, 'IS_EMAIL_VERIFICATION_REQUIRED', undefined);

  // accounts
  await o.step('delete-account-admin', 'the only administrator deletes its account', admin, 'DeleteUserAccount', {});
  await o.step('delete-account', 'a member deletes its account', hugo.client, 'DeleteUserAccount', {}, { settle: 3000 });
  await o.pause(65000);
  await o.step('delete-account-read', 'and reads afterwards', hugo.client, 'GetCurrentUser', {}, { rows: false });
  await o.step('delete-account-sign-in', 'and signs in', new Client('hugo, a new browser'), 'GetLoginTokenFromCredentials', { email: 'hugo.new@example.com', password: hugo.password, origin: ORIGIN });
  await o.step('delete-account-exists', 'and the address afterwards', nobody, 'CheckUserExists', { email: 'hugo.new@example.com' }, { rows: false });
  await o.whoMay('who-delete-account', 'who may not delete an account at all', 'DeleteUserAccount', {}, { callers: ['api key', 'nobody'] });
};

const DOC = (kind, name, args, call) => `${kind} ${name}${args} {\n  ${call}\n}`;
const notHere = async (o) => {
  const admin = await o.client('admin');
  const nobody = await o.client('nobody');
  const own = 'a document of our own: the one of the frontend lies in a file we do not open';
  const X = (id, title, operation, variables = {}, more = {}) => o.step(id, title, admin, operation, variables, more);
  await X('sso-list', 'single sign-on: the providers', 'GetSSO', {}, { query: DOC('query', 'GetSSO', '', 'getSSOIdentityProviders {\n    id\n    name\n    type\n    status\n    issuer\n  }'), documentName: own });
  await X('sso-oidc', 'a provider of OpenID Connect', 'NewOIDC', { input: { name: 'x', issuer: 'https://id.example.com', clientID: 'x', clientSecret: 'x' } }, { query: DOC('mutation', 'NewOIDC', '($input: SetupOIDCSsoInput!)', 'createOIDCIdentityProvider(input: $input) {\n    id\n    name\n    type\n    status\n    issuer\n  }'), documentName: own });
  await X('sso-saml', 'a provider of SAML', 'NewSAML', { input: { id: NONE, name: 'x', issuer: 'https://id.example.com', ssoURL: 'https://id.example.com/sso', certificate: 'x' } }, { query: DOC('mutation', 'NewSAML', '($input: SetupSAMLSsoInput!)', 'createSAMLIdentityProvider(input: $input) {\n    id\n    name\n    type\n    status\n    issuer\n  }'), documentName: own });
  await o.step('sso-url', 'the address of a provider, asked by the sign-in screen', nobody, 'Url', { input: { identityProviderId: NONE } }, { query: DOC('mutation', 'Url', '($input: GetAuthorizationUrlForSSOInput!)', 'getAuthorizationUrlForSSO(input: $input) {\n    id\n    type\n    authorizationURL\n  }'), documentName: own });
  await X('domains', 'approved domains: the list', 'GetApprovedAccessDomains');
  await X('domains-create', 'approved domains: a new one', 'CreateApprovedAccessDomain', { input: { domain: 'example.com', email: 'jane.austen@example.com' } }, { mails: 0 });
  await X('domains-validate', 'approved domains: a wrong token', 'ValidateApprovedAccessDomain', { input: { validationToken: 'x', approvedAccessDomainId: NONE } });
  await X('domains-delete', 'approved domains: one that does not exist', 'DeleteApprovedAccessDomain', { input: { id: NONE } });
  await X('billing-plans', 'billing: the plans', 'BillingPlans');
  await X('billing-portal', 'billing: the portal', 'BillingPortalSession', { returnUrlPath: '/settings/billing' });
  await X('billing-checkout', 'billing: a checkout', 'CheckoutSession', { recurringInterval: 'Month', plan: 'PRO', requirePaymentMethod: true });
  await X('two-factor-start', 'two-factor sign-in: a signed-in user starts', 'initiateOTPProvisioningForAuthenticatedUser');
  await X('two-factor-verify', 'two-factor sign-in: a wrong code', 'verifyTwoFactorAuthenticationMethodForAuthenticatedUser', { otp: '000000' });
  await X('two-factor-delete', 'two-factor sign-in: a method that does not exist', 'deleteTwoFactorAuthenticationMethod', { twoFactorAuthenticationMethodId: NONE });
  await X('two-factor-codes', 'two-factor sign-in: backup codes', 'generateTwoFactorAuthenticationBackupCodes', { otp: '000000' });
  await X('two-factor-codes-status', 'two-factor sign-in: how many are left', 'twoFactorAuthenticationBackupCodeStatus');
  await o.step('two-factor-sign-in', 'two-factor sign-in: a code with a login token that is none', nobody, 'getAuthTokensFromOTP', { loginToken: 'x', otp: '000000', origin: ORIGIN });
  await X('getting-started', 'the first-steps list', 'GettingStartedProgress');
  await X('getting-started-update', 'the first-steps list: hidden', 'UpdateGettingStarted', { input: { isHidden: true } });
  await X('getting-started-previews', 'the first-steps list: previews of workflows', 'GettingStartedWorkflowPreviews');
  await X('embedding-camera', 'a permission of an embedding page', 'UpdateWorkspaceIframeMediaPermissions', { input: { origin: 'https://portal.example.com', microphone: true, camera: false } });
  await X('admin-panel', 'the admin panel: one setting', 'One', { key: 'IS_MULTIWORKSPACE_ENABLED' }, { route: '/admin-panel', query: 'query One($key: String!) { getDatabaseConfigVariable(key: $key) { name value source } }', documentName: 'a shorter selection than the screen has' });
};

// ---- 8. the workspaces are deleted, and the first person of an empty installation makes one --------------------------------------------------

const schemaTables = async (schema) => (await sql('select table_name as t from information_schema.tables where table_schema = $1 order by 1', [schema])).map((x) => x.t);
// The worker goes on filling these after the answer: the hidden roles of the memberships, snapshots, access groups.
const BY_THE_WORKER = /^core\.(role\w*|objectPermission|fieldPermission|rowLevel\w+|metricSnapshot|deferredWorkspaceOperation)$|\.(accessGroup\w*|timelineActivity)$/;
const contentsOf = async (workspaceId) => {
  const [w] = await sql('select * from core.workspace where id = $1', [workspaceId]);
  const columns = (await sql(`select c.table_name as t from information_schema.columns c join information_schema.tables x on x.table_schema = c.table_schema and x.table_name = c.table_name and x.table_type = 'BASE TABLE' where c.table_schema = 'core' and c.column_name = 'workspaceId' order by 1`)).map((x) => x.t);
  const core = {};
  for (const t of columns.filter((x) => !BY_THE_WORKER.test(`core.${x}`))) { const [{ n }] = await sql(`select count(*)::int as n from core."${t}" where "workspaceId" = $1`, [workspaceId]); if (n) core[t] = n; }
  const records = {};
  for (const t of (await schemaTables(w.databaseSchema)).filter((x) => !BY_THE_WORKER.test(`workspace.${x}`))) { const [{ n }] = await sql(`select count(*)::int as n from "${w.databaseSchema}"."${t}"`); records[t] = n; }
  const q = (text) => sql(text, [workspaceId]);
  return {
    workspace: w, 'rows of core by table': core, 'records by table': records,
    objects: (await q('select o."nameSingular", o."isSystem", o."isActive", o."isRemote", o."isSearchable", (select count(*)::int from core."fieldMetadata" f where f."objectMetadataId" = o.id) as fields from core."objectMetadata" o where o."workspaceId" = $1 order by 1')).map((x) => `${x.nameSingular}: ${x.fields} fields${x.isSystem ? ', system' : ''}${x.isActive ? '' : ', inactive'}${x.isSearchable ? ', searchable' : ''}`),
    views: (await q('select v.name, v.type, v.key, v."isPrivate", v.position, o."nameSingular", (select count(*)::int from core."viewField" f where f."viewId" = v.id) as fields from core.view v join core."objectMetadata" o on o.id = v."objectMetadataId" where v."workspaceId" = $1 order by o."nameSingular", v.position, v.name')).map((x) => `${x.nameSingular}: ${x.name} (${x.type}, key ${x.key}${x.isPrivate ? ', private' : ''}, position ${x.position}, ${x.fields} fields)`),
    roles: await q('select label, description, icon, "isEditable", "canUpdateAllSettings", "canAccessAllTools", "canReadAllObjectRecords", "canUpdateAllObjectRecords", "canSoftDeleteAllObjectRecords", "canDestroyAllObjectRecords", "canBeAssignedToUsers", "canBeAssignedToAgents", "canBeAssignedToApiKeys" from core.role where "workspaceId" = $1 and not "isSystemSideEffect" order by label'),
    applications: (await q('select * from core.application where "workspaceId" = $1 order by name')).map((x) => ({ name: x.name, version: x.version, sourceType: x.sourceType, canBeUninstalled: x.canBeUninstalled })),
    flags: await q('select key, value from core."featureFlag" where "workspaceId" = $1 order by key'),
    'navigation menu': (await q('select n.type, n.name, n.position, o."nameSingular", v.name as view from core."navigationMenuItem" n left join core.view v on v.id = n."viewId" left join core."objectMetadata" o on o.id = coalesce(n."targetObjectMetadataId", v."objectMetadataId") where n."workspaceId" = $1 order by n.position, n.name nulls last, o."nameSingular"')),
  };
};

const newWorkspace = async (o) => {
  const admin = await o.client('admin');
  const jony = await o.client('member');
  const nobody = await o.client('nobody');
  await o.watch('the same user, second session', await o.another('admin'));
  await o.watch('a member', await o.another('member'));
  await o.step('delete-first', 'the workspace is deleted by its administrator', admin, 'DeleteCurrentWorkspace', {}, { settle: 6000 });
  await o.step('deleted-admin-read', 'the browser of the administrator reads', admin, 'GetCurrentUser', {}, { rows: false });
  await o.step('deleted-member-read', 'the browser of a member of another workspace too', jony, 'GetCurrentUser', {}, { rows: false });
  await o.step('deleted-member-records', 'and a company', jony, 'Probe', { id: A_COMPANY }, { query: probeRead, route: '/graphql' });
  await o.step('deleted-key', 'the API key', await o.client('api key'), 'Probe', { id: A_COMPANY }, { query: probeRead, route: '/graphql' });
  await o.step('deleted-public', 'the public data of the address of the server', nobody, 'GetPublicWorkspaceDataByDomain', { origin: ORIGIN }, { rows: false });
  await o.step('deleted-sign-in-single', 'a member of that workspace only signs in', new Client('a new browser'), 'GetLoginTokenFromCredentials', { email: 'heather.rivera187@apple.dev', password: o.demoPassword, origin: ORIGIN });
  o.unwatch();
  for (const c of ['admin', 'member', 'guest', 'demo']) o.forget(c);
  const tim = await o.client('demo');
  await o.step('second-read', 'a member of both signs in: where it is now', tim, 'GetCurrentUser', {}, { rows: false });
  await o.step('delete-second', 'the last workspace is deleted', tim, 'DeleteCurrentWorkspace', {}, { settle: 6000 });
  const [{ n }] = await sql(`select count(*)::int as n from core.workspace where "deletedAt" is null`);
  if (n > 0) throw new Error('a workspace is left: the way of a first person cannot be seen');
  await o.step('empty-public', 'the public data of an installation without a workspace', nobody, 'GetPublicWorkspaceDataByDomain', { origin: ORIGIN }, { rows: false });

  const iris = person('iris');
  await o.step('first-exists', 'the first person: is the address known', iris.client, 'CheckUserExists', { email: iris.email }, { rows: false });
  await o.step('first-weak', 'a password of five characters', iris.client, 'SignUp', { email: iris.email, password: 'short', locale: 'en' });
  await o.step('first-sign-up', 'signs up without a workspace', iris.client, 'SignUp', { email: iris.email, password: iris.password, locale: 'en' }, { names: async () => { const [u] = await sql('select id from core."user" where email = $1', [iris.email]); o.name(u?.id, 'user of iris'); } });
  await o.step('first-again', 'the same a second time', new Client('iris, a new browser'), 'SignUp', { email: iris.email, password: iris.password, locale: 'en' });
  await o.step('first-read', 'reads itself', iris.client, 'GetCurrentUser', {}, { rows: false });
  await o.step('first-defaults', 'the proposed name', iris.client, 'GetWorkspaceCreationDefaults', {}, { rows: false });
  await o.step('first-no-name', 'a workspace without a name', iris.client, 'SignUpInNewWorkspace', { input: { displayName: '', subdomain: 'orchard' } });
  const settled = { settle: 3000, names: async (d) => { o.name(d?.workspace?.id, 'the new workspace'); await member(o, iris).catch(() => {}); } };
  let made = await o.step('first-bad-subdomain', 'with a subdomain that may not be', iris.client, 'SignUpInNewWorkspace', { input: { displayName: 'Orchard', subdomain: 'Not valid!' } }, settled);
  if (!made.data?.loginToken?.token) made = await o.step('first-workspace', 'a workspace', iris.client, 'SignUpInNewWorkspace', { input: { displayName: 'Orchard', subdomain: 'orchard' } }, settled);
  if (!made.data?.loginToken?.token) throw new Error('no new workspace');
  await exchange(o, 'first-session', iris, made.data.loginToken.token);
  await o.step('first-before-activation', 'reads itself before the activation', iris.client, 'GetCurrentUser', {}, { rows: false });
  const outsider = person('kurt');
  await o.step('second-closed', 'a second person signs up now', outsider.client, 'SignUp', { email: outsider.email, password: outsider.password, locale: 'en' });
  await o.step('activate', 'the activation', iris.client, 'ActivateWorkspace', { input: {} }, { settle: 8000 });
  const id = made.data.workspace.id;
  await member(o, iris);
  await o.step('activate-again', 'a second time', iris.client, 'ActivateWorkspace', { input: {} });
  await o.step('activated-read', 'reads itself after it', iris.client, 'GetCurrentUser', {}, { rows: false });
  await o.note('contents', 'what the new workspace holds', { contents: await contentsOf(id) });
  const S = (name, title, operation, variables, more) => o.step(name, title, iris.client, operation, variables, { reads: [me(iris.client)], ...more });
  await S('step-back-first', 'one step back at the first step', 'GoBackToPreviousOnboardingStep', {});
  await S('step-skip-sync', 'the step of the mail account is skipped', 'SkipSyncEmailOnboardingStep', { isAutoSkipped: false });
  await S('step-back', 'one step back', 'GoBackToPreviousOnboardingStep', {});
  await S('step-skip-sync-again', 'and skipped again', 'SkipSyncEmailOnboardingStep', { isAutoSkipped: true });
  await S('step-profile', 'the step of the profile', 'UpdateWorkspaceMemberSettings', { input: { workspaceMemberId: iris.memberId, update: { name: { firstName: 'Iris', lastName: 'Example' } } } });
  await S('step-company', 'the step of the company', 'EnrichWorkspaceCompany', {});
  await S('step-invite', 'the step of the invitations, with nobody', 'SendInvitations', { emails: [] });
  await S('step-back-end', 'one step back at the end', 'GoBackToPreviousOnboardingStep', {});
  await o.step('getting-started', 'the first-steps list', iris.client, 'GettingStartedProgress', {}, { rows: false });
  await o.step('workspace-public', 'the public data of the address of the server', nobody, 'GetPublicWorkspaceDataByDomain', { origin: ORIGIN }, { rows: false });
};

export const PHASES = {
  profile: { about: 'Profile and preferences of a member, the address of a user.', run: profile },
  workspace: { about: 'Settings of the workspace, its subdomain, the public flags of the lab.', run: workspace },
  invitations: { about: 'Invitations, the way of an invited person into the workspace, the role of a member, taking a member away.', run: invitations },
  roles: { about: 'Roles and their permissions, with one read and one write of a member after each change.', run: roles },
  keys: { about: 'API keys, the playground token, webhooks.', run: keys },
  sessions: { about: 'Sessions, the reset of a password, impersonation.', run: sessions },
  'sign-up': { about: 'Sign-up while it is closed, verified addresses, deleting an account.', run: signUp },
  'not-here': { about: 'One call of each thing that is not of this package, on the plain build.', run: notHere },
  'new-workspace': { about: 'Both workspaces deleted, then the first person of an empty installation and the workspace it makes.', run: newWorkspace },
};
