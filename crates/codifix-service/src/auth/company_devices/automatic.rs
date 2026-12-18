// SPDX-License-Identifier: AGPL-3.0-or-later
//! Revocable owning-human consent renews time only. No bearer or browser actor
//! is synthesized by the server worker, and an expired lease is never restored.
use super::*;
use axum::extract::Query;

const WINDOW_DAYS: i64 = 7;
const RETRY_SECONDS: i64 = 300;

#[derive(Deserialize)]
pub(crate) struct ReviewQuery {
    pub device_id: Uuid,
}

fn gate(state: &AppState) -> Result<(), ApiError> {
    device::configuration(state)?;
    if state
        .config
        .auth
        .company_onboarding
        .as_ref()
        .is_none_or(|c| c.company_id.is_nil())
    {
        return Err(denied());
    }
    Ok(())
}
async fn now(tx: &mut Transaction<'_, Postgres>) -> Result<DateTime<Utc>, ApiError> {
    sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::sql)
}
fn due_at(until: DateTime<Utc>) -> DateTime<Utc> {
    until - chrono::Duration::days(WINDOW_DAYS)
}
fn needs_renewal(until: DateTime<Utc>, current: DateTime<Utc>) -> bool {
    until > current && due_at(until) <= current
}
fn automatic_code() -> String {
    use rand::Rng;
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut rng = rand::rng();
    let code: String = (0..8)
        .map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char)
        .collect();
    format!("{}-{}", &code[..4], &code[4..])
}

/// Only operation identity and lease time vary between renewals. Everything
/// which authorizes the exact device, audience, trust and upload scope is pinned.
fn scope(bindings: &[CompanyDeviceBinding]) -> Result<serde_json::Value, ApiError> {
    let grants: Vec<_> = bindings
        .iter()
        .map(|b| {
            let mut authority = b.approval.request.clone();
            authority.operation_id = Uuid::nil();
            authority.expires_at = DateTime::<Utc>::UNIX_EPOCH;
            json!({"device":b.device_id,"human":b.human_id,"issuer":b.issuer,"subject":b.subject,
            "machine":b.machine_principal_id,"token":b.service_token_id,
            "manifest":b.manifest,"authority":authority,"owner_human":b.approval.human_principal_id,
            "bootstrap":b.bootstrap,"registry":b.registry_sha256})
        })
        .collect();
    Ok(json!({"schema_version":1,"grants":grants}))
}
fn fingerprint(bindings: &[CompanyDeviceBinding]) -> Result<String, ApiError> {
    company_catalog::digest(&scope(bindings)?)
}
async fn live(
    tx: &mut Transaction<'_, Postgres>,
    bindings: &[CompanyDeviceBinding],
) -> Result<DateTime<Utc>, ApiError> {
    let until = bindings
        .first()
        .ok_or_else(denied)?
        .approval
        .request
        .expires_at;
    if bindings
        .iter()
        .any(|b| b.approval.request.expires_at != until)
        || until <= now(tx).await?
    {
        return Err(expired());
    }
    Ok(until)
}
async fn head(tx: &mut Transaction<'_, Postgres>, device: Uuid) -> Result<Option<Uuid>, ApiError> {
    sqlx::query_scalar(
        "SELECT consent_id FROM onboarding_company_device_automatic_heads WHERE device_id=$1",
    )
    .bind(device)
    .fetch_optional(&mut **tx)
    .await
    .map_err(ApiError::sql)
}
async fn owner(
    tx: &mut Transaction<'_, Postgres>,
    device: Uuid,
    human_id: Uuid,
) -> Result<PgRow, ApiError> {
    sqlx::query("SELECT d.id,r.name,t.expires_at FROM onboarding_devices d JOIN onboarding_device_requests r ON r.device_id=d.id JOIN auth_service_tokens t ON t.id=d.service_token_id WHERE d.id=$1 AND d.principal_id=$2 FOR SHARE OF d,r,t")
        .bind(device).bind(human_id).fetch_optional(&mut **tx).await.map_err(ApiError::sql)?.ok_or_else(denied)
}
/// Before the device fence, lock only the owning human in the common lock order.
/// Head/revocation authority is rechecked after the fence by authorize().
pub(super) async fn prepare(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    consent: Uuid,
) -> Result<Uuid, ApiError> {
    gate(state)?;
    let row=sqlx::query("SELECT c.human_id,p.issuer,p.subject FROM onboarding_company_device_automatic_consents c JOIN auth_principals p ON p.id=c.human_id WHERE c.consent_id=$1 AND p.kind='human_oidc' AND p.disabled_at IS NULL FOR SHARE OF p")
        .bind(consent).fetch_optional(&mut **tx).await.map_err(ApiError::sql)?.ok_or_else(denied)?;
    let issuer: Option<String> = row.try_get("issuer").map_err(ApiError::sql)?;
    let subject: Option<String> = row.try_get("subject").map_err(ApiError::sql)?;
    if issuer.as_deref()
        != Some(codifix_config::oidc_principal_namespace(
            &state.config.auth.oidc.issuer_url,
        ))
        || subject
            .as_deref()
            .is_none_or(|s| s.is_empty() || s.len() > 512 || s.chars().any(char::is_control))
    {
        return Err(denied());
    }
    row.try_get("human_id").map_err(ApiError::sql)
}
/// The caller holds the shared device fence through its final activation commit.
pub(super) async fn authorize(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    consent: Uuid,
    device: Uuid,
) -> Result<Vec<CompanyDeviceBinding>, ApiError> {
    let human_id = prepare(state, tx, consent).await?;
    // The device fence serializes head/revocation changes, and consent history
    // is immutable. Lock only the mutable head: locking c would unnecessarily
    // require UPDATE on the append-only consent table for the runtime role.
    let row=sqlx::query("SELECT c.scope_sha256,c.scope_json FROM onboarding_company_device_automatic_heads h JOIN onboarding_company_device_automatic_consents c ON c.consent_id=h.consent_id WHERE h.device_id=$1 AND h.consent_id=$2 AND c.device_id=$1 AND c.human_id=$3 AND NOT EXISTS(SELECT 1 FROM onboarding_company_device_automatic_revocations r WHERE r.consent_id=c.consent_id) FOR SHARE OF h")
        .bind(device).bind(consent).bind(human_id).fetch_optional(&mut **tx).await.map_err(ApiError::sql)?.ok_or_else(denied)?;
    let bindings = renewal::bindings(state, tx, device, human_id).await?;
    live(tx, &bindings).await?;
    let document = scope(&bindings)?;
    if row
        .try_get::<String, _>("scope_sha256")
        .map_err(ApiError::sql)?
        != company_catalog::digest(&document)?
        || row
            .try_get::<serde_json::Value, _>("scope_json")
            .map_err(ApiError::sql)?
            != document
    {
        return Err(changed());
    }
    Ok(bindings)
}

