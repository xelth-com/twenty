//! The client configuration (`GET /client-config`, and the same body inside the application's page): **our server's**, not a
//! copy of the reference's (WP-066, decision 4). One row per field of the reference's body
//! (`contract/<release>/client-config.json`, in its order; v2.65.1 has one more field than the 38 rows here, see the test): the value ours has, and why that is true of this
//! server. A field that names a capability this server does not have takes the disabled or absent value even where the
//! reference says otherwise. The same rows are in `docs/notes/current-user.md`; the test below holds the names and the
//! order to the reference's file.
//!
//! The configuration reveals nothing but these rows: no secret, no path, no store, no user, no version of anything but
//! the contract. `GET /client-config` needs no caller (the sign-in page asks for it).

use serde_json::{json, Map, Value};

use crate::identity::normalise_origin;

/// The contract version this gateway serves: the reference's release (the data files and the schema snapshot it is built
/// with are of it). `compat/workspace-state.json` says `Twenty <release>`; a test holds the two together.
pub const APP_VERSION: &str = crate::release::RELEASE;

/// What the configuration depends on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientConfig {
    /// The gateway's public origin (`scheme://host[:port]`, normalised): the first of `ECK_CRM_PUBLIC_ORIGINS`.
    origin: String,
    /// The host of the origin.
    host: String,
    /// Development only (`ECK_CRM_DEV_SIGN_IN_PREFILLED=on`): the sign-in form is filled with the demo user.
    sign_in_prefilled: bool,
}

impl ClientConfig {
    /// `origin` is the configured public origin. `None` for text that is not an origin.
    pub fn new(origin: &str, sign_in_prefilled: bool) -> Option<ClientConfig> {
        let origin = normalise_origin(origin)?;
        let host = reqwest::Url::parse(&origin)
            .ok()?
            .host_str()?
            .trim_matches(['[', ']'])
            .to_owned();
        Some(ClientConfig {
            origin,
            host,
            sign_in_prefilled,
        })
    }

    /// The fields, in the reference's order, each with its value and the reason it is true of this server.
    pub fn rows(&self) -> Vec<(&'static str, Value, &'static str)> {
        vec![
            ("appVersion", json!(APP_VERSION), "the contract version this gateway serves (the schema snapshot and data files are of it)"),
            ("billing", json!({"isBillingEnabled": false, "trialPeriods": []}), "no billing and no trial exist in this server; the reference lists two trial periods, which would offer one"),
            ("aiModels", json!([]), "no AI model is wired"),
            ("aiEvaluationModels", json!([]), "no AI model is wired (the reference lists one evaluation model)"),
            ("aiModelTiers", json!([]), "no AI model is wired"),
            ("authProviders", json!({"google": false, "magicLink": false, "password": true, "microsoft": false, "sso": []}), "password sign-in is the only one this server has (WP-065); the same as the reference's"),
            ("signInPrefilled", json!(self.sign_in_prefilled), "false unless the development-only setting ECK_CRM_DEV_SIGN_IN_PREFILLED=on switches it on"),
            ("isMultiWorkspaceEnabled", json!(false), "one workspace per store"),
            ("isEmailVerificationRequired", json!(false), "no e-mail is ever sent, so none can be verified"),
            ("defaultSubdomain", json!("app"), "only read when several workspaces are enabled, which they are not; the reference's value, not a capability"),
            ("frontDomain", json!(self.host), "the host of the configured public origin"),
            ("serverUrl", json!(self.origin), "the configured public origin (the request's Host header is never used)"),
            ("publicFunctionDomain", Value::Null, "no public functions exist"),
            ("support", json!({"supportDriver": "NONE"}), "no support chat"),
            ("sentry", json!({"release": APP_VERSION, "tracesSampleRate": 0}), "no error-reporting DSN and no tracing (the reference samples a tenth of traces)"),
            ("captcha", json!({}), "no captcha provider"),
            ("api", json!({"mutationMaximumAffectedRecords": 100}), "a limit, not a capability: the frontend batches by it; the reference's value, and no smaller than what this server accepts (open for the supervisor: whether the executor enforces 100)"),
            ("onboarding", Value::Null, "no onboarding flow"),
            ("isAttachmentPreviewEnabled", json!(false), "attachment files are not served (the reference says true)"),
            ("analyticsEnabled", json!(false), "analytics are answered and dropped (TrackAnalytics); nothing is collected"),
            ("canManageFeatureFlags", json!(false), "feature flags are the stored workspace state; this server has no admin panel to change them"),
            ("publicFeatureFlags", json!([]), "the one lab flag of the reference is for the REST metadata API, which this server does not serve"),
            ("isCookieSessionEnabled", json!(true), "sessions are cookies (WP-065)"),
            ("isMicrosoftMessagingEnabled", json!(false), "no messaging sync"),
            ("isMicrosoftCalendarEnabled", json!(false), "no calendar sync"),
            ("isGoogleMessagingEnabled", json!(false), "no messaging sync"),
            ("isGoogleCalendarEnabled", json!(false), "no calendar sync"),
            ("isConfigVariablesInDbEnabled", json!(false), "no admin panel and no configuration kept in the database (the reference says true)"),
            ("isImapSmtpCaldavEnabled", json!(false), "no connected accounts (the reference says true)"),
            ("isEmailingDomainInDemoMode", json!(false), "no emailing domains exist (the reference says true)"),
            ("allowRequestsToTwentyIcons", json!(false), "the page makes no request to an outside icon service (the reference says true)"),
            ("isBookCallOnboardingStepEnabled", json!(false), "no onboarding"),
            ("isCompanyEnrichmentEnabled", json!(false), "no enrichment"),
            ("isCloudflareIntegrationEnabled", json!(false), "no Cloudflare integration"),
            ("isClickHouseConfigured", json!(false), "no ClickHouse"),
            ("isWorkspaceSchemaDDLLocked", json!(false), "this server has no workspace schema of that kind to lock"),
            ("isOnboardingAiChatEnabled", json!(false), "no AI chat"),
            ("enterpriseInstanceType", Value::Null, "no enterprise licence of any kind; the reference says `production`, a value this server cannot stand behind (open for the supervisor: what the frontend does with null)"),
        ]
    }

