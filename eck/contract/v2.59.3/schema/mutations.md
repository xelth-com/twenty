307 root mutation fields in 93 groups (sum 307). Not run. Family = the upstream resolver file that holds the field.

| family (resolver file) | fields |
|---|--:|
| admin-panel | 1 |
| api-key | 4 |
| application-authorization | 1 |
| workspace-application-authorization | 1 |
| application-development | 5 |
| application-health | 1 |
| application-capability | 1 |
| application-iframe-media-permission | 1 |
| application-install | 8 |
| application-job | 2 |
| application-key-value | 2 |
| application-oauth | 1 |
| application-preferences | 1 |
| application-registration | 9 |
| application-upgrade | 1 |
| application-variable | 1 |
| user-application-variable-value | 1 |
| connection-provider-api-key | 1 |
| application-connections | 1 |
| approved-access-domain | 3 |
| auth | 23 |
| company-enrichment | 1 |
| email-verification | 1 |
| emailing-domain | 3 |
| event-log-emitter | 2 |
| file-core-picture | 4 |
| file-upload | 2 |
| files-field | 1 |
| getting-started-workflow | 1 |
| getting-started | 1 |
| imap-smtp-caldav-connection | 1 |
| impersonation | 2 |
| lab | 1 |
| onboarding | 3 |
| public-domain | 3 |
| two-factor-authentication | 7 |
| usage-limit | 3 |
| user-session | 2 |
| user | 4 |
| workspace-invitation | 3 |
| workspace-assistant-profile | 1 |
| workspace | 6 |
| agent-run | 3 |
| agent | 3 |
| agent-chat-channel | 7 |
| agent-chat-message-reaction | 2 |
| agent-chat-thread-participant | 2 |
| agent-chat | 6 |
| agent-inbox-thread | 2 |
| agent-inbox | 2 |
| workspace-setup-chat | 1 |
| calendar-channel | 1 |
| command-menu-item | 4 |
| connected-account | 2 |
| field-metadata | 3 |
| front-component | 4 |
| index-metadata | 2 |
| logic-function | 4 |
| mcp-server | 4 |
| application-message-channels | 3 |
| application-message-folders | 1 |
| application-message-ingestion | 1 |
| application-message-read | 1 |
| application-message-send | 1 |
| message-channel | 4 |
| message-folder | 2 |
| navigation-menu-item | 6 |
| object-metadata | 4 |
| page-layout-tab | 3 |
| page-layout-widget | 3 |
| page-layout | 7 |
| role | 9 |
| skill | 5 |
| timeline-activity-type | 2 |
| view-field-group | 6 |
| view-field | 5 |
| view-filter-group | 4 |
| view-filter | 4 |
| view-group | 6 |
| view-sort | 4 |
| view | 5 |
| webhook | 3 |
| record-sharing | 3 |
| event-stream | 2 |
| create-calendar-event | 1 |
| channel-sync | 1 |
| dashboard | 1 |
| emailing-send | 3 |
| message-list | 2 |
| message-suppression | 2 |
| unsubscribe-topic | 3 |
| send-email | 1 |
| (not found in a non-Enterprise resolver file of the checkout) | 26 |
| **all** | **307** |

#### admin-panel (`engine/core-modules/admin-panel/admin-panel.resolver.ts`) - 1

- `syncMarketplaceCatalog(): Boolean!` (also in packages/twenty-server/src/engine/core-modules/application/application-marketplace/marketplace.resolver.ts)

#### api-key (`engine/core-modules/api-key/api-key.resolver.ts`) - 4

- `createApiKey(input: CreateApiKeyInput!): ApiKey!`
- `updateApiKey(input: UpdateApiKeyInput!): ApiKey`
- `revokeApiKey(input: RevokeApiKeyInput!): ApiKey`
- `assignRoleToApiKey(apiKeyId: UUID!, roleId: UUID!): Boolean!`

#### application-authorization (`engine/core-modules/application/application-authorization/application-authorization.resolver.ts`) - 1

- `revokeApplicationAuthorization(applicationAuthorizationId: UUID!): Boolean!`

#### workspace-application-authorization (`engine/core-modules/application/application-authorization/workspace-application-authorization.resolver.ts`) - 1

- `revokeWorkspaceApplicationAuthorization(applicationAuthorizationId: UUID!): Boolean!`

#### application-development (`engine/core-modules/application/application-development/application-development.resolver.ts`) - 5

- `createDevelopmentApplication(universalIdentifier: String!, name: String!): DevelopmentApplication!`
- `syncApplication(manifest: JSON!, dryRun: Boolean, inferDeletionFromMissingEntities: Boolean): WorkspaceMigration!`
- `uploadApplicationFile(file: Upload!, applicationUniversalIdentifier: String!, fileFolder: FileFolder!, filePath: String!): File!` (deprecated)
- `createApplicationFileUploads(applicationUniversalIdentifier: String!, files: [ApplicationFileUploadRequestInput!]!): CreateApplicationFileUploadsResult!`
- `completeApplicationFileUploads(applicationUniversalIdentifier: String!, fileIds: [UUID!]!): CompleteApplicationFileUploadsResult!`

#### application-health (`engine/core-modules/application/application-health/application-health.resolver.ts`) - 1

- `runApplicationHealthCheck(applicationId: UUID!): ApplicationHealthCheckResult`

#### application-capability (`engine/core-modules/application/application-install/application-capability.resolver.ts`) - 1

- `grantApplicationCapabilities(input: GrantApplicationCapabilitiesInput!): ApplicationCapabilityGrant!`

