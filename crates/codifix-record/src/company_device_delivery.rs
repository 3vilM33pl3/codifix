// SPDX-License-Identifier: AGPL-3.0-or-later
//! Company-to-owner control plane. No laptop bearer, email or caller-supplied
//! endpoint is transported. These objects do not grant ordinary local access.
use crate::{OnboardingArea, OnboardingDeviceReviewProject, OnboardingProjectSnapshotRequest};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct OwnerDeviceApprovalRequest {
    pub operation_id: Uuid,
    pub company_id: Uuid,
    pub device_request_id: Uuid,
    pub device_id: Uuid,
    /// Client-generated credential fingerprint, never the credential itself.
    pub credential_sha256: String,
    pub owner_instance_id: Uuid,
    pub area: OnboardingArea,
    pub project_id: Uuid,
    pub issuer: String,
    pub subject: String,
    pub manifest_revision: i64,
    pub manifest_sha256: String,
    pub delivery_policy_revision: i64,
    pub expires_at: DateTime<Utc>,
    /// Immutable device consent; omitted legacy approvals remain download-only.
    #[serde(default, skip_serializing_if = "is_false")]
    pub curated_contributions_allowed: bool,
}
fn is_false(value: &bool) -> bool {
    !value
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct OwnerDeviceApprovalReceipt {
    pub request: OwnerDeviceApprovalRequest,
    pub request_sha256: String,
    pub human_principal_id: Uuid,
    pub committed_at: DateTime<Utc>,
}

impl OwnerDeviceApprovalReceipt {
    /// Compare the immutable authority behind two approval receipts, allowing
    /// only the operation UUID and lease expiry to differ. This is not an
    /// authorization check: callers must verify digests and authorize the
    /// current live grant before consulting historical receipts.
    pub fn has_same_authority(&self, other: &Self) -> bool {
        let mut normalized = other.request.clone();
        normalized.operation_id = self.request.operation_id;
        normalized.expires_at = self.request.expires_at;
        self.human_principal_id == other.human_principal_id && self.request == normalized
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnerDeviceCatalogRequest {
    pub company_id: Uuid,
    pub owner_instance_id: Uuid,
    pub area: OnboardingArea,
    pub issuer: String,
    pub subject: String,
    pub delivery_policy_revision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnerDeviceCatalogProject {
    pub project: OnboardingDeviceReviewProject,
    pub manifest_sha256: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub curated_contributions_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnerDeviceCatalogResponse {
    pub request_sha256: String,
    pub projects: Vec<OwnerDeviceCatalogProject>,
    pub observed_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnerDeviceSubscriptionRequest {
    pub approval_id: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnerDeviceSnapshotRequest {
    pub approval_id: Uuid,
    pub snapshot: OnboardingProjectSnapshotRequest,
}

#[cfg(test)]
mod renewal_equivalence_tests {
    use super::*;
    #[test]
    fn only_operation_and_expiry_may_change_between_leases() {
        let old = OwnerDeviceApprovalReceipt {
            request: OwnerDeviceApprovalRequest {
                operation_id: Uuid::new_v4(),
                company_id: Uuid::new_v4(),
                device_request_id: Uuid::new_v4(),
                device_id: Uuid::new_v4(),
                credential_sha256: "a".repeat(64),
                owner_instance_id: Uuid::new_v4(),
                area: OnboardingArea::Workshop,
                project_id: Uuid::new_v4(),
                issuer: "https://identity.example".into(),
                subject: "same-human".into(),
                manifest_revision: 1,
                manifest_sha256: "b".repeat(64),
                delivery_policy_revision: 2,
                expires_at: Utc::now(),
                curated_contributions_allowed: true,
            },
            request_sha256: "c".repeat(64),
            human_principal_id: Uuid::new_v4(),
            committed_at: Utc::now(),
        };
        let mut renewed = old.clone();
        renewed.request.operation_id = Uuid::new_v4();
        renewed.request.expires_at += chrono::Duration::days(30);
        renewed.request_sha256 = "d".repeat(64);
        renewed.committed_at += chrono::Duration::days(1);
        assert!(old.has_same_authority(&renewed));
        assert!(renewed.has_same_authority(&old));
        let fields = serde_json::to_value(&old.request).unwrap();
        for (name, value) in fields.as_object().unwrap() {
            if matches!(name.as_str(), "operation_id" | "expires_at") {
                continue;
            }
            let mut changed = serde_json::to_value(&renewed.request).unwrap();
            changed[name] = match value {
                serde_json::Value::Bool(b) => serde_json::json!(!b),
                serde_json::Value::Number(n) => serde_json::json!(n.as_i64().unwrap() + 1),
                serde_json::Value::String(v) => serde_json::json!(if name == "area" {
                    "homelab".to_owned()
                } else if Uuid::parse_str(v).is_ok() {
                    Uuid::new_v4().to_string()
                } else {
                    format!("{v}-changed")
                }),
                _ => panic!("unexpected authority field"),
            };
            let mut other = renewed.clone();
            other.request = serde_json::from_value(changed).unwrap();
            assert!(
                !old.has_same_authority(&other),
                "changed {name} must not match"
            );
        }
        renewed.human_principal_id = Uuid::new_v4();
        assert!(!old.has_same_authority(&renewed));
    }
}
