// SPDX-License-Identifier: AGPL-3.0-or-later
//! Resumable renewal uses a separate Keychain item; original enrollment is never rewritten.
use super::{CompanyOrigin, CredentialStore, RenewArgs, credentials, print_projects, transport};
use anyhow::{Result, bail};
use codifix_record::{CompanyDeviceRenewalStartRequest, OnboardingDevicePollRequest};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use uuid::Uuid;

// No Debug: the polling secret is credential material.
#[derive(Serialize, Deserialize)]
struct Challenge {
    enrollment_request_id: Uuid,
    device_id: Uuid,
    renewal_id: Uuid,
    poll_secret: String,
}

pub(super) async fn run(args: &RenewArgs, store: &impl CredentialStore) -> Result<()> {
    let origin = CompanyOrigin::parse(&args.company.company, args.company.allow_loopback)?;
    let enrollment = credentials::load(store, &origin)?.ok_or_else(|| {
        anyhow::anyhow!(
            "no existing company device to renew; use auth login for initial enrollment"
        )
    })?;
    if !enrollment.approved || enrollment.pending_logout {
        bail!(
            "renewal requires an approved enrollment without a pending logout; enrollment retained"
        );
    }
    let service = credentials::service(&origin);
    let account = format!("renewal:{}", enrollment.device_id);
    let remote = transport::CompanyClient::new(origin.clone())?;
    let mut old = store.get(&service, &account)?;
    if args.new_request {
        if let Some(bytes) = &old {
            let saved: Challenge = serde_json::from_slice(bytes).map_err(|_| {
                anyhow::anyhow!("saved renewal challenge is invalid; enrollment retained")
            })?;
            validate_challenge(&saved, &enrollment)?;
            let status = remote
                .renewal_poll(&OnboardingDevicePollRequest {
                    request_id: saved.renewal_id,
                    poll_secret: saved.poll_secret,
                })
                .await?;
            if !matches!(status.status.as_str(), "expired" | "denied") {
                bail!(
                    "existing renewal is not confirmed expired or denied; rerun without --new-request to resume it; saved challenge retained"
                );
            }
            old = None;
        }
    }
    let challenge: Challenge = match old {
        Some(bytes) => serde_json::from_slice(&bytes).map_err(|_| {
            anyhow::anyhow!("saved renewal challenge is invalid; enrollment retained")
        })?,
        None => {
            let challenge = Challenge {
                enrollment_request_id: enrollment.request_id,
                device_id: enrollment.device_id,
                renewal_id: Uuid::new_v4(),
                poll_secret: format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
            };
            store.put(&service, &account, &serde_json::to_vec(&challenge)?)?;
            challenge
        }
    };
    validate_challenge(&challenge, &enrollment)?;
    let started = remote
        .renewal_start(
            &enrollment,
            &CompanyDeviceRenewalStartRequest {
                enrollment_request_id: enrollment.request_id,
                renewal_id: challenge.renewal_id,
                device_id: enrollment.device_id,
                poll_sha256: credentials::sha256(&challenge.poll_secret),
            },
        )
        .await?;
    if started.request_id != challenge.renewal_id || started.poll_interval_seconds != 2 {
        bail!("renewal start receipt mismatch; saved enrollment and challenge retained");
    }
    let approval_url = validated_approval_url(
        &origin,
        &started.user_code,
        &started.verification_uri_complete,
    )?;
    let remaining = (started.expires_at - chrono::Utc::now())
        .to_std()
        .unwrap_or_default()
        .min(Duration::from_secs(600));
    let deadline = tokio::time::Instant::now() + remaining;
    let mut initial_poll = true;
    let mut displayed = false;
    loop {
        if !initial_poll && tokio::time::Instant::now() >= deadline {
            bail!(
                "renewal challenge expired; use auth renew --new-request for a fresh challenge; original enrollment retained"
            );
        }
        // A saved challenge may already be approved even after its ten-minute
        // review deadline. Inspect it once before asking for a new challenge.
        let poll_deadline = if initial_poll {
            deadline.max(tokio::time::Instant::now() + Duration::from_secs(10))
        } else {
            deadline
        };
        initial_poll = false;
        let receipt = tokio::time::timeout_at(
            poll_deadline,
            remote.renewal_poll(&OnboardingDevicePollRequest {
                request_id: challenge.renewal_id,
                poll_secret: challenge.poll_secret.clone(),
            }),
        )
        .await
        .map_err(|_| {
            anyhow::anyhow!("renewal deadline reached; saved enrollment and challenge retained")
        })??;
        match receipt.status.as_str() {
            "approved" => {
                if receipt.device_id != Some(enrollment.device_id)
                    || receipt.principal_id.is_none_or(|id| id.is_nil())
                    || receipt.projects.as_ref().is_none_or(|p| {
                        p.is_empty()
                            || p.iter().any(|p| {
                                p.role != codifix_record::AuthRole::Reader
                                    || p.manifest.entry.area
                                        == codifix_record::OnboardingArea::Trust
                            })
                    })
                {
                    bail!("renewed device receipt mismatch; original enrollment retained");
                }
                // Inventory independently checks live owner authority before reporting success.
                let projects = remote.projects(&enrollment).await?;
                let approved = receipt.projects.as_ref().expect("validated projects");
                let current_manifests = projects
                    .projects
                    .iter()
                    .map(|p| serde_json::to_string(&p.manifest))
                    .collect::<std::result::Result<std::collections::BTreeSet<_>, _>>()?;
                let approved_manifests = approved
                    .iter()
                    .map(|p| serde_json::to_string(&p.manifest))
                    .collect::<std::result::Result<std::collections::BTreeSet<_>, _>>()?;
                if approved_manifests.len() != approved.len()
                    || current_manifests.len() != projects.projects.len()
                    || approved_manifests != current_manifests
                {
                    bail!(
                        "renewal receipt differs from current exact project inventory; saved enrollment and challenge retained"
                    );
                }
                store.delete(&service, &account)?;
                println!(
                    "Renewed device {}. Existing subscriptions and queued uploads retained.",
                    enrollment.device_id
                );
                return print_projects(projects);
            }
            "pending" => {
                if tokio::time::Instant::now() >= deadline {
                    bail!("renewal challenge expired; original enrollment and challenge retained");
                }
                if !displayed {
                    println!(
                        "Renew existing device: {} ({})",
                        enrollment.name, enrollment.device_id
                    );
                    println!("User code: {}", started.user_code);
                    println!("Approve at: {approval_url}");
                    if !args.no_browser {
                        transport::open_browser(&approval_url)?;
                    }
                    displayed = true;
                }
                tokio::time::sleep_until(
                    (tokio::time::Instant::now() + Duration::from_secs(2)).min(deadline),
                )
                .await
            }
            "denied" | "expired" => bail!(
                "renewal {}; original enrollment retained; use auth renew --new-request for a fresh challenge",
                receipt.status
            ),
            _ => bail!("unrecognized renewal outcome; original enrollment and challenge retained"),
        }
    }
}