#### application-iframe-media-permission (`engine/core-modules/application/application-install/application-iframe-media-permission.resolver.ts`) - 1

- `approveApplicationIframeMediaPermissions(applicationId: UUID!, approvedIframeMediaPermissions: [IframeMediaPermissionInput!]!): Application!`

#### application-install (`engine/core-modules/application/application-install/application-install.resolver.ts`) - 8

- `installMarketplaceApp(universalIdentifier: String!, version: String): Boolean!` (deprecated)
- `installApplication(universalIdentifier: String!, version: String): Application!`
- `triggerInstallApplication(input: TriggerInstallApplicationInput!): TriggerInstallApplicationResult!`
- `triggerUninstallApplication(input: TriggerUninstallApplicationInput!): TriggerUninstallApplicationResult!`
- `triggerInstallApplicationJob(input: TriggerInstallApplicationJobInput!): TriggerInstallApplicationJobResult!` (deprecated)
- `triggerUninstallApplicationJob(input: TriggerUninstallApplicationJobInput!): TriggerUninstallApplicationJobResult!` (deprecated)
- `updateApplication(id: UUID!, input: UpdateApplicationInput!): Application!`
- `uninstallApplication(universalIdentifier: String!): Boolean!`

#### application-job (`engine/core-modules/application/application-job/application-job.resolver.ts`) - 2

- `enqueueJob(input: EnqueueJobInput!): EnqueueJobResult!` (deprecated)
- `enqueueJobs(input: EnqueueJobsInput!): EnqueueJobsResult!`

#### application-key-value (`engine/core-modules/application/application-key-value/application-key-value.resolver.ts`) - 2

- `setAppKeyValue(input: SetAppKeyValueInput!): AppKeyValue!`
- `deleteAppKeyValue(key: String!, scope: AppKeyValueScope): Boolean!`

#### application-oauth (`engine/core-modules/application/application-oauth/application-oauth.resolver.ts`) - 1

- `renewApplicationToken(applicationRefreshToken: String!): ApplicationTokenPair!`

#### application-preferences (`engine/core-modules/application/application-preferences/application-preferences.resolver.ts`) - 1

- `runMyApplicationHealthCheck(applicationId: UUID!): ApplicationHealthCheckResult`

#### application-registration (`engine/core-modules/application/application-registration/application-registration.resolver.ts`) - 9

- `createApplicationRegistration(input: CreateApplicationRegistrationInput!): CreateApplicationRegistration!`
- `updateApplicationRegistration(input: UpdateApplicationRegistrationInput!): ApplicationRegistration!`
- `deleteApplicationRegistration(id: String!): Boolean!`
- `rotateApplicationRegistrationClientSecret(id: String!): RotateClientSecret!`
- `updateApplicationRegistrationVariable(input: UpdateApplicationRegistrationVariableInput!): ApplicationRegistrationVariable!`
- `completeAppTarballUpload(fileId: UUID!): ApplicationRegistration!`
- `uploadAppTarball(file: Upload!, universalIdentifier: String): ApplicationRegistration!` (deprecated)
- `claimApplicationRegistrationOwnership(applicationRegistrationId: String!): ApplicationRegistration!`
- `transferApplicationRegistrationOwnership(applicationRegistrationId: String!, targetWorkspaceSubdomain: String!): ApplicationRegistration!`

#### application-upgrade (`engine/core-modules/application/application-upgrade/application-upgrade.resolver.ts`) - 1

- `triggerUpgradeApplication(input: TriggerUpgradeApplicationInput!): TriggerUpgradeApplicationResult!`

#### application-variable (`engine/core-modules/application/application-variable/application-variable.resolver.ts`) - 1

- `updateOneApplicationVariable(key: String!, value: String!, applicationId: UUID): Boolean!`

#### user-application-variable-value (`engine/core-modules/application/application-variable/user-application-variable-value.resolver.ts`) - 1

- `updateMyUserApplicationVariable(applicationUniversalIdentifier: String!, key: String!, value: String!): Boolean!`

#### connection-provider-api-key (`engine/core-modules/application/connection-provider/connection-provider-api-key.resolver.ts`) - 1

- `connectApplicationWithApiKey(input: ConnectApplicationWithApiKeyInput!): UUID!`

#### application-connections (`engine/core-modules/application/connection-provider/connections/application-connections.resolver.ts`) - 1

- `reportAppConnectionAuthFailure(input: ReportAppConnectionAuthFailureInput!): Boolean!`

#### approved-access-domain (`engine/core-modules/approved-access-domain/approved-access-domain.resolver.ts`) - 3

- `createApprovedAccessDomain(input: CreateApprovedAccessDomainInput!): ApprovedAccessDomain!`
- `deleteApprovedAccessDomain(input: DeleteApprovedAccessDomainInput!): Boolean!`
- `validateApprovedAccessDomain(input: ValidateApprovedAccessDomainInput!): ApprovedAccessDomain!`

#### auth (`engine/core-modules/auth/auth.resolver.ts`) - 23

