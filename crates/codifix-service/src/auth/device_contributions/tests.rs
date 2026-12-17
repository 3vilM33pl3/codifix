use super::*;
use crate::auth::device::tests::fixture;

#[tokio::test]
async fn curated_receipts_are_atomic_idempotent_and_authority_checked() {
    let Some(mut f) = fixture().await else { return };
    let (actor, mut approval) = crate::auth::company_device_delivery::tests::setup(&mut f).await;
    approval.curated_contributions_allowed = true;
    let _ = crate::auth::company_device_delivery::approve(
        State(f.state.clone()),
        Extension(actor.clone()),
        Json(approval.clone()),
    )
    .await
    .unwrap();
    let input = CuratedDeviceContribution {
        schema_version: 2,
        operation_id: Uuid::new_v4(),
        binding: LaptopContributionBinding {
            scope: LaptopContributionScope {
                company_id: approval.company_id,
                area: approval.area,
                owner_instance_id: approval.owner_instance_id,
                project_id: approval.project_id,
                space_id: Uuid::new_v4(),
            },
            device_id: approval.device_id,
            manifest_revision: approval.manifest_revision,
            manifest_sha256: approval.manifest_sha256.clone(),
        },
        local_memory_id: Uuid::new_v4(),
        authored_at: chrono::Utc::now(),
        change: CuratedDeviceChange::Add {
            content: CuratedDeviceContent {
                canonical_text: "Synthetic curated knowledge".into(),
                summary: "Synthetic fact".into(),
                memory_type: MemoryType::Implementation,
                importance: 3,
                confidence: 0.8,
            },
        },
    };
    let request = OwnerDeviceContributionRequest {
        approval_id: approval.operation_id,
        contribution: input.clone(),
    };
    let mut read_only = approval.clone();
    read_only.operation_id = Uuid::new_v4();
    read_only.curated_contributions_allowed = false;
    assert!(
        serde_json::to_value(&read_only)
            .unwrap()
            .get("curated_contributions_allowed")
            .is_none()
    );
    let _ = crate::auth::company_device_delivery::approve(
        State(f.state.clone()),
        Extension(actor.clone()),
        Json(read_only.clone()),
    )
    .await
    .unwrap();
    let mut legacy = request.clone();
    legacy.approval_id = read_only.operation_id;
    assert_eq!(
        submit(
            State(f.state.clone()),
            Extension(actor.clone()),
            Json(legacy)
        )
        .await
        .unwrap_err()
        .status,
        StatusCode::FORBIDDEN
    );
    let call = |r: OwnerDeviceContributionRequest| {
        submit(State(f.state.clone()), Extension(actor.clone()), Json(r))
    };
    let first = call(request.clone()).await.unwrap().0;
    assert_eq!(first, call(request.clone()).await.unwrap().0);
    let mut altered = request.clone();
    altered.contribution.authored_at += chrono::Duration::seconds(1);
    assert_eq!(
        call(altered).await.unwrap_err().status,
        StatusCode::CONFLICT
    );
    assert_eq!(
        1,
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM device_curated_contribution_receipts")
            .fetch_one(&f.db.pool)
            .await
            .unwrap()
    );
    let mut correction = request.clone();
    correction.contribution.operation_id = Uuid::new_v4();
    correction.contribution.local_memory_id = Uuid::new_v4();
    let CuratedDeviceChange::Add { content } = input.change else {
        panic!()
    };
    correction.contribution.change = CuratedDeviceChange::Correct {
        target_canonical_id: first.owner_canonical_id.unwrap(),
        expected_version: 2,
        content,
    };
    let proposal = call(correction.clone()).await.unwrap().0;
    assert_eq!(proposal.outcome, DeviceContributionOutcome::Conflict);
    assert!(proposal.proposal_id.is_some());
    assert_eq!(
        1,
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM memory_entries WHERE canonical_id=$1")
            .bind(first.owner_canonical_id)
            .fetch_one(&f.db.pool)
            .await
            .unwrap()
    );
    // A timeline failure rolls back both the accepted content and its receipt.
    sqlx::query("CREATE FUNCTION fail_device_event() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'synthetic event unavailable'; END $$").execute(&f.db.pool).await.unwrap();
    sqlx::query("CREATE TRIGGER fail_device_event BEFORE INSERT ON project_timeline_events FOR EACH ROW EXECUTE FUNCTION fail_device_event()").execute(&f.db.pool).await.unwrap();
    let context = codifix_store::events::MutationContext {
        actor_id: f.human.id.to_string(),
        actor_name: "Synthetic reviewer".into(),
        source: "device-proposal-test".into(),
        occurred_at: None,
    };
    let decision = LoopMemoryProposalDecisionRequest {
        reviewer: None,
        reason: None,
        edited_candidate: None,
        edited_evidence: None,
        edited_risk_notes: None,
    };
    let jobactor = codifix_store::jobs::JobActor::Principal(f.human.id);
    let decide = |id, status| {
        crate::repository::handlers::loops::proposal_decisions::decide(
            &f.db.pool,
            &f.state.config.procedural,
            id,
            status,
            &decision,
            &context,
            &jobactor,
        )
    };
    assert!(
        decide(proposal.proposal_id.unwrap(), "approved")
            .await
            .is_err()
    );
    assert_eq!(
        0,
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM device_curated_contribution_resolutions"
        )
        .fetch_one(&f.db.pool)
        .await
        .unwrap()
    );
    sqlx::query("DROP TRIGGER fail_device_event ON project_timeline_events")
        .execute(&f.db.pool)
        .await
        .unwrap();
    let accepted = decide(proposal.proposal_id.unwrap(), "approved")
        .await
        .unwrap();
    let outcome = owner_resolution(
        State(f.state.clone()),
        Extension(actor.clone()),
        Json(OwnerDeviceContributionStatusRequest {
            approval_id: approval.operation_id,
            operation_id: proposal.operation_id,
        }),
    )
    .await
    .unwrap()
    .0
    .unwrap();
    assert_eq!(
        outcome.receipt, proposal,
        "historical conflict receipt must remain immutable"
    );
    let resolution = outcome.resolution.unwrap();
    assert_eq!(resolution.decision, DeviceContributionDecision::Approved);
    assert_eq!(resolution.owner_memory_id, accepted.response.memory_id);
    assert_eq!(resolution.owner_version, Some(2));
    assert_eq!(call(correction.clone()).await.unwrap().0, proposal);
    let mut rejected_input = correction;
    rejected_input.contribution.operation_id = Uuid::new_v4();
    rejected_input.contribution.local_memory_id = Uuid::new_v4();
    if let CuratedDeviceChange::Correct {
        expected_version, ..
    } = &mut rejected_input.contribution.change
    {
        *expected_version = 2
    }
    let rejected = call(rejected_input).await.unwrap().0;
    decide(rejected.proposal_id.unwrap(), "rejected")
        .await
        .unwrap();
    let status = owner_resolution(
        State(f.state.clone()),
        Extension(actor.clone()),
        Json(OwnerDeviceContributionStatusRequest {
            approval_id: approval.operation_id,
            operation_id: rejected.operation_id,
        }),
    )
    .await
    .unwrap()
    .0
    .unwrap();
    assert_eq!(status.receipt, rejected);
    assert_eq!(
        status.resolution.unwrap().decision,
        DeviceContributionDecision::Rejected
    );
    sqlx::query("CREATE TRIGGER fail_device_event BEFORE INSERT ON project_timeline_events FOR EACH ROW EXECUTE FUNCTION fail_device_event()").execute(&f.db.pool).await.unwrap();
    let mut retry = request.clone();
    retry.contribution.operation_id = Uuid::new_v4();
    retry.contribution.local_memory_id = Uuid::new_v4();
    assert!(call(retry.clone()).await.is_err());
    assert!(!sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM device_curated_contribution_receipts WHERE operation_id=$1)").bind(retry.contribution.operation_id).fetch_one(&f.db.pool).await.unwrap());
    assert_eq!(
        2,
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM memory_entries WHERE project_id=$1")
            .bind(f.project)
            .fetch_one(&f.db.pool)
            .await
            .unwrap()
    );
    sqlx::query("UPDATE auth_project_memberships SET role='reader' WHERE id=$1")
        .bind(f.membership)
        .execute(&f.db.pool)
        .await
        .unwrap();
    assert_eq!(
        call(request).await.unwrap_err().status,
        StatusCode::FORBIDDEN
    );
    f.db.cleanup().await.unwrap();
}

