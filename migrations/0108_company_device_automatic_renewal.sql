-- Explicit owning-human consent is independent of the current 30-day lease.
-- Histories are immutable; the head is fenced by the same device lock as renewal.
CREATE TABLE onboarding_company_device_automatic_consents (
    consent_id UUID PRIMARY KEY,
    device_id UUID NOT NULL REFERENCES onboarding_devices(id),
    human_id UUID NOT NULL REFERENCES auth_principals(id),
    previous_consent_id UUID REFERENCES onboarding_company_device_automatic_consents(consent_id),
    scope_sha256 TEXT NOT NULL CHECK(scope_sha256 ~ '^[0-9a-f]{64}$'),
    scope_json JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()
);
CREATE TRIGGER onboarding_company_device_automatic_consent_retained BEFORE UPDATE OR DELETE ON onboarding_company_device_automatic_consents
FOR EACH ROW EXECUTE FUNCTION federation_accepted_immutable();
CREATE TABLE onboarding_company_device_automatic_heads (
    device_id UUID PRIMARY KEY REFERENCES onboarding_devices(id),
    consent_id UUID NOT NULL REFERENCES onboarding_company_device_automatic_consents(consent_id)
);
CREATE TABLE onboarding_company_device_automatic_revocations (
    consent_id UUID PRIMARY KEY REFERENCES onboarding_company_device_automatic_consents(consent_id),
    human_id UUID NOT NULL REFERENCES auth_principals(id),
    revoked_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()
);
CREATE TRIGGER onboarding_company_device_automatic_revocation_retained BEFORE UPDATE OR DELETE ON onboarding_company_device_automatic_revocations
FOR EACH ROW EXECUTE FUNCTION federation_accepted_immutable();
CREATE TABLE onboarding_company_device_automatic_checks (
    consent_id UUID PRIMARY KEY REFERENCES onboarding_company_device_automatic_consents(consent_id),
    next_check_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    last_checked_at TIMESTAMPTZ,
    last_error TEXT CHECK(length(last_error)<=128)
);
CREATE TABLE onboarding_company_device_automatic_attempts (
    consent_id UUID NOT NULL REFERENCES onboarding_company_device_automatic_consents(consent_id),
    base_sha256 TEXT NOT NULL CHECK(base_sha256 ~ '^[0-9a-f]{64}$'),
    renewal_id UUID NOT NULL UNIQUE REFERENCES onboarding_company_device_renewals(renewal_id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY(consent_id,base_sha256)
);
CREATE TRIGGER onboarding_company_device_automatic_attempt_retained BEFORE UPDATE OR DELETE ON onboarding_company_device_automatic_attempts
FOR EACH ROW EXECUTE FUNCTION federation_accepted_immutable();