- `getAuthorizationUrlForSSO(input: GetAuthorizationUrlForSSOInput!): GetAuthorizationUrlForSSO!`
- `getLoginTokenFromCredentials(email: String!, password: String!, captchaToken: String, locale: String, verifyEmailRedirectPath: String, origin: String!): LoginToken!`
- `signIn(email: String!, password: String!, captchaToken: String, locale: String, verifyEmailRedirectPath: String): AvailableWorkspacesAndAccessTokens!`
- `verifyEmailAndGetLoginToken(emailVerificationToken: String!, email: String!, captchaToken: String, origin: String!): VerifyEmailAndGetLoginToken!`
- `verifyEmailAndGetWorkspaceAgnosticToken(emailVerificationToken: String!, email: String!, captchaToken: String): AvailableWorkspacesAndAccessTokens!`
- `getAuthTokensFromOTP(otp: String!, loginToken: String!, captchaToken: String, origin: String!): AuthTokens!`
- `getAuthTokensFromTwoFactorAuthenticationRecoveryCode(recoveryCode: String!, loginToken: String!, captchaToken: String, origin: String!): TwoFactorAuthenticationRecoveryCodeRedemption!`
- `signUp(email: String!, password: String!, captchaToken: String, locale: String, verifyEmailRedirectPath: String, affiliatePartnerName: String): AvailableWorkspacesAndAccessTokens!`
- `signUpInWorkspace(email: String!, password: String!, workspaceId: UUID, workspaceInviteHash: String, workspacePersonalInviteToken: String, captchaToken: String, locale: String, verifyEmailRedirectPath: String): SignUp!`
- `signUpInNewWorkspace(input: SignUpInNewWorkspaceInput): SignUp!`
- `uploadNewWorkspaceLogo(workspaceId: String!, file: Upload!): FileWithSignedUrl!` (deprecated)
- `createNewWorkspaceLogoUpload(workspaceId: String!, filename: String!, size: Float!): FileUploadTarget!`
- `completeNewWorkspaceLogoUpload(workspaceId: String!, fileId: String!): FileWithSignedUrl!`
- `generateTransientToken(): TransientToken!`
- `getAuthTokensFromLoginToken(loginToken: String!, origin: String!): AuthTokens!`
- `getAuthTokensFromSSOExchangeToken(ssoExchangeToken: String!): AuthTokens!`
- `authorizeApp(clientId: String!, codeChallenge: String, redirectUrl: String!, state: String, scope: String, issuer: String, resource: String): AuthorizeApp!`
- `renewToken(appToken: String!): AuthTokens!`
- `signOut(refreshToken: String): Boolean!`
- `generateApiKeyToken(apiKeyId: UUID!, expiresAt: String!): ApiKeyToken!`
- `generatePlaygroundToken(): AuthToken!`
- `emailPasswordResetLink(email: String!, workspaceId: UUID, captchaToken: String): EmailPasswordResetLink!`
- `updatePasswordViaResetToken(passwordResetToken: String!, newPassword: String!): InvalidatePassword!`

#### company-enrichment (`engine/core-modules/company-enrichment/resolvers/company-enrichment.resolver.ts`) - 1

- `enrichWorkspaceCompany(): WorkspaceCompanyEnrichmentResult!`

#### email-verification (`engine/core-modules/email-verification/email-verification.resolver.ts`) - 1

- `resendEmailVerificationToken(email: String!, affiliatePartnerName: String, origin: String!): ResendEmailVerificationToken!`

#### emailing-domain (`engine/core-modules/emailing-domain/emailing-domain.resolver.ts`) - 3

- `createEmailingDomain(input: CreateEmailingDomainInput!): EmailingDomain!`
- `deleteEmailingDomain(id: String!): Boolean!`
- `verifyEmailingDomain(id: String!): EmailingDomain!`

#### event-log-emitter (`engine/core-modules/event-logs/emit/event-log-emitter.resolver.ts`) - 2

- `createObjectEvent(event: String!, recordId: UUID!, objectMetadataId: UUID!, properties: JSON): Analytics!`
- `trackAnalytics(type: AnalyticsType!, name: String, event: String, properties: JSON): Analytics!`

#### file-core-picture (`engine/core-modules/file/file-core-picture/resolvers/file-core-picture.resolver.ts`) - 4

- `uploadWorkspaceLogo(file: Upload!): FileWithSignedUrl!` (deprecated)
- `uploadWorkspaceMemberProfilePicture(file: Upload!): FileWithSignedUrl!` (deprecated)
- `completeWorkspaceLogoUpload(fileId: String!): FileWithSignedUrl!`
- `completeWorkspaceMemberProfilePictureUpload(fileId: String!): FileWithSignedUrl!`

#### file-upload (`engine/core-modules/file/file-upload/resolvers/file-upload.resolver.ts`) - 2

- `createFileUpload(filename: String!, size: Float!, fileFolder: FileFolder!, fieldMetadataId: String, fieldMetadataUniversalIdentifier: String): FileUploadTarget!`
- `completeFileUpload(fileId: String!): FileWithSignedUrl!`

#### files-field (`engine/core-modules/file/files-field/resolvers/files-field.resolver.ts`) - 1

- `uploadFilesFieldFileByUniversalIdentifier(file: Upload!, fieldMetadataUniversalIdentifier: String!): FileWithSignedUrl!` (deprecated)

#### getting-started-workflow (`engine/core-modules/getting-started/getting-started-workflow.resolver.ts`) - 1

- `prepareGettingStartedWorkflow(stepActionKey: GettingStartedStepActionKey!): GettingStartedWorkflow!`

#### getting-started (`engine/core-modules/getting-started/getting-started.resolver.ts`) - 1

- `updateGettingStarted(input: UpdateGettingStartedInput!): GettingStartedProgress!`

#### imap-smtp-caldav-connection (`engine/core-modules/imap-smtp-caldav-connection/imap-smtp-caldav-connection.resolver.ts`) - 1

- `saveImapSmtpCaldavAccount(handle: String!, connectionParameters: EmailAccountConnectionParameters!, id: UUID): ImapSmtpCaldavConnectionSuccess!`

#### impersonation (`engine/core-modules/impersonation/impersonation.resolver.ts`) - 2

