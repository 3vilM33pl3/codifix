// SPDX-License-Identifier: AGPL-3.0-or-later
use super::super::automatic as api;
use super::renewal::RenewFixture;
use super::*;

async fn review(f: &RenewFixture) -> CompanyDeviceAutomaticRenewalReview {
    api::review(
        State(f.f.state.clone()),
        Extension(f.f.human.clone()),
        Query(api::ReviewQuery {
            device_id: f.device,
        }),
    )
    .await
    .unwrap()
    .0
}
async fn decide(
    f: &RenewFixture,
    request: CompanyDeviceAutomaticRenewalConsentRequest,
) -> Result<CompanyDeviceAutomaticRenewalReview, ApiError> {
    api::consent(
        State(f.f.state.clone()),
        Extension(f.f.human.clone()),
        Json(request),
    )
    .await
    .map(|r| r.0)
}
async fn enable(
    f: &RenewFixture,
) -> (
    CompanyDeviceAutomaticRenewalReview,
    CompanyDeviceAutomaticRenewalConsentRequest,
) {
    let reviewed = review(f).await;
    assert!(reviewed.eligible);
    let request = CompanyDeviceAutomaticRenewalConsentRequest {
        device_id: f.device,
        scope_sha256: reviewed.scope_sha256,
        enabled: true,
        confirmed: true,
        expected_consent_id: reviewed.consent_id,
    };
    let result = decide(f, request.clone()).await.unwrap();
    assert!(result.enabled);
    assert!(result.consent_id.is_some());
    (result, request)
}
async fn attempts(f: &RenewFixture) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM onboarding_company_device_automatic_attempts")
        .fetch_one(&f.f.db.pool)
        .await
        .unwrap()
}
async fn activations(f: &RenewFixture) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM onboarding_company_device_renewal_activations")
        .fetch_one(&f.f.db.pool)
        .await
        .unwrap()
}
async fn ready(f: &RenewFixture, id: Uuid) {
    // Operational retry scheduling is mutable; authority and lease records are not.
    sqlx::query("UPDATE onboarding_company_device_automatic_checks SET next_check_at=clock_timestamp() WHERE consent_id=$1").bind(id).execute(&f.f.db.pool).await.unwrap();
}
async fn wait_owner(f: &RenewFixture) {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            if f.owner.fake.receipts.lock().unwrap().len() > 1 {
                break;
            };
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn opt_in_renews_only_in_window_and_preserves_exact_scope_and_history() {
    let Some(f) = RenewFixture::with_until(Utc::now() + chrono::Duration::days(1)).await else {
        return;
    };
    api::tick(&f.f.state).await.unwrap();
    assert_eq!(attempts(&f).await, 0);
    let before = f.immutable_history().await;
    let (consent, original_request) = enable(&f).await;
    assert!(consent.next_due.unwrap() < Utc::now());
    // A lost enable reply replays the same frozen decision without a new policy.
    assert_eq!(
        decide(&f, original_request.clone())
            .await
            .unwrap()
            .consent_id,
        consent.consent_id
    );
    api::tick(&f.f.state).await.unwrap();
    assert_eq!(attempts(&f).await, 1);
    assert_eq!(activations(&f).await, 1);
    assert_eq!(before, f.immutable_history().await);
    let current = review(&f).await;
    assert_eq!(current.scope_sha256, consent.scope_sha256);
    assert!(current.grant_until > Utc::now() + chrono::Duration::days(29));
    assert_eq!(
        current.next_due,
        Some(current.grant_until - chrono::Duration::days(7))
    );
    assert!(current.last_checked_at.is_some());
    assert!(current.last_error.is_none());
    ready(&f, consent.consent_id.unwrap()).await;
    api::tick(&f.f.state).await.unwrap();
    assert_eq!(attempts(&f).await, 1);
    assert_eq!(activations(&f).await, 1);
    let disabled = decide(
        &f,
        CompanyDeviceAutomaticRenewalConsentRequest {
            enabled: false,
            expected_consent_id: consent.consent_id,
            ..original_request.clone()
        },
    )
    .await
    .unwrap();
    assert!(!disabled.enabled);
    assert!(decide(&f, original_request).await.is_err()); // stale enable cannot undo disable.
    f.close().await;
}

#[tokio::test]
async fn runtime_role_renews_without_update_on_immutable_consent_history() {
    let Some(f) = RenewFixture::with_until(Utc::now() + chrono::Duration::days(1)).await else {
        return;
    };
    let (consent, _) = enable(&f).await;
    let role = format!("automatic_runtime_{}", Uuid::new_v4().simple());
    let password = Uuid::new_v4().simple().to_string();
    sqlx::raw_sql(&format!(
        "CREATE ROLE {role} LOGIN PASSWORD '{password}';
         GRANT USAGE ON SCHEMA public TO {role};
         GRANT SELECT,INSERT,UPDATE,DELETE ON ALL TABLES IN SCHEMA public TO {role};
         GRANT USAGE,SELECT ON ALL SEQUENCES IN SCHEMA public TO {role};
         REVOKE ALL ON onboarding_company_device_automatic_consents,
           onboarding_company_device_automatic_revocations,
           onboarding_company_device_automatic_attempts FROM {role};
         GRANT SELECT,INSERT ON onboarding_company_device_automatic_consents,
           onboarding_company_device_automatic_revocations,
           onboarding_company_device_automatic_attempts TO {role};
         REVOKE DELETE ON onboarding_company_device_automatic_heads,
           onboarding_company_device_automatic_checks FROM {role};
         REVOKE INSERT,UPDATE,DELETE ON _sqlx_migrations FROM {role};"
    ))
    .execute(&f.f.db.pool)
    .await
    .unwrap();
    let options =
        f.f.db
            .pool
            .connect_options()
            .as_ref()
            .clone()
            .username(&role)
            .password(&password);
    let runtime = sqlx::postgres::PgPoolOptions::new()
        .max_connections(4)
        .connect_with(options)
        .await
        .unwrap();
    let can_update: bool = sqlx::query_scalar(
        "SELECT has_table_privilege(current_user,'onboarding_company_device_automatic_consents','UPDATE')"
    ).fetch_one(&runtime).await.unwrap();
    assert!(!can_update);
    let mut state = f.f.state.clone();
    state.pool = Arc::new(tokio::sync::RwLock::new(Some(runtime.clone())));
    api::tick(&state).await.unwrap();
    assert_eq!(attempts(&f).await, 1);
    assert_eq!(activations(&f).await, 1);
    let current = review(&f).await;
    assert!(current.last_error.is_none());
    assert!(current.last_checked_at.is_some());
    assert!(current.grant_until > Utc::now() + chrono::Duration::days(29));
    // The same minimum privileges also permit an early scheduling-only check.
    ready(&f, consent.consent_id.unwrap()).await;
    api::tick(&state).await.unwrap();
    assert_eq!(attempts(&f).await, 1);
    assert!(review(&f).await.last_error.is_none());
    runtime.close().await;
    sqlx::raw_sql(&format!("DROP OWNED BY {role}; DROP ROLE {role};"))
        .execute(&f.f.db.pool)
        .await
        .unwrap();
    f.close().await;
}

#[tokio::test]
async fn standing_consent_outlives_browser_session_but_never_disabled_human_or_revoked_device() {
    for mode in 0..4 {
        let Some(f) = RenewFixture::with_until(Utc::now() + chrono::Duration::days(1)).await else {
            return;
        };
        enable(&f).await;
        match mode {
            0 => {
                sqlx::query(
                    "UPDATE auth_web_sessions SET revoked_at=clock_timestamp() WHERE id=$1",
                )
                .bind(f.f.human.session_id)
                .execute(&f.f.db.pool)
                .await
                .unwrap();
            }
            1 => {
                sqlx::query("UPDATE auth_principals SET disabled_at=clock_timestamp() WHERE id=$1")
                    .bind(f.f.human.id)
                    .execute(&f.f.db.pool)
                    .await
                    .unwrap();
            }
            2 => {
                sqlx::query(
                    "UPDATE auth_service_tokens SET revoked_at=clock_timestamp() WHERE id=$1",
                )
                .bind(f.token)
                .execute(&f.f.db.pool)
                .await
                .unwrap();
            }
            _ => {
                sqlx::query(
                    "UPDATE onboarding_devices SET revoked_at=clock_timestamp() WHERE id=$1",
                )
                .bind(f.device)
                .execute(&f.f.db.pool)
                .await
                .unwrap();
            }
        }
        api::tick(&f.f.state).await.unwrap();
        assert_eq!(activations(&f).await, if mode == 0 { 1 } else { 0 });
        f.close().await;
    }
}

#[tokio::test]
async fn manually_renewed_lease_invalidates_an_allocated_automatic_attempt_before_intent() {
    let Some(f) = RenewFixture::with_until(Utc::now() + chrono::Duration::days(1)).await else {
        return;
    };
    let (consent, _) = enable(&f).await;
    let mut tx = f.f.db.pool.begin().await.unwrap();
    let original = super::super::renewal::bindings(&f.f.state, &mut tx, f.device, f.f.human.id)
        .await
        .unwrap();
    let base = super::super::renewal::binding_digest(&original).unwrap();
    let request_projects = super::super::renewal::selections(&original).unwrap();
    let id = Uuid::new_v4();
    // Deterministically pause at the persisted allocation/intent boundary.
    sqlx::query("INSERT INTO onboarding_company_device_renewals(renewal_id,enrollment_request_id,device_id,human_id,poll_hash,user_code,expires_at) VALUES($1,$2,$3,$4,$5,'STAL-E123',$6)")
        .bind(id).bind(f.enrollment.request_id).bind(f.device).bind(f.f.human.id).bind(vec![71_u8;32]).bind(consent.grant_until).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO onboarding_company_device_automatic_attempts(consent_id,base_sha256,renewal_id) VALUES($1,$2,$3)")
        .bind(consent.consent_id.unwrap()).bind(base).bind(id).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let (manual, _) = f.challenge().await;
    f.approve(f.request(&manual)).await.unwrap();
    let calls = f.owner.fake.seen.lock().unwrap().len();
    let result = super::super::renewal::run_standing(
        f.f.state.clone(),
        consent.consent_id.unwrap(),
        CompanyDeviceApproveRequest {
            user_code: "STAL-E123".into(),
            confirmed: true,
            projects: request_projects,
        },
    )
    .await;
    assert_eq!(result.unwrap_err().status, StatusCode::CONFLICT);
    assert_eq!(calls, f.owner.fake.seen.lock().unwrap().len());
    assert_eq!(activations(&f).await, 1); // manual activation only.
    let intent: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT intent_json FROM onboarding_company_device_renewals WHERE renewal_id=$1",
    )
    .bind(id)
    .fetch_one(&f.f.db.pool)
    .await
    .unwrap();
    assert!(intent.is_none());
    f.close().await;
}

