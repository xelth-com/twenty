//! The six operations of the sign-in exchange, each answering what the reference answers in its recorded
//! case of `docs/upstream/12-sign-in-observed.md`, and `renewToken`, refused by name.
//!
//! A request with an identity root field reaches [`Identity::serve`] with the credential rules already
//! applied by [`Identity::authenticate`] (the reference checks a presented credential before any
//! operation, public ones included: probed in the twin run). Arguments are read from the document and its
//! variables; a form this layer does not serve (an alias, a directive, a missing or non-text argument, two
//! root fields) is refused by name with `eck_unsupported` and **never forwarded**: a sign-in that reached
//! the reference would make a session there that this gateway knows nothing of.

use std::net::IpAddr;

use crm_auth::{
    exchange_login_token, peek_kind, sign_in, sign_out, ClientInfo, Password, RngCoreAdapter,
    SecretHash, SecretKind, SignInError, ThrottleDecision, Timestamp,
};
use crm_state::query::{collect_fields, effective_variables, resolve_args, Doc, OpKind, Operation};
use crm_state::validate;
use crm_store::AttemptKeys;
use rand_core::OsRng;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use tracing::{info, warn};

use super::project::project;
use super::reply::{self, Extensions, Reply};
use super::{header_str, Authenticated, Identity, Parsed, RequestCtx};
use crate::native::refusal;

/// A refusal by name: the reference is not asked, nothing is performed.
pub fn refuse_by_name(why: &str) -> Reply {
    Reply {
        status: 200,
        content_type: "application/json; charset=utf-8".into(),
        body: refusal(why).to_string(),
        set_cookies: Vec::new(),
        headers: Vec::new(),
    }
}

fn text<'a>(args: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Value::as_str)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The text of an address as the reference shows one (`::ffff:172.19.0.1` for an IPv4 peer).
fn ip_text(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => format!("::ffff:{v4}"),
        IpAddr::V6(v6) => v6.to_string(),
    }
}

/// A value of an operation: the field's value and the cookies the answer sets.
type Served = Result<(Value, Vec<String>), Reply>;

impl Identity {
    /// Serves a request whose only root field is an identity operation.
    pub(super) async fn serve(
        &self,
        ctx: &RequestCtx<'_>,
        parsed: &Parsed,
        doc: &Doc,
        op: &Operation<'_>,
        names: &[String],
        accepts: bool,
    ) -> Reply {
        // 1. a mutation runs on POST only (decision 1)
        if op.kind == OpKind::Mutation && ctx.method != "POST" {
            return reply::mutation_by_get();
        }
        if op.kind == OpKind::Subscription {
            return refuse_by_name("an identity operation as a subscription");
        }
        // 2. one root field, in a form this layer serves
        if names.len() != 1 {
            return refuse_by_name("an identity operation together with other root fields");
        }
        let root = match op.kind {
            OpKind::Query => self.schema.query.clone(),
            _ => self.schema.mutation.clone().unwrap_or_default(),
        };
        let collected = match collect_fields(&self.schema, &op.fragments, &[op.selection], &root) {
            Ok(c) if c.len() == 1 => c,
            Ok(_) => return refuse_by_name("an identity operation with more than one root field"),
            Err(r) => return refuse_by_name(&r.message),
        };
        let field = &collected[0];
        let variables = match effective_variables(op, &parsed.variables) {
            Ok(v) => v,
            Err(r) => return refuse_by_name(&r.message),
        };
        // 3. the credential, if one is presented (public operations included)
        let auth = match self.authenticate(ctx).await {
            Ok(auth) => auth,
            Err(reply) => return reply,
        };
        // 4. a query is validated against the schema as the reference validates it
        if op.kind == OpKind::Query {
            match validate::check(&self.schema, doc, op, &variables) {
                Ok(None) => {}
                Ok(Some(invalid)) => {
                    return Reply {
                        status: 200,
                        content_type: "application/json; charset=utf-8".into(),
                        body: json!({ "errors": [invalid.to_json()] }).to_string(),
                        set_cookies: Vec::new(),
                        headers: Vec::new(),
                    }
                }
                Err(r) => return refuse_by_name(&r.message),
            }
        }
        let args = match resolve_args(&field.field.arguments, &variables) {
            Ok(a) => a,
            Err(r) => return refuse_by_name(&r.message),
        };
        let now = self.now();
        let served = match field.name.as_str() {
            "getPublicWorkspaceDataByDomain" => Ok((self.public_value(), Vec::new())),
            "checkUserExists" => self.check_user_exists(&args).await,
            "getLoginTokenFromCredentials" => self.login(ctx, &args, now, accepts).await,
            "getAuthTokensFromLoginToken" => self.exchange(ctx, &args, now, accepts).await,
            "signOut" => self.sign_out(ctx, auth.as_ref()).await,
            "currentUserSessions" => self.current_sessions(auth.as_ref(), now, ctx, accepts).await,
            "trackAnalytics" => self.track_analytics(ctx, now, accepts),
            "renewToken" => Err(refuse_by_name(
                "renewToken is not served: the stock frontend never calls it, and the reference's behaviour \
                 (a new session on every call, a refresh token that still works after sign-out) is not reproduced",
            )),
            other => Err(refuse_by_name(&format!("the identity operation {other}"))),
        };
        let (value, cookies) = match served {
            Ok(v) => v,
            Err(reply) => return reply,
        };
        let Some(def) = self.schema.field(&root, &field.name) else {
            return refuse_by_name(&format!("{root} has no field {}", field.name));
        };
        match project(
            &self.schema,
            &op.fragments,
            &def.ty,
            &field.selections,
            &value,
        ) {
            Ok(projected) => {
                let mut data = Map::new();
                data.insert(field.name.clone(), projected);
                info!(operation = %field.name, "identity operation served");
                reply::data(accepts, Value::Object(data)).with_cookies(cookies)
            }
            Err(r) => refuse_by_name(&r.message),
        }
    }