- `impersonate(userId: UUID!, workspaceId: UUID!): Impersonate!`
- `stopImpersonation(): StopImpersonation!`

#### lab (`engine/core-modules/lab/lab.resolver.ts`) - 1

- `updateLabPublicFeatureFlag(input: UpdateLabPublicFeatureFlagInput!): FeatureFlag!`

#### onboarding (`engine/core-modules/onboarding/onboarding.resolver.ts`) - 3

- `skipSyncEmailOnboardingStep(isAutoSkipped: Boolean!): OnboardingStepSuccess!`
- `completeBookCallOnboardingStep(hasBookedCall: Boolean!, isAutoSkipped: Boolean!): OnboardingStepSuccess!`
- `goBackToPreviousOnboardingStep(): OnboardingStepNavigation!`

#### public-domain (`engine/core-modules/public-domain/public-domain.resolver.ts`) - 3

- `createPublicDomain(domain: String!, applicationId: String!): PublicDomain!`
- `deletePublicDomain(domain: String!): Boolean!`
- `checkPublicDomainValidRecords(domain: String!): DomainValidRecords`

#### two-factor-authentication (`engine/core-modules/two-factor-authentication/two-factor-authentication.resolver.ts`) - 7

- `initiateOTPProvisioning(loginToken: String!, origin: String!): InitiateTwoFactorAuthenticationProvisioning!`
- `initiateOTPProvisioningForAuthenticatedUser(): InitiateTwoFactorAuthenticationProvisioning!`
- `deleteTwoFactorAuthenticationMethod(twoFactorAuthenticationMethodId: UUID!): DeleteTwoFactorAuthenticationMethod!`
- `verifyTwoFactorAuthenticationMethodForAuthenticatedUser(otp: String!): VerifyTwoFactorAuthenticationMethod!`
- `generateTwoFactorAuthenticationBackupCodes(otp: String): TwoFactorAuthenticationBackupCodes!`
- `generateTwoFactorAuthenticationRecoveryCode(userId: UUID!, otp: String): TwoFactorAuthenticationRecoveryCode!`
- `revokeTwoFactorAuthenticationRecoveryCode(userId: UUID!): Boolean!`

#### usage-limit (`engine/core-modules/usage-limit/usage-limit.resolver.ts`) - 3

- `createUsageLimit(input: CreateUsageLimitInput!): UsageLimit!`
- `updateUsageLimit(input: UpdateUsageLimitInput!): UsageLimit!`
- `deleteUsageLimit(usageLimitId: UUID!): Boolean!`

#### user-session (`engine/core-modules/user-session/user-session.resolver.ts`) - 2

- `revokeUserSession(userSessionId: UUID!): Boolean!`
- `revokeAllOtherUserSessions(): Int!`

#### user (`engine/core-modules/user/user.resolver.ts`) - 4

- `deleteUser(): User!`
- `deleteUserFromWorkspace(workspaceMemberIdToDelete: String!): UserWorkspace!`
- `updateWorkspaceMemberSettings(input: UpdateWorkspaceMemberSettingsInput!): Boolean!`
- `updateUserEmail(newEmail: String!, verifyEmailRedirectPath: String): Boolean!`

#### workspace-invitation (`engine/core-modules/workspace-invitation/workspace-invitation.resolver.ts`) - 3

- `deleteWorkspaceInvitation(appTokenId: String!): String!`
- `resendWorkspaceInvitation(appTokenId: String!): SendInvitations!`
- `sendInvitations(emails: [String!]!, roleId: UUID): SendInvitations!`

#### workspace-assistant-profile (`engine/core-modules/workspace/workspace-assistant-profile.resolver.ts`) - 1

- `resetAiChatAssistantProfile(): AiChatAssistantProfile!`

#### workspace (`engine/core-modules/workspace/workspace.resolver.ts`) - 6

- `activateWorkspace(data: ActivateWorkspaceInput!): Workspace!`
- `updateWorkspace(data: UpdateWorkspaceInput!): Workspace!`
- `updateWorkspaceAllowedEmbeddingOrigins(data: UpdateWorkspaceAllowedEmbeddingOriginsInput!): Workspace!`
- `updateWorkspaceIframeMediaPermissions(data: UpdateWorkspaceIframeMediaPermissionsInput!): Workspace!`
- `deleteCurrentWorkspace(): Workspace!`
- `checkCustomDomainValidRecords(): DomainValidRecords`

#### agent-run (`engine/metadata-modules/ai/ai-agent-execution/resolvers/agent-run.resolver.ts`) - 3

- `runAgent(input: RunAgentInput!): RunAgentResult!`
- `generate(input: GenerateInput!): GenerateResult!`
- `stopGenerate(input: StopGenerateInput!): Boolean!`

#### agent (`engine/metadata-modules/ai/ai-agent/agent.resolver.ts`) - 3

- `createOneAgent(input: CreateAgentInput!): Agent!`
- `updateOneAgent(input: UpdateAgentInput!): Agent!`
- `deleteOneAgent(input: AgentIdInput!): Agent!`

#### agent-chat-channel (`engine/metadata-modules/ai/ai-chat/resolvers/agent-chat-channel.resolver.ts`) - 7

- `createAgentChatChannel(input: CreateAgentChatChannelInput!): AgentChatChannel!`
- `updateAgentChatChannel(channelId: UUID!, input: UpdateAgentChatChannelInput!): AgentChatChannel!`
- `deleteAgentChatChannel(channelId: UUID!, destinationChannelId: UUID): Boolean!`
- `moveAgentChatThreadToChannel(threadId: UUID!, channelId: UUID): Boolean!`
- `markAgentChatThreadAsDoneInChannel(threadId: UUID!): Boolean!`
- `snoozeAgentChatThreadInChannel(threadId: UUID!, snoozedUntil: DateTime!): Boolean!`
- `reopenAgentChatThreadInChannel(threadId: UUID!): Boolean!`

