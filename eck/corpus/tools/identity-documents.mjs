// WP-077a: the stock frontend's own documents of the settings of people and access, as it sends them.
//
//   node eck/corpus/tools/identity-documents.mjs <checkout with packages/twenty-front> [--check] [--operations A,B --out <file>]
//
// Reads the frontend's generated documents (syntax trees, fragments already inlined), prints each as Apollo does: `__typename` in every
// selection but an operation's root. Writes `eck/contract/<release>/identity-writes/documents.json`: { operation: { kind, query } }.
// `--check` compares the printer with the recorded requests of `eck/corpus/<release>/`: the text must be the same byte for byte, the order of definitions aside.
import fs from 'node:fs';
import path from 'node:path';
import { CONTRACT_DIR, CORPUS_DIR } from './lib.mjs';

const OPERATIONS = [
  'GetCurrentUser', 'CheckUserExists', 'GetPublicWorkspaceDataByDomain', 'GetLoginTokenFromCredentials', 'GetAuthTokensFromLoginToken', 'SignOut', 'SignIn',
  'UpdateWorkspaceMemberSettings', 'UpdateUserEmail', 'DeleteUserAccount',
  'UpdateWorkspace', 'CheckWorkspaceSubdomainAvailability', 'UpdateLabPublicFeatureFlag', 'DeleteCurrentWorkspace',
  'UpdateWorkspaceAllowedEmbeddingOrigins', 'UpdateWorkspaceIframeMediaPermissions', 'GetWorkspaceAllowedEmbeddingOrigins', 'CheckCustomDomainValidRecords',
  'SendInvitations', 'ResendWorkspaceInvitation', 'DeleteWorkspaceInvitation', 'GetWorkspaceInvitations', 'GetWorkspaceFromInviteHash', 'GetInviteSuggestions',
  'UpdateWorkspaceMemberRole', 'DeleteUserWorkspace', 'GetPublicWorkspaceDataById',
  'GetRoles', 'GetRole', 'CreateOneRole', 'UpdateOneRole', 'DeleteOneRole', 'UpsertObjectPermissions', 'UpsertFieldPermissions', 'UpsertPermissionFlags', 'UpsertRowLevelPermissionRules',
  'AssignRoleToApiKey', 'GetApiKeys', 'GetApiKey', 'GetApiKeyRoles', 'CreateApiKey', 'GenerateApiKeyToken', 'UpdateApiKey', 'RevokeApiKey', 'GeneratePlaygroundToken',
  'GetWebhooks', 'GetWebhook', 'CreateWebhook', 'UpdateWebhook', 'DeleteWebhook',
  'CurrentUserSessions', 'RevokeUserSession', 'RevokeAllOtherUserSessions', 'EmailPasswordResetLink', 'ValidatePasswordResetToken', 'UpdatePasswordViaResetToken',
  'Impersonate', 'StopImpersonation',
  'SignUp', 'SignUpInWorkspace', 'SignUpInNewWorkspace', 'VerifyEmailAndGetLoginToken', 'VerifyEmailAndGetWorkspaceAgnosticToken', 'ResendEmailVerificationToken',
  'GetWorkspaceCreationDefaults', 'ActivateWorkspace', 'GettingStartedProgress', 'UpdateGettingStarted', 'SkipSyncEmailOnboardingStep', 'GoBackToPreviousOnboardingStep',
  'EnrichWorkspaceCompany', 'StartWorkspaceSetupChat', 'GettingStartedWorkflowPreviews',
  'InitiateOtpProvisioning', 'InitiateOtpProvisioningForAuthenticatedUser', 'VerifyTwoFactorAuthenticationMethodForAuthenticatedUser', 'DeleteTwoFactorAuthenticationMethod',
  'GetAuthTokensFromOtp', 'GetAuthTokensFromTwoFactorAuthenticationRecoveryCode', 'GenerateTwoFactorAuthenticationBackupCodes', 'GenerateTwoFactorAuthenticationRecoveryCode',
  'RevokeTwoFactorAuthenticationRecoveryCode', 'TwoFactorAuthenticationBackupCodeStatus', 'TwoFactorAuthenticationRecoveryStatus',
  'CreateApprovedAccessDomain', 'DeleteApprovedAccessDomain', 'ValidateApprovedAccessDomain', 'GetApprovedAccessDomains',
  'BillingPlans', 'BillingPortalSession', 'CheckoutSession',
  'AddQueryToEventStream', 'RemoveQueryFromEventStream', 'OnEventSubscription', 'FindMinimalMetadata', 'ObjectMetadataItems', 'FindManyViews', 'FindManyNavigationMenuItems',
  'FindManyApplications', 'FindAllRecordPageLayouts', 'FindManyCommandMenuItems',
];

const indent = (s) => s.replace(/\n/g, '\n  ');
const block = (list) => (list.length ? `{\n  ${indent(list.join('\n'))}\n}` : '');
const TYPENAME = { kind: 'Field', name: { value: '__typename' } };

// Apollo's rule: every selection set but the root of an operation asks for the type name, once
const withTypeName = (set) => {
  const has = set.selections.some((s) => s.kind === 'Field' && (s.name.value === '__typename' || s.name.value.startsWith('__')));
  return has ? set.selections : [...set.selections, TYPENAME];
};

