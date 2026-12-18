-- Time-limited, same-device renewal. Original enrollment/approval records remain immutable.
CREATE TABLE onboarding_company_device_renewals (
    renewal_id UUID PRIMARY KEY,
    enrollment_request_id UUID NOT NULL REFERENCES onboarding_device_requests(request_id),
    device_id UUID NOT NULL REFERENCES onboarding_devices(id),
    human_id UUID NOT NULL REFERENCES auth_principals(id),
    poll_hash BYTEA NOT NULL CHECK(octet_length(poll_hash)=32),
    user_code TEXT NOT NULL UNIQUE CHECK(user_code ~ '^[A-Z0-9]{4}-[A-Z0-9]{4}$'),
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    expires_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()+interval '10 minutes',
    intent_json JSONB,
    last_poll_at TIMESTAMPTZ
);
CREATE FUNCTION onboarding_company_device_renewal_retained() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='DELETE' OR
       (NEW.renewal_id,NEW.enrollment_request_id,NEW.device_id,NEW.human_id,NEW.poll_hash,NEW.user_code,NEW.created_at,NEW.expires_at)
       IS DISTINCT FROM
       (OLD.renewal_id,OLD.enrollment_request_id,OLD.device_id,OLD.human_id,OLD.poll_hash,OLD.user_code,OLD.created_at,OLD.expires_at)
       OR (OLD.intent_json IS NOT NULL AND NEW.intent_json IS DISTINCT FROM OLD.intent_json) THEN
        RAISE EXCEPTION 'device renewal identities and reviewed intents are retained';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER onboarding_company_device_renewal_retained BEFORE UPDATE OR DELETE ON onboarding_company_device_renewals
FOR EACH ROW EXECUTE FUNCTION onboarding_company_device_renewal_retained();
CREATE TABLE onboarding_company_device_renewal_activations (
    renewal_id UUID PRIMARY KEY REFERENCES onboarding_company_device_renewals(renewal_id),
    device_id UUID NOT NULL REFERENCES onboarding_devices(id),
    evidence_json JSONB NOT NULL,
    grant_until TIMESTAMPTZ NOT NULL,
    activated_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX onboarding_company_device_latest_renewal ON onboarding_company_device_renewal_activations(device_id,activated_at DESC);
CREATE TRIGGER onboarding_company_device_renewal_activation_retained BEFORE UPDATE OR DELETE ON onboarding_company_device_renewal_activations
FOR EACH ROW EXECUTE FUNCTION federation_accepted_immutable();
CREATE TABLE onboarding_company_device_renewal_outcomes (
    operation_id UUID PRIMARY KEY,
    renewal_id UUID NOT NULL REFERENCES onboarding_company_device_renewals(renewal_id),
    receipt_json JSONB,
    bootstrap_json JSONB
);
CREATE FUNCTION onboarding_company_device_renewal_outcome_retained() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='DELETE' OR (NEW.operation_id,NEW.renewal_id) IS DISTINCT FROM (OLD.operation_id,OLD.renewal_id)
       OR (OLD.receipt_json IS NOT NULL AND NEW.receipt_json IS DISTINCT FROM OLD.receipt_json)
       OR (OLD.bootstrap_json IS NOT NULL AND NEW.bootstrap_json IS DISTINCT FROM OLD.bootstrap_json) THEN
        RAISE EXCEPTION 'device renewal owner confirmations are retained';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER onboarding_company_device_renewal_outcome_retained BEFORE UPDATE OR DELETE ON onboarding_company_device_renewal_outcomes
FOR EACH ROW EXECUTE FUNCTION onboarding_company_device_renewal_outcome_retained();