pub(crate) async fn review(
    State(state): State<AppState>,
    Extension(actor): Extension<AuthenticatedPrincipal>,
    Query(query): Query<ReviewQuery>,
) -> Result<Json<CompanyDeviceAutomaticRenewalReview>, ApiError> {
    review_for(&state, &actor, query.device_id, true)
        .await
        .map(Json)
}
async fn review_for(
    state: &AppState,
    actor: &AuthenticatedPrincipal,
    device: Uuid,
    verify_owners: bool,
) -> Result<CompanyDeviceAutomaticRenewalReview, ApiError> {
    gate(state)?;
    let mut tx = state.pool()?.begin().await.map_err(ApiError::sql)?;
    let identity = human(state, &mut tx, actor).await?;
    renewal::fence(&mut tx, device).await?;
    let device_row = owner(&mut tx, device, identity.id).await?;
    let consent = head(&mut tx, device).await?;
    let policy = if let Some(id) = consent {
        Some(sqlx::query("SELECT c.scope_sha256,r.consent_id IS NULL AS enabled,s.last_checked_at,s.last_error FROM onboarding_company_device_automatic_consents c LEFT JOIN onboarding_company_device_automatic_revocations r USING(consent_id) LEFT JOIN onboarding_company_device_automatic_checks s USING(consent_id) WHERE c.consent_id=$1")
        .bind(id).fetch_one(&mut *tx).await.map_err(ApiError::sql)?)
    } else {
        None
    };
    let until: DateTime<Utc> = device_row
        .try_get::<Option<DateTime<Utc>>, _>("expires_at")
        .map_err(ApiError::sql)?
        .ok_or_else(denied)?;
    let valid = match renewal::bindings(state, &mut tx, device, identity.id).await {
        Ok(bindings) => {
            if live(&mut tx, &bindings).await.is_ok() {
                Some(bindings)
            } else {
                None
            }
        }
        Err(_) => None,
    };
    let observed = now(&mut tx).await?;
    let mut result = CompanyDeviceAutomaticRenewalReview {
        device_id: device,
        name: device_row.try_get("name").map_err(ApiError::sql)?,
        company_id: state
            .config
            .auth
            .company_onboarding
            .as_ref()
            .ok_or_else(denied)?
            .company_id,
        scope_sha256: policy
            .as_ref()
            .map(|p| p.try_get("scope_sha256").map_err(ApiError::sql))
            .transpose()?
            .unwrap_or_else(|| "0".repeat(64)),
        projects: Vec::new(),
        grant_until: until,
        enabled: policy
            .as_ref()
            .map(|p| p.try_get("enabled").map_err(ApiError::sql))
            .transpose()?
            .unwrap_or(false),
        consent_id: consent,
        next_due: None,
        last_checked_at: policy
            .as_ref()
            .map(|p| p.try_get("last_checked_at").map_err(ApiError::sql))
            .transpose()?
            .flatten(),
        last_error: policy
            .as_ref()
            .map(|p| p.try_get("last_error").map_err(ApiError::sql))
            .transpose()?
            .flatten(),
        eligible: false,
        observed_at: observed,
    };
    let before = valid.as_ref().map(|b| fingerprint(b)).transpose()?;
    let saved_scope = result.scope_sha256.clone();
    tx.commit().await.map_err(ApiError::sql)?;
    if !verify_owners {
        result.next_due = if result.enabled {
            Some(due_at(until))
        } else {
            None
        };
        if valid.is_some() {
            result.last_error = Some("owner_review_required".into());
        }
        return Ok(result);
    }
    if let Some(bindings) = valid {
        let mut projects = Vec::new();
        let owners = async {
            let response =
                company_catalog::catalog(State(state.clone()), Extension(actor.clone())).await?;
            let bytes = axum::body::to_bytes(response.into_body(), 3 * 512 * 1024)
                .await
                .map_err(|_| denied())?;
            let catalog: CompanyDeviceCatalogResponse =
                serde_json::from_slice(&bytes).map_err(|_| denied())?;
            for b in &bindings {
                let digest = company_catalog::digest(&b.manifest)?;
                let mut item = catalog
                    .projects
                    .iter()
                    .find(|p| p.manifest_sha256 == digest)
                    .ok_or_else(changed)?
                    .clone();
                if !item.project.offline_available
                    || (b.approval.request.curated_contributions_allowed
                        && !item.curated_contributions_available)
                {
                    return Err(denied());
                }
                current_owner(b).await?;
                item.project.curated_contributions_allowed =
                    b.approval.request.curated_contributions_allowed;
                projects.push(item);
            }
            Ok::<(), ApiError>(())
        }
        .await;
        let mut tx = state.pool()?.begin().await.map_err(ApiError::sql)?;
        human(state, &mut tx, actor).await?;
        renewal::fence(&mut tx, device).await?;
        let current = renewal::bindings(state, &mut tx, device, identity.id).await;
        if owners.is_ok()
            && head(&mut tx, device).await? == consent
            && let Ok(current) = current
            && let Some(expected_scope) = before
            && live(&mut tx, &current).await.is_ok()
            && fingerprint(&current)? == expected_scope
        {
            result.eligible = true;
            result.scope_sha256 = expected_scope;
            result.projects = projects;
        }
        tx.commit().await.map_err(ApiError::sql)?;
    }
    if result.enabled {
        result.next_due = Some(due_at(until));
    }
    if !result.eligible && result.last_error.is_none() {
        result.last_error = Some("current_authority_unavailable".into());
    }
    if result.enabled && result.eligible && result.scope_sha256 != saved_scope {
        result.last_error = Some("consent_scope_changed".into());
    }
    Ok(result)
}