#[tokio::test]
async fn owner_outage_retries_exact_operations_beyond_manual_challenge_deadline() {
    let Some(f) = RenewFixture::with_until(Utc::now() + chrono::Duration::days(1)).await else {
        return;
    };
    let (consent, _) = enable(&f).await;
    f.owner.mode(1);
    api::tick(&f.f.state).await.unwrap();
    assert_eq!(attempts(&f).await, 1);
    assert_eq!(activations(&f).await, 0);
    let row=sqlx::query("SELECT r.expires_at,r.intent_json,s.last_error,s.next_check_at FROM onboarding_company_device_automatic_attempts a JOIN onboarding_company_device_renewals r USING(renewal_id) JOIN onboarding_company_device_automatic_checks s USING(consent_id)")
        .fetch_one(&f.f.db.pool).await.unwrap();
    let deadline: DateTime<Utc> = row.try_get("expires_at").unwrap();
    assert!(deadline > Utc::now() + chrono::Duration::minutes(10));
    assert_eq!(deadline, consent.grant_until);
    assert!(
        row.try_get::<Option<String>, _>("last_error")
            .unwrap()
            .is_some()
    );
    assert!(
        row.try_get::<DateTime<Utc>, _>("next_check_at").unwrap()
            > Utc::now() + chrono::Duration::minutes(4)
    );
    let intent: serde_json::Value = row.try_get("intent_json").unwrap();
    let operations = f.owner.fake.receipts.lock().unwrap().len();
    ready(&f, consent.consent_id.unwrap()).await;
    api::tick(&f.f.state).await.unwrap();
    assert_eq!(attempts(&f).await, 1);
    assert_eq!(activations(&f).await, 1);
    assert_eq!(f.owner.fake.receipts.lock().unwrap().len(), operations);
    let after:serde_json::Value=sqlx::query_scalar("SELECT intent_json FROM onboarding_company_device_renewals WHERE renewal_id=(SELECT renewal_id FROM onboarding_company_device_automatic_attempts)").fetch_one(&f.f.db.pool).await.unwrap();
    assert_eq!(intent, after);
    f.close().await;
}

