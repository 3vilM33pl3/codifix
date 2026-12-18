import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { automaticRenewalReview, getAuthMe, setAutomaticRenewalConsent } from "../../api";
import { AutomaticRenewalPage } from "./AutomaticRenewalPage";
import type { AutomaticRenewalReview } from "./automaticRenewalTypes";
import type { AuthMeResponse } from "../../types";
vi.mock("../../api", async original => ({ authLoginUrl: (await original<typeof import("../../api")>()).authLoginUrl,
  automaticRenewalReview: vi.fn(), getAuthMe: vi.fn(), setAutomaticRenewalConsent: vi.fn() }));
const id = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const auth: AuthMeResponse = { authenticated: true, mode: "multi_user", read_only: false, principal: { id: id(1), display_name: "Ada", kind: "human_oidc", groups: [], projects: [] } };
const manifest = { project_id: id(2), project: "Workshop", area: "workshop" as const, owner_instance_id: id(3), repository_url: "https://repo.example/project", default_branch: "main", offline_allowed: true,
  tools: [], destinations: [], revision: 3, reviewed_by: id(6), reviewed_at: "2026-12-17T00:00:00Z" };
const review: AutomaticRenewalReview = { device_id: id(7), company_id: id(8), name: "Existing Mac", scope_sha256: "a".repeat(64), projects: [{ project: { manifest, allowed_roles: ["reader"], offline_available: true, curated_contributions_allowed: true }, manifest_sha256: "b".repeat(64), curated_contributions_available: true }], grant_until: "2030-01-17T12:00:00Z", enabled: false, consent_id: null, next_due: null, last_checked_at: null, last_error: null, eligible: true, observed_at: "2030-01-01T12:00:00Z" };
const consent = "I approve automatic 30-day renewals for these exact existing projects until I turn it off or access is revoked.";
afterEach(() => { cleanup(); vi.restoreAllMocks(); });
beforeEach(() => { vi.mocked(getAuthMe).mockReset().mockResolvedValue(auth); vi.mocked(automaticRenewalReview).mockReset().mockResolvedValue(review); vi.mocked(setAutomaticRenewalConsent).mockReset().mockResolvedValue({ ...review, enabled: true, consent_id: id(9), next_due: "2030-01-10T12:00:00Z" }); });
async function inspect() {
  render(<AutomaticRenewalPage deviceId={review.device_id} />);
  await screen.findByText("Reviewing as Ada."); fireEvent.click(screen.getByText("Review automatic renewal"));
  await screen.findByRole("heading", { name: "Existing Mac" });
}
it("requires explicit continuing consent after displaying exact device and original scope", async () => {
  await inspect();
  expect(screen.getByText(review.device_id)).toBeInTheDocument(); expect(screen.getByText(/curated uploads allowed/)).toBeInTheDocument();
  expect(screen.getByText(/7 days before expiry/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Enable automatic renewal" })).toBeDisabled();
  expect(setAutomaticRenewalConsent).not.toHaveBeenCalled();
  fireEvent.click(screen.getByLabelText(consent)); fireEvent.click(screen.getByText("Enable automatic renewal"));
  await screen.findByText("Automatic renewal enabled for these existing projects.");
  expect(setAutomaticRenewalConsent).toHaveBeenCalledWith({ device_id: review.device_id, scope_sha256: review.scope_sha256, enabled: true, confirmed: true, expected_consent_id: null }, expect.any(AbortSignal));
  expect(screen.getByText("Enabled")).toBeInTheDocument();
});
it("can disable existing consent even when current access is no longer eligible", async () => {
  vi.mocked(automaticRenewalReview).mockResolvedValue({ ...review, enabled: true, consent_id: id(9), projects: [], eligible: false, last_error: "Current owner permission denied" });
  vi.mocked(setAutomaticRenewalConsent).mockResolvedValue({ ...review, enabled: false, consent_id: id(9), projects: [], eligible: false });
  await inspect(); fireEvent.click(screen.getByLabelText("I want to turn off automatic renewal for this device.")); fireEvent.click(screen.getByText("Turn off automatic renewal"));
  await screen.findByText("Automatic renewal disabled. No further automatic lease renewals will be requested.");
  expect(vi.mocked(setAutomaticRenewalConsent).mock.calls[0][0]).toMatchObject({ enabled: false, expected_consent_id: id(9) });
});
it("prevents enabling an expired or otherwise ineligible device", async () => {
  vi.mocked(automaticRenewalReview).mockResolvedValue({ ...review, projects: [], eligible: false });
  await inspect(); expect(screen.getByLabelText(consent)).toBeDisabled(); expect(screen.getByText("Enable automatic renewal")).toBeDisabled();
  expect(setAutomaticRenewalConsent).not.toHaveBeenCalled();
});
it("retains the exact decision after an uncertain response", async () => {
  vi.mocked(setAutomaticRenewalConsent).mockRejectedValueOnce(new Error("Outcome unconfirmed")).mockResolvedValueOnce({ ...review, enabled: true, consent_id: id(9) });
  await inspect(); fireEvent.click(screen.getByLabelText(consent)); fireEvent.click(screen.getByText("Enable automatic renewal"));
  await screen.findByRole("alert"); const first = vi.mocked(setAutomaticRenewalConsent).mock.calls[0][0];
  fireEvent.click(screen.getByLabelText(consent)); fireEvent.click(screen.getByText("Retry same consent decision"));
  await screen.findByText("Automatic renewal enabled for these existing projects.");
  expect(vi.mocked(setAutomaticRenewalConsent).mock.calls[1][0]).toEqual(first);
});
it("does not submit as a different human after review", async () => {
  await inspect(); vi.mocked(getAuthMe).mockResolvedValue({ ...auth, principal: { ...auth.principal, id: id(99) } });
  fireEvent.click(screen.getByLabelText(consent)); fireEvent.click(screen.getByText("Enable automatic renewal"));
  expect(await screen.findByRole("alert")).toHaveTextContent("Human identity changed"); expect(setAutomaticRenewalConsent).not.toHaveBeenCalled();
});
it("rejects a changed-scope consent receipt without claiming success", async () => {
  vi.mocked(setAutomaticRenewalConsent).mockResolvedValue({ ...review, enabled: true, scope_sha256: "f".repeat(64) });
  await inspect(); fireEvent.click(screen.getByLabelText(consent)); fireEvent.click(screen.getByText("Enable automatic renewal"));
  expect(await screen.findByRole("alert")).toHaveTextContent("does not match"); expect(screen.queryByText("Automatic renewal enabled for these existing projects.")).toBeNull();
});
it("rejects invalid device links without reading scope or writing consent", async () => {
  render(<AutomaticRenewalPage deviceId="not-a-device" />); await screen.findByRole("alert");
  expect(automaticRenewalReview).not.toHaveBeenCalled(); expect(setAutomaticRenewalConsent).not.toHaveBeenCalled();
});
it("requires writable human authentication rather than service or read-only context", async () => {
  vi.mocked(getAuthMe).mockResolvedValue({ ...auth, read_only: true });
  render(<AutomaticRenewalPage deviceId={review.device_id} />);
  await screen.findByText("Sign in to review automatic renewal");
  await waitFor(() => expect(screen.getByText("Review automatic renewal")).toBeDisabled());
});
it.each(["missing consent", "changed project", "changed upload consent"])("rejects malformed successful enable receipt: %s", async failure => {
  const result: AutomaticRenewalReview = { ...review, enabled: true, consent_id: id(9) };
  if (failure === "missing consent") result.consent_id = null;
  if (failure === "changed project") result.projects = [{ ...review.projects[0], project: { ...review.projects[0].project, manifest: { ...manifest, project_id: id(55) } } }];
  if (failure === "changed upload consent") result.projects = [{ ...review.projects[0], project: { ...review.projects[0].project, curated_contributions_allowed: false } }];
  vi.mocked(setAutomaticRenewalConsent).mockResolvedValue(result);
  await inspect(); fireEvent.click(screen.getByLabelText(consent)); fireEvent.click(screen.getByText("Enable automatic renewal"));
  expect(await screen.findByRole("alert")).toHaveTextContent("does not match"); expect(screen.queryByText("Automatic renewal enabled for these existing projects.")).toBeNull();
});
it("does not confirm disabling a different consent policy", async () => {
  vi.mocked(automaticRenewalReview).mockResolvedValue({ ...review, enabled: true, consent_id: id(9) });
  vi.mocked(setAutomaticRenewalConsent).mockResolvedValue({ ...review, enabled: false, consent_id: id(10) });
  await inspect(); fireEvent.click(screen.getByLabelText("I want to turn off automatic renewal for this device.")); fireEvent.click(screen.getByText("Turn off automatic renewal"));
  expect(await screen.findByRole("alert")).toHaveTextContent("does not match"); expect(screen.queryByText("Automatic renewal disabled. No further automatic lease renewals will be requested.")).toBeNull();
});
it("explains paused standing consent without exposing machine error codes and keeps turn-off available", async () => {
  vi.mocked(automaticRenewalReview).mockResolvedValue({ ...review, enabled: true, consent_id: id(9), last_error: "consent_scope_changed" });
  await inspect();
  expect(screen.getByText("Enabled (paused)")).toBeInTheDocument();
  expect(screen.getByText(/paused because project access changed/)).toBeInTheDocument();
  expect(screen.queryByText(/consent_scope_changed/)).toBeNull();
  fireEvent.click(screen.getByLabelText("I want to turn off automatic renewal for this device."));
  expect(screen.getByText("Turn off automatic renewal")).toBeEnabled();
});
it("shows disabled policy awaiting owner review as off and offers a status reload", async () => {
  vi.mocked(automaticRenewalReview).mockResolvedValue({ ...review, consent_id: id(9), projects: [], eligible: false, last_error: "owner_review_required" });
  await inspect();
  expect(screen.getByText("Disabled")).toBeInTheDocument();
  expect(screen.getByText(/Reload current status to review owner authorization/)).toBeInTheDocument();
  expect(screen.getByText(/current lease remains valid until its expiry/)).toBeInTheDocument();
  expect(screen.getByText("Reload current status")).toBeEnabled();
  expect(screen.queryByText(/owner_review_required/)).toBeNull();
});