#### agent-chat-message-reaction (`engine/metadata-modules/ai/ai-chat/resolvers/agent-chat-message-reaction.resolver.ts`) - 2

- `addAgentChatMessageReaction(messageId: UUID!, emoji: String!): [AgentMessageReactionSummary!]!`
- `removeAgentChatMessageReaction(messageId: UUID!, emoji: String!): [AgentMessageReactionSummary!]!`

#### agent-chat-thread-participant (`engine/metadata-modules/ai/ai-chat/resolvers/agent-chat-thread-participant.resolver.ts`) - 2

- `updateAgentChatThreadInboxState(threadIds: [UUID!]!, action: AgentChatInboxAction!, snoozedUntil: DateTime): [AgentChatThreadParticipant!]!`
- `assignAgentChatThread(threadId: UUID!, assigneeWorkspaceMemberId: UUID): Boolean!`

#### agent-chat (`engine/metadata-modules/ai/ai-chat/resolvers/agent-chat.resolver.ts`) - 6

- `openDirectMessage(workspaceMemberId: UUID!): UUID!`
- `createChatThread(channelId: UUID): AgentChatThread!`
- `sendChatMessage(threadId: UUID!, text: String!, messageId: UUID!, browsingContext: JSON, modelId: String, fileAttachments: [FileAttachmentInput!], mentionedWorkspaceMemberIds: [UUID!], channelId: UUID, shouldAssistantReply: Boolean, isAssistantParticipant: Boolean, isAssistantMentioned: Boolean, recipientWorkspaceMemberIds: [UUID!]): SendChatMessageResult!`
- `retryChatMessage(threadId: UUID!, modelId: String): SendChatMessageResult!`
- `stopAgentChatStream(threadId: UUID!): Boolean!`
- `deleteQueuedChatMessage(messageId: UUID!): Boolean!`

#### agent-inbox-thread (`engine/metadata-modules/ai/ai-chat/resolvers/agent-inbox-thread.resolver.ts`) - 2

- `attachRecordToInboxThread(input: InboxThreadRecordInput!): Boolean!`
- `detachRecordFromInboxThread(input: InboxThreadRecordInput!): Boolean!`

#### agent-inbox (`engine/metadata-modules/ai/ai-chat/resolvers/agent-inbox.resolver.ts`) - 2

- `sendInboxMessage(input: SendInboxMessageInput!): SendInboxMessageResult!`
- `archiveInboxThread(input: ArchiveInboxThreadInput!): Boolean!`

#### workspace-setup-chat (`engine/metadata-modules/ai/ai-chat/resolvers/workspace-setup-chat.resolver.ts`) - 1

- `startWorkspaceSetupChat(companyContext: JSON, personContext: JSON): StartWorkspaceSetupChatResult!`

#### calendar-channel (`engine/metadata-modules/calendar-channel/resolvers/calendar-channel.resolver.ts`) - 1

- `updateCalendarChannel(input: UpdateCalendarChannelInput!): CalendarChannel!`

#### command-menu-item (`engine/metadata-modules/command-menu-item/command-menu-item.resolver.ts`) - 4

- `createCommandMenuItem(input: CreateCommandMenuItemInput!): CommandMenuItem!`
- `updateCommandMenuItem(input: UpdateCommandMenuItemInput!): CommandMenuItem!`
- `resetCommandMenuItem(id: UUID!): CommandMenuItem!`
- `deleteCommandMenuItem(id: UUID!): CommandMenuItem!`

#### connected-account (`engine/metadata-modules/connected-account/resolvers/connected-account.resolver.ts`) - 2

- `deleteConnectedAccount(id: UUID!): ConnectedAccountPublicDTO!`
- `disconnectConnectedAccount(id: UUID!): ConnectedAccountPublicDTO!`

#### field-metadata (`engine/metadata-modules/field-metadata/field-metadata.resolver.ts`) - 3

- `createOneField(input: CreateOneFieldMetadataInput!): Field!`
- `updateOneField(input: UpdateOneFieldMetadataInput!): Field!`
- `deleteOneField(input: DeleteOneFieldInput!): Field!`

#### front-component (`engine/metadata-modules/front-component/front-component.resolver.ts`) - 4

- `generateFrontComponentApplicationTokenPair(applicationId: UUID!): ApplicationTokenPair!`
- `createFrontComponent(input: CreateFrontComponentInput!): FrontComponent!`
- `updateFrontComponent(input: UpdateFrontComponentInput!): FrontComponent!`
- `deleteFrontComponent(id: UUID!): FrontComponent!`

#### index-metadata (`engine/metadata-modules/index-metadata/index-metadata.resolver.ts`) - 2

- `createOneIndex(input: CreateOneIndexInput!): Index!`
- `deleteOneIndex(input: DeleteOneIndexInput!): Index!`

#### logic-function (`engine/metadata-modules/logic-function/logic-function.resolver.ts`) - 4

- `deleteOneLogicFunction(input: LogicFunctionIdInput!): LogicFunction!`
- `createOneLogicFunction(input: CreateLogicFunctionFromSourceInput!): LogicFunction!`
- `executeOneLogicFunction(input: ExecuteOneLogicFunctionInput!): LogicFunctionExecutionResult!`
- `updateOneLogicFunction(input: UpdateLogicFunctionFromSourceInput!): Boolean!`