    /// `getPublicWorkspaceDataByDomain`: the mark's public data with this gateway's own address.
    pub(super) fn public_value(&self) -> Value {
        let mut public = self.public.clone();
        public.insert(
            "id".into(),
            Value::String(self.workspace.as_str().to_owned()),
        );
        public.insert(
            "workspaceUrls".into(),
            json!({
                "subdomainUrl": format!("{}/", self.config.public_origins.first().cloned().unwrap_or_default()),
                "customUrl": null,
            }),
        );
        Value::Object(public)
    }

    /// `checkUserExists`: whether the e-mail is a live user's, and in how many workspaces it is a member
    /// (the store holds one workspace; the reference counts every workspace of its server, so its answer
    /// for a user who is in two is 2 - see the notes).
    async fn check_user_exists(&self, args: &Map<String, Value>) -> Served {
        let Some(email) = text(args, "email") else {
            return Err(refuse_by_name("checkUserExists needs an e-mail as text"));
        };
        let user = self
            .store
            .user_by_email(email)
            .await
            .map_err(|e| self.store_failure(&e, false))?;
        let (exists, count) = match user {
            Some(user) => {
                let count = self
                    .store
                    .memberships_of_user(&user.id)
                    .await
                    .map_err(|e| self.store_failure(&e, false))?
                    .len();
                (true, count)
            }
            None => (false, 0),
        };
        Ok((
            json!({ "exists": exists, "availableWorkspacesCount": count, "isEmailVerified": exists }),
            Vec::new(),
        ))
    }

