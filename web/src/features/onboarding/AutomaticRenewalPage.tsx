import { useEffect, useRef, useState } from "react";
import { authLoginUrl, automaticRenewalReview, getAuthMe, setAutomaticRenewalConsent } from "../../api";
import type { AuthMeResponse } from "../../types";
import type { AutomaticRenewalConsent, AutomaticRenewalReview } from "./automaticRenewalTypes";

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const SHA = /^[0-9a-f]{64}$/;
const uuid = (v: unknown): v is string => typeof v === "string" && UUID.test(v) && v !== "00000000-0000-0000-0000-000000000000";
const date = (v: unknown): v is string => typeof v === "string" && Number.isFinite(Date.parse(v));
const human = (a: AuthMeResponse) => a.authenticated && a.mode === "multi_user" && a.principal.kind === "human_oidc" && !a.read_only;
function validReview(r: AutomaticRenewalReview, deviceId: string): boolean {
  try {
    return r.device_id === deviceId && uuid(r.company_id) && typeof r.name === "string" && SHA.test(r.scope_sha256)
      && typeof r.enabled === "boolean" && typeof r.eligible === "boolean" && (r.consent_id === null || uuid(r.consent_id)) && (!r.enabled || r.consent_id !== null)
      && date(r.grant_until) && date(r.observed_at) && (r.next_due === null || date(r.next_due))
      && (r.last_checked_at === null || date(r.last_checked_at)) && (r.last_error === null || typeof r.last_error === "string")
      && Array.isArray(r.projects) && r.projects.length <= 32 && (!r.eligible || r.projects.length > 0)
      && new Set(r.projects.map(p => `${p.project.manifest.area}/${p.project.manifest.owner_instance_id}/${p.project.manifest.project_id}`)).size === r.projects.length
      && r.projects.every(p => {
        const m = p.project.manifest;
        return ["homelab", "workshop", "general"].includes(m.area) && uuid(m.owner_instance_id) && uuid(m.project_id)
          && typeof m.project === "string" && m.offline_allowed === true && Number.isSafeInteger(m.revision) && m.revision > 0 && SHA.test(p.manifest_sha256)
          && p.project.allowed_roles.length === 1 && p.project.allowed_roles[0] === "reader"
          && (p.project.curated_contributions_allowed === undefined || typeof p.project.curated_contributions_allowed === "boolean");
      });
  } catch { return false; }
}

function scopeTerms(r: AutomaticRenewalReview): string {
  return JSON.stringify(r.projects.map(p => {
    const m = p.project.manifest;
    return [m.area, m.owner_instance_id, m.project_id, m.revision, p.manifest_sha256, Boolean(p.project.curated_contributions_allowed)];
  }).sort((a, b) => JSON.stringify(a).localeCompare(JSON.stringify(b))));
}

function renewalIssue(error: string): string {
  if (error === "consent_scope_changed") return "Automatic renewal is paused because project access changed. Turn it off, then review the current scope before enabling it again.";
  if (error === "owner_review_required") return "Reload current status to review owner authorization before enabling automatic renewal again.";
  if (error === "current_authority_unavailable") return "Current owner authorization is unavailable. Automatic renewal cannot proceed without current access; reload status for another check.";
  return "The renewal check could not be completed. Reload current status to inspect access.";
}

