use super::*;
use login::default_client::get_codex_user_agent;

// Duration before a browser ChatGPT login attempt is abandoned.
const LOGIN_CHATGPT_TIMEOUT: Duration = Duration::from_secs(10 * 60);
// The override is intentionally available only in debug builds, matching the login path below.
#[cfg(debug_assertions)]
const LOGIN_ISSUER_OVERRIDE_ENV_VAR: &str = "CODEX_APP_SERVER_LOGIN_ISSUER";

#[derive(Clone)]
struct LoginApiKeyParams {
    api_key: String,
}

enum ActiveLogin {
    Browser {
        shutdown_handle: ShutdownHandle,
        login_id: Uuid,
        gate: Arc<LoginPersistGate>,
    },
    DeviceCode {
        cancel: CancellationToken,
        login_id: Uuid,
        gate: Arc<LoginPersistGate>,
    },
}

impl ActiveLogin {
    fn login_id(&self) -> Uuid {
        match self {
            ActiveLogin::Browser { login_id, .. } | ActiveLogin::DeviceCode { login_id, .. } => {
                *login_id
            }
        }
    }

    fn gate(&self) -> &Arc<LoginPersistGate> {
        match self {
            ActiveLogin::Browser { gate, .. } | ActiveLogin::DeviceCode { gate, .. } => gate,
        }
    }