    /// `trackAnalytics`: the sign-in page sends it before anybody is signed in. Answered `{ success: true }` as the reference answers
    /// and **kept nowhere**: the body limit is the gateway's (`MAX_GRAPHQL_BODY`), and each address may send as many in the window as
    /// it may sign-in attempts (`max_per_address`); beyond that it is throttled like a sign-in. The counter is in memory.
    fn track_analytics(&self, ctx: &RequestCtx<'_>, now: Timestamp, accepts: bool) -> Served {
        let address: [u8; 32] = Sha256::digest(
            format!(
                "analytics\0{}",
                ctx.peer
                    .map_or_else(|| "unknown".to_owned(), |p| ip_text(p.ip()))
            )
            .as_bytes(),
        )
        .into();
        let limits = &self.config.limits;
        let refuse_in_ms = {
            let Ok(mut counters) = self.analytics.lock() else {
                return Err(reply::throttled(1, accepts));
            };
            // the counters of other windows are dropped, and the map is bounded
            counters.retain(|_, (start, _)| now.since_ms(Timestamp(*start)) < limits.window_ms);
            if counters.len() >= 4096 && !counters.contains_key(&address) {
                Some(limits.window_ms)
            } else {
                let entry = counters.entry(address).or_insert((now.0, 0));
                if entry.1 >= limits.max_per_address {
                    Some((limits.window_ms - now.since_ms(Timestamp(entry.0))).max(1))
                } else {
                    entry.1 += 1;
                    None
                }
            }
        };
        if let Some(ms) = refuse_in_ms {
            let seconds = u64::try_from(ms.max(1)).unwrap_or(1).div_ceil(1000);
            info!("a trackAnalytics call was throttled");
            return Err(reply::throttled(seconds.max(1), accepts));
        }
        Ok((json!({ "success": true }), Vec::new()))
    }

    fn store_failure(&self, error: &crm_store::StoreError, accepts: bool) -> Reply {
        warn!(%error, "the identity store failed");
        reply::store_error(accepts)
    }

    /// `getLoginTokenFromCredentials`: throttle, then one verification on every path (`crm_auth::sign_in`).
    async fn login(
        &self,
        ctx: &RequestCtx<'_>,
        args: &Map<String, Value>,
        now: Timestamp,
        accepts: bool,
    ) -> Served {
        let (Some(email), Some(password_text), Some(origin)) = (
            text(args, "email"),
            text(args, "password"),
            text(args, "origin"),
        ) else {
            return Err(refuse_by_name(
                "getLoginTokenFromCredentials needs email, password and origin as text",
            ));
        };
        // the counters: per account (the e-mail lower-cased) and per address (the TCP peer)
        let account = hex(&Sha256::digest(
            format!("account\0{}", crm_store::normalise_email(email)).as_bytes(),
        ));
        let address = hex(&Sha256::digest(
            format!(
                "address\0{}",
                ctx.peer
                    .map_or_else(|| "unknown".to_owned(), |p| ip_text(p.ip()))
            )
            .as_bytes(),
        ));
        let keys = AttemptKeys {
            account: &account,
            address: &address,
        };
        let outcome = self
            .store
            .throttle_attempt(keys, now, &self.config.limits)
            .await
            .map_err(|e| self.store_failure(&e, accepts))?;
        if let ThrottleDecision::Refuse { retry_after_ms } = outcome.decision {
            let seconds = u64::try_from(retry_after_ms.max(1))
                .unwrap_or(1)
                .div_ceil(1000);
            info!("a sign-in attempt was throttled");
            return Err(reply::throttled(seconds.max(1), accepts));
        }
        // too short or too long a password is refused before any hashing; it is a wrong password
        let Ok(password) = Password::new(password_text) else {
            return Err(wrong_password(accepts));
        };
        let user = self
            .store
            .user_by_email(email)
            .await
            .map_err(|e| self.store_failure(&e, accepts))?;
        let membership = match &user {
            Some(user) => self
                .store
                .membership(&user.id, &self.workspace)
                .await
                .map_err(|e| self.store_failure(&e, accepts))?,
            None => None,
        };
        let (hasher, policy) = (self.hasher, self.config.policy);
        let (blocking_user, blocking_membership, origin_owned) = (
            user.clone(),
            membership.as_ref().map(|m| m.membership.clone()),
            origin.to_owned(),
        );
        // Argon2id is the work of a sign-in: it runs off the async threads
        let result = tokio::task::spawn_blocking(move || {
            sign_in(
                &hasher,
                &mut RngCoreAdapter(OsRng),
                blocking_user.as_ref(),
                blocking_membership.as_ref(),
                &password,
                &origin_owned,
                now,
                &policy,
            )
        })
        .await;
        let Ok(result) = result else {
            warn!("the sign-in task failed");
            return Err(reply::store_error(accepts));
        };
        let issued = match result {
            Ok(issued) => issued,
            Err(SignInError::UserNotFound | SignInError::NoMembership) => {
                return Err(reply::resolver_error(
                    accepts,
                    "User not found",
                    "UNAUTHENTICATED",
                    "USER_NOT_FOUND",
                    "User not found.",
                    Extensions::SubCodeFirst,
                ))
            }
            Err(SignInError::WrongPassword) => return Err(wrong_password(accepts)),
            Err(SignInError::InvalidOrigin) => {
                return Err(reply::resolver_error(
                    accepts,
                    "origin is invalid",
                    "BAD_USER_INPUT",
                    "BAD_USER_INPUT",
                    "An error occurred.",
                    Extensions::SubCodeFirst,
                ))
            }
            Err(SignInError::Random) => return Err(reply::store_error(accepts)),
        };
        let expect = user.as_ref().and_then(|u| u.password_hash.as_ref());
        let rehash = issued.rehash.as_ref().zip(expect);
        self.store
            .issue_login_token(&issued.stored, rehash)
            .await
            .map_err(|e| self.store_failure(&e, accepts))?;
        // the attempt succeeded: it is taken back, so the limits are limits on failures
        if let Err(e) = self.store.throttle_success(keys).await {
            warn!(error = %e, "a successful sign-in's attempt could not be taken back");
        }
        if let Some(bridge) = &self.bridge {
            bridge
                .login(
                    &issued.stored.token_hash.to_hex(),
                    email,
                    password_text,
                    origin,
                    header_str(ctx.headers, "host"),
                )
                .await;
        }
        Ok((
            json!({ "loginToken": {
                "token": issued.shown.expose(),
                "expiresAt": reply::iso_ms(issued.stored.expires_at),
            } }),
            Vec::new(),
        ))
    }

