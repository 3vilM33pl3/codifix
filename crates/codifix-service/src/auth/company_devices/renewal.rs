// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fresh human/owner approval extends time without replacing device identity,
//! credential, subscriptions, projections or pending contribution bindings.
use super::*;
use axum::{extract::ConnectInfo, http::HeaderMap};
use std::net::SocketAddr;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RenewGrant {
    request: OwnerDeviceApprovalRequest,
    bootstrap: DeviceProjectSubscription,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RenewIntent {
    #[serde(default)]
    authority_consent: Option<Uuid>,
    approval: CompanyDeviceApproveRequest,
    human_id: Uuid,
    enrollment_request_id: Uuid,
    device_id: Uuid,
    base_sha256: String,
    registry_sha256: String,
    grant_until: DateTime<Utc>,
    grants: Vec<RenewGrant>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    receipts: Vec<OwnerDeviceApprovalReceipt>,
}

// A renewal may change only its operation and expiry, never scope or consent.
fn same_authority(old: &OwnerDeviceApprovalRequest, new: &OwnerDeviceApprovalRequest) -> bool {
    let mut normalized = new.clone();
    normalized.operation_id = old.operation_id;
    normalized.expires_at = old.expires_at;
    normalized == *old && new.operation_id != old.operation_id
}

/// Called only after every original enrollment/selection invariant was checked.
pub(super) async fn effective(
    tx: &mut Transaction<'_, Postgres>,
    device: Uuid,
    human_id: Uuid,
    original: &Intent,
    selected: &Binding,
    bootstrap: &DeviceProjectSubscription,
) -> Result<Option<(OwnerDeviceApprovalReceipt, DateTime<Utc>)>, ApiError> {
    let row = sqlx::query("SELECT a.grant_until,a.evidence_json,r.intent_json,r.enrollment_request_id,r.device_id,r.human_id FROM onboarding_company_device_renewal_activations a JOIN onboarding_company_device_renewals r USING(renewal_id) WHERE a.device_id=$1 ORDER BY a.activated_at DESC,a.renewal_id DESC LIMIT 1")
        .bind(device).fetch_optional(&mut **tx).await.map_err(ApiError::sql)?;
    let Some(row) = row else { return Ok(None) };
    let intent = row
        .try_get::<SqlJson<RenewIntent>, _>("intent_json")
        .map_err(ApiError::sql)?
        .0;
    let evidence = row
        .try_get::<SqlJson<Evidence>, _>("evidence_json")
        .map_err(ApiError::sql)?
        .0;
    let until: DateTime<Utc> = row.try_get("grant_until").map_err(ApiError::sql)?;
    if intent.device_id != device
        || intent.human_id != human_id
        || row.try_get::<Uuid, _>("human_id").map_err(ApiError::sql)? != human_id
        || row.try_get::<Uuid, _>("device_id").map_err(ApiError::sql)? != device
        || row
            .try_get::<Uuid, _>("enrollment_request_id")
            .map_err(ApiError::sql)?
            != intent.enrollment_request_id
        || intent.enrollment_request_id != selected.request.device_request_id
        || intent.registry_sha256 != original.registry_sha256
        || intent.grant_until != until
        || intent.grants.len() != original.bindings.len()
        || evidence.receipts.len() != intent.grants.len()
    {
        return Err(denied());
    }
    // Check the complete renewed set, so a malformed overlay cannot widen any
    // other project while the current caller asks about only one selection.
    let mut seen = std::collections::BTreeSet::new();
    for grant in &intent.grants {
        if !seen.insert((
            grant.request.area.as_str(),
            grant.request.owner_instance_id,
            grant.request.project_id,
        )) {
            return Err(denied());
        }
        let matches: Vec<_> = original
            .bindings
            .iter()
            .filter(|b| same_authority(&b.request, &grant.request))
            .collect();
        if matches.len() != 1 || grant.request.expires_at != until {
            return Err(denied());
        }
        let receipts: Vec<_> = evidence
            .receipts
            .iter()
            .filter(|r| r.request == grant.request)
            .collect();
        if receipts.len() != 1 {
            return Err(denied());
        }
        transport::validate_receipt(&grant.request, receipts[0])?;
        transport::validate_bootstrap(&grant.request, &grant.bootstrap)?;
    }
    let matches: Vec<_> = intent
        .grants
        .iter()
        .filter(|g| same_authority(&selected.request, &g.request))
        .collect();
    if matches.len() != 1 || matches[0].bootstrap != *bootstrap {
        return Err(denied());
    }
    let receipt = evidence
        .receipts
        .into_iter()
        .find(|r| r.request == matches[0].request)
        .ok_or_else(denied)?;
    Ok(Some((receipt, until)))
}

pub(super) async fn bindings(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    device: Uuid,
    human_id: Uuid,
) -> Result<Vec<CompanyDeviceBinding>, ApiError> {
    let rows = sqlx::query("SELECT area,owner_instance_id,project_id FROM onboarding_company_device_selections WHERE device_id=$1 ORDER BY area,owner_instance_id,project_id LIMIT 33")
        .bind(device).fetch_all(&mut **tx).await.map_err(ApiError::sql)?;
    if rows.is_empty() || rows.len() > 32 {
        return Err(denied());
    }
    let mut result = Vec::new();
    for row in rows {
        result.push(
            binding_with_expiry(
                state,
                tx,
                device,
                human_id,
                (
                    &row.try_get::<String, _>("area").map_err(ApiError::sql)?,
                    row.try_get("owner_instance_id").map_err(ApiError::sql)?,
                    row.try_get("project_id").map_err(ApiError::sql)?,
                ),
                false,
            )
            .await?,
        );
    }
    Ok(result)
}
pub(super) fn binding_digest(bindings: &[CompanyDeviceBinding]) -> Result<String, ApiError> {
    company_catalog::digest(
        &bindings
            .iter()
            .map(|b| {
                json!({"device":b.device_id,"human":b.human_id,
        "machine":b.machine_principal_id,"token":b.service_token_id,"manifest":b.manifest,
        "approval":b.approval,"bootstrap":b.bootstrap,"registry":b.registry_sha256})
            })
            .collect::<Vec<_>>(),
    )
}
pub(super) fn selections(
    bindings: &[CompanyDeviceBinding],
) -> Result<Vec<CompanyDeviceSelection>, ApiError> {
    bindings
        .iter()
        .map(|b| {
            Ok(CompanyDeviceSelection {
                area: b.approval.request.area,
                owner_instance_id: b.bootstrap.scope.owner.as_uuid(),
                project_id: b.bootstrap.scope.project,
                manifest_revision: b.manifest.revision,
                manifest_sha256: company_catalog::digest(&b.manifest)?,
                offline_confirmed: true,
                contribution_confirmed: b.approval.request.curated_contributions_allowed,
            })
        })
        .collect()
}
fn exact_selections(
    request: &CompanyDeviceApproveRequest,
    bindings: &[CompanyDeviceBinding],
) -> Result<(), ApiError> {
    let mut supplied = request.projects.clone();
    let mut expected = selections(bindings)?;
    let sort = |s: &CompanyDeviceSelection| {
        (
            s.area.as_str().to_owned(),
            s.owner_instance_id,
            s.project_id,
        )
    };
    supplied.sort_by_key(sort);
    expected.sort_by_key(sort);
    if !request.confirmed || supplied != expected {
        return Err(changed());
    }
    Ok(())
}
async fn challenge(tx: &mut Transaction<'_, Postgres>, code: &str) -> Result<PgRow, ApiError> {
    device::code(code)?;
    let device: Uuid = sqlx::query_scalar(
        "SELECT device_id FROM onboarding_company_device_renewals WHERE user_code=$1",
    )
    .bind(code)
    .fetch_optional(&mut **tx)
    .await
    .map_err(ApiError::sql)?
    .ok_or_else(expired)?;
    fence(tx, device).await?;
    sqlx::query("SELECT *,expires_at>clock_timestamp() AS active FROM onboarding_company_device_renewals WHERE user_code=$1 FOR UPDATE")
        .bind(code).fetch_optional(&mut **tx).await.map_err(ApiError::sql)?.ok_or_else(expired)
}
pub(super) async fn fence(
    tx: &mut Transaction<'_, Postgres>,
    device: Uuid,
) -> Result<(), ApiError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("codifix:company-device-renewal:{device}"))
        .execute(&mut **tx)
        .await
        .map_err(ApiError::sql)?;
    Ok(())
}
async fn ensure_human(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    actor: &AuthenticatedPrincipal,
    row: &PgRow,
) -> Result<Vec<CompanyDeviceBinding>, ApiError> {
    let identity = human(state, tx, actor).await?;
    if identity.id != row.try_get::<Uuid, _>("human_id").map_err(ApiError::sql)? {
        return Err(denied());
    }
    bindings(
        state,
        tx,
        row.try_get("device_id").map_err(ApiError::sql)?,
        identity.id,
    )
    .await
}
pub(super) async fn response(
    tx: &mut Transaction<'_, Postgres>,
    row: &PgRow,
    bindings: &[CompanyDeviceBinding],
) -> Result<OnboardingDevicePollResponse, ApiError> {
    let activation_live: Option<bool> = sqlx::query_scalar("SELECT grant_until>clock_timestamp() FROM onboarding_company_device_renewal_activations WHERE renewal_id=$1")
        .bind(row.try_get::<Uuid,_>("renewal_id").map_err(ApiError::sql)?).fetch_optional(&mut **tx).await.map_err(ApiError::sql)?;
    let approved = activation_live == Some(true);
    Ok(OnboardingDevicePollResponse {
        status: if approved {
            "approved"
        } else if activation_live.is_none()
            && row.try_get::<bool, _>("active").map_err(ApiError::sql)?
        {
            "pending"
        } else {
            "expired"
        }
        .into(),
        device_id: approved.then_some(row.try_get("device_id").map_err(ApiError::sql)?),
        principal_id: approved.then(|| bindings[0].machine_principal_id),
        projects: approved.then(|| {
            bindings
                .iter()
                .map(|b| OnboardingDeviceGrant {
                    manifest: b.manifest.clone(),
                    role: AuthRole::Reader,
                })
                .collect()
        }),
    })
}