#[test]
fn wire_accepts_no_raw_or_session_fields() {
    assert!(
        serde_json::from_value::<CuratedDeviceChange>(
            json!({"kind":"raw_capture","text":"secret"})
        )
        .is_err()
    );
    assert!(
        serde_json::from_value::<CuratedDeviceChange>(
            json!({"kind":"add","session":"secret","content":{}})
        )
        .is_err()
    );
}

#[tokio::test]
async fn renewed_authority_replays_expired_grant_contributions_and_resolutions() {
    let Some(mut f) = fixture().await else { return };
    let (actor, mut old) = crate::auth::company_device_delivery::tests::setup(&mut f).await;
    old.curated_contributions_allowed = true;
    old.expires_at = chrono::Utc::now() + chrono::Duration::seconds(5);
    let _ = crate::auth::company_device_delivery::approve(
        State(f.state.clone()),
        Extension(actor.clone()),
        Json(old.clone()),
    )
    .await
    .unwrap();
    let input = CuratedDeviceContribution {
        schema_version: 2,
        operation_id: Uuid::new_v4(),
        binding: LaptopContributionBinding {
            scope: LaptopContributionScope {
                company_id: old.company_id,
                area: old.area,
                owner_instance_id: old.owner_instance_id,
                project_id: old.project_id,
                space_id: Uuid::new_v4(),
            },
            device_id: old.device_id,
            manifest_revision: old.manifest_revision,
            manifest_sha256: old.manifest_sha256.clone(),
        },
        local_memory_id: Uuid::new_v4(),
        authored_at: chrono::Utc::now(),
        change: CuratedDeviceChange::Add {
            content: CuratedDeviceContent {
                canonical_text: "Retained renewal contribution".into(),
                summary: "Retained fact".into(),
                memory_type: MemoryType::Implementation,
                importance: 3,
                confidence: 0.8,
            },
        },
    };
    let add = OwnerDeviceContributionRequest {
        approval_id: old.operation_id,
        contribution: input.clone(),
    };
    let call = |r| submit(State(f.state.clone()), Extension(actor.clone()), Json(r));
    let first = call(add.clone()).await.unwrap().0;
    let mut correction = add.clone();
    correction.contribution.operation_id = Uuid::new_v4();
    correction.contribution.local_memory_id = Uuid::new_v4();
    let CuratedDeviceChange::Add { content } = input.change else {
        panic!()
    };
    correction.contribution.change = CuratedDeviceChange::Correct {
        target_canonical_id: first.owner_canonical_id.unwrap(),
        expected_version: 1,
        content,
    };
    let proposal = call(correction.clone()).await.unwrap().0;
    let decision = LoopMemoryProposalDecisionRequest {
        reviewer: None,
        reason: None,
        edited_candidate: None,
        edited_evidence: None,
        edited_risk_notes: None,
    };
    let context = codifix_store::events::MutationContext {
        actor_id: f.human.id.to_string(),
        actor_name: "Reviewer".into(),
        source: "renewal-test".into(),
        occurred_at: None,
    };
    crate::repository::handlers::loops::proposal_decisions::decide(
        &f.db.pool,
        &f.state.config.procedural,
        proposal.proposal_id.unwrap(),
        "approved",
        &decision,
        &context,
        &codifix_store::jobs::JobActor::Principal(f.human.id),
    )
    .await
    .unwrap();
    let status = |approval_id| OwnerDeviceContributionStatusRequest {
        approval_id,
        operation_id: proposal.operation_id,
    };
    let original = owner_resolution(
        State(f.state.clone()),
        Extension(actor.clone()),
        Json(status(old.operation_id)),
    )
    .await
    .unwrap()
    .0
    .unwrap();
    let mut renewed = old.clone();
    renewed.operation_id = Uuid::new_v4();
    renewed.expires_at = chrono::Utc::now() + chrono::Duration::days(1);
    let _ = crate::auth::company_device_delivery::approve(
        State(f.state.clone()),
        Extension(actor.clone()),
        Json(renewed.clone()),
    )
    .await
    .unwrap();
    tokio::time::sleep(
        (old.expires_at - chrono::Utc::now())
            .to_std()
            .unwrap_or_default()
            + std::time::Duration::from_millis(20),
    )
    .await;
    assert!(
        call(add.clone()).await.is_err(),
        "expired historical approval grants no access"
    );
    let mut new_add = add.clone();
    new_add.approval_id = renewed.operation_id;
    assert_eq!(call(new_add.clone()).await.unwrap().0, first);
    correction.approval_id = renewed.operation_id;
    assert_eq!(call(correction.clone()).await.unwrap().0, proposal);
    assert_eq!(
        super::status(
            State(f.state.clone()),
            Extension(actor.clone()),
            Json(status(renewed.operation_id))
        )
        .await
        .unwrap()
        .0
        .unwrap(),
        proposal
    );
    let replay = owner_resolution(
        State(f.state.clone()),
        Extension(actor.clone()),
        Json(status(renewed.operation_id)),
    )
    .await
    .unwrap()
    .0
    .unwrap();
    assert_eq!(
        serde_json::to_value(replay).unwrap(),
        serde_json::to_value(original).unwrap()
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM device_curated_contribution_receipts")
            .fetch_one(&f.db.pool)
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        sqlx::query_scalar::<_, Uuid>(
            "SELECT approval_id FROM device_curated_contribution_receipts WHERE operation_id=$1"
        )
        .bind(first.operation_id)
        .fetch_one(&f.db.pool)
        .await
        .unwrap(),
        old.operation_id
    );
    let mut changed = renewed.clone();
    changed.operation_id = Uuid::new_v4();
    changed.credential_sha256 = "f".repeat(64);
    let _ = crate::auth::company_device_delivery::approve(
        State(f.state.clone()),
        Extension(actor.clone()),
        Json(changed.clone()),
    )
    .await
    .unwrap();
    new_add.approval_id = changed.operation_id;
    assert_eq!(
        call(new_add).await.unwrap_err().status,
        StatusCode::CONFLICT
    );
    assert!(
        super::status(
            State(f.state.clone()),
            Extension(actor.clone()),
            Json(status(changed.operation_id))
        )
        .await
        .is_err()
    );
    assert!(
        owner_resolution(
            State(f.state.clone()),
            Extension(actor.clone()),
            Json(status(changed.operation_id))
        )
        .await
        .is_err()
    );
    sqlx::query("UPDATE auth_project_memberships SET role='reader' WHERE id=$1")
        .bind(f.membership)
        .execute(&f.db.pool)
        .await
        .unwrap();
    assert!(
        call(correction).await.is_err(),
        "historical replay still requires current curation permission"
    );
    f.db.cleanup().await.unwrap();
}