    /// `getAuthTokensFromLoginToken`: one login token, once, into a session (`crm_auth::exchange_login_token`
    /// and the store's compare-and-set), and its cookie.
    async fn exchange(
        &self,
        ctx: &RequestCtx<'_>,
        args: &Map<String, Value>,
        now: Timestamp,
        accepts: bool,
    ) -> Served {
        let (Some(presented), Some(origin)) = (text(args, "loginToken"), text(args, "origin"))
        else {
            return Err(refuse_by_name(
                "getAuthTokensFromLoginToken needs loginToken and origin as text",
            ));
        };
        let unauthenticated = |message: &str| {
            reply::resolver_error(
                accepts,
                message,
                "UNAUTHENTICATED",
                "UNAUTHENTICATED",
                "You must be authenticated to perform this action.",
                Extensions::FriendlyFirst,
            )
        };
        // a secret of ours that is not a login token (case 83: an access token as a login token)
        if peek_kind(presented).is_some_and(|k| k != SecretKind::LoginToken) {
            return Err(reply::resolver_error(
                accepts,
                "Expected a login token",
                "FORBIDDEN",
                "INVALID_JWT_TOKEN_TYPE",
                "An error occurred.",
                Extensions::SubCodeFirst,
            ));
        }
        let Ok(hash) = SecretHash::from_presented(SecretKind::LoginToken, presented) else {
            return Err(unauthenticated("Token invalid."));
        };
        let stored = self
            .store
            .login_token(&hash)
            .await
            .map_err(|e| self.store_failure(&e, accepts))?;
        let membership = match &stored {
            Some(token) => self
                .store
                .membership_by_id(&token.membership_id)
                .await
                .map_err(|e| self.store_failure(&e, accepts))?,
            None => None,
        };
        let client = ClientInfo {
            user_agent: header_str(ctx.headers, "user-agent").map(str::to_owned),
            ip_address: ctx.peer.map(|p| ip_text(p.ip())),
            ..ClientInfo::default()
        };
        let exchange = exchange_login_token(
            &mut RngCoreAdapter(OsRng),
            presented,
            origin,
            &self.workspace,
            stored.as_ref(),
            membership.as_ref().map(|m| &m.membership),
            client,
            now,
            &self.config.policy,
        )
        .map_err(|e| {
            use crm_auth::ExchangeError as E;
            match e {
                E::AlreadyUsed => unauthenticated("Login token has already been used"),
                E::Expired => unauthenticated("Token has expired."),
                E::Random => reply::store_error(accepts),
                E::Unknown
                | E::WorkspaceMismatch
                | E::OriginMismatch
                | E::NoMembership
                | E::InvalidOrigin => unauthenticated("Token invalid."),
            }
        })?;
        let won = self
            .store
            .apply_exchange(&exchange.consumption, &exchange.session)
            .await
            .map_err(|e| self.store_failure(&e, accepts))?;
        if !won {
            // another exchange of this token was applied first
            return Err(unauthenticated("Login token has already been used"));
        }
        if let Some(bridge) = &self.bridge {
            bridge
                .exchange(
                    &hash.to_hex(),
                    exchange.session.id.as_str(),
                    header_str(ctx.headers, "host"),
                )
                .await;
        }
        let secure = self.secure_for(header_str(ctx.headers, "origin"));
        let cookie = reply::session_cookie(
            exchange.issued.session_secret.expose(),
            exchange.session.expires_at,
            secure,
        );
        let token = |t: &crm_auth::IssuedToken| json!({ "token": t.secret.expose(), "expiresAt": reply::iso_ms(t.expires_at) });
        Ok((
            json!({ "tokens": {
                "accessOrWorkspaceAgnosticToken": token(&exchange.issued.access),
                // v2.65.1 issues none: "Always null. Will be removed."
                "refreshToken": null,
            } }),
            vec![cookie],
        ))
    }