const print = (n) => {
  switch (n.kind) {
    case 'Document': return n.definitions.map(print).join('\n\n');
    case 'OperationDefinition': {
      const vars = n.variableDefinitions?.length ? `(${n.variableDefinitions.map(print).join(', ')})` : '';
      return `${n.operation} ${n.name.value}${vars} ${block(n.selectionSet.selections.map(print))}`;
    }
    case 'VariableDefinition': return `${print(n.variable)}: ${print(n.type)}${n.defaultValue ? ` = ${print(n.defaultValue)}` : ''}`;
    case 'Variable': return `$${n.name.value}`;
    case 'NamedType': return n.name.value;
    case 'ListType': return `[${print(n.type)}]`;
    case 'NonNullType': return `${print(n.type)}!`;
    case 'SelectionSet': return block(withTypeName(n).map(print));
    case 'Field': {
      const prefix = `${n.alias ? `${n.alias.value}: ` : ''}${n.name.value}`;
      const args = (n.arguments ?? []).map(print);
      let line = prefix + (args.length ? `(${args.join(', ')})` : '');
      if (line.length > 80) line = `${prefix}(\n  ${indent(args.join('\n'))}\n)`;
      return [line, ...(n.directives ?? []).map(print), n.selectionSet ? print(n.selectionSet) : ''].filter(Boolean).join(' ');
    }
    case 'Argument': case 'ObjectField': return `${n.name.value}: ${print(n.value)}`;
    case 'Directive': return `@${n.name.value}${n.arguments?.length ? `(${n.arguments.map(print).join(', ')})` : ''}`;
    case 'FragmentSpread': return `...${n.name.value}`;
    case 'InlineFragment': return ['...', n.typeCondition ? `on ${print(n.typeCondition)}` : '', print(n.selectionSet)].filter(Boolean).join(' ');
    case 'FragmentDefinition': return `fragment ${n.name.value} on ${print(n.typeCondition)} ${print(n.selectionSet)}`;
    case 'IntValue': case 'FloatValue': case 'EnumValue': return n.value;
    case 'StringValue': return JSON.stringify(n.value);
    case 'BooleanValue': return String(n.value);
    case 'NullValue': return 'null';
    case 'ListValue': return `[${n.values.map(print).join(', ')}]`;
    case 'ObjectValue': return `{${n.fields.map(print).join(', ')}}`;
    default: throw new Error(`a syntax this printer does not know: ${n.kind}`);
  }
};

const root = process.argv[2];
const opt = (name, fallback) => { const i = process.argv.indexOf(`--${name}`); return i >= 0 ? process.argv[i + 1] : fallback; };
if (!root) throw new Error('usage: identity-documents.mjs <checkout> [--check]');
const trees = new Map();
for (const line of fs.readFileSync(path.join(root, 'packages/twenty-front/src/generated-metadata/graphql.ts'), 'utf8').split('\n')) {
  const m = /^export const ([A-Za-z0-9]+)Document = (\{.*\}) as unknown as DocumentNode/.exec(line);
  if (m) trees.set(m[1], m[2]);
}

if (process.argv.includes('--check')) {
  const recorded = new Map();
  for (const f of fs.readdirSync(CORPUS_DIR).filter((x) => x.endsWith('.jsonl'))) {
    for (const l of fs.readFileSync(path.join(CORPUS_DIR, f), 'utf8').split('\n').filter(Boolean)) {
      const { request: r } = JSON.parse(l);
      if (r.path === '/metadata' && r.body?.operationName) recorded.set(r.body.operationName, r.body.query);
    }
  }
  // A document whose definitions stand in another order asks the same thing: it is counted apart, not as a difference.
  const definitions = (text) => text.split('\n\n').sort().join('\n\n');
  let same = 0; const reordered = []; const other = [];
  for (const [name, text] of recorded) {
    const tree = trees.get(name[0].toUpperCase() + name.slice(1));
    const mine = tree && print(JSON.parse(tree));
    if (mine === text) same += 1;
    else if (mine && definitions(mine) === definitions(text)) reordered.push(name);
    else other.push(name);
  }
  console.log(`${same} of ${recorded.size} recorded documents printed byte for byte; definitions in another order: ${reordered.join(', ') || 'none'}; other: ${other.join(', ') || 'none'}`);
  process.exit(other.length ? 1 : 0);
}

const out = {};
for (const name of opt('operations')?.split(',') ?? OPERATIONS) {
  const tree = trees.get(name);
  if (!tree) { console.log(`not in the frontend: ${name}`); continue; }
  const doc = JSON.parse(tree);
  const op = doc.definitions.find((d) => d.kind === 'OperationDefinition');
  out[op.name.value] = { kind: op.operation, query: print(doc) };
}
const file = path.resolve(opt('out', path.join(CONTRACT_DIR, 'identity-writes', 'documents.json')));
fs.mkdirSync(path.dirname(file), { recursive: true });
fs.writeFileSync(file, `${JSON.stringify(out, null, 1)}\n`);
console.log(`${Object.keys(out).length} documents`);