pub(crate) async fn start(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<CompanyDeviceRenewalStartRequest>,
) -> Result<Json<OnboardingDeviceStartResponse>, ApiError> {
    device::configuration(&state)?;
    device::limit_start(peer.ip())?;
    if request.renewal_id.is_nil()
        || request.device_id.is_nil()
        || request.enrollment_request_id.is_nil()
        || request.poll_sha256.len() != 64
        || !request
            .poll_sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(denied());
    }
    if !headers.contains_key(axum::http::header::AUTHORIZATION)
        || headers.contains_key("x-api-token")
    {
        return Err(denied());
    }
    let super::super::Credential::ApiToken(secret) =
        super::super::credential_from_headers(&headers, super::super::CookiePolicy::Allow)?
    else {
        return Err(denied());
    };
    if !(32..=4096).contains(&secret.len()) {
        return Err(denied());
    }
    let proof = super::super::hash_secret(&secret);
    let mut tx = state.pool()?.begin().await.map_err(ApiError::sql)?;
    // This proof never becomes an authenticated actor and grants no API access.
    let row = sqlx::query("SELECT d.principal_id,r.credential_hash FROM onboarding_devices d JOIN onboarding_device_requests r ON r.device_id=d.id JOIN auth_service_tokens t ON t.id=d.service_token_id AND t.principal_id=d.machine_principal_id WHERE d.id=$1 AND r.request_id=$2 AND r.credential_hash=$3 AND t.token_hash=$3 AND d.revoked_at IS NULL AND t.revoked_at IS NULL")
        .bind(request.device_id).bind(request.enrollment_request_id).bind(&proof).fetch_optional(&mut *tx).await.map_err(ApiError::sql)?.ok_or_else(denied)?;
    if hex(&proof) == request.poll_sha256 {
        return Err(denied());
    }
    let human_id: Uuid = row.try_get("principal_id").map_err(ApiError::sql)?;
    fence(&mut tx, request.device_id).await?;
    let _ = bindings(&state, &mut tx, request.device_id, human_id).await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('codifix:device-renewal-start',0))")
        .execute(&mut *tx)
        .await
        .map_err(ApiError::sql)?;
    let existing = sqlx::query(
        "SELECT * FROM onboarding_company_device_renewals WHERE renewal_id=$1 FOR UPDATE",
    )
    .bind(request.renewal_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::sql)?;
    let row = if let Some(row) = existing {
        if row.try_get::<Uuid, _>("device_id").map_err(ApiError::sql)? != request.device_id
            || row
                .try_get::<Uuid, _>("enrollment_request_id")
                .map_err(ApiError::sql)?
                != request.enrollment_request_id
            || row.try_get::<Uuid, _>("human_id").map_err(ApiError::sql)? != human_id
            || hex(&row
                .try_get::<Vec<u8>, _>("poll_hash")
                .map_err(ApiError::sql)?)
                != request.poll_sha256
        {
            return Err(changed());
        }
        row
    } else {
        let pending:i64=sqlx::query_scalar("SELECT count(*) FROM onboarding_company_device_renewals WHERE expires_at>clock_timestamp()")
            .fetch_one(&mut *tx).await.map_err(ApiError::sql)?;
        if pending >= 1000 {
            return Err(ApiError::status_message(
                StatusCode::TOO_MANY_REQUESTS,
                "renewal challenge capacity reached",
            ));
        }
        use rand::Rng;
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
        let code: String = {
            let mut rng = rand::rng();
            (0..8)
                .map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char)
                .collect()
        };
        let code = format!("{}-{}", &code[..4], &code[4..]);
        sqlx::query("INSERT INTO onboarding_company_device_renewals(renewal_id,enrollment_request_id,device_id,human_id,poll_hash,user_code) VALUES($1,$2,$3,$4,decode($5,'hex'),$6) RETURNING *")
            .bind(request.renewal_id).bind(request.enrollment_request_id).bind(request.device_id).bind(human_id).bind(&request.poll_sha256).bind(code)
            .fetch_one(&mut *tx).await.map_err(ApiError::sql)?
    };
    let code: String = row.try_get("user_code").map_err(ApiError::sql)?;
    let mut uri = reqwest::Url::parse(
        state
            .config
            .auth
            .public_base_url
            .as_deref()
            .ok_or_else(denied)?,
    )
    .map_err(|_| denied())?;
    uri.set_path("/");
    uri.set_query(Some(&format!(
        "device_code={code}&company_device=1&company_renewal=1"
    )));
    let response = OnboardingDeviceStartResponse {
        request_id: request.renewal_id,
        user_code: code,
        expires_at: row.try_get("expires_at").map_err(ApiError::sql)?,
        poll_interval_seconds: 2,
        verification_uri_complete: uri.to_string(),
    };
    tx.commit().await.map_err(ApiError::sql)?;
    Ok(Json(response))
}