pub(crate) async fn consent(
    State(state): State<AppState>,
    Extension(actor): Extension<AuthenticatedPrincipal>,
    Json(request): Json<CompanyDeviceAutomaticRenewalConsentRequest>,
) -> Result<Json<CompanyDeviceAutomaticRenewalReview>, ApiError> {
    gate(&state)?;
    if !request.confirmed
        || request.device_id.is_nil()
        || request.scope_sha256.len() != 64
        || !request
            .scope_sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(denied());
    }
    let mut tx = state.pool()?.begin().await.map_err(ApiError::sql)?;
    let identity = human(&state, &mut tx, &actor).await?;
    renewal::fence(&mut tx, request.device_id).await?;
    owner(&mut tx, request.device_id, identity.id).await?;
    let prior = head(&mut tx, request.device_id).await?;
    if prior != request.expected_consent_id {
        let replay = if let Some(id) = prior {
            sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM onboarding_company_device_automatic_consents c WHERE c.consent_id=$1 AND c.device_id=$2 AND c.human_id=$3 AND c.previous_consent_id IS NOT DISTINCT FROM $4 AND c.scope_sha256=$5 AND NOT EXISTS(SELECT 1 FROM onboarding_company_device_automatic_revocations r WHERE r.consent_id=c.consent_id))")
            .bind(id).bind(request.device_id).bind(identity.id).bind(request.expected_consent_id).bind(&request.scope_sha256).fetch_one(&mut *tx).await.map_err(ApiError::sql)?
        } else {
            false
        };
        if !request.enabled || !replay {
            return Err(changed());
        }
        tx.commit().await.map_err(ApiError::sql)?;
        return review_for(&state, &actor, request.device_id, true)
            .await
            .map(Json);
    }
    if !request.enabled {
        if let Some(id) = prior {
            sqlx::query("INSERT INTO onboarding_company_device_automatic_revocations(consent_id,human_id) VALUES($1,$2) ON CONFLICT DO NOTHING").bind(id).bind(identity.id).execute(&mut *tx).await.map_err(ApiError::sql)?;
            audit(
                &mut tx,
                identity.id,
                "onboarding.company_device.automatic.disable",
                request.device_id,
                id,
            )
            .await?;
        }
        human(&state, &mut tx, &actor).await?;
        tx.commit().await.map_err(ApiError::sql)?;
        return review_for(&state, &actor, request.device_id, false)
            .await
            .map(Json);
    }
    let bindings = renewal::bindings(&state, &mut tx, request.device_id, identity.id).await?;
    live(&mut tx, &bindings).await?;
    let document = scope(&bindings)?;
    if company_catalog::digest(&document)? != request.scope_sha256 {
        return Err(changed());
    }
    tx.commit().await.map_err(ApiError::sql)?;
    for binding in &bindings {
        current_owner(binding).await?;
    }
    let mut tx = state.pool()?.begin().await.map_err(ApiError::sql)?;
    human(&state, &mut tx, &actor).await?;
    renewal::fence(&mut tx, request.device_id).await?;
    if head(&mut tx, request.device_id).await? != prior {
        return Err(changed());
    }
    let current = renewal::bindings(&state, &mut tx, request.device_id, identity.id).await?;
    let until = live(&mut tx, &current).await?;
    if scope(&current)? != document {
        return Err(changed());
    }
    let already: bool = if let Some(id) = prior {
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM onboarding_company_device_automatic_consents c WHERE consent_id=$1 AND scope_sha256=$2 AND NOT EXISTS(SELECT 1 FROM onboarding_company_device_automatic_revocations r WHERE r.consent_id=c.consent_id))")
        .bind(id).bind(&request.scope_sha256).fetch_one(&mut *tx).await.map_err(ApiError::sql)?
    } else {
        false
    };
    if !already {
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO onboarding_company_device_automatic_consents(consent_id,device_id,human_id,scope_sha256,scope_json,previous_consent_id) VALUES($1,$2,$3,$4,$5,$6)")
            .bind(id).bind(request.device_id).bind(identity.id).bind(&request.scope_sha256).bind(&document).bind(prior).execute(&mut *tx).await.map_err(ApiError::sql)?;
        sqlx::query("INSERT INTO onboarding_company_device_automatic_heads(device_id,consent_id) VALUES($1,$2) ON CONFLICT(device_id) DO UPDATE SET consent_id=EXCLUDED.consent_id")
            .bind(request.device_id).bind(id).execute(&mut *tx).await.map_err(ApiError::sql)?;
        sqlx::query("INSERT INTO onboarding_company_device_automatic_checks(consent_id,next_check_at) VALUES($1,LEAST($2,clock_timestamp()))")
            .bind(id).bind(due_at(until)).execute(&mut *tx).await.map_err(ApiError::sql)?;
        audit(
            &mut tx,
            identity.id,
            "onboarding.company_device.automatic.enable",
            request.device_id,
            id,
        )
        .await?;
    }
    human(&state, &mut tx, &actor).await?;
    tx.commit().await.map_err(ApiError::sql)?;
    review_for(&state, &actor, request.device_id, true)
        .await
        .map(Json)
}
async fn audit(
    tx: &mut Transaction<'_, Postgres>,
    human: Uuid,
    event: &str,
    device: Uuid,
    consent: Uuid,
) -> Result<(), ApiError> {
    sqlx::query("INSERT INTO auth_audit_events(id,actor_principal_id,event_type,outcome,metadata_json) VALUES($1,$2,$3,'success',$4)")
        .bind(Uuid::new_v4()).bind(human).bind(event).bind(json!({"device_id":device,"consent_id":consent})).execute(&mut **tx).await.map_err(ApiError::sql)?;
    Ok(())
}