#### mcp-server (`engine/metadata-modules/mcp-server/mcp-server.resolver.ts`) - 4

- `createMcpServer(input: CreateMcpServerInput!): McpServer!`
- `updateMcpServer(input: UpdateMcpServerInput!): McpServer!`
- `syncMcpServerTools(id: UUID!): McpServer!`
- `deleteMcpServer(id: UUID!): McpServer!`

#### application-message-channels (`engine/metadata-modules/message-channel/resolvers/application-message-channels.resolver.ts`) - 3

- `createAppMessageChannel(input: CreateAppMessageChannelInput!): MessageChannel!`
- `updateAppMessageChannel(input: UpdateAppMessageChannelInput!): MessageChannel!`
- `deleteAppMessageChannel(id: UUID!): MessageChannel!`

#### application-message-folders (`engine/metadata-modules/message-channel/resolvers/application-message-folders.resolver.ts`) - 1

- `syncAppMessageFolders(input: SyncAppMessageFoldersInput!): [MessageFolder!]!`

#### application-message-ingestion (`engine/metadata-modules/message-channel/resolvers/application-message-ingestion.resolver.ts`) - 1

- `ingestAppMessages(input: IngestAppMessagesInput!): IngestAppMessagesOutput!`

#### application-message-read (`engine/metadata-modules/message-channel/resolvers/application-message-read.resolver.ts`) - 1

- `markAppChannelThreadAsRead(input: MarkAppChannelThreadAsReadInput!): Boolean!`

#### application-message-send (`engine/metadata-modules/message-channel/resolvers/application-message-send.resolver.ts`) - 1

- `sendAppChannelMessage(input: SendAppChannelMessageInput!): SendAppChannelMessageOutput!`

#### message-channel (`engine/metadata-modules/message-channel/resolvers/message-channel.resolver.ts`) - 4

- `updateMessageChannel(input: UpdateMessageChannelInput!): MessageChannel!`
- `createEmailGroupChannel(input: CreateEmailGroupChannelInput!): CreateEmailGroupChannelOutput!`
- `updateEmailGroupChannel(input: UpdateEmailGroupChannelInput!): MessageChannel!`
- `deleteEmailGroupChannel(id: UUID!): MessageChannel!`

#### message-folder (`engine/metadata-modules/message-folder/resolvers/message-folder.resolver.ts`) - 2

- `updateMessageFolder(input: UpdateMessageFolderInput!): MessageFolder!`
- `updateMessageFolders(input: UpdateMessageFoldersInput!): [MessageFolder!]!`

#### navigation-menu-item (`engine/metadata-modules/navigation-menu-item/navigation-menu-item.resolver.ts`) - 6

- `createManyNavigationMenuItems(inputs: [CreateNavigationMenuItemInput!]!): [NavigationMenuItem!]!`
- `createNavigationMenuItem(input: CreateNavigationMenuItemInput!): NavigationMenuItem!`
- `updateManyNavigationMenuItems(inputs: [UpdateOneNavigationMenuItemInput!]!): [NavigationMenuItem!]!`
- `updateNavigationMenuItem(input: UpdateOneNavigationMenuItemInput!): NavigationMenuItem!`
- `deleteManyNavigationMenuItems(ids: [UUID!]!): [NavigationMenuItem!]!`
- `deleteNavigationMenuItem(id: UUID!): NavigationMenuItem!`

#### object-metadata (`engine/metadata-modules/object-metadata/object-metadata.resolver.ts`) - 4

- `createOneObject(input: CreateOneObjectInput!): Object!`
- `deleteOneObject(input: DeleteOneObjectInput!): Object!`
- `updateOneObject(input: UpdateOneObjectInput!): Object!`
- `updateManyObjects(inputs: [UpdateOneObjectInput!]!): [Object!]!`

#### page-layout-tab (`engine/metadata-modules/page-layout-tab/resolvers/page-layout-tab.resolver.ts`) - 3

- `createPageLayoutTab(input: CreatePageLayoutTabInput!): PageLayoutTab!`
- `updatePageLayoutTab(id: String!, input: UpdatePageLayoutTabInput!): PageLayoutTab!`
- `destroyPageLayoutTab(id: String!): Boolean!`

#### page-layout-widget (`engine/metadata-modules/page-layout-widget/resolvers/page-layout-widget.resolver.ts`) - 3

- `createPageLayoutWidget(input: CreatePageLayoutWidgetInput!): PageLayoutWidget!`
- `updatePageLayoutWidget(id: String!, input: UpdatePageLayoutWidgetInput!): PageLayoutWidget!`
- `destroyPageLayoutWidget(id: String!): Boolean!`

#### page-layout (`engine/metadata-modules/page-layout/resolvers/page-layout.resolver.ts`) - 7

- `createPageLayout(input: CreatePageLayoutInput!): PageLayout!`
- `updatePageLayout(id: String!, input: UpdatePageLayoutInput!): PageLayout!`
- `destroyPageLayout(id: String!): Boolean!`
- `updatePageLayoutWithTabsAndWidgets(id: String!, input: UpdatePageLayoutWithTabsInput!): PageLayout!`
- `resetPageLayoutToDefault(id: String!): PageLayout!`
- `resetPageLayoutWidgetToDefault(id: String!): PageLayoutWidget!`
- `resetPageLayoutTabToDefault(id: String!): PageLayoutTab!`

#### role (`engine/metadata-modules/role/role.resolver.ts`) - 9

