// SPDX-License-Identifier: AGPL-3.0-or-later
use super::super::renewal as api;
use super::*;

pub(super) struct RenewFixture {
    pub(super) f: Fixture,
    pub(super) owner: Owner,
    pub(super) enrollment: OnboardingDeviceStartResponse,
    pub(super) device: Uuid,
    pub(super) credential: String,
    pub(super) approval: CompanyDeviceApproveRequest,
    pub(super) token: Uuid,
}
impl RenewFixture {
    async fn new() -> Option<Self> {
        Self::with_until(Utc::now() - chrono::Duration::days(1)).await
    }
    pub(super) async fn with_until(until: DateTime<Utc>) -> Option<Self> {
        let mut f = fixture().await?;
        let owner = Owner::new(&f).await;
        configure(&mut f, &owner);
        let (enrollment, credential, _) = start(&f).await;
        let mut approval = request(&f, &enrollment).await;
        approval.projects[0].contribution_confirmed = true;
        let result = call(&f, &approval).await.unwrap();
        let device = result.device_id.unwrap();
        let token: Uuid =
            sqlx::query_scalar("SELECT service_token_id FROM onboarding_devices WHERE id=$1")
                .bind(device)
                .fetch_one(&f.db.pool)
                .await
                .unwrap();
        // Construct a coherent initial historical lease in this disposable
        // fixture before exercising consent/renewal. Production never rewrites
        // retained history; short future leases can expire naturally in tests.
        let row = sqlx::query(
            "SELECT bindings_json FROM onboarding_company_device_intents WHERE request_id=$1",
        )
        .bind(enrollment.request_id)
        .fetch_one(&f.db.pool)
        .await
        .unwrap();
        let mut bindings = row
            .try_get::<SqlJson<Vec<Binding>>, _>("bindings_json")
            .unwrap()
            .0;
        for b in &mut bindings {
            b.request.expires_at = until;
        }
        let mut receipts = owner.fake.receipts.lock().unwrap().clone();
        for b in &bindings {
            let r = receipts.get_mut(&b.request.operation_id).unwrap();
            r.request = b.request.clone();
            r.request_sha256 = company_catalog::digest(&r.request).unwrap();
            r.committed_at = until - chrono::Duration::days(1);
        }
        let mut tx = f.db.pool.begin().await.unwrap();
        sqlx::query("SET LOCAL session_replication_role='replica'")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("UPDATE onboarding_company_device_intents SET grant_until=$2,bindings_json=$3 WHERE request_id=$1").bind(enrollment.request_id).bind(until).bind(SqlJson(&bindings)).execute(&mut *tx).await.unwrap();
        for b in &bindings {
            let receipt = receipts.get(&b.request.operation_id).unwrap();
            sqlx::query("UPDATE onboarding_company_device_selections SET grant_until=$2,approval_json=$3 WHERE device_id=$1").bind(device).bind(until).bind(SqlJson(receipt)).execute(&mut *tx).await.unwrap();
            sqlx::query("UPDATE onboarding_company_device_outcomes SET receipt_json=$2 WHERE operation_id=$1").bind(b.request.operation_id).bind(SqlJson(receipt)).execute(&mut *tx).await.unwrap();
        }
        sqlx::query("UPDATE auth_service_tokens SET expires_at=$2 WHERE id=$1")
            .bind(token)
            .bind(until)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        *owner.fake.receipts.lock().unwrap() = receipts;
        Some(Self {
            f,
            owner,
            enrollment,
            device,
            credential,
            approval,
            token,
        })
    }
    pub(super) async fn challenge(&self) -> (OnboardingDeviceStartResponse, String) {
        let poll = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let request = CompanyDeviceRenewalStartRequest {
            enrollment_request_id: self.enrollment.request_id,
            renewal_id: Uuid::new_v4(),
            device_id: self.device,
            poll_sha256: hex(&crate::auth::hash_secret(&poll)),
        };
        (
            self.start_with(&self.credential, request).await.unwrap(),
            poll,
        )
    }
    async fn start_with(
        &self,
        credential: &str,
        request: CompanyDeviceRenewalStartRequest,
    ) -> Result<OnboardingDeviceStartResponse, ApiError> {
        static PEER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
        let n = PEER.fetch_add(1, Ordering::Relaxed);
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {credential}").parse().unwrap(),
        );
        api::start(
            State(self.f.state.clone()),
            ConnectInfo(std::net::SocketAddr::from((
                [192, 0, (n >> 8) as u8, n as u8],
                4242,
            ))),
            headers,
            Json(request),
        )
        .await
        .map(|r| r.0)
    }
    pub(super) fn request(
        &self,
        challenge: &OnboardingDeviceStartResponse,
    ) -> CompanyDeviceApproveRequest {
        let mut r = self.approval.clone();
        r.user_code = challenge.user_code.clone();
        r
    }
    pub(super) async fn approve(
        &self,
        request: CompanyDeviceApproveRequest,
    ) -> Result<OnboardingDevicePollResponse, ApiError> {
        api::approve(
            State(self.f.state.clone()),
            Extension(self.f.human.clone()),
            Json(request),
        )
        .await
        .map(|r| r.0)
    }
    pub(super) async fn immutable_history(&self) -> serde_json::Value {
        let row=sqlx::query("SELECT jsonb_build_object('enrollment',(SELECT to_jsonb(r) FROM onboarding_device_requests r WHERE request_id=$1),'intent',(SELECT to_jsonb(i) FROM onboarding_company_device_intents i WHERE request_id=$1),'selections',(SELECT jsonb_agg(to_jsonb(s) ORDER BY area,owner_instance_id,project_id) FROM onboarding_company_device_selections s WHERE device_id=$2),'device',(SELECT to_jsonb(d) FROM onboarding_devices d WHERE id=$2),'token_identity',(SELECT jsonb_build_object('id',id,'principal_id',principal_id,'token_hash',encode(token_hash,'hex'),'revoked_at',revoked_at) FROM auth_service_tokens WHERE id=$3)) AS history")
            .bind(self.enrollment.request_id).bind(self.device).bind(self.token).fetch_one(&self.f.db.pool).await.unwrap();
        row.try_get("history").unwrap()
    }
    async fn activations(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM onboarding_company_device_renewal_activations")
            .fetch_one(&self.f.db.pool)
            .await
            .unwrap()
    }
    pub(super) async fn close(self) {
        self.owner.close().await;
        self.f.db.cleanup().await.unwrap();
    }
}