fn validate_challenge(challenge: &Challenge, enrollment: &credentials::Enrollment) -> Result<()> {
    if challenge.device_id != enrollment.device_id
        || challenge.enrollment_request_id != enrollment.request_id
        || challenge.renewal_id.is_nil()
        || challenge.poll_secret.len() != 64
        || !challenge.poll_secret.bytes().all(|b| b.is_ascii_hexdigit())
    {
        bail!("saved renewal company/device binding mismatch; enrollment retained");
    }
    Ok(())
}

fn validated_approval_url(origin: &CompanyOrigin, code: &str, received: &str) -> Result<String> {
    let expected = format!(
        "{}&company_device=1&company_renewal=1",
        transport::approval_url(origin, code)?
    );
    if received != expected {
        bail!("renewal approval URL mismatch; saved enrollment and challenge retained");
    }
    Ok(expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approval_requires_exact_origin_code_and_renewal_mode() {
        let origin = CompanyOrigin::parse("https://company.example", false).unwrap();
        let exact =
            "https://company.example/?device_code=ABCD-1234&company_device=1&company_renewal=1";
        assert!(validated_approval_url(&origin, "ABCD-1234", exact).is_ok());
        for bad in [
            exact.replace("company.example", "other.example"),
            exact.replace("ABCD-1234", "AAAA-1234"),
            exact.replace("&company_renewal=1", ""),
            format!("{exact}&poll_secret=private"),
        ] {
            assert!(validated_approval_url(&origin, "ABCD-1234", &bad).is_err());
        }
    }
}