- `updateWorkspaceMemberRole(workspaceMemberId: UUID!, roleId: UUID!): WorkspaceMember!`
- `createOneRole(createRoleInput: CreateRoleInput!): Role!`
- `updateOneRole(updateRoleInput: UpdateRoleInput!): Role!`
- `deleteOneRole(roleId: UUID!): String!`
- `upsertObjectPermissions(upsertObjectPermissionsInput: UpsertObjectPermissionsInput!): [ObjectPermission!]!`
- `upsertPermissionFlags(upsertPermissionFlagsInput: UpsertPermissionFlagsInput!): [RolePermissionFlag!]!`
- `upsertFieldPermissions(upsertFieldPermissionsInput: UpsertFieldPermissionsInput!): [FieldPermission!]!`
- `assignRoleToAgent(agentId: UUID!, roleId: UUID!): Boolean!`
- `removeRoleFromAgent(agentId: UUID!): Boolean!`

#### skill (`engine/metadata-modules/skill/skill.resolver.ts`) - 5

- `createSkill(input: CreateSkillInput!): Skill!`
- `updateSkill(input: UpdateSkillInput!): Skill!`
- `deleteSkill(id: UUID!): Skill!`
- `activateSkill(id: UUID!): Skill!`
- `deactivateSkill(id: UUID!): Skill!`

#### timeline-activity-type (`engine/metadata-modules/timeline-activity-type/timeline-activity-type.resolver.ts`) - 2

- `updateTimelineActivityType(input: UpdateTimelineActivityTypeInput!): TimelineActivityType!`
- `resetTimelineActivityType(id: UUID!): TimelineActivityType!`

#### view-field-group (`engine/metadata-modules/view-field-group/resolvers/view-field-group.resolver.ts`) - 6

- `updateViewFieldGroup(input: UpdateViewFieldGroupInput!): ViewFieldGroup!`
- `createViewFieldGroup(input: CreateViewFieldGroupInput!): ViewFieldGroup!`
- `createManyViewFieldGroups(inputs: [CreateViewFieldGroupInput!]!): [ViewFieldGroup!]!`
- `deleteViewFieldGroup(input: DeleteViewFieldGroupInput!): ViewFieldGroup!`
- `destroyViewFieldGroup(input: DestroyViewFieldGroupInput!): ViewFieldGroup!`
- `upsertFieldsWidget(input: UpsertFieldsWidgetInput!): View!`

#### view-field (`engine/metadata-modules/view-field/resolvers/view-field.resolver.ts`) - 5

- `updateViewField(input: UpdateViewFieldInput!): ViewField!`
- `createViewField(input: CreateViewFieldInput!): ViewField!`
- `createManyViewFields(inputs: [CreateViewFieldInput!]!): [ViewField!]!`
- `deleteViewField(input: DeleteViewFieldInput!): ViewField!`
- `destroyViewField(input: DestroyViewFieldInput!): ViewField!`

#### view-filter-group (`engine/metadata-modules/view-filter-group/resolvers/view-filter-group.resolver.ts`) - 4

- `createViewFilterGroup(input: CreateViewFilterGroupInput!): ViewFilterGroup!`
- `updateViewFilterGroup(id: String!, input: UpdateViewFilterGroupInput!): ViewFilterGroup!`
- `deleteViewFilterGroup(id: String!): Boolean!`
- `destroyViewFilterGroup(id: String!): Boolean!`

#### view-filter (`engine/metadata-modules/view-filter/resolvers/view-filter.resolver.ts`) - 4

- `createViewFilter(input: CreateViewFilterInput!): ViewFilter!`
- `updateViewFilter(input: UpdateViewFilterInput!): ViewFilter!`
- `deleteViewFilter(input: DeleteViewFilterInput!): ViewFilter!`
- `destroyViewFilter(input: DestroyViewFilterInput!): ViewFilter!`

#### view-group (`engine/metadata-modules/view-group/resolvers/view-group.resolver.ts`) - 6

- `createViewGroup(input: CreateViewGroupInput!): ViewGroup!`
- `createManyViewGroups(inputs: [CreateViewGroupInput!]!): [ViewGroup!]!`
- `updateViewGroup(input: UpdateViewGroupInput!): ViewGroup!`
- `updateManyViewGroups(inputs: [UpdateViewGroupInput!]!): [ViewGroup!]!`
- `deleteViewGroup(input: DeleteViewGroupInput!): ViewGroup!`
- `destroyViewGroup(input: DestroyViewGroupInput!): ViewGroup!`

#### view-sort (`engine/metadata-modules/view-sort/resolvers/view-sort.resolver.ts`) - 4

- `createViewSort(input: CreateViewSortInput!): ViewSort!`
- `updateViewSort(input: UpdateViewSortInput!): ViewSort!`
- `deleteViewSort(input: DeleteViewSortInput!): Boolean!`
- `destroyViewSort(input: DestroyViewSortInput!): Boolean!`

#### view (`engine/metadata-modules/view/resolvers/view.resolver.ts`) - 5

- `createView(input: CreateViewInput!): View!`
- `updateView(id: String!, input: UpdateViewInput!): View!`
- `deleteView(id: String!): Boolean!`
- `destroyView(id: String!): Boolean!`
- `upsertViewWidget(input: UpsertViewWidgetInput!): View!`

#### webhook (`engine/metadata-modules/webhook/webhook.resolver.ts`) - 3

- `createWebhook(input: CreateWebhookInput!): Webhook!`
- `updateWebhook(input: UpdateWebhookInput!): Webhook!`
- `deleteWebhook(id: UUID!): Webhook!`

#### record-sharing (`engine/permissions/record-share/resolvers/record-sharing.resolver.ts`) - 3

