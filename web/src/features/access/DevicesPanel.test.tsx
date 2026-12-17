import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { onboardingRequest } from "../../api";
import { DevicesPanel } from "./DevicesPanel";
vi.mock("../../api", () => ({ onboardingRequest: vi.fn() }));
vi.mock("./CompanyAgentsPanel", () => ({ CompanyAgentsPanel: () => null }));
afterEach(cleanup);
it("makes automatic renewal management discoverable for each enrolled device without changing consent", async () => {
  const id = "00000000-0000-4000-8000-000000000007";
  vi.mocked(onboardingRequest).mockResolvedValue({ devices: [{ id, name: "Existing Mac", principal_id: "human", platform: "macos", revoked_at: null, last_seen_at: null }] });
  render(<DevicesPanel readOnly={false} />);
  expect(await screen.findByRole("link", { name: "Manage automatic renewal for Existing Mac" })).toHaveAttribute("href", `/?company_device_auto_renewal=${id}`);
  expect(onboardingRequest).toHaveBeenCalledTimes(1);
  expect(vi.mocked(onboardingRequest).mock.calls[0][0]).toBe("/devices");
});