async fn check_one(state: &AppState, consent: Uuid) -> Result<(), ApiError> {
    let mut tx = state.pool()?.begin().await.map_err(ApiError::sql)?;
    prepare(state, &mut tx, consent).await?;
    let device: Uuid = sqlx::query_scalar(
        "SELECT device_id FROM onboarding_company_device_automatic_consents WHERE consent_id=$1",
    )
    .bind(consent)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::sql)?;
    renewal::fence(&mut tx, device).await?;
    let bindings = authorize(state, &mut tx, consent, device).await?;
    let until = live(&mut tx, &bindings).await?;
    let current = now(&mut tx).await?;
    if !needs_renewal(until, current) {
        sqlx::query("UPDATE onboarding_company_device_automatic_checks SET next_check_at=$2,last_checked_at=clock_timestamp(),last_error=NULL WHERE consent_id=$1")
            .bind(consent).bind(due_at(until)).execute(&mut *tx).await.map_err(ApiError::sql)?;
        tx.commit().await.map_err(ApiError::sql)?;
        return Ok(());
    }
    let base = renewal::binding_digest(&bindings)?;
    let existing:Option<Uuid>=sqlx::query_scalar("SELECT renewal_id FROM onboarding_company_device_automatic_attempts WHERE consent_id=$1 AND base_sha256=$2")
        .bind(consent).bind(&base).fetch_optional(&mut *tx).await.map_err(ApiError::sql)?;
    let id = if let Some(id) = existing {
        id
    } else {
        let id = Uuid::new_v4();
        let code = automatic_code();
        // No client poll proof is issued for an unattended attempt. Its bound
        // policy and original live lease are the only renewal authority.
        let random = super::super::hash_secret(&Uuid::new_v4().to_string());
        sqlx::query("INSERT INTO onboarding_company_device_renewals(renewal_id,enrollment_request_id,device_id,human_id,poll_hash,user_code,expires_at) VALUES($1,$2,$3,$4,$5,$6,$7)")
            .bind(id).bind(bindings[0].approval.request.device_request_id).bind(device).bind(bindings[0].human_id).bind(random).bind(code).bind(until).execute(&mut *tx).await.map_err(ApiError::sql)?;
        sqlx::query("INSERT INTO onboarding_company_device_automatic_attempts(consent_id,base_sha256,renewal_id) VALUES($1,$2,$3)")
            .bind(consent).bind(base).bind(id).execute(&mut *tx).await.map_err(ApiError::sql)?;
        id
    };
    let code: String = sqlx::query_scalar(
        "SELECT user_code FROM onboarding_company_device_renewals WHERE renewal_id=$1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::sql)?;
    let request = CompanyDeviceApproveRequest {
        user_code: code,
        confirmed: true,
        projects: renewal::selections(&bindings)?,
    };
    tx.commit().await.map_err(ApiError::sql)?;
    let Json(result) = renewal::run_standing(state.clone(), consent, request).await?;
    if result.status != "approved" {
        return Err(denied());
    }
    let mut tx = state.pool()?.begin().await.map_err(ApiError::sql)?;
    prepare(state, &mut tx, consent).await?;
    renewal::fence(&mut tx, device).await?;
    let current = authorize(state, &mut tx, consent, device).await?;
    let until = live(&mut tx, &current).await?;
    sqlx::query("UPDATE onboarding_company_device_automatic_checks SET next_check_at=$2,last_checked_at=clock_timestamp(),last_error=NULL WHERE consent_id=$1")
        .bind(consent).bind(due_at(until)).execute(&mut *tx).await.map_err(ApiError::sql)?;
    tx.commit().await.map_err(ApiError::sql)?;
    Ok(())
}