pub(crate) async fn poll(
    State(state): State<AppState>,
    Json(request): Json<OnboardingDevicePollRequest>,
) -> Result<Json<OnboardingDevicePollResponse>, ApiError> {
    device::configuration(&state)?;
    if request.poll_secret.len() != 64
        || !request.poll_secret.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(denied());
    }
    let mut tx = state.pool()?.begin().await.map_err(ApiError::sql)?;
    let row=sqlx::query("SELECT *,expires_at>clock_timestamp() AS active,last_poll_at>clock_timestamp()-interval '2 seconds' AS too_soon FROM onboarding_company_device_renewals WHERE renewal_id=$1 AND poll_hash=$2 FOR UPDATE")
        .bind(request.request_id).bind(super::super::hash_secret(&request.poll_secret)).fetch_optional(&mut *tx).await.map_err(ApiError::sql)?.ok_or_else(denied)?;
    if row
        .try_get::<Option<bool>, _>("too_soon")
        .map_err(ApiError::sql)?
        == Some(true)
    {
        return Err(ApiError::status_message(
            StatusCode::TOO_MANY_REQUESTS,
            "poll interval is two seconds",
        ));
    }
    let bindings = bindings(
        &state,
        &mut tx,
        row.try_get("device_id").map_err(ApiError::sql)?,
        row.try_get("human_id").map_err(ApiError::sql)?,
    )
    .await?;
    let result = response(&mut tx, &row, &bindings).await?;
    sqlx::query("UPDATE onboarding_company_device_renewals SET last_poll_at=clock_timestamp() WHERE renewal_id=$1").bind(request.request_id).execute(&mut *tx).await.map_err(ApiError::sql)?;
    tx.commit().await.map_err(ApiError::sql)?;
    Ok(Json(result))
}

