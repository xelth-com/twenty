// The product area of a frontend operation (WP-085), by its name: the rows of the table in docs/notes/surface.md. The first line that
// matches decides; a third element names operations a pattern would take by mistake.
const OVERRIDES = {
  'live updates (event stream)': ['OnEventSubscription', 'AddQueryToEventStream', 'RemoveQueryFromEventStream'],
  'billing and enterprise licence': ['UsageQuotaDefinitions', 'UsageQuotaScopeConsumption', 'UsageQuotasWithConsumption'],
  'current user, start-up and workspace settings': ['UpsertWebPushSubscription', 'DismissMaintenanceModeBanner', 'IsMaintenanceModeBannerDismissed', 'SetInboxAttentionPreferences', 'GetInboxAttention'],
  'SSO and security': ['RevokeUserSession', 'RevokeAllOtherUserSessions', 'CurrentUserSessions', 'GetWorkspaceAllowedEmbeddingOrigins', 'UpdateWorkspaceAllowedEmbeddingOrigins'],
  'sign-in and sign-up': ['StopImpersonation'],
  'applications and logic functions': ['authorizeApp', 'ConnectionChecks'],
  'API keys and webhooks': ['GeneratePlaygroundToken'],
  'AI and agents': ['StopGenerate', 'RunSettingsFormAi', 'OpenDirectMessage'],
  'email campaigns and messaging channels out': ['TriggerAddPeopleToMessageListJob', 'DuplicateMessageList'],
  'accounts: mail and calendar': ['CallRecordingIdForCall'],
  'roles, permissions and record sharing': ['SetRecordPrivate'],
};
const AREAS = [
  ['admin panel', (o) => o.endpoint === '/admin-panel'],
  ...Object.entries(OVERRIDES).map(([area, names]) => [area, (o) => names.includes(o.name)]),
  ['geo map', /Address/],
  ['frontend placeholders', /^Empty(Query|Mutation)$/],
  ['billing and enterprise licence', /Billing|Subscription(?!.*Push)|Checkout|Credit|MeteredProduct|Enterprise|SwitchSubscription|SwitchPlan|SetupIntent|Plans\b|BaseProduct|ListPlans|ResourceUsage|UsageAnalytics|UsageLimit/i, ['OnAgentChatEvent']],
  ['SSO and security', /SSO|OIDC|SAML|TwoFactor|twoFactor|OTP|Dpa|ApprovedAccess|EventLog/],
  ['domains (custom, public, emailing)', /Domain/],
  ['API keys and webhooks', /ApiKey|Webhook/],
  ['AI and agents', /Agent|Chat|AiModel|Ai[A-Z]|ToolCall|Skill|McpServer|Mcp[A-Z]|SystemPrompt|ToolIndex|ToolInput|Turn\b|Evaluation|Assistant|BrowsingContext|AI/, ['TestMcpToolStep']],
  ['email campaigns and messaging channels out', /Campaign|MessageTopic|Unsubscri|Suppress|EmailDocument|AppChannel|EmailingSettings/],
  ['workflows', /Workflow|FormStep|ComputeStepOutput|TestHttpRequest|TestMcpToolStep|CodeStep/],
  ['accounts: mail and calendar', /ConnectedAccount|ImapSmtp|MessageChannel|CalendarChannel|MessageFolder|Channel|Timeline(Thread|CalendarEvent)|SendEmail|CalendarEvent|MessageThread|ThreadTitle|DraftEmail|EmailDraft|SyncStatus|ReconnectAccount/],
  ['applications and logic functions', /Application|LogicFunction|Marketplace|FrontComponent|AppToken|AppConnection|Connection(Provider)|Variable|CommandMenuItem|MarketplaceCatalog|PackageJson|AvailablePackages/],
  ['members and invitations', /Invit|WorkspaceMember|Member|UserWorkspace|DeleteUser|InviteHash|UpdateUserEmail/],
  ['roles, permissions and record sharing', /Role|Permission|Sharing|Share|AccessGroup|AccessRequest|RecordAccess|RecordLevel/],
  ['sign-in and sign-up', /SignIn|SignUp|LoginToken|AuthTokens|Password|CheckUserExists|AuthorizationUrl|VerifyEmail|VerificationToken|Passkey|ImpersonationSession|SignOut|RenewToken|TransientToken|PublicWorkspaceData|Impersonate|Captcha|AuthorizeApp|Authenticat/],
  ['onboarding and workspace creation', /Onboard|ActivateWorkspace|NewWorkspace|SkipSync|SkipInvite|SkipBook|BookCall|CreateProfile|GettingStarted|Getstarted|InstallTemplate/i],
  ['current user, start-up and workspace settings', /CurrentUser|ClientConfig|UpdateUser|UserVars|Locale|Workspace(?!Invitation)|TabPresence|Presence|WebPush|InboxNotification|Notification|Banner|MetadataEntit|CollectionHashes|ObjectMetadataItems/],
  ['page layouts and dashboards', /PageLayout|Widget|Dashboard|Chart|BarChart|LineChart|PieChart|FieldsWidget|RecordPageLayout|GroupByData/],
  ['views, filters and sorts', /View|FilterGroup|Filter\b|Sort\b/],
  ['favorites and navigation', /Navigation|Favorite|PinnedCommand/],
  ['data model settings (objects, fields, indexes, validation)', /Object|Field|Index|Relation|Validation|DataModel|Metadata|RecordPath|UniqueValue/],
  ['files, attachments, import and export', /Upload|File|Attachment|Export|Import|Picture|Logo/],
  ['search, timeline and activities', /Search|Timeline|Activity|Activities|Note|Task|Duplicate/i],
  ['lab, feature flags and analytics', /Lab|FeatureFlag|Analytics|TrackEvent|Track|PageView/],
  ['geo map and other', /./],
];

export const AREA_NAMES = [...new Set(AREAS.map(([area]) => area))];
export const areaOf = (o) => AREAS.find(([, match, except]) => (typeof match === 'function' ? match(o) : match.test(o.name) && !except?.includes(o.name)))[0];