- `setRecordPrivate(target: RecordTargetInput!, isPrivate: Boolean!): RecordSharingDTO!`
- `setRecordShare(target: RecordTargetInput!, principal: RecordSharePrincipalInput!, accessLevel: RecordShareAccessLevel!): RecordSharingDTO!`
- `removeRecordShare(target: RecordTargetInput!, principal: RecordSharePrincipalInput!): RecordSharingDTO!`

#### event-stream (`engine/subscriptions/event-stream.resolver.ts`) - 2

- `addQueryToEventStream(input: AddQuerySubscriptionInput!): Boolean!`
- `removeQueryFromEventStream(input: RemoveQueryFromEventStreamInput!): Boolean!`

#### create-calendar-event (`modules/calendar/calendar-event-creation-manager/resolvers/create-calendar-event.resolver.ts`) - 1

- `createCalendarEvent(input: CreateCalendarEventInput!): CreateCalendarEventOutput!`

#### channel-sync (`modules/connected-account/channel-sync/channel-sync.resolver.ts`) - 1

- `startChannelSync(connectedAccountId: UUID!): ChannelSyncSuccess!`

#### dashboard (`modules/dashboard/resolvers/dashboard.resolver.ts`) - 1

- `duplicateDashboard(id: UUID!): DuplicatedDashboard!`

#### emailing-send (`modules/emailing/resolvers/emailing-send.resolver.ts`) - 3

- `sendMessageCampaign(input: SendMessageCampaignInput!): SendMessageCampaignOutputDTO!`
- `cancelMessageCampaign(input: CancelMessageCampaignInput!): CancelMessageCampaignOutputDTO!`
- `sendMessageCampaignTest(input: SendMessageCampaignTestInput!): SendEmailViaDomainOutput!`

#### message-list (`modules/emailing/resolvers/message-list.resolver.ts`) - 2

- `duplicateMessageList(id: UUID!): DuplicatedMessageList!`
- `triggerAddPeopleToMessageListJob(input: TriggerAddPeopleToMessageListJobInput!): TriggerAddPeopleToMessageListJobResult!`

#### message-suppression (`modules/emailing/resolvers/message-suppression.resolver.ts`) - 2

- `createMessageSuppression(input: CreateMessageSuppressionInput!): MessageSuppression!`
- `deleteMessageSuppression(id: UUID!): Boolean!`

#### unsubscribe-topic (`modules/emailing/resolvers/unsubscribe-topic.resolver.ts`) - 3

- `createUnsubscribeTopic(input: CreateUnsubscribeTopicInput!): UnsubscribeTopic!`
- `updateUnsubscribeTopic(input: UpdateUnsubscribeTopicInput!): UnsubscribeTopic!`
- `deleteUnsubscribeTopic(id: String!): Boolean!`

#### send-email (`modules/messaging/message-outbound-manager/resolvers/send-email.resolver.ts`) - 1

- `sendEmail(input: SendEmailInput!): SendEmailOutput!`

#### (not found in a non-Enterprise resolver file of the checkout) - 26

- `refreshEnterpriseValidityToken(): Boolean!`
- `releaseEnterpriseServerBinding(): EnterpriseLicenseInfoDTO!`
- `setEnterpriseKey(enterpriseKey: String!): EnterpriseLicenseInfoDTO!`
- `setBillingPartnerCode(partnerCode: String!): BillingPartnerCode!`
- `checkoutSession(recurringInterval: SubscriptionInterval!, plan: BillingPlanKey!, requirePaymentMethod: Boolean!, successUrlPath: String): BillingSession!`
- `createSubscriptionPaymentIntent(recurringInterval: SubscriptionInterval!, plan: BillingPlanKey!, requirePaymentMethod: Boolean!, successUrlPath: String, idempotencyKey: String!): BillingPaymentIntent!`
- `createBillingPaymentMethodSetupIntent(): BillingPaymentIntent!`
- `switchSubscriptionInterval(): BillingUpdate!`
- `switchBillingPlan(plan: BillingPlanKey): BillingUpdate!`
- `cancelSwitchBillingPlan(): BillingUpdate!`
- `cancelSwitchBillingInterval(): BillingUpdate!`
- `setResourceCreditSubscriptionPrice(priceId: String!): BillingUpdate!`
- `updateUserCreditsFallback(userCreditsFallback: UserCreditsFallback!): BillingCustomer!`
- `endSubscriptionTrialPeriod(): BillingEndTrialPeriod!`
- `cancelSwitchResourceCreditPrice(): BillingUpdate!`
- `createValidationRule(input: CreateValidationRuleInput!): ValidationRule!`
- `updateValidationRule(input: UpdateValidationRuleInput!): ValidationRule!`
- `deleteValidationRule(id: UUID!): ValidationRule!`
- `upsertRowLevelPermissionPredicates(input: UpsertRowLevelPermissionPredicatesInput!): UpsertRowLevelPermissionPredicatesResult!`
- `createRelatedRecordPath(input: CreateRelatedRecordPathInput!): RelatedRecordPath!`
- `deleteRelatedRecordPath(id: UUID!): RelatedRecordPath!`
- `upgradeApplication(appRegistrationId: String!, targetVersion: String!): Boolean!`
- `createOIDCIdentityProvider(input: SetupOIDCSsoInput!): SetupSso!`
- `createSAMLIdentityProvider(input: SetupSAMLSsoInput!): SetupSso!`
- `deleteSSOIdentityProvider(input: DeleteSsoInput!): DeleteSso!`
- `editSSOIdentityProvider(input: EditSsoInput!): EditSso!`
