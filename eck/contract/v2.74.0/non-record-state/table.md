#### Run without arguments: 87

| field | key | session | items (key / session) | leaves (key / session) | key = session | corpus uses it |
|---|---|---|--:|--:|---|---|
| currentUserApplicationAuthorizations | FORBIDDEN: This endpoint is not available to this caller | answered | - / 0 | - / 0 | differs: `/errors` | yes (CurrentUserApplicationAuthorizations) |
| workspaceApplicationAuthorizations | FORBIDDEN: This endpoint is not available to this caller | answered | - / 0 | - / 0 | differs: `/errors` | no |
| workspaceApplicationConnectedMemberCounts | FORBIDDEN: This endpoint is not available to this caller | answered | - / 0 | - / 0 | differs: `/errors` | no |
| billingPortalSession | INTERNAL_SERVER_ERROR: No metadata for "BillingSubscriptionEntity" was found. | INTERNAL_SERVER_ERROR: No metadata for "BillingSubscriptionEntity" was found. | - | - | equal | no |
| billingPartnerCode | FORBIDDEN: This endpoint is not available to this caller | INTERNAL_SERVER_ERROR: No metadata for "BillingCustomerEntity" was found. | - | - | differs: `/errors/*/message`, `/errors/*/extensions/code`, `/errors/*/extensions/userFriendlyMessage` | no |
| billingPlans | INTERNAL_SERVER_ERROR: No metadata for "BillingProductEntity" was found. | INTERNAL_SERVER_ERROR: No metadata for "BillingProductEntity" was found. | - | - | equal | no |
| listPlans (deprecated) | INTERNAL_SERVER_ERROR: No metadata for "BillingProductEntity" was found. | INTERNAL_SERVER_ERROR: No metadata for "BillingProductEntity" was found. | - | - | equal | no |
| billingApplicationConnectedAccountOwners | FORBIDDEN: This endpoint is not available to this caller | INTERNAL_SERVER_ERROR: No metadata for "BillingSubscriptionEntity" was found. | - | - | differs: `/errors/*/message`, `/errors/*/extensions/code`, `/errors/*/extensions/userFriendlyMessage` | no |
| getResourceCreditUsage | INTERNAL_SERVER_ERROR: No metadata for "BillingSubscriptionEntity" was found. | INTERNAL_SERVER_ERROR: No metadata for "BillingSubscriptionEntity" was found. | - | - | equal | no |
| enterprisePortalSession | FORBIDDEN: This endpoint is not available to this caller | null | - | - | differs: `/errors` | no |
| enterpriseCheckoutSession | FORBIDDEN: This endpoint is not available to this caller | answered | - / 1 | - / 1 | differs: `/errors`, `/data/enterpriseCheckoutSession` | no |
| enterpriseSubscriptionStatus | FORBIDDEN: This endpoint is not available to this caller | null | - | - | differs: `/errors` | no |
| getInviteSuggestions | FORBIDDEN: This endpoint is not available to this caller | answered | - / 0 | - / 0 | differs: `/errors` | no |
| currentUserSessions | FORBIDDEN: This endpoint is not available to this caller | answered | - / 6 | - / 78 | differs: `/errors` | yes (CurrentUserSessions) |
| findWorkspaceInvitations | answered | answered | 0 | 0 | equal | no |
| gettingStartedProgress | FORBIDDEN: This endpoint is not available to this caller | FORBIDDEN: Forbidden resource | - | - | differs: `/errors/*/message`, `/errors/*/extensions/userFriendlyMessage` | no |
| findManyMarketplaceApps | answered | answered | 58 | 580 | equal | no |
| publicMarketplaceApps | answered | answered | 1 | 10 | equal | no |
| findManyApplicationRegistrations | answered | answered | 2 | 28 | equal | no |
| findClaimableApplicationRegistration | BAD_USER_INPUT: Provide exactly one of sourcePackage or universalIdentifier | BAD_USER_INPUT: Provide exactly one of sourcePackage or universalIdentifier | - | - | equal | no |
| myConnectedAccounts | FORBIDDEN: This endpoint requires a token bound to a user workspace. | answered | - / 5 | - / 95 | differs: `/errors` | yes (MyConnectedAccounts) |
| rolesBypassingChannelVisibility | FORBIDDEN: This endpoint is not available to this caller | answered | - / 1 | - / 4 | differs: `/errors` | no |
| getApprovedAccessDomains | answered | answered | 0 | 0 | equal | no |
| navigationMenuItems | answered | answered | 31 | 868 | equal | yes (FindManyNavigationMenuItems) |
| usageLimits | answered | answered | 0 | 0 | equal | no |
| usageQuotasWithConsumption | answered | answered | 0 | 0 | equal | no |
| usageQuotaDefinitions | answered | answered | 1 | 57 | equal | no |
| getUsageAnalytics | answered | answered | 1 | 96 | differs: `/data/getUsageAnalytics/periodStart`, `/data/getUsageAnalytics/periodEnd` | no |
| myUserApplicationVariables | FORBIDDEN: This endpoint requires an APPLICATION_ACCESS token. | FORBIDDEN: This endpoint requires an APPLICATION_ACCESS token. | - | - | equal | no |
| myMessageFolders | FORBIDDEN: This endpoint requires a token bound to a user workspace. | answered | - / 1 | - / 10 | differs: `/errors` | no |
| myMessageChannels | FORBIDDEN: This endpoint requires a token bound to a user workspace. | answered | - / 5 | - / 220 | differs: `/errors` | yes (MyMessageChannels) |
| appMessageChannels | FORBIDDEN: This endpoint is not available to this caller | FORBIDDEN: This endpoint is not available to this caller | - | - | equal | no |
| appMessageFolders | FORBIDDEN: This endpoint is not available to this caller | FORBIDDEN: This endpoint is not available to this caller | - | - | equal | no |
| getEmailingDomains | answered | answered | 2 | 41 | equal | no |
| myCalendarChannels | FORBIDDEN: This endpoint requires a token bound to a user workspace. | answered | - / 3 | - / 102 | differs: `/errors` | yes (MyCalendarChannels) |
| calendarChannels | FORBIDDEN: This endpoint is not available to this caller | FORBIDDEN: This endpoint is not available to this caller | - | - | equal | no |
| mcpServers | answered | answered | 0 | 0 | equal | no |
| webhooks | answered | answered | 0 | 0 | equal | no |
| getPermissionFlags | answered | answered | 27 | 270 | equal | no |
| getRoles | answered | answered | 8 | 17047 | equal | no |
| accessGroupPropagationProgress | answered | answered | 1 | 3 | equal | no |
| apiKeys | answered | answered | 2 | 106 | equal | no |
| getApiKeyRoles | answered | answered | 3 | 125 | equal | no |
| getViews | answered | answered | 95 | 23097 | equal | yes (FindManyViews) |
| minimalMetadata | answered | answered | 1 | 1508 | equal | yes (FindMinimalMetadata) |
| myApplicationPreferences | FORBIDDEN: This endpoint is not available to this caller | answered | - / 0 | - / 0 | differs: `/errors` | no |
| appConnections | FORBIDDEN: This endpoint is not available to this caller | FORBIDDEN: This endpoint is not available to this caller | - | - | equal | no |
| findWorkspaceAiStats | answered | answered | 1 | 3 | differs: `/data/findWorkspaceAiStats/toolsCount` | no |
| getToolIndex | answered | answered | 479 / 484 | 4790 / 4840 | differs: `/data/getToolIndex (length 479 / 484)`, `/data/getToolIndex/*/name`, `/data/getToolIndex/*/label` ... | no |
| unsubscribeTopics | answered | answered | 3 | 18 | equal | no |
| getViewSorts | answered | answered | 14 | 126 | equal | no |
| getViewFilterGroups | answered | answered | 0 | 0 | equal | no |
| getViewFilters | answered | answered | 15 | 180 | equal | no |
| getPageLayouts | answered | answered | 85 | 10951 | equal | yes (FindAllRecordFormPageLayouts, FindAllRecordPageLayouts) |
| getWorkspaceCreationDefaults | FORBIDDEN: This endpoint is not available to this caller | answered | - / 1 | - / 2 | differs: `/errors` | no |
| findManyAgents | answered | answered | 1 | 21 | equal | no |
| twoFactorAuthenticationBackupCodeStatus | FORBIDDEN: This endpoint is not available to this caller | answered | - / 1 | - / 1 | differs: `/errors` | no |
| currentUser | BAD_USER_INPUT: Query too complex - Too many fields requested: 2817 - Maximum allowed fields: 2000 | BAD_USER_INPUT: Query too complex - Too many fields requested: 2817 - Maximum allowed fields: 2000 | - | - | equal | yes (GetCurrentUser) |
| &nbsp;&nbsp;part `scalars` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 18 | differs: `/errors` | |
| &nbsp;&nbsp;part `workspaceMember` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 38 | differs: `/errors` | |
| &nbsp;&nbsp;part `userWorkspaces` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 24 | differs: `/errors` | |
| &nbsp;&nbsp;part `currentUserWorkspace` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 1344 | differs: `/errors` | |
| &nbsp;&nbsp;part `workspaceMembers` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 38201 | differs: `/errors` | |
| &nbsp;&nbsp;part `deletedWorkspaceMembers` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 0 | differs: `/errors` | |
| &nbsp;&nbsp;part `workspaces` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 24 | differs: `/errors` | |
| &nbsp;&nbsp;part `availableWorkspaces` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 16 | differs: `/errors` | |
| &nbsp;&nbsp;parts over the limit, not run: currentWorkspace | | | | | | |
| currentWorkspace | BAD_USER_INPUT: Query too complex - Too many fields requested: 2227 - Maximum allowed fields: 2000 | BAD_USER_INPUT: Query too complex - Too many fields requested: 2227 - Maximum allowed fields: 2000 | - | - | equal | no |
| &nbsp;&nbsp;part `scalars` | answered | answered | - | 48 | equal | |
| &nbsp;&nbsp;part `views` | answered | answered | - | 23097 | equal | |
| &nbsp;&nbsp;part `viewFields` | answered | answered | - | 1 | equal | |
| &nbsp;&nbsp;part `viewFilters` | answered | answered | - | 1 | equal | |
| &nbsp;&nbsp;part `viewFilterGroups` | answered | answered | - | 1 | equal | |
| &nbsp;&nbsp;part `viewGroups` | answered | answered | - | 1 | equal | |
| &nbsp;&nbsp;part `viewSorts` | answered | answered | - | 1 | equal | |
| &nbsp;&nbsp;part `iframeMediaPermissions` | answered | answered | - | 0 | equal | |
| &nbsp;&nbsp;part `defaultRole` | answered | answered | - | 16185 | equal | |
| &nbsp;&nbsp;part `aiChatAssistantProfile` | answered | answered | - | 5 | equal | |
| &nbsp;&nbsp;part `workspaceCustomApplication` | answered | answered | - | 26254 | equal | |
| &nbsp;&nbsp;part `featureFlags` | answered | answered | - | 16 | equal | |
| &nbsp;&nbsp;part `aiDataPolicy` | answered | answered | - | 3 | equal | |
| &nbsp;&nbsp;part `billingSubscriptions` | answered | answered | - | 0 | equal | |
| &nbsp;&nbsp;part `installedApplications` | answered | answered | - | 78752 | equal | |
| &nbsp;&nbsp;part `currentBillingSubscription` | answered | answered | - | 1 | equal | |
| &nbsp;&nbsp;part `billingCustomer` | answered | answered | - | 1 | equal | |
| &nbsp;&nbsp;part `billingEntitlements` | answered | answered | - | 16 | equal | |
| &nbsp;&nbsp;part `workspaceUrls` | answered | answered | - | 2 | equal | |
| getPublicWorkspaceDataByDomain | INTERNAL_SERVER_ERROR: Invalid UUID: 'default-workspace' | INTERNAL_SERVER_ERROR: Invalid UUID: 'default-workspace' | - | - | equal | yes (GetPublicWorkspaceDataByDomain) |
| findManyApplications | answered | answered | 3 | 78758 | equal | yes (FindManyApplications) |
| findOneApplication | BAD_USER_INPUT: applicationId or applicationUniversalIdentifier is required unless the caller is an application | BAD_USER_INPUT: applicationId or applicationUniversalIdentifier is required unless the caller is an application | - | - | equal | no |
| fields | answered | answered | 1 | 2834 | equal | no |
| getViewGroups | answered | answered | 12 | 96 | equal | no |
| objects | answered | answered | 1 | 10837 | equal | yes (ObjectMetadataItems) |
| objectRecordCounts | answered | answered | 48 | 96 | equal | no |
| frontComponents | answered | answered | 5 | 92 | equal | yes (FindManyFrontComponents) |
| getSSOIdentityProviders | INTERNAL_SERVER_ERROR: Cannot read properties of undefined (reading 'headers') | INTERNAL_SERVER_ERROR: Cannot read properties of undefined (reading 'headers') | - | - | equal | no |
| skills | answered | answered | 16 | 192 | equal | no |
| relatedRecordPaths | FORBIDDEN: This endpoint is not available to this caller | answered | - / 33 | - / 231 | differs: `/errors` | no |
| aiChatUsage | FORBIDDEN: This endpoint requires a token bound to a user workspace. | null | - | - | differs: `/errors` | no |
| aiChatUserCreditsUsage | FORBIDDEN: This endpoint requires a token bound to a user workspace. | null | - | - | differs: `/errors` | no |
| getAiSystemPromptPreview | FORBIDDEN: This endpoint is not available to this caller | answered | - / 1 | - / 34 | differs: `/errors` | no |
| chatMessages | FORBIDDEN: This endpoint is not available to this caller | BAD_USER_INPUT: Pass either threadId, or agentUniversalIdentifier and threadKey with an application access token | - | - | differs: `/errors/*/message`, `/errors/*/extensions/code`, `/errors/*/extensions/userFriendlyMessage` ... | no |
| chatStreamCatchupChunks | FORBIDDEN: This endpoint is not available to this caller | BAD_USER_INPUT: Pass either threadId, or agentUniversalIdentifier and threadKey with an application access token | - | - | differs: `/errors/*/message`, `/errors/*/extensions/code`, `/errors/*/extensions/userFriendlyMessage` ... | no |
| agentChatChannelSummaries | FORBIDDEN: This endpoint is not available to this caller | answered | - / 1 | - / 9 | differs: `/errors` | yes (GetAgentChatChannelSummaries) |
| agentChatChannels | FORBIDDEN: This endpoint is not available to this caller | answered | - / 1 | - / 8 | differs: `/errors` | yes (GetAgentChatChannels) |
| agentChatChannelRoles | FORBIDDEN: This endpoint is not available to this caller | answered | - / 5 | - / 25 | differs: `/errors` | no |
| inboxAttention | FORBIDDEN: This endpoint is not available to this caller | answered | - / 1 | - / 13 | differs: `/errors` | yes (GetInboxAttention) |
| onlineWorkspaceMemberIds | FORBIDDEN: This endpoint is not available to this caller | answered | - / 0 | - / 0 | differs: `/errors` | yes (GetOnlineWorkspaceMemberIds) |
| agentRunSummaries | answered | answered | 1 | 8 | equal | no |
| timelineActivityTypes | answered | answered | 16 | 276 | equal | yes (FindManyTimelineActivityTypes) |
| commandMenuItems | answered | answered | 134 | 5501 | equal | yes (FindManyCommandMenuItems) |
| findManyEventMetadata | answered | answered | 0 | 0 | equal | no |
| findManyLogicFunctions | answered | answered | 0 | 0 | equal | yes (FindManyLogicFunctions) |
| gettingStartedWorkflowPreviews | FORBIDDEN: This endpoint is not available to this caller | FORBIDDEN: Forbidden resource | - | - | differs: `/errors/*/message`, `/errors/*/extensions/userFriendlyMessage` | no |
| findManyPublicDomains | answered | answered | 0 | 0 | equal | no |