pub(crate) async fn tick(state: &AppState) -> Result<(), ApiError> {
    gate(state)?;
    let mut tx = state.pool()?.begin().await.map_err(ApiError::sql)?;
    let rows=sqlx::query("SELECT s.consent_id FROM onboarding_company_device_automatic_checks s JOIN onboarding_company_device_automatic_consents c USING(consent_id) JOIN onboarding_company_device_automatic_heads h ON h.consent_id=c.consent_id AND h.device_id=c.device_id WHERE s.next_check_at<=clock_timestamp() AND NOT EXISTS(SELECT 1 FROM onboarding_company_device_automatic_revocations r WHERE r.consent_id=c.consent_id) ORDER BY s.next_check_at LIMIT 8 FOR UPDATE OF s SKIP LOCKED")
        .fetch_all(&mut *tx).await.map_err(ApiError::sql)?;
    let mut ids = Vec::new();
    for row in rows {
        let id: Uuid = row.try_get("consent_id").map_err(ApiError::sql)?;
        sqlx::query("UPDATE onboarding_company_device_automatic_checks SET next_check_at=clock_timestamp()+make_interval(secs=>$2),last_checked_at=clock_timestamp() WHERE consent_id=$1")
            .bind(id).bind(RETRY_SECONDS as f64).execute(&mut *tx).await.map_err(ApiError::sql)?;
        ids.push(id);
    }
    tx.commit().await.map_err(ApiError::sql)?;
    for id in ids {
        let result =
            tokio::time::timeout(std::time::Duration::from_secs(120), check_one(state, id)).await;
        if !matches!(result, Ok(Ok(()))) {
            // No owner bodies, SQL diagnostics or credentials enter status.
            sqlx::query("UPDATE onboarding_company_device_automatic_checks SET last_error='current_authority_unavailable',last_checked_at=clock_timestamp() WHERE consent_id=$1")
                .bind(id).execute(&state.pool()?).await.map_err(ApiError::sql)?;
        }
    }
    Ok(())
}