    /// `signOut`: revokes the session the request is signed in with (the reference's sign-out is per
    /// session) and clears the cookie; with no credential at all the answer is `true` and nothing happens
    /// (what the reference answers, probed).
    async fn sign_out(&self, ctx: &RequestCtx<'_>, auth: Option<&Authenticated>) -> Served {
        let Some(Authenticated::Session { session, .. }) = auth else {
            return Ok((Value::Bool(true), Vec::new()));
        };
        let revocation = sign_out(session, self.now());
        self.store
            .revoke_session(&revocation)
            .await
            .map_err(|e| self.store_failure(&e, false))?;
        // its event streams end now, and what they had queued is not sent
        self.session_ended(session.id.as_str());
        if let Some(bridge) = &self.bridge {
            let origin = header_str(ctx.headers, "origin");
            bridge
                .sign_out(session.id.as_str(), header_str(ctx.headers, "host"), origin)
                .await;
        }
        let secure = self.secure_for(header_str(ctx.headers, "origin"));
        Ok((Value::Bool(true), reply::clearing_cookies(secure)))
    }

    /// `currentUserSessions`: the live sessions of the caller's user in the workspace, newest first.
    async fn current_sessions(
        &self,
        auth: Option<&Authenticated>,
        now: Timestamp,
        ctx: &RequestCtx<'_>,
        accepts: bool,
    ) -> Served {
        let Some(Authenticated::Session { session, .. }) = auth else {
            return Err(self.no_credential(ctx.endpoint, accepts));
        };
        let sessions = self
            .store
            .sessions_of_user(&session.user_id, &self.workspace)
            .await
            .map_err(|e| self.store_failure(&e, accepts))?;
        let shown: Vec<Value> = sessions
            .iter()
            .filter(|s| s.revoked_at.is_none() && now < s.expires_at)
            .map(|s| {
                json!({
                    "id": s.id.as_str(),
                    "workspaceId": s.workspace_id.as_str(),
                    "authProvider": s.auth_provider,
                    "isImpersonating": s.is_impersonating,
                    "userAgent": s.client.user_agent,
                    "ipAddress": s.client.ip_address,
                    "country": s.client.country,
                    "region": s.client.region,
                    "city": s.client.city,
                    "createdAt": reply::iso_ms(s.created_at),
                    "lastActiveAt": reply::iso_ms(s.last_active_at),
                    "expiresAt": reply::iso_ms(s.expires_at),
                    "isCurrent": s.id == session.id,
                })
            })
            .collect();
        Ok((Value::Array(shown), Vec::new()))
    }
}

fn wrong_password(accepts: bool) -> Reply {
    reply::resolver_error(
        accepts,
        "Wrong password",
        "FORBIDDEN",
        "FORBIDDEN_EXCEPTION",
        "Wrong password.",
        Extensions::SubCodeFirst,
    )
}
