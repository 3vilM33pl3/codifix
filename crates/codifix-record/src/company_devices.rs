// SPDX-License-Identifier: AGPL-3.0-or-later
//! Explicit composite company selections; never owner endpoints or human aliases.
use crate::{OnboardingArea, OwnerDeviceCatalogProject};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompanyDeviceReview {
    pub request_id: Uuid,
    pub device_id: Uuid,
    pub user_code: String,
    pub name: String,
    pub platform: String,
    pub credential_sha256: String,
    pub expires_at: DateTime<Utc>,
    pub company_id: Uuid,
    pub observed_at: DateTime<Utc>,
    pub projects: Vec<OwnerDeviceCatalogProject>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CompanyDeviceSelection {
    pub area: OnboardingArea,
    pub owner_instance_id: Uuid,
    pub project_id: Uuid,
    pub manifest_revision: i64,
    pub manifest_sha256: String,
    pub offline_confirmed: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub contribution_confirmed: bool,
}
fn is_false(value: &bool) -> bool {
    !value
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CompanyDeviceApproveRequest {
    pub user_code: String,
    pub confirmed: bool,
    pub projects: Vec<CompanyDeviceSelection>,
}

/// Same credential and device; a fresh browser ceremony grants time only.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompanyDeviceRenewalStartRequest {
    pub enrollment_request_id: Uuid,
    pub renewal_id: Uuid,
    pub device_id: Uuid,
    pub poll_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompanyDeviceAutomaticRenewalConsentRequest {
    pub device_id: Uuid,
    pub scope_sha256: String,
    pub enabled: bool,
    pub confirmed: bool,
    pub expected_consent_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompanyDeviceAutomaticRenewalReview {
    pub device_id: Uuid,
    pub name: String,
    pub company_id: Uuid,
    pub scope_sha256: String,
    pub projects: Vec<OwnerDeviceCatalogProject>,
    pub grant_until: DateTime<Utc>,
    pub enabled: bool,
    pub consent_id: Option<Uuid>,
    pub next_due: Option<DateTime<Utc>>,
    pub last_checked_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub eligible: bool,
    pub observed_at: DateTime<Utc>,
}