/// Dropping the runtime-owned handle cancels retries and in-flight HTTP work.
pub(crate) struct Worker {
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Worker {
    pub(crate) fn stop(&self) {
        self.task.abort();
    }
    pub(crate) fn control(&self) -> tokio::task::AbortHandle {
        self.task.abort_handle()
    }
}
pub(crate) fn start(state: AppState) -> Option<Worker> {
    if gate(&state).is_err() {
        return None;
    }
    Some(Worker {
        task: tokio::spawn(async move {
            let mut timer = tokio::time::interval(std::time::Duration::from_secs(60));
            timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                timer.tick().await;
                if gate(&state).is_ok() {
                    let _ = tick(&state).await;
                }
            }
        }),
    })
}

#[cfg(test)]
mod clock_tests {
    use super::*;
    #[test]
    fn renewal_window_is_exact_and_never_admits_expired_leases() {
        let current: DateTime<Utc> = "2026-12-17T12:00:00Z".parse().unwrap();
        assert!(!needs_renewal(current + chrono::Duration::days(8), current));
        assert!(needs_renewal(current + chrono::Duration::days(7), current));
        assert!(needs_renewal(
            current + chrono::Duration::seconds(1),
            current
        ));
        assert!(!needs_renewal(current, current));
        assert!(!needs_renewal(
            current - chrono::Duration::seconds(1),
            current
        ));
    }
}