export function AutomaticRenewalPage({ deviceId }: { deviceId: string }) {
  const [auth, setAuth] = useState<AuthMeResponse | null>(null);
  const [review, setReview] = useState<AutomaticRenewalReview | null>(null);
  const [reviewer, setReviewer] = useState<string | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [pending, setPending] = useState<AutomaticRenewalConsent | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const controller = useRef<AbortController | null>(null);
  useEffect(() => {
    let cancelled = false;
    void getAuthMe(true).then(a => { if (!cancelled) setAuth(a); }).catch(() => {});
    return () => { cancelled = true; controller.current?.abort(); };
  }, []);
  const validId = uuid(deviceId);
  const allowed = validId && auth !== null && human(auth);
  async function identity() {
    const a = await getAuthMe(true);
    setAuth(a);
    if (!human(a)) throw new Error("A current writable human browser session is required.");
    return a.principal.id;
  }
  async function load() {
    if (!allowed || busy) return;
    const request = new AbortController(); controller.current = request;
    setBusy(true); setError(""); setMessage(""); setConfirmed(false);
    try {
      const who = await identity();
      if (request.signal.aborted) return;
      const value = await automaticRenewalReview(deviceId, request.signal);
      if (request.signal.aborted) return;
      if (!validReview(value, deviceId)) throw new Error("Automatic renewal review identity or scope is invalid. No consent changed.");
      setReview(value); setReviewer(who); setPending(null);
    } catch (e) { if (!request.signal.aborted) setError(e instanceof Error ? e.message : "Automatic renewal review unavailable."); }
    finally { if (!request.signal.aborted) setBusy(false); }
  }
  async function change() {
    if (!allowed || busy || !review || !confirmed || (!review.enabled && !review.eligible)) return;
    const request = new AbortController(); controller.current = request;
    const body: AutomaticRenewalConsent = pending ?? { device_id: deviceId, scope_sha256: review.scope_sha256,
      enabled: !review.enabled, confirmed: true, expected_consent_id: review.consent_id };
    setBusy(true); setError(""); setMessage("");
    try {
      if (await identity() !== reviewer) throw new Error("Human identity changed after review. Reload the current status before changing consent.");
      if (request.signal.aborted) return;
      setPending(body);
      const value = await setAutomaticRenewalConsent(body, request.signal);
      if (request.signal.aborted) return;
      if (!validReview(value, deviceId) || value.scope_sha256 !== body.scope_sha256 || value.enabled !== body.enabled
        || (!body.enabled && value.consent_id !== body.expected_consent_id)
        || (value.eligible && scopeTerms(value) !== scopeTerms(review)))
        throw new Error("Automatic renewal receipt does not match the reviewed device, scope and decision. Reload current status; no success is confirmed.");
      setReview(value); setPending(null);
      setMessage(value.enabled ? "Automatic renewal enabled for these existing projects." : "Automatic renewal disabled. No further automatic lease renewals will be requested.");
    } catch (e) { if (!request.signal.aborted) setError(e instanceof Error ? e.message : "Consent outcome unconfirmed. Retry this same decision or reload current status."); }
    finally { if (!request.signal.aborted) { setBusy(false); setConfirmed(false); } }
  }
  return <div className="approval-shell"><header>Codifix</header><main className="panel-stack">
    <h1>Automatic company sync renewal</h1>
    {!validId ? <p role="alert">Invalid existing device identity. Open the exact device link to review automatic renewal.</p> : <>
      <section className="panel"><p>Keep this device's existing company access current without signing in again for each renewal. Your company service renews each lease for 30 days, starting 7 days before expiry, even while this laptop is asleep.</p>
        <p>Automatic renewal continues until you turn it off or access is revoked. It preserves the device identity, local data and queued uploads. It grants no additional projects or model disclosure.</p>
        {auth && human(auth) ? <p>Reviewing as {auth.principal.display_name}.</p> : <a href={authLoginUrl(`/?company_device_auto_renewal=${deviceId}`)}>Sign in to review automatic renewal</a>}
        <button disabled={!allowed || busy} onClick={() => void load()}>{review ? "Reload current status" : "Review automatic renewal"}</button>
      </section>
      {review ? <section className="panel" aria-label="Existing device automatic renewal"><h2>{review.name}</h2>
        <dl><dt>Device</dt><dd>{review.device_id}</dd><dt>Company</dt><dd>{review.company_id}</dd><dt>Automatic renewal</dt><dd>{review.enabled ? review.last_error ? "Enabled (paused)" : "Enabled" : "Disabled"}</dd>
          <dt>Current lease expires</dt><dd>{review.grant_until}</dd><dt>Next renewal due</dt><dd>{review.next_due ?? "Not scheduled"}</dd>
          <dt>Last checked</dt><dd>{review.last_checked_at ?? "Not yet checked"}</dd><dt>Scope SHA-256</dt><dd>{review.scope_sha256}</dd></dl>
        {review.last_error ? <p role="status">{renewalIssue(review.last_error)}</p> : null}
        <h3>Existing projects and permissions</h3>
        {review.projects.map(p => { const m = p.project.manifest; return <article key={`${m.area}/${m.owner_instance_id}/${m.project_id}`}>
          <h4>{m.project}</h4><p>{m.area} · project {m.project_id} · owner {m.owner_instance_id} · revision {m.revision}</p>
          <p>Offline copy retained; curated uploads {p.project.curated_contributions_allowed ? "allowed" : "not allowed"}. Manifest SHA-256 {p.manifest_sha256}.</p>
        </article>; })}
        {!review.eligible ? <p>Current access needs review before automatic renewal can be enabled. Expired or revoked access cannot be renewed automatically. Existing automatic renewal can still be turned off.</p> : null}
        {review.enabled ? <p>Turning this off stops future automatic renewals. Existing lease expiry and project revocation still apply.</p> : <p>Automatic renewal is off. Your current lease remains valid until its expiry unless access is revoked.</p>}
        <label><input type="checkbox" checked={confirmed} disabled={!allowed || busy || (!review.enabled && !review.eligible)} onChange={e => setConfirmed(e.target.checked)} />{review.enabled ? "I want to turn off automatic renewal for this device." : "I approve automatic 30-day renewals for these exact existing projects until I turn it off or access is revoked."}</label>
        <button disabled={!allowed || busy || !confirmed || (!review.enabled && !review.eligible)} onClick={() => void change()}>{pending ? "Retry same consent decision" : review.enabled ? "Turn off automatic renewal" : "Enable automatic renewal"}</button>
        {pending ? <p>Outcome may already be recorded. Retry the same decision or reload current status before choosing a different decision.</p> : null}
      </section> : null}
    </>}
    {error ? <p role="alert">{error}</p> : null}{message ? <p role="status">{message}</p> : null}
    <a href="/">Return to Codifix</a>
  </main></div>;
}