    fn cancel(&self) {
        match self {
            ActiveLogin::Browser {
                shutdown_handle, ..
            } => shutdown_handle.shutdown(),
            ActiveLogin::DeviceCode { cancel, .. } => cancel.cancel(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum CancelLoginError {
    NotFound,
}

enum RefreshTokenRequestOutcome {
    NotAttemptedOrSucceeded,
    FailedTransiently,
    FailedPermanently,
}

#[derive(Clone, Copy)]
enum AccountBackendAction {
    ReadRateLimits,
    NotifyWorkspaceOwner,
}

struct AccountBackendRequest {
    client: BackendClient,
}

struct AddCreditsNudgeEmailRequest {
    credit_type: BackendAddCreditsNudgeCreditType,
}

enum AddCreditsNudgeEmailOutcome {
    Sent,
    CooldownActive,
}

struct AccountRateLimitSnapshots {
    primary: CoreRateLimitSnapshot,
    by_limit_id: HashMap<String, CoreRateLimitSnapshot>,
}

impl Drop for ActiveLogin {
    fn drop(&mut self) {
        // Any transition that drops the active login (cancel, logout, or being
        // replaced by a newer attempt) supersedes this attempt's credential
        // persistence and post-login notification.
        self.gate().invalidate();
        self.cancel();
    }
}

#[derive(Clone)]
pub(crate) struct AccountRequestProcessor {
    auth_manager: Arc<AuthManager>,
    thread_service: Arc<ThreadService>,
    outgoing: Arc<OutgoingMessageSender>,
    config: Arc<Config>,
    config_manager: ConfigManager,
    active_login: Arc<Mutex<Option<ActiveLogin>>>,
    /// Serializes credential persistence, reload, and account notifications
    /// against logout/cancel so a superseded login can never re-activate
    /// credentials after logout.
    login_persist_lock: Arc<tokio::sync::Mutex<()>>,
}

impl AccountRequestProcessor {
    pub(crate) fn new(
        auth_manager: Arc<AuthManager>,
        thread_service: Arc<ThreadService>,
        outgoing: Arc<OutgoingMessageSender>,
        config: Arc<Config>,
        config_manager: ConfigManager,
    ) -> Self {
        Self {
            auth_manager,
            thread_service,
            outgoing,
            config,
            config_manager,
            active_login: Arc::new(Mutex::new(None)),
            login_persist_lock: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    pub(crate) async fn login_account(
        &self,
        request_id: ConnectionRequestId,
        params: LoginAccountParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.login_v2(request_id, params).await.map(|()| None)
    }

    pub(crate) async fn logout_account(
        &self,
        request_id: ConnectionRequestId,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.logout_v2(request_id).await.map(|()| None)
    }

    pub(crate) async fn cancel_login_account(
        &self,
        params: CancelLoginAccountParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.cancel_login_response(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn get_account(
        &self,
        params: GetAccountParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.get_account_response(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn get_account_rate_limits(
        &self,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.get_account_rate_limits_response()
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn send_add_credits_nudge_email(
        &self,
        params: SendAddCreditsNudgeEmailParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.send_add_credits_nudge_email_response(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn cancel_active_login(&self) {
        let _persist_guard = self.login_persist_lock.lock().await;
        self.take_active_login_locked().await;
    }

    /// Takes the current active login while the persist lock is held, marking
    /// it superseded. If that attempt already wrote credentials, they are
    /// removed so a cancelled/logged-out login cannot leave the account
    /// signed in.
    async fn take_active_login_locked(&self) -> Option<ActiveLogin> {
        let active_login = { self.active_login.lock().await.take() };
        if let Some(active_login) = active_login.as_ref() {
            active_login.gate().invalidate();
            if active_login.gate().cleanup_needed()
                && let Err(err) = self.cleanup_superseded_credentials().await
            {
                warn!("failed to remove credentials from superseded login: {err}");
            }
        }
        active_login
    }

    /// Removes credentials written by a login attempt that was superseded
    /// before it could publish its success state. The store is reloaded first
    /// so revocation targets the superseded tokens rather than the previously
    /// cached ones.
    async fn cleanup_superseded_credentials(&self) -> std::io::Result<bool> {
        self.auth_manager.reload().await;
        self.auth_manager.logout_with_revoke().await
    }

    pub(crate) fn clear_external_auth(&self) {
        self.auth_manager.clear_external_auth();
    }

    fn current_account_updated_notification(&self) -> AccountUpdatedNotification {
        let auth = self.auth_manager.auth_cached();
        AccountUpdatedNotification {
            auth_mode: auth.as_ref().map(AuthMethod::api_auth_mode),
            plan_type: auth.as_ref().and_then(AuthMethod::account_plan_type),
        }
    }

    async fn login_v2(
        &self,
        request_id: ConnectionRequestId,
        params: LoginAccountParams,
    ) -> Result<(), JSONRPCErrorError> {
        match params {
            LoginAccountParams::ApiKey { api_key } => {
                self.login_api_key_v2(request_id, LoginApiKeyParams { api_key })
                    .await;
            }
            LoginAccountParams::Chatgpt {
                codex_streamlined_login,
            } => {
                self.login_chatgpt_v2(request_id, codex_streamlined_login)
                    .await;
            }
            LoginAccountParams::ChatgptDeviceCode => {
                self.login_chatgpt_device_code_v2(request_id).await;
            }
            LoginAccountParams::ChatgptAuthTokens {
                access_token,
                chatgpt_account_id,
                chatgpt_plan_type,
            } => {
                self.login_chatgpt_auth_tokens(
                    request_id,
                    access_token,
                    chatgpt_account_id,
                    chatgpt_plan_type,
                )
                .await;
            }
        }
        Ok(())
    }

    fn external_auth_active_error(&self) -> JSONRPCErrorError {
        invalid_request(
            "External auth is active. Use account/login/start (chatgptAuthTokens) to update it or account/logout to clear it.",
        )
    }

    async fn login_api_key_common(
        &self,
        params: &LoginApiKeyParams,
    ) -> std::result::Result<(), JSONRPCErrorError> {
        if self.auth_manager.is_external_chatgpt_auth_active() {
            return Err(self.external_auth_active_error());
        }

        if matches!(
            self.config.forced_login_method,
            Some(ForcedLoginMethod::Chatgpt)
        ) {
            return Err(invalid_request(
                "API key login is disabled. Use ChatGPT login instead.",
            ));
        }

        // Cancel any active login attempt.
        self.cancel_active_login().await;

        match login_with_api_key(
            &self.config.codex_home,
            &params.api_key,
            self.config.cli_auth_credentials_store_mode,
        ) {
            Ok(()) => {
                self.auth_manager.reload().await;
                Ok(())
            }
            Err(err) => Err(internal_error(format!("failed to save api key: {err}"))),
        }
    }

    async fn login_api_key_v2(&self, request_id: ConnectionRequestId, params: LoginApiKeyParams) {
        let result = self
            .login_api_key_common(&params)
            .await
            .map(|()| LoginAccountResponse::ApiKey {});
        let logged_in = result.is_ok();
        self.outgoing.send_result(request_id, result).await;

        if logged_in {
            self.send_login_success_notifications(/*login_id*/ None)
                .await;
        }
    }

    // Build options for a ChatGPT login attempt; performs validation.
    async fn login_chatgpt_common(
        &self,
        codex_streamlined_login: bool,
    ) -> std::result::Result<LoginServerOptions, JSONRPCErrorError> {
        let config = self.config.as_ref();

        if self.auth_manager.is_external_chatgpt_auth_active() {
            return Err(self.external_auth_active_error());
        }

        if matches!(config.forced_login_method, Some(ForcedLoginMethod::Api)) {
            return Err(invalid_request(
                "ChatGPT login is disabled. Use API key login instead.",
            ));
        }

        let opts = LoginServerOptions {
            open_browser: false,
            codex_streamlined_login,
            ..LoginServerOptions::new(
                config.codex_home.to_path_buf(),
                CLIENT_ID.to_string(),
                config.forced_chatgpt_workspace_id.clone(),
                config.cli_auth_credentials_store_mode,
            )
        };
        #[cfg(debug_assertions)]
        let opts = {
            let mut opts = opts;
            if let Ok(issuer) = std::env::var(LOGIN_ISSUER_OVERRIDE_ENV_VAR)
                && !issuer.trim().is_empty()
            {
                opts.issuer = issuer;
            }
            opts
        };

        Ok(opts)
    }

    fn login_chatgpt_device_code_start_error(err: IoError) -> JSONRPCErrorError {
        let is_not_found = err.kind() == std::io::ErrorKind::NotFound;
        if is_not_found {
            invalid_request(err.to_string())
        } else {
            internal_error(format!("failed to request device code: {err}"))
        }
    }

    async fn login_chatgpt_v2(
        &self,
        request_id: ConnectionRequestId,
        codex_streamlined_login: bool,
    ) {
        let result = self.login_chatgpt_response(codex_streamlined_login).await;
        self.outgoing.send_result(request_id, result).await;
    }

    async fn login_chatgpt_response(
        &self,
        codex_streamlined_login: bool,
    ) -> Result<LoginAccountResponse, JSONRPCErrorError> {
        let opts = self.login_chatgpt_common(codex_streamlined_login).await?;
        let login_id = Uuid::new_v4();
        let gate = Arc::new(LoginPersistGate::new(Arc::clone(&self.login_persist_lock)));
        let gate_for_task = Arc::clone(&gate);
        let (server, shutdown_handle, auth_url) = {
            let _persist_guard = self.login_persist_lock.lock().await;
            let server = run_login_server_with_gate(opts, Arc::clone(&gate))
                .map_err(|err| internal_error(format!("failed to start login server: {err}")))?;
            let shutdown_handle = server.cancel_handle();
            let auth_url = server.auth_url.clone();
            // Replace active login if present. Serialize with credential
            // persistence and notification so a superseded attempt cannot
            // write credentials or publish success.
            let _ = self.take_active_login_locked().await;
            let mut guard = self.active_login.lock().await;
            *guard = Some(ActiveLogin::Browser {
                shutdown_handle: shutdown_handle.clone(),
                login_id,
                gate,
            });
            (server, shutdown_handle, auth_url)
        };

        let outgoing_clone = self.outgoing.clone();
        let config_manager = self.config_manager.clone();
        let thread_service = Arc::clone(&self.thread_service);
        let auth_manager = Arc::clone(&self.auth_manager);
        let chatgpt_base_url = self.config.chatgpt_base_url.clone();
        let active_login = self.active_login.clone();
        let login_persist_lock = Arc::clone(&self.login_persist_lock);
        tokio::spawn(async move {
            let (success, error_msg) = match tokio::time::timeout(
                LOGIN_CHATGPT_TIMEOUT,
                server.block_until_done(),
            )
            .await
            {
                Ok(Ok(())) => (true, None),
                Ok(Err(err)) => (false, Some(format!("Login server error: {err}"))),
                Err(_elapsed) => {
                    shutdown_handle.shutdown();
                    (false, Some("Login timed out".to_string()))
                }
            };

            Self::send_chatgpt_login_completion_notifications(
                &outgoing_clone,
                config_manager,
                thread_service,
                auth_manager,
                chatgpt_base_url,
                login_id,
                success,
                error_msg,
                &gate_for_task,
                &login_persist_lock,
            )
            .await;

            // Clear the active login if it matches this attempt. It may have been replaced or cancelled.
            let _persist_guard = login_persist_lock.lock().await;
            let mut guard = active_login.lock().await;
            if guard.as_ref().map(ActiveLogin::login_id) == Some(login_id) {
                *guard = None;
            }
        });

        Ok(LoginAccountResponse::Chatgpt {
            login_id: login_id.to_string(),
            auth_url,
        })
    }

    async fn login_chatgpt_device_code_v2(&self, request_id: ConnectionRequestId) {
        let result = self.login_chatgpt_device_code_response().await;
        self.outgoing.send_result(request_id, result).await;
    }

    async fn login_chatgpt_device_code_response(
        &self,
    ) -> Result<LoginAccountResponse, JSONRPCErrorError> {
        let opts = self
            .login_chatgpt_common(/*codex_streamlined_login*/ false)
            .await?;
        let device_code = request_device_code(&opts)
            .await
            .map_err(Self::login_chatgpt_device_code_start_error)?;
        let login_id = Uuid::new_v4();
        let cancel = CancellationToken::new();
        let gate = Arc::new(LoginPersistGate::new(Arc::clone(&self.login_persist_lock)));
        let gate_for_task = Arc::clone(&gate);

        {
            let _persist_guard = self.login_persist_lock.lock().await;
            let _ = self.take_active_login_locked().await;
            let mut guard = self.active_login.lock().await;
            *guard = Some(ActiveLogin::DeviceCode {
                cancel: cancel.clone(),
                login_id,
                gate: Arc::clone(&gate),
            });
        }

        let verification_url = device_code.verification_url.clone();
        let user_code = device_code.user_code.clone();

        let outgoing_clone = self.outgoing.clone();
        let config_manager = self.config_manager.clone();
        let thread_service = Arc::clone(&self.thread_service);
        let auth_manager = Arc::clone(&self.auth_manager);
        let chatgpt_base_url = self.config.chatgpt_base_url.clone();
        let active_login = self.active_login.clone();
        let login_persist_lock = Arc::clone(&self.login_persist_lock);
        tokio::spawn(async move {
            let (success, error_msg) = tokio::select! {
                _ = cancel.cancelled() => {
                    (false, Some("Login was not completed".to_string()))
                }
                r = complete_device_code_login_with_gate(opts, device_code, Some(gate_for_task.clone())) => {
                    match r {
                        Ok(()) => (true, None),
                        Err(err) => (false, Some(err.to_string())),
                    }
                }
            };

            Self::send_chatgpt_login_completion_notifications(
                &outgoing_clone,
                config_manager,
                thread_service,
                auth_manager,
                chatgpt_base_url,
                login_id,
                success,
                error_msg,
                &gate_for_task,
                &login_persist_lock,
            )
            .await;

            let _persist_guard = login_persist_lock.lock().await;
            let mut guard = active_login.lock().await;
            if guard.as_ref().map(ActiveLogin::login_id) == Some(login_id) {
                *guard = None;
            }
        });

        Ok(LoginAccountResponse::ChatgptDeviceCode {
            login_id: login_id.to_string(),
            verification_url,
            user_code,
        })
    }

    async fn cancel_login_chatgpt_common(
        &self,
        login_id: Uuid,
    ) -> std::result::Result<(), CancelLoginError> {
        let _persist_guard = self.login_persist_lock.lock().await;
        let guard = self.active_login.lock().await;
        if guard.as_ref().map(ActiveLogin::login_id) == Some(login_id) {
            drop(guard);
            self.take_active_login_locked().await;
            Ok(())
        } else {
            Err(CancelLoginError::NotFound)
        }
    }

    async fn cancel_login_response(
        &self,
        params: CancelLoginAccountParams,
    ) -> Result<CancelLoginAccountResponse, JSONRPCErrorError> {
        let login_id = params.login_id;
        let uuid = Uuid::parse_str(&login_id)
            .map_err(|_| invalid_request(format!("invalid login id: {login_id}")))?;
        let status = match self.cancel_login_chatgpt_common(uuid).await {
            Ok(()) => CancelLoginAccountStatus::Canceled,
            Err(CancelLoginError::NotFound) => CancelLoginAccountStatus::NotFound,
        };
        Ok(CancelLoginAccountResponse { status })
    }

    async fn login_chatgpt_auth_tokens(
        &self,
        request_id: ConnectionRequestId,
        access_token: String,
        chatgpt_account_id: String,
        chatgpt_plan_type: Option<String>,
    ) {
        let result = self
            .login_chatgpt_auth_tokens_response(access_token, chatgpt_account_id, chatgpt_plan_type)
            .await;
        let logged_in = result.is_ok();
        self.outgoing.send_result(request_id, result).await;

        if logged_in {
            self.send_login_success_notifications(/*login_id*/ None)
                .await;
        }
    }

    async fn login_chatgpt_auth_tokens_response(
        &self,
        access_token: String,
        chatgpt_account_id: String,
        chatgpt_plan_type: Option<String>,
    ) -> Result<LoginAccountResponse, JSONRPCErrorError> {
        if matches!(
            self.config.forced_login_method,
            Some(ForcedLoginMethod::Api)
        ) {
            return Err(invalid_request(
                "External ChatGPT auth is disabled. Use API key login instead.",
            ));
        }

        if let Some(expected_workspaces) = self.config.forced_chatgpt_workspace_id.as_deref()
            && !expected_workspaces.contains(&chatgpt_account_id)
        {
            return Err(invalid_request(format!(
                "External auth must use one of workspace(s) {expected_workspaces:?}, but received {chatgpt_account_id:?}.",
            )));
        }

        // Cancel any active login attempt only after the request has passed
        // validation, so a rejected external token does not abort a login in progress.
        self.cancel_active_login().await;

        login_with_chatgpt_auth_tokens(
            &self.config.codex_home,
            &access_token,
            &chatgpt_account_id,
            chatgpt_plan_type.as_deref(),
        )
        .map_err(|err| internal_error(format!("failed to set external auth: {err}")))?;
        self.auth_manager.reload().await;
        self.config_manager.replace_cloud_requirements_loader(
            self.auth_manager.clone(),
            self.config.chatgpt_base_url.clone(),
        );
        self.config_manager
            .sync_default_client_residency_requirement()
            .await;

        Ok(LoginAccountResponse::ChatgptAuthTokens {})
    }

    async fn send_login_success_notifications(&self, login_id: Option<Uuid>) {
        // The account credentials just changed. Re-arm MCP servers for live
        // threads so any child that failed earlier with `Auth required` (e.g.
        // codex_apps) is rebuilt with the fresh auth instead of staying cached
        // and permanently unavailable. This reuses the single owner of MCP
        // child lifecycle (the live session) and only queues a refresh.
        crate::mcp_refresh::queue_auth_recovery_refresh(
            self.thread_service.as_ref(),
            &self.config_manager,
        )
        .await;

        let payload_login_completed = AccountLoginCompletedNotification {
            login_id: login_id.map(|id| id.to_string()),
            success: true,
            error: None,
        };
        self.outgoing
            .send_server_notification(ServerNotification::AccountLoginCompleted(
                payload_login_completed,
            ))
            .await;

        self.outgoing
            .send_server_notification(ServerNotification::AccountUpdated(
                self.current_account_updated_notification(),
            ))
            .await;
    }

    #[allow(clippy::too_many_arguments)]
    async fn send_chatgpt_login_completion_notifications(
        outgoing: &OutgoingMessageSender,
        config_manager: ConfigManager,
        thread_service: Arc<ThreadService>,
        auth_manager: Arc<AuthManager>,
        chatgpt_base_url: String,
        login_id: Uuid,
        success: bool,
        error_msg: Option<String>,
        gate: &LoginPersistGate,
        login_persist_lock: &Arc<tokio::sync::Mutex<()>>,
    ) {
        // Serialize with logout/cancel and credential persistence: a superseded
        // attempt must neither reload stale credentials nor publish success.
        let _persist_guard = login_persist_lock.lock().await;
        // Re-check under the lock: a logout/cancel that ran after this attempt
        // finished persisting may have already been applied, in which case we
        // must not reload or announce success.
        if !gate.is_active() {
            // Keep the existing cancellation semantics: the client still gets a
            // failed completion for its login id, but no success/account update.
            let payload_v2 = AccountLoginCompletedNotification {
                login_id: Some(login_id.to_string()),
                success: false,
                error: Some(error_msg.unwrap_or_else(|| "Login was not completed".to_string())),
            };
            outgoing
                .send_server_notification(ServerNotification::AccountLoginCompleted(payload_v2))
                .await;
            return;
        }

        if success {
            // Reload and refresh config/MCP *before* announcing completion so a
            // client that reads the account on `account/login/completed`
            // observes the new credentials.
            auth_manager.reload().await;
            config_manager
                .replace_cloud_requirements_loader(auth_manager.clone(), chatgpt_base_url);
            config_manager
                .sync_default_client_residency_requirement()
                .await;

            // Credentials changed: re-arm MCP servers for live threads so a
            // codex_apps child that failed with `Auth required` is rebuilt with
            // the fresh auth instead of staying cached and unavailable.
            crate::mcp_refresh::queue_auth_recovery_refresh(
                thread_service.as_ref(),
                &config_manager,
            )
            .await;

            // Re-check after the awaits: a logout/cancel may have superseded
            // this attempt while we were reloading.
            if !gate.is_active() {
                let payload_v2 = AccountLoginCompletedNotification {
                    login_id: Some(login_id.to_string()),
                    success: false,
                    error: Some(error_msg.unwrap_or_else(|| "Login was not completed".to_string())),
                };
                outgoing
                    .send_server_notification(ServerNotification::AccountLoginCompleted(payload_v2))
                    .await;
                return;
            }
        }

        let payload_v2 = AccountLoginCompletedNotification {
            login_id: Some(login_id.to_string()),
            success,
            error: error_msg,
        };
        outgoing
            .send_server_notification(ServerNotification::AccountLoginCompleted(payload_v2))
            .await;

        if success {
            let auth = auth_manager.auth_cached();
            let payload_v2 = AccountUpdatedNotification {
                auth_mode: auth.as_ref().map(AuthMethod::api_auth_mode),
                plan_type: auth.as_ref().and_then(AuthMethod::account_plan_type),
            };
            outgoing
                .send_server_notification(ServerNotification::AccountUpdated(payload_v2))
                .await;
            gate.mark_completed();
        }
    }

    async fn logout_common(&self) -> std::result::Result<Option<AuthMode>, JSONRPCErrorError> {
        // Serialize with credential persistence and login completion: cancel
        // any active login and clear credentials while no attempt can write or
        // publish a success state in between.
        let _persist_guard = self.login_persist_lock.lock().await;
        self.take_active_login_locked().await;

        match self.auth_manager.logout_with_revoke().await {
            Ok(_) => {}
            Err(err) => {
                return Err(internal_error(format!("logout failed: {err}")));
            }
        }

        // Reflect the current auth method after logout (likely None).
        Ok(self
            .auth_manager
            .auth_cached()
            .as_ref()
            .map(AuthMethod::api_auth_mode))
    }

    async fn logout_v2(&self, request_id: ConnectionRequestId) -> Result<(), JSONRPCErrorError> {
        let result = self.logout_common().await;
        // Publish the real auth state even on failure: a failed local delete
        // may leave the user signed in, and clients must not keep a stale view.
        let account_updated = self.current_account_updated_notification();
        self.outgoing
            .send_result(request_id, result.map(|_| LogoutAccountResponse {}))
            .await;

        self.outgoing
            .send_server_notification(ServerNotification::AccountUpdated(account_updated))
            .await;
        Ok(())
    }

    async fn refresh_token_if_requested(&self, do_refresh: bool) -> RefreshTokenRequestOutcome {
        if self.auth_manager.is_external_chatgpt_auth_active() {
            return RefreshTokenRequestOutcome::NotAttemptedOrSucceeded;
        }
        if do_refresh && let Err(err) = self.auth_manager.refresh_token().await {
            let failed_reason = err.failed_reason();
            if failed_reason.is_none() {
                tracing::warn!("failed to refresh token while getting account: {err}");
                return RefreshTokenRequestOutcome::FailedTransiently;
            }
            return RefreshTokenRequestOutcome::FailedPermanently;
        }
        RefreshTokenRequestOutcome::NotAttemptedOrSucceeded
    }

    async fn get_account_response(
        &self,
        params: GetAccountParams,
    ) -> Result<GetAccountResponse, JSONRPCErrorError> {
        let do_refresh = params.refresh_token;

        let _refresh_outcome = self.refresh_token_if_requested(do_refresh).await;

        let provider = create_model_provider(
            self.config.model_provider.clone(),
            Some(self.auth_manager.clone()),
        );
        let account_state = match provider.account_state() {
            Ok(account_state) => account_state,
            Err(ProviderAccountError::MissingChatgptAccountDetails) => {
                // ChatGPT credentials without an email claim still authenticate
                // the account; `account/read` degrades to an empty account instead
                // of failing the whole RPC (clients need logout/switch to work).
                ProviderAccountState {
                    account: None,
                    requires_openai_auth: self.config.model_provider.requires_openai_auth,
                }
            }
        };
        let account = account_state.account.map(Account::from);

        // Project only a *permanent* refresh failure, and only when it belongs
        // to the auth value currently cached. `refresh_failure_for_auth` already
        // filters by auth equality and only stores permanent failures, so a
        // transient/network error or a failure recorded for a previous auth is
        // never surfaced here. This covers both the proactive
        // `refresh_token=true` path (the failure was just recorded above) and
        // the passive path where a prior turn already hit it.
        let auth_failure = self.auth_manager.auth_cached().and_then(|auth| {
            self.auth_manager
                .refresh_failure_for_auth(&auth)
                .map(|failure| AuthFailure {
                    reason: failure.reason,
                    message: failure.message,
                })
        });

        Ok(GetAccountResponse {
            account,
            requires_openai_auth: account_state.requires_openai_auth,
            auth_failure,
        })
    }

    async fn get_account_rate_limits_response(
        &self,
    ) -> Result<GetAccountRateLimitsResponse, JSONRPCErrorError> {
        let request = self
            .account_backend_request(AccountBackendAction::ReadRateLimits)
            .await?;
        let snapshots = self.fetch_account_rate_limits(request).await?;
        Ok(rate_limits_response_from_snapshots(snapshots))
    }

    async fn send_add_credits_nudge_email_response(
        &self,
        params: SendAddCreditsNudgeEmailParams,
    ) -> Result<SendAddCreditsNudgeEmailResponse, JSONRPCErrorError> {
        let request = self
            .account_backend_request(AccountBackendAction::NotifyWorkspaceOwner)
            .await?;
        let target = AddCreditsNudgeEmailRequest::from_params(params);
        let outcome = self
            .send_add_credits_nudge_email_inner(request, target)
            .await?;
        Ok(SendAddCreditsNudgeEmailResponse {
            status: AddCreditsNudgeEmailStatus::from(outcome),
        })
    }

    async fn account_backend_request(
        &self,
        action: AccountBackendAction,
    ) -> Result<AccountBackendRequest, JSONRPCErrorError> {
        let Some(auth) = self.auth_manager.auth().await else {
            return Err(invalid_request(action.missing_auth_message()));
        };

        if !auth.uses_codex_backend() {
            return Err(invalid_request(action.non_chatgpt_auth_message()));
        }

        let client = BackendClient::from_auth_snapshot(
            self.config.chatgpt_base_url.clone(),
            &auth.request_auth_snapshot(),
        )
        .map(|client| client.with_user_agent(get_codex_user_agent()))
        .map_err(|err| internal_error(format!("failed to construct backend client: {err}")))?;

        Ok(AccountBackendRequest { client })
    }

    async fn send_add_credits_nudge_email_inner(
        &self,
        request: AccountBackendRequest,
        target: AddCreditsNudgeEmailRequest,
    ) -> Result<AddCreditsNudgeEmailOutcome, JSONRPCErrorError> {
        match request
            .client
            .send_add_credits_nudge_email(target.credit_type)
            .await
        {
            Ok(()) => Ok(AddCreditsNudgeEmailOutcome::Sent),
            Err(err) if err.status().is_some_and(|status| status.as_u16() == 429) => {
                Ok(AddCreditsNudgeEmailOutcome::CooldownActive)
            }
            Err(err) => Err(internal_error(format!(
                "failed to notify workspace owner: {err}"
            ))),
        }
    }

    async fn fetch_account_rate_limits(
        &self,
        request: AccountBackendRequest,
    ) -> Result<AccountRateLimitSnapshots, JSONRPCErrorError> {
        let snapshots =
            request.client.get_rate_limits_many().await.map_err(|err| {
                internal_error(format!("failed to fetch codex rate limits: {err}"))
            })?;
        AccountRateLimitSnapshots::try_from_snapshots(snapshots)
    }
}

impl AccountBackendAction {
    fn missing_auth_message(self) -> &'static str {
        match self {
            AccountBackendAction::ReadRateLimits => {
                "codex account authentication required to read rate limits"
            }
            AccountBackendAction::NotifyWorkspaceOwner => {
                "codex account authentication required to notify workspace owner"
            }
        }
    }

    fn non_chatgpt_auth_message(self) -> &'static str {
        match self {
            AccountBackendAction::ReadRateLimits => {
                "chatgpt authentication required to read rate limits"
            }
            AccountBackendAction::NotifyWorkspaceOwner => {
                "chatgpt authentication required to notify workspace owner"
            }
        }
    }
}

impl AddCreditsNudgeEmailRequest {
    fn from_params(params: SendAddCreditsNudgeEmailParams) -> Self {
        Self {
            credit_type: backend_credit_type(params.credit_type),
        }
    }
}

impl From<AddCreditsNudgeEmailOutcome> for AddCreditsNudgeEmailStatus {
    fn from(outcome: AddCreditsNudgeEmailOutcome) -> Self {
        match outcome {
            AddCreditsNudgeEmailOutcome::Sent => Self::Sent,
            AddCreditsNudgeEmailOutcome::CooldownActive => Self::CooldownActive,
        }
    }
}

impl AccountRateLimitSnapshots {
    fn try_from_snapshots(
        snapshots: Vec<CoreRateLimitSnapshot>,
    ) -> Result<Self, JSONRPCErrorError> {
        if snapshots.is_empty() {
            return Err(internal_error(
                "failed to fetch codex rate limits: no snapshots returned",
            ));
        }
        let rate_limits_by_limit_id: HashMap<String, CoreRateLimitSnapshot> = snapshots
            .iter()
            .cloned()
            .map(|snapshot| {
                let limit_id = snapshot
                    .limit_id
                    .clone()
                    .unwrap_or_else(|| "codex".to_string());
                (limit_id, snapshot)
            })
            .collect();

        let primary = snapshots
            .iter()
            .find(|snapshot| snapshot.limit_id.as_deref() == Some("codex"))
            .cloned()
            .unwrap_or_else(|| snapshots[0].clone());

        Ok(Self {
            primary,
            by_limit_id: rate_limits_by_limit_id,
        })
    }
}

fn backend_credit_type(value: AddCreditsNudgeCreditType) -> BackendAddCreditsNudgeCreditType {
    match value {
        AddCreditsNudgeCreditType::Credits => BackendAddCreditsNudgeCreditType::Credits,
        AddCreditsNudgeCreditType::UsageLimit => BackendAddCreditsNudgeCreditType::UsageLimit,
    }
}

fn rate_limits_response_from_snapshots(
    snapshots: AccountRateLimitSnapshots,
) -> GetAccountRateLimitsResponse {
    GetAccountRateLimitsResponse {
        rate_limits: snapshots.primary.into(),
        rate_limits_by_limit_id: Some(
            snapshots
                .by_limit_id
                .into_iter()
                .map(|(limit_id, snapshot)| (limit_id, snapshot.into()))
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::protocol::RateLimitWindow as CoreRateLimitWindow;

    fn rate_limit_snapshot(limit_id: Option<&str>, used_percent: f64) -> CoreRateLimitSnapshot {
        CoreRateLimitSnapshot {
            limit_id: limit_id.map(str::to_string),
            limit_name: limit_id.map(str::to_string),
            primary: Some(CoreRateLimitWindow {
                used_percent,
                window_minutes: Some(60),
                resets_at: Some(123),
            }),
            secondary: None,
            credits: None,
            plan_type: None,
            rate_limit_reached_type: None,
        }
    }

    #[test]
    fn backend_credit_type_preserves_protocol_mapping() {
        assert_eq!(
            backend_credit_type(AddCreditsNudgeCreditType::Credits),
            BackendAddCreditsNudgeCreditType::Credits
        );
        assert_eq!(
            backend_credit_type(AddCreditsNudgeCreditType::UsageLimit),
            BackendAddCreditsNudgeCreditType::UsageLimit
        );
    }

    #[test]
    fn account_rate_limit_snapshots_reject_empty_backend_response() {
        let err = match AccountRateLimitSnapshots::try_from_snapshots(Vec::new()) {
            Ok(_) => panic!("empty backend response should fail"),
            Err(err) => err,
        };

        assert_eq!(
            err.message,
            "failed to fetch codex rate limits: no snapshots returned"
        );
    }

    #[test]
    fn account_rate_limit_snapshots_preserve_primary_and_limit_id_fallbacks() {
        let snapshots = AccountRateLimitSnapshots::try_from_snapshots(vec![
            rate_limit_snapshot(Some("other"), 10.0),
            rate_limit_snapshot(None, 20.0),
            rate_limit_snapshot(Some("codex"), 30.0),
        ])
        .expect("snapshots should project");

        assert_eq!(snapshots.primary.limit_id.as_deref(), Some("codex"));
        assert_eq!(
            snapshots
                .by_limit_id
                .get("codex")
                .and_then(|snapshot| snapshot.primary.as_ref())
                .map(|window| window.used_percent),
            Some(30.0)
        );
        assert_eq!(
            snapshots
                .by_limit_id
                .get("other")
                .and_then(|snapshot| snapshot.primary.as_ref())
                .map(|window| window.used_percent),
            Some(10.0)
        );
    }

    #[test]
    fn account_rate_limit_snapshots_use_first_snapshot_when_codex_is_absent() {
        let snapshots = AccountRateLimitSnapshots::try_from_snapshots(vec![
            rate_limit_snapshot(Some("other"), 10.0),
            rate_limit_snapshot(None, 20.0),
        ])
        .expect("snapshots should project");
        let response = rate_limits_response_from_snapshots(snapshots);

        assert_eq!(response.rate_limits.limit_id.as_deref(), Some("other"));
        assert_eq!(
            response
                .rate_limits_by_limit_id
                .as_ref()
                .expect("limit map")
                .get("codex")
                .and_then(|snapshot| snapshot.primary.as_ref())
                .map(|window| window.used_percent),
            Some(20)
        );
    }
}