#[tokio::test]
async fn disable_during_owner_http_stops_activation_without_contacting_owner() {
    let Some(f) = RenewFixture::with_until(Utc::now() + chrono::Duration::days(1)).await else {
        return;
    };
    let (consent, request) = enable(&f).await;
    f.owner.mode(20);
    let state = f.f.state.clone();
    let task = tokio::spawn(async move { api::tick(&state).await });
    wait_owner(&f).await;
    let calls = f.owner.fake.seen.lock().unwrap().len();
    let disabled = decide(
        &f,
        CompanyDeviceAutomaticRenewalConsentRequest {
            enabled: false,
            expected_consent_id: consent.consent_id,
            scope_sha256: "f".repeat(64),
            ..request.clone()
        },
    )
    .await
    .unwrap();
    assert!(!disabled.enabled);
    assert_eq!(calls, f.owner.fake.seen.lock().unwrap().len());
    f.owner.fake.resume.notify_one();
    task.await.unwrap().unwrap();
    assert_eq!(activations(&f).await, 0);
    assert!(decide(&f, request).await.is_err());
    f.close().await;
}

#[tokio::test]
async fn expired_lease_is_never_automatically_restored_and_policy_can_still_be_disabled() {
    let until = Utc::now() + chrono::Duration::seconds(5);
    let Some(f) = RenewFixture::with_until(until).await else {
        return;
    };
    let (consent, request) = enable(&f).await;
    let remaining = (until - Utc::now()).to_std().unwrap_or_default();
    tokio::time::sleep(remaining + std::time::Duration::from_millis(20)).await;
    api::tick(&f.f.state).await.unwrap();
    assert_eq!(attempts(&f).await, 0);
    assert_eq!(activations(&f).await, 0);
    assert!(
        crate::auth::resolve_principal(
            &f.f.state,
            crate::auth::Credential::ApiToken(f.credential.clone())
        )
        .await
        .is_err()
    );
    let reviewed = review(&f).await;
    assert!(!reviewed.eligible);
    assert!(reviewed.enabled);
    assert!(reviewed.last_error.is_some());
    let calls = f.owner.fake.seen.lock().unwrap().len();
    assert!(
        !decide(
            &f,
            CompanyDeviceAutomaticRenewalConsentRequest {
                enabled: false,
                expected_consent_id: consent.consent_id,
                ..request
            }
        )
        .await
        .unwrap()
        .enabled
    );
    assert_eq!(calls, f.owner.fake.seen.lock().unwrap().len());
    f.close().await;
}