    /// The body of `GET /client-config`.
    pub fn json(&self) -> Value {
        let mut out = Map::new();
        for (name, value, _) in self.rows() {
            out.insert(name.to_owned(), value);
        }
        Value::Object(out)
    }

    /// The public origin.
    pub fn origin(&self) -> &str {
        &self.origin
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference() -> Value {
        serde_json::from_str(crate::release::contract_text!("client-config.json"))
            .expect("the committed reference body is JSON")
    }

    #[test]
    fn the_fields_and_their_order_are_the_references() {
        let ours = ClientConfig::new("http://127.0.0.1:3480", false)
            .unwrap()
            .json();
        // v2.65.1 added `webPushVapidPublicKey` (a public key of the reference's push service): the row, and what this server says
        // for it, is stage 3's (WP-071), so the reference's list less that one is what ours holds until then
        let want: Vec<String> = reference()
            .as_object()
            .unwrap()
            .keys()
            .filter(|k| k.as_str() != "webPushVapidPublicKey")
            .cloned()
            .collect();
        let got: Vec<String> = ours.as_object().unwrap().keys().cloned().collect();
        assert_eq!(got, want);
        assert_eq!(got.len(), 38);
        assert!(reference().get("webPushVapidPublicKey").is_some());
    }

    #[test]
    fn the_server_url_is_the_configured_origin_and_nothing_names_the_references_address() {
        let c = ClientConfig::new("http://127.0.0.1:3480/", false)
            .unwrap()
            .json();
        assert_eq!(c["serverUrl"], "http://127.0.0.1:3480");
        assert_eq!(c["frontDomain"], "127.0.0.1");
        let text = c.to_string();
        assert!(
            !text.contains("3410") && !text.contains("localhost"),
            "{text}"
        );
        assert!(ClientConfig::new("not an origin", false).is_none());
        assert!(ClientConfig::new("http://h/path", false).is_none());
    }

    #[test]
    fn sign_in_is_prefilled_only_when_the_development_setting_says_so() {
        assert_eq!(
            ClientConfig::new("http://h", false).unwrap().json()["signInPrefilled"],
            false
        );
        assert_eq!(
            ClientConfig::new("http://h", true).unwrap().json()["signInPrefilled"],
            true
        );
    }

    #[test]
    fn a_capability_this_server_lacks_is_never_copied() {
        let c = ClientConfig::new("http://h", false).unwrap().json();
        let r = reference();
        // every boolean the reference says true that names a capability ours lacks is false here
        for name in [
            "isAttachmentPreviewEnabled",
            "isConfigVariablesInDbEnabled",
            "isImapSmtpCaldavEnabled",
            "isEmailingDomainInDemoMode",
            "allowRequestsToTwentyIcons",
        ] {
            assert_eq!(r[name], true, "{name}: the reference says true");
            assert_eq!(c[name], false, "{name}");
        }
        for name in [
            "aiModels",
            "aiEvaluationModels",
            "aiModelTiers",
            "publicFeatureFlags",
        ] {
            assert_eq!(c[name], json!([]), "{name}");
        }
        assert_eq!(c["billing"]["trialPeriods"], json!([]));
        assert!(c["authProviders"]["sso"].as_array().unwrap().is_empty());
        assert_eq!(c["authProviders"]["google"], false);
    }

    #[test]
    fn it_reveals_no_secret_path_or_address_of_the_machine() {
        let text = ClientConfig::new("http://127.0.0.1:3480", true)
            .unwrap()
            .json()
            .to_string();
        for forbidden in [
            "eyJ", "Bearer", "\\\\", ":\\", "/Users/", "store", "api_key", "key_",
        ] {
            assert!(!text.contains(forbidden), "{forbidden}");
        }
    }

    #[test]
    fn the_app_version_is_the_state_files() {
        let state = include_str!("../../../compat/workspace-state.json");
        assert!(
            state.contains(&format!("Twenty {APP_VERSION}")),
            "compat/workspace-state.json names another release"
        );
    }
}