pub(crate) async fn review(
    State(state): State<AppState>,
    Extension(actor): Extension<AuthenticatedPrincipal>,
    Query(query): Query<device::ReviewQuery>,
) -> Result<Json<CompanyDeviceReview>, ApiError> {
    let mut tx = state.pool()?.begin().await.map_err(ApiError::sql)?;
    human(&state, &mut tx, &actor).await?;
    let row = challenge(&mut tx, &query.code).await?;
    if !row.try_get::<bool, _>("active").map_err(ApiError::sql)? {
        return Err(expired());
    }
    let bindings = ensure_human(&state, &mut tx, &actor, &row).await?;
    let fingerprint = binding_digest(&bindings)?;
    let renewal_id: Uuid = row.try_get("renewal_id").map_err(ApiError::sql)?;
    let enrollment: Uuid = row
        .try_get("enrollment_request_id")
        .map_err(ApiError::sql)?;
    let original = sqlx::query(
        "SELECT name,platform,credential_hash FROM onboarding_device_requests WHERE request_id=$1",
    )
    .bind(enrollment)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::sql)?;
    tx.commit().await.map_err(ApiError::sql)?;
    let catalog = company_catalog::catalog(State(state.clone()), Extension(actor.clone())).await?;
    let bytes = axum::body::to_bytes(catalog.into_body(), 3 * 512 * 1024)
        .await
        .map_err(|_| uncertain(renewal_id))?;
    let catalog: CompanyDeviceCatalogResponse =
        serde_json::from_slice(&bytes).map_err(|_| uncertain(renewal_id))?;
    let mut projects = Vec::new();
    for b in &bindings {
        let manifest_sha256 = company_catalog::digest(&b.manifest)?;
        let item = catalog
            .projects
            .iter()
            .find(|p| p.manifest_sha256 == manifest_sha256)
            .ok_or_else(changed)?;
        if !item.project.offline_available
            || (b.approval.request.curated_contributions_allowed
                && !item.curated_contributions_available)
        {
            return Err(denied());
        }
        let mut item = item.clone();
        item.project.curated_contributions_allowed =
            b.approval.request.curated_contributions_allowed;
        projects.push(item);
    }
    let mut tx = state.pool()?.begin().await.map_err(ApiError::sql)?;
    human(&state, &mut tx, &actor).await?;
    let current = challenge(&mut tx, &query.code).await?;
    if !current
        .try_get::<bool, _>("active")
        .map_err(ApiError::sql)?
        || binding_digest(&ensure_human(&state, &mut tx, &actor, &current).await?)? != fingerprint
    {
        return Err(changed());
    }
    tx.commit().await.map_err(ApiError::sql)?;
    Ok(Json(CompanyDeviceReview {
        request_id: renewal_id,
        device_id: bindings[0].device_id,
        user_code: query.code,
        name: original.try_get("name").map_err(ApiError::sql)?,
        platform: original.try_get("platform").map_err(ApiError::sql)?,
        credential_sha256: hex(&original
            .try_get::<Vec<u8>, _>("credential_hash")
            .map_err(ApiError::sql)?),
        expires_at: row.try_get("expires_at").map_err(ApiError::sql)?,
        company_id: catalog.company_id,
        observed_at: catalog.observed_at,
        projects,
    }))
}