#[tokio::test]
async fn worker_cancellation_restart_and_concurrent_ticks_retain_one_attempt() {
    let Some(f) = RenewFixture::with_until(Utc::now() + chrono::Duration::days(1)).await else {
        return;
    };
    let (consent, _) = enable(&f).await;
    f.owner.mode(20);
    let worker = api::start(f.f.state.clone()).unwrap();
    wait_owner(&f).await;
    worker.stop();
    drop(worker);
    tokio::task::yield_now().await;
    assert_eq!(activations(&f).await, 0);
    assert_eq!(attempts(&f).await, 1);
    f.owner.mode(0);
    f.owner.fake.resume.notify_one();
    ready(&f, consent.consent_id.unwrap()).await;
    let (a, b) = tokio::join!(api::tick(&f.f.state), api::tick(&f.f.state));
    a.unwrap();
    b.unwrap();
    assert_eq!(attempts(&f).await, 1);
    assert_eq!(activations(&f).await, 1);
    f.close().await;
}

#[tokio::test]
async fn automatic_renewal_is_gated_and_consent_audit_failure_rolls_back() {
    let Some(f) = RenewFixture::with_until(Utc::now() + chrono::Duration::days(1)).await else {
        return;
    };
    for mode in 0..4 {
        let mut state = f.f.state.clone();
        match mode {
            0 => state.config.service.read_only = true,
            1 => state.config.evaluation.semantic_time = Some(Utc::now()),
            2 => state.role = crate::ServiceRole::Relay,
            _ => state.config.auth.mode = AuthMode::SingleUser,
        };
        assert!(api::start(state.clone()).is_none());
        assert!(api::tick(&state).await.is_err());
    }
    let reviewed = review(&f).await;
    sqlx::query("CREATE FUNCTION fail_auto_consent_audit() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.event_type='onboarding.company_device.automatic.enable' THEN RAISE EXCEPTION 'synthetic audit failure'; END IF; RETURN NEW; END $$").execute(&f.f.db.pool).await.unwrap();
    sqlx::query("CREATE TRIGGER fail_auto_consent_audit BEFORE INSERT ON auth_audit_events FOR EACH ROW EXECUTE FUNCTION fail_auto_consent_audit()").execute(&f.f.db.pool).await.unwrap();
    assert!(
        decide(
            &f,
            CompanyDeviceAutomaticRenewalConsentRequest {
                device_id: f.device,
                scope_sha256: reviewed.scope_sha256,
                enabled: true,
                confirmed: true,
                expected_consent_id: None
            }
        )
        .await
        .is_err()
    );
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM onboarding_company_device_automatic_consents")
            .fetch_one(&f.f.db.pool)
            .await
            .unwrap();
    assert_eq!(count, 0);
    assert_eq!(attempts(&f).await, 0);
    f.close().await;
}