#### Run with an id that an earlier answer supplies: 22

| field | argument | key (answered / ids) | session (answered / ids) | items (key / session), per id | key = session, per id | corpus uses it |
|---|---|---|---|---|---|---|
| applicationConnectionProviders | applicationId: UUID! (required) | 3/3 | 3/3 | 0, 0, 0 | equal, equal, equal | no |
| applicationSdkClientChecksums | applicationId: UUID! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | yes (GetApplicationSdkClientChecksums) |
| findOneApplicationRegistration | id: String! (required) | 2/2 | 2/2 | 1, 1 | equal, equal | no |
| applicationConnectedAccounts | applicationId: UUID! (required) | 0/3 (FORBIDDEN: This endpoint requires a token bound to a user workspace.) | 3/3 | - / 0, - / 0, - / 0 | differs, differs, differs | no |
| navigationMenuItem | id: UUID! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| getRole | id: UUID! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| getView | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| getViewFields | viewId: String! (required) | 3/3 | 3/3 | 6, 0, 6 | equal, equal, equal | no |
| getViewField | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| getViewFieldGroups | viewId: String! (required) | 3/3 | 3/3 | 0, 0, 0 | equal, equal, equal | no |
| getViewFieldGroup | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| getViewSort | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| getViewFilter | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| getPageLayoutWidgets | pageLayoutTabId: String! (required) | 3/3 | 3/3 | 1, 1, 0 | equal, equal, equal | no |
| getPageLayoutWidget | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | yes (GetIframeWidgetMediaPermissions) |
| getPageLayoutTabs | pageLayoutId: String! (required) | 3/3 | 3/3 | 2, 1, 1 | equal, equal, equal | no |
| getPageLayoutTab | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| getPageLayout | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | yes (FindOnePageLayout, FindOnePageLayoutType) |
| getViewGroup | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| frontComponent | id: UUID! (required) | 0/3 (FORBIDDEN: This endpoint is not available to this caller) | 3/3 | - / 1, - / 1, - / 1 | differs, differs, differs | yes (FindOneFrontComponent) |
| skill | id: UUID! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| commandMenuItem | id: UUID! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |

#### Not run, the arguments listed: 64

| field | arguments | returns | corpus uses it |
|---|---|---|---|
| connectionChecks | connectionProviderId: UUID! (required) | [ConnectionCheckResult!]! | no |
| isApplicationStopped | applicationUniversalIdentifier: String! (required) | Boolean! | no |
| findMarketplaceAppDetail | universalIdentifier: String! (required) | MarketplaceAppDetail! | no |
| publicMarketplaceAppDetail | universalIdentifier: String! (required) | MarketplaceAppDetail! | no |
| findApplicationRegistrationByUniversalIdentifier | universalIdentifier: String! (required) | ApplicationRegistration | no |
| findApplicationRegistrationStats | id: String! (required), periodStart: DateTime, periodEnd: DateTime | ApplicationRegistrationStats! | no |
| findApplicationRegistrationVariables | applicationRegistrationId: String! (required) | [ApplicationRegistrationVariable!]! | no |
| applicationRegistrationTarballUrl | id: String! (required) | String | no |
| githubClaimAuthorizationUrl | applicationRegistrationId: String! (required) | String! | no |
| recordSharing | target: RecordTargetInput! (required) | RecordSharingDTO! | no |
| usageQuotaScopeConsumption | input: UsageQuotaScopeInput! (required) | UsageQuotaScopeConsumption | no |
| mcpServer | id: UUID! (required) | McpServer | no |
| webhook | id: UUID! (required) | Webhook | no |
| apiKey | input: GetApiKeyInput! (required) | ApiKey | no |
| appKeyValue | key: String! (required), scope: AppKeyValueScope | AppKeyValue | no |
| getJobs | jobIds: [String!]! (required) | [JobStatus!]! | no |
| appConnection | id: ID! (required) | AppConnection! | no |
| getToolInputSchema | toolName: String! (required) | JSON | no |
| previewMessageCampaignAudience | input: PreviewMessageCampaignAudienceInput! (required) | CampaignAudiencePreviewDTO! | no |
| previewMessageCampaignSend | input: PreviewMessageCampaignSendInput! (required) | PreviewMessageCampaignSendOutputDTO! | no |
| messageSuppressions | input: FindMessageSuppressionsInput! (required) | MessageSuppressionList! | no |
| getViewFilterGroup | id: String! (required) | ViewFilterGroup | no |
| pieChartData | input: PieChartDataInput! (required) | PieChartData! | no |
| lineChartData | input: LineChartDataInput! (required) | LineChartData! | no |
| barChartData | input: BarChartDataInput! (required) | BarChartData! | no |
| checkUserExists | email: String! (required), captchaToken: String | CheckUserExist! | yes (CheckUserExists) |
| checkWorkspaceInviteHashIsValid | inviteHash: String! (required) | WorkspaceInviteHashValid! | no |
| findWorkspaceFromInviteHash | inviteHash: String! (required) | WorkspaceFromInviteHash! | no |
| checkWorkspaceSubdomainAvailability | subdomain: String! (required) | SubdomainAvailabilityDTO! | no |
| validatePasswordResetToken | passwordResetToken: String! (required) | ValidatePasswordResetToken! | no |
| findOneAgent | input: AgentIdInput! (required) | Agent! | no |
| findApplicationRegistrationByClientId | clientId: String! (required) | PublicApplicationRegistration | no |
| twoFactorAuthenticationRecoveryStatus | userId: UUID! (required) | TwoFactorAuthenticationRecoveryStatus! | no |
| getPublicWorkspaceDataById | id: UUID! (required) | PublicWorkspaceDataSummary! | no |
| findUpgradeApplicationJobStatus | universalIdentifier: String! (required), jobId: String | JobStatus | no |
| findInstallApplicationJobStatus | universalIdentifier: String! (required), jobId: String | JobStatus | no |
| findUninstallApplicationJobStatus | universalIdentifier: String! (required), jobId: String | JobStatus | no |
| findApplicationPendingDeferredOperationCount | universalIdentifier: String! (required) | Int! | no |
| field | id: UUID! (required) | Field! | no |
| object | id: UUID! (required) | Object! | no |
| mostlyEmptyFieldMetadataIds | objectMetadataId: UUID! (required) | [UUID!]! | no |
| validationRules | objectMetadataId: UUID! (required) | [ValidationRule!]! | no |
| validationRulesReadingField | fieldMetadataId: UUID! (required) | [ValidationRule!]! | no |
| chatThread | id: UUID! (required) | AgentChatThread! | no |
| agentChatChannelThreadIds | channelId: UUID! (required), status: AgentChatChannelThreadStatus, assignment: AgentChatChannelAssignmentFilter, filter: AgentChatChannelThreadFilter, first: Int, after: String | AgentChatChannelThreadIds! | yes (GetAgentChatChannelThreadIds) |
| agentRuns | agentId: UUID! (required), limit: Int! | [AgentRun!]! | no |
| agentRunInsights | agentId: UUID! (required), timeZone: String! (required) | AgentRunInsights! | no |
| metadataTranslations | input: MetadataTranslationsInput! (required) | [MetadataTranslation!]! | no |
| findOneLogicFunction | input: LogicFunctionIdInput! (required) | LogicFunction! | no |
| getAvailablePackages | input: LogicFunctionIdInput! (required) | JSON! | no |
| getLogicFunctionSourceCode | input: LogicFunctionIdInput! (required) | String | no |
| recordPermissions | targets: [RecordTargetInput!]! (required) | [RecordPermissionsResult!]! | yes (GetRecordPermissions) |
| eventLogs | input: EventLogQueryInput! (required) | EventLogQueryResult! | no |
| getConnectedImapSmtpCaldavAccount | id: UUID! (required) | ConnectedImapSmtpCaldavAccount! | no |
| getAutoCompleteAddress | address: String! (required), token: String! (required), country: String, isFieldCity: Boolean | [AutocompleteResult!]! | no |
| getAddressDetails | placeId: String! (required), token: String! (required) | PlaceDetailsResult! | no |
| findApplicationFiles | applicationUniversalIdentifier: String! (required) | [ApplicationFile!]! | no |
| exportApplication | universalIdentifier: UUID! (required), shouldIncludeDependencies: Boolean, shouldIncludeSourceFiles: Boolean, shouldIncludeSourceDependencies: Boolean, shouldIncludeLogicFunctionSources: Boolean, shouldIncludePublicAssets: Boolean | ApplicationExport! | no |
| applicationCoreGraphqlSchema | applicationUniversalIdentifier: String! (required) | String! | no |
| findApplicationRegistrationMonitoring | id: String! (required), periodStart: DateTime, periodEnd: DateTime | ApplicationMonitoring! | no |
| metadataSharing | metadata: ShareableMetadataInput! (required) | MetadataSharingDTO! | no |
| compileEmailDocumentHtml | body: String! (required), shouldPrettify: Boolean | CompiledEmailDocumentHtml! | no |
| callRecordingIdForCalendarEvent | calendarEventId: UUID! (required) | UUID | no |
| callRecordingIdForCall | callId: UUID! (required) | UUID | no |