pub(crate) async fn approve(
    State(state): State<AppState>,
    Extension(actor): Extension<AuthenticatedPrincipal>,
    Json(request): Json<CompanyDeviceApproveRequest>,
) -> Result<Json<OnboardingDevicePollResponse>, ApiError> {
    approve_with_authority(state, Authority::Browser(Box::new(actor)), request).await
}

enum Authority {
    Browser(Box<AuthenticatedPrincipal>),
    StandingConsent(Uuid),
}
impl Authority {
    fn consent(&self) -> Option<Uuid> {
        match self {
            Self::Browser(_) => None,
            Self::StandingConsent(id) => Some(*id),
        }
    }
    async fn prepare(
        &self,
        state: &AppState,
        tx: &mut Transaction<'_, Postgres>,
    ) -> Result<Uuid, ApiError> {
        match self {
            Self::Browser(actor) => Ok(human(state, tx, actor).await?.id),
            Self::StandingConsent(id) => super::automatic::prepare(state, tx, *id).await,
        }
    }
    async fn check(
        &self,
        state: &AppState,
        tx: &mut Transaction<'_, Postgres>,
        row: &PgRow,
    ) -> Result<Vec<CompanyDeviceBinding>, ApiError> {
        let id: Uuid = row.try_get("renewal_id").map_err(ApiError::sql)?;
        let automatic:Option<(Uuid,String)>=sqlx::query_as("SELECT consent_id,base_sha256 FROM onboarding_company_device_automatic_attempts WHERE renewal_id=$1")
            .bind(id).fetch_optional(&mut **tx).await.map_err(ApiError::sql)?;
        if automatic.as_ref().map(|(consent, _)| *consent) != self.consent() {
            return Err(denied());
        }
        match self {
            Self::Browser(actor) => ensure_human(state, tx, actor, row).await,
            Self::StandingConsent(consent) => {
                let bindings = super::automatic::authorize(
                    state,
                    tx,
                    *consent,
                    row.try_get("device_id").map_err(ApiError::sql)?,
                )
                .await?;
                let activated:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM onboarding_company_device_renewal_activations WHERE renewal_id=$1)")
                    .bind(id).fetch_one(&mut **tx).await.map_err(ApiError::sql)?;
                // Allocation and intent freezing are separate transactions.
                // A manual renewal between them must make this old attempt
                // stale before it can issue owner effects or extend a new lease.
                if !activated
                    && automatic.as_ref().map(|(_, base)| base.as_str())
                        != Some(binding_digest(&bindings)?.as_str())
                {
                    return Err(changed());
                }
                Ok(bindings)
            }
        }
    }
}
pub(super) async fn run_standing(
    state: AppState,
    consent: Uuid,
    request: CompanyDeviceApproveRequest,
) -> Result<Json<OnboardingDevicePollResponse>, ApiError> {
    approve_with_authority(state, Authority::StandingConsent(consent), request).await
}
async fn approve_with_authority(
    state: AppState,
    authority: Authority,
    request: CompanyDeviceApproveRequest,
) -> Result<Json<OnboardingDevicePollResponse>, ApiError> {
    device::code(&request.user_code)?;
    let mut tx = state.pool()?.begin().await.map_err(ApiError::sql)?;
    let human_id = authority.prepare(&state, &mut tx).await?;
    let row = challenge(&mut tx, &request.user_code).await?;
    let bindings = authority.check(&state, &mut tx, &row).await?;
    exact_selections(&request, &bindings)?;
    let id: Uuid = row.try_get("renewal_id").map_err(ApiError::sql)?;
    let replay = response(&mut tx, &row, &bindings).await?;
    if replay.status == "approved" {
        tx.commit().await.map_err(ApiError::sql)?;
        return Ok(Json(replay));
    }
    if replay.status == "expired" {
        return Err(expired());
    }
    if !row.try_get::<bool, _>("active").map_err(ApiError::sql)? {
        return Err(expired());
    }
    let intent = if let Some(saved) = row
        .try_get::<Option<SqlJson<RenewIntent>>, _>("intent_json")
        .map_err(ApiError::sql)?
    {
        if saved.0.authority_consent != authority.consent()
            || saved.0.approval != request
            || saved.0.base_sha256 != binding_digest(&bindings)?
        {
            return Err(changed());
        }
        saved.0
    } else {
        let until: DateTime<Utc> =
            sqlx::query_scalar("SELECT clock_timestamp()+interval '30 days'")
                .fetch_one(&mut *tx)
                .await
                .map_err(ApiError::sql)?;
        let intent = RenewIntent {
            authority_consent: authority.consent(),
            approval: request.clone(),
            human_id,
            enrollment_request_id: row
                .try_get("enrollment_request_id")
                .map_err(ApiError::sql)?,
            device_id: bindings[0].device_id,
            base_sha256: binding_digest(&bindings)?,
            registry_sha256: company_catalog::registry_sha256(&state)?,
            grant_until: until,
            grants: bindings
                .iter()
                .map(|b| {
                    let mut r = b.approval.request.clone();
                    r.operation_id = Uuid::new_v4();
                    r.expires_at = until;
                    RenewGrant {
                        request: r,
                        bootstrap: b.bootstrap.clone(),
                    }
                })
                .collect(),
        };
        sqlx::query(
            "UPDATE onboarding_company_device_renewals SET intent_json=$2 WHERE renewal_id=$1",
        )
        .bind(id)
        .bind(SqlJson(&intent))
        .execute(&mut *tx)
        .await
        .map_err(ApiError::sql)?;
        for grant in &intent.grants {
            sqlx::query("INSERT INTO onboarding_company_device_renewal_outcomes(operation_id,renewal_id) VALUES($1,$2)").bind(grant.request.operation_id).bind(id).execute(&mut *tx).await.map_err(ApiError::sql)?;
        }
        intent
    };
    tx.commit().await.map_err(ApiError::sql)?;
    let mut receipts = Vec::new();
    for grant in &intent.grants {
        let owner = company_catalog::delivery_owner(
            &state,
            grant.request.area.as_str(),
            grant.request.owner_instance_id,
        )?;
        let receipt: OwnerDeviceApprovalReceipt = transport::post(
            &owner,
            "/v1/onboarding/company-delivery/approve",
            &grant.request,
        )
        .await?;
        transport::validate_receipt(&grant.request, &receipt)?;
        // Save the exact result before proceeding; a lost reply replays the
        // same owner operation rather than issuing another grant.
        sqlx::query("UPDATE onboarding_company_device_renewal_outcomes SET receipt_json=$2 WHERE operation_id=$1").bind(grant.request.operation_id).bind(SqlJson(&receipt)).execute(&state.pool()?).await.map_err(ApiError::sql)?;
        transport::current_bootstrap(&owner, &receipt, &grant.bootstrap).await?;
        sqlx::query("UPDATE onboarding_company_device_renewal_outcomes SET bootstrap_json=$2 WHERE operation_id=$1").bind(grant.request.operation_id).bind(SqlJson(&grant.bootstrap)).execute(&state.pool()?).await.map_err(ApiError::sql)?;
        receipts.push(receipt);
    }
    // Recheck every owner after all external effects, with no local DB locks.
    for (grant, receipt) in intent.grants.iter().zip(&receipts) {
        let owner = company_catalog::delivery_owner(
            &state,
            grant.request.area.as_str(),
            grant.request.owner_instance_id,
        )?;
        transport::current_bootstrap(&owner, receipt, &grant.bootstrap).await?;
    }
    let mut tx = state.pool()?.begin().await.map_err(ApiError::sql)?;
    let final_human = authority.prepare(&state, &mut tx).await?;
    let row = challenge(&mut tx, &request.user_code).await?;
    let current = authority.check(&state, &mut tx, &row).await?;
    let replay = response(&mut tx, &row, &current).await?;
    if replay.status == "approved" {
        tx.commit().await.map_err(ApiError::sql)?;
        return Ok(Json(replay));
    }
    if replay.status == "expired" {
        return Err(expired());
    }
    let fresh: bool = sqlx::query_scalar("SELECT $1::timestamptz>clock_timestamp()")
        .bind(intent.grant_until)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::sql)?;
    if !fresh
        || !row.try_get::<bool, _>("active").map_err(ApiError::sql)?
        || intent.approval != request
        || intent.human_id != final_human
        || intent.authority_consent != authority.consent()
        || intent.registry_sha256 != company_catalog::registry_sha256(&state)?
        || intent.base_sha256 != binding_digest(&current)?
    {
        return Err(changed());
    }
    exact_selections(&request, &current)?;
    for (grant, receipt) in intent.grants.iter().zip(&receipts) {
        transport::validate_receipt(&grant.request, receipt)?;
        transport::validate_bootstrap(&grant.request, &grant.bootstrap)?;
    }
    let changed=sqlx::query("UPDATE auth_service_tokens SET expires_at=$2 WHERE id=$1 AND principal_id=$3 AND revoked_at IS NULL AND expires_at=$4 AND $2>expires_at AND ($5::boolean OR expires_at>clock_timestamp())")
        .bind(current[0].service_token_id).bind(intent.grant_until).bind(current[0].machine_principal_id)
        .bind(current[0].approval.request.expires_at).bind(authority.consent().is_none()).execute(&mut *tx).await.map_err(ApiError::sql)?;
    if changed.rows_affected() != 1 {
        return Err(denied());
    }
    sqlx::query("INSERT INTO onboarding_company_device_renewal_activations(renewal_id,device_id,evidence_json,grant_until) VALUES($1,$2,$3,$4)")
        .bind(id).bind(intent.device_id).bind(SqlJson(Evidence{receipts})).bind(intent.grant_until).execute(&mut *tx).await.map_err(ApiError::sql)?;
    sqlx::query("INSERT INTO auth_audit_events(id,actor_principal_id,event_type,outcome,metadata_json) VALUES($1,$2,'onboarding.company_device.renew','success',$3)")
        .bind(Uuid::new_v4()).bind(human_id).bind(json!({"renewal_id":id,"device_id":intent.device_id,"enrollment_request_id":intent.enrollment_request_id,"grant_until":intent.grant_until,"standing_consent_id":authority.consent()})).execute(&mut *tx).await.map_err(ApiError::sql)?;
    // An unattended attempt may not cross its prior expiry while waiting on
    // activation/audit locks. The whole extension is rolled back in that case.
    if authority.consent().is_some() {
        let prior_live: bool = sqlx::query_scalar("SELECT $1::timestamptz>clock_timestamp()")
            .bind(current[0].approval.request.expires_at)
            .fetch_one(&mut *tx)
            .await
            .map_err(ApiError::sql)?;
        if !prior_live {
            return Err(expired());
        }
    }
    let result = response(&mut tx, &row, &current).await?;
    tx.commit().await.map_err(ApiError::sql)?;
    Ok(Json(result))
}