#[tokio::test]
async fn expired_same_device_renewal_preserves_history_bootstrap_and_credential() {
    let Some(f) = RenewFixture::new().await else {
        return;
    };
    assert!(
        crate::auth::resolve_principal(
            &f.f.state,
            crate::auth::Credential::ApiToken(f.credential.clone())
        )
        .await
        .is_err()
    );
    let before = f.immutable_history().await;
    let (challenge, poll) = f.challenge().await;
    assert!(
        challenge
            .verification_uri_complete
            .ends_with("&company_renewal=1")
    );
    let Json(review) = api::review(
        State(f.f.state.clone()),
        Extension(f.f.human.clone()),
        Query(device::ReviewQuery {
            code: challenge.user_code.clone(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(review.device_id, f.device);
    assert_eq!(review.request_id, challenge.request_id);
    assert!(review.projects[0].project.curated_contributions_allowed);
    let approved = f.approve(f.request(&challenge)).await.unwrap();
    assert_eq!(approved.status, "approved");
    assert_eq!(approved.device_id, Some(f.device));
    assert_eq!(before, f.immutable_history().await);
    assert_eq!(f.activations().await, 1);
    let actor = crate::auth::resolve_principal(
        &f.f.state,
        crate::auth::Credential::ApiToken(f.credential.clone()),
    )
    .await
    .unwrap()
    .unwrap();
    let mut tx = f.f.db.pool.begin().await.unwrap();
    let selected = &f.approval.projects[0];
    let renewed = company_binding(
        &f.f.state,
        &mut tx,
        &actor,
        selected.area.as_str(),
        selected.owner_instance_id,
        selected.project_id,
    )
    .await
    .unwrap()
    .unwrap();
    let saved: SqlJson<DeviceProjectSubscription> = sqlx::query_scalar(
        "SELECT bootstrap_json FROM onboarding_company_device_selections WHERE device_id=$1",
    )
    .bind(f.device)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(renewed.bootstrap, saved.0);
    assert_eq!(
        renewed.approval.request.device_request_id,
        f.enrollment.request_id
    );
    tx.commit().await.unwrap();
    assert_eq!(
        f.approve(f.request(&challenge)).await.unwrap().status,
        "approved"
    );
    assert_eq!(f.activations().await, 1);
    let Json(result) = api::poll(
        State(f.f.state.clone()),
        Json(OnboardingDevicePollRequest {
            request_id: challenge.request_id,
            poll_secret: poll,
        }),
    )
    .await
    .unwrap();
    assert_eq!(result.status, "approved");
    // A retained successful challenge must not report approval forever after
    // its grant expires. Simulate the later DB clock in an isolated rollback.
    let mut tx = f.f.db.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role='replica'")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE onboarding_company_device_renewal_activations SET grant_until=clock_timestamp()-interval '1 second' WHERE renewal_id=$1")
        .bind(challenge.request_id).execute(&mut *tx).await.unwrap();
    let row=sqlx::query("SELECT *,expires_at>clock_timestamp() AS active FROM onboarding_company_device_renewals WHERE renewal_id=$1")
        .bind(challenge.request_id).fetch_one(&mut *tx).await.unwrap();
    let expired = api::response(&mut tx, &row, &[]).await.unwrap();
    assert_eq!(expired.status, "expired");
    assert!(expired.projects.is_none());
    assert!(expired.principal_id.is_none());
    tx.rollback().await.unwrap();
    f.close().await;
}

#[tokio::test]
async fn exact_selection_and_uncertain_owner_leave_expired_credential_until_retry() {
    let Some(f) = RenewFixture::new().await else {
        return;
    };
    let (challenge, _) = f.challenge().await;
    let mut omitted = f.request(&challenge);
    omitted.projects.clear();
    assert!(f.approve(omitted).await.is_err());
    let mut consent = f.request(&challenge);
    consent.projects[0].contribution_confirmed = false;
    assert!(f.approve(consent).await.is_err());
    f.owner.mode(1);
    assert!(f.approve(f.request(&challenge)).await.is_err());
    assert_eq!(f.activations().await, 0);
    assert!(
        crate::auth::resolve_principal(
            &f.f.state,
            crate::auth::Credential::ApiToken(f.credential.clone())
        )
        .await
        .is_err()
    );
    let count = f.owner.fake.receipts.lock().unwrap().len();
    assert_eq!(
        f.approve(f.request(&challenge)).await.unwrap().status,
        "approved"
    );
    assert_eq!(f.activations().await, 1);
    assert_eq!(f.owner.fake.receipts.lock().unwrap().len(), count);
    f.close().await;
}

#[tokio::test]
async fn renewal_rejects_wrong_proof_revocation_and_disabled_identities() {
    for mode in 0..5 {
        let Some(f) = RenewFixture::new().await else {
            return;
        };
        match mode {
            1 => {
                sqlx::query("UPDATE auth_service_tokens SET revoked_at=now() WHERE id=$1")
                    .bind(f.token)
                    .execute(&f.f.db.pool)
                    .await
                    .unwrap();
            }
            2 => {
                sqlx::query("UPDATE auth_principals SET disabled_at=now() WHERE id=$1")
                    .bind(f.f.human.id)
                    .execute(&f.f.db.pool)
                    .await
                    .unwrap();
            }
            3 => {
                sqlx::query("UPDATE auth_principals SET disabled_at=now() WHERE id=(SELECT machine_principal_id FROM onboarding_devices WHERE id=$1)").bind(f.device).execute(&f.f.db.pool).await.unwrap();
            }
            4 => {
                sqlx::query("UPDATE onboarding_devices SET revoked_at=now() WHERE id=$1")
                    .bind(f.device)
                    .execute(&f.f.db.pool)
                    .await
                    .unwrap();
            }
            _ => {}
        }
        let request = CompanyDeviceRenewalStartRequest {
            enrollment_request_id: f.enrollment.request_id,
            renewal_id: Uuid::new_v4(),
            device_id: f.device,
            poll_sha256: "a".repeat(64),
        };
        assert!(
            f.start_with(
                if mode == 0 {
                    "wrong-proof"
                } else {
                    &f.credential
                },
                request
            )
            .await
            .is_err()
        );
        assert_eq!(f.activations().await, 0);
        f.close().await;
    }
}

#[tokio::test]
async fn current_owner_denial_changed_trust_and_browser_revocation_prevent_activation() {
    for mode in [3, 5, 10, 14] {
        let Some(f) = RenewFixture::new().await else {
            return;
        };
        let (challenge, _) = f.challenge().await;
        f.owner.mode(mode);
        assert!(f.approve(f.request(&challenge)).await.is_err());
        assert_eq!(f.activations().await, 0);
        let live: bool = sqlx::query_scalar(
            "SELECT expires_at>clock_timestamp() FROM auth_service_tokens WHERE id=$1",
        )
        .bind(f.token)
        .fetch_one(&f.f.db.pool)
        .await
        .unwrap();
        assert!(!live);
        f.close().await;
    }
}

#[tokio::test]
async fn wrong_poll_other_human_and_expired_challenge_cannot_restore_authority() {
    let Some(f) = RenewFixture::new().await else {
        return;
    };
    let (challenge, poll) = f.challenge().await;
    assert!(
        api::poll(
            State(f.f.state.clone()),
            Json(OnboardingDevicePollRequest {
                request_id: challenge.request_id,
                poll_secret: "0".repeat(64)
            })
        )
        .await
        .is_err()
    );
    let other: Uuid = sqlx::query_scalar(
        "SELECT id FROM auth_principals WHERE kind='human_oidc' AND id<>$1 LIMIT 1",
    )
    .bind(f.f.human.id)
    .fetch_one(&f.f.db.pool)
    .await
    .unwrap();
    let (session, _) = crate::auth::mint_web_session(&f.f.state, &f.f.db.pool, other)
        .await
        .unwrap();
    let other = crate::auth::resolve_principal(
        &f.f.state,
        crate::auth::Credential::BrowserSession(session),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        api::review(
            State(f.f.state.clone()),
            Extension(other),
            Query(device::ReviewQuery {
                code: challenge.user_code.clone()
            })
        )
        .await
        .is_err()
    );
    let mut tx = f.f.db.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role='replica'")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE onboarding_company_device_renewals SET expires_at=clock_timestamp()-interval '1 second' WHERE renewal_id=$1").bind(challenge.request_id).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let Json(result) = api::poll(
        State(f.f.state.clone()),
        Json(OnboardingDevicePollRequest {
            request_id: challenge.request_id,
            poll_secret: poll,
        }),
    )
    .await
    .unwrap();
    assert_eq!(result.status, "expired");
    assert_eq!(f.activations().await, 0);
    assert!(f.approve(f.request(&challenge)).await.is_err());
    // Expired challenges are retained; a separately pinned new challenge is
    // allowed and still requires fresh browser approval.
    let (fresh, _) = f.challenge().await;
    assert_ne!(fresh.request_id, challenge.request_id);
    assert_eq!(
        f.approve(f.request(&fresh)).await.unwrap().status,
        "approved"
    );
    f.close().await;
}

#[tokio::test]
async fn http_renewal_proof_has_no_ordinary_authority_and_browser_writes_require_csrf() {
    let Some(f) = RenewFixture::new().await else {
        return;
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = crate::routes::build_http_app(f.f.state.clone());
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap()
    });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let poll = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let body = CompanyDeviceRenewalStartRequest {
        enrollment_request_id: f.enrollment.request_id,
        renewal_id: Uuid::new_v4(),
        device_id: f.device,
        poll_sha256: hex(&crate::auth::hash_secret(&poll)),
    };
    assert!(
        !client
            .post(format!("{base}/v1/onboarding/company/device/renewal/start"))
            .json(&body)
            .send()
            .await
            .unwrap()
            .status()
            .is_success()
    );
    let response = client
        .post(format!("{base}/v1/onboarding/company/device/renewal/start"))
        .bearer_auth(&f.credential)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let challenge: OnboardingDeviceStartResponse = response.json().await.unwrap();
    assert_eq!(
        client
            .get(format!("{base}/v1/onboarding/projects"))
            .bearer_auth(&f.credential)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let endpoint = format!(
        "{base}/v1/onboarding/company/device/renewal/review?code={}",
        challenge.user_code
    );
    assert_eq!(
        client
            .get(&endpoint)
            .bearer_auth(&f.credential)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let cookie = format!("codifix_session={}; codifix_csrf={}", f.f.session, f.f.csrf);
    assert_eq!(
        client
            .get(&endpoint)
            .header("cookie", &cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let endpoint = format!("{base}/v1/onboarding/company/device/renewal/approve");
    let selection = f.request(&challenge);
    assert_eq!(
        client
            .post(&endpoint)
            .header("cookie", &cookie)
            .json(&selection)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(f.activations().await, 0);
    assert_eq!(
        client
            .post(endpoint)
            .header("cookie", cookie)
            .header("origin", "https://company.example.test")
            .header("x-csrf-token", &f.f.csrf)
            .json(&selection)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(f.activations().await, 1);
    server.abort();
    let _ = server.await;
    f.close().await;
}

#[tokio::test]
async fn concurrent_renewals_cannot_roll_back_a_newer_activation() {
    let Some(f) = RenewFixture::new().await else {
        return;
    };
    let (first, _) = f.challenge().await;
    let (second, _) = f.challenge().await;
    // Keep a durable old-base intent after a lost owner reply.
    f.owner.mode(1);
    assert!(f.approve(f.request(&first)).await.is_err());
    // Both durable ceremonies now pin the same effective prior grant.
    f.owner.mode(1);
    assert!(f.approve(f.request(&second)).await.is_err());
    let second_request = f.request(&second);
    let first_request = f.request(&first);
    let (a, b) = tokio::join!(f.approve(first_request), f.approve(second_request));
    assert_ne!(a.is_ok(), b.is_ok());
    assert_eq!(f.activations().await, 1);
    let loser = if a.is_err() {
        first.request_id
    } else {
        second.request_id
    };
    let loser_activated:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM onboarding_company_device_renewal_activations WHERE renewal_id=$1)")
        .bind(loser).fetch_one(&f.f.db.pool).await.unwrap();
    assert!(!loser_activated);
    let until: DateTime<Utc> =
        sqlx::query_scalar("SELECT expires_at FROM auth_service_tokens WHERE id=$1")
            .bind(f.token)
            .fetch_one(&f.f.db.pool)
            .await
            .unwrap();
    let latest:DateTime<Utc>=sqlx::query_scalar("SELECT grant_until FROM onboarding_company_device_renewal_activations WHERE device_id=$1 ORDER BY activated_at DESC LIMIT 1").bind(f.device).fetch_one(&f.f.db.pool).await.unwrap();
    assert_eq!(until, latest);
    assert!(until > Utc::now());
    // Old intent can only replay a committed success or fail stale; it cannot
    // reduce the effective expiry established by another activation.
    let _ = f.approve(f.request(&first)).await;
    let after: DateTime<Utc> =
        sqlx::query_scalar("SELECT expires_at FROM auth_service_tokens WHERE id=$1")
            .bind(f.token)
            .fetch_one(&f.f.db.pool)
            .await
            .unwrap();
    assert!(after >= until);
    f.close().await;
}
