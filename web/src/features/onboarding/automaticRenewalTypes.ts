import type { CompanyDeviceReview } from "./types";

export interface AutomaticRenewalReview {
  device_id: string;
  name: string;
  company_id: string;
  scope_sha256: string;
  projects: CompanyDeviceReview["projects"];
  grant_until: string;
  enabled: boolean;
  consent_id: string | null;
  next_due: string | null;
  last_checked_at: string | null;
  last_error: string | null;
  eligible: boolean;
  observed_at: string;
}
export interface AutomaticRenewalConsent {
  device_id: string;
  scope_sha256: string;
  enabled: boolean;
  confirmed: true;
  expected_consent_id: string | null;
}