#[tokio::test]
async fn automatic_expiry_guard_rolls_back_after_audit_wait_crosses_prior_expiry() {
    let Some(f) = RenewFixture::with_until(Utc::now() + chrono::Duration::seconds(8)).await else {
        return;
    };
    enable(&f).await;
    sqlx::query("CREATE FUNCTION delay_auto_activation() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.event_type='onboarding.company_device.renew' THEN PERFORM pg_sleep(9); END IF; RETURN NEW; END $$").execute(&f.f.db.pool).await.unwrap();
    sqlx::query("CREATE TRIGGER delay_auto_activation BEFORE INSERT ON auth_audit_events FOR EACH ROW EXECUTE FUNCTION delay_auto_activation()").execute(&f.f.db.pool).await.unwrap();
    api::tick(&f.f.state).await.unwrap();
    assert_eq!(attempts(&f).await, 1);
    assert_eq!(activations(&f).await, 0);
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

#[tokio::test]
async fn standing_consent_http_requires_owning_browser_session_csrf_and_exact_scope() {
    let Some(f) = RenewFixture::with_until(Utc::now() + chrono::Duration::days(1)).await else {
        return;
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = crate::routes::build_http_app(f.f.state.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let endpoint = format!(
        "{base}/v1/onboarding/company/device/automatic-renewal/review?device_id={}",
        f.device
    );
    assert_eq!(
        client
            .get(&endpoint)
            .bearer_auth(&f.credential)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let cookie = format!("codifix_session={}; codifix_csrf={}", f.f.session, f.f.csrf);
    let reviewed: CompanyDeviceAutomaticRenewalReview = client
        .get(endpoint)
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let request = CompanyDeviceAutomaticRenewalConsentRequest {
        device_id: f.device,
        scope_sha256: reviewed.scope_sha256,
        enabled: true,
        confirmed: true,
        expected_consent_id: None,
    };
    let endpoint = format!("{base}/v1/onboarding/company/device/automatic-renewal/consent");
    assert_eq!(
        client
            .post(&endpoint)
            .header("cookie", &cookie)
            .json(&request)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let mut wrong = request.clone();
    wrong.scope_sha256 = "f".repeat(64);
    assert_eq!(
        client
            .post(&endpoint)
            .header("cookie", &cookie)
            .header("origin", "https://company.example.test")
            .header("x-csrf-token", &f.f.csrf)
            .json(&wrong)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        client
            .post(&endpoint)
            .header("cookie", &cookie)
            .header("origin", "https://company.example.test")
            .header("x-csrf-token", &f.f.csrf)
            .json(&request)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    server.abort();
    let _ = server.await;
    f.close().await;
}
