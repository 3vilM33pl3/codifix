import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import App from "../../App";
import { useAppShell } from "../../hooks/useAppShell";
vi.mock("../../hooks/useAppShell", () => ({ useAppShell: vi.fn() }));
vi.mock("../../api", async (importOriginal) => ({ ...(await importOriginal<typeof import("../../api")>()), getAuthMe: vi.fn().mockRejectedValue(new Error("401")) }));
afterEach(() => { cleanup(); window.history.replaceState({}, "", "/"); });
it("opens the device landing without mounting project storage or forwarding unrelated credential parameters", async () => {
  window.history.replaceState({}, "", "/?device_code=ABCD-1234&poll_secret=must-not-forward&bearer=must-not-forward");
  const storage = vi.spyOn(Storage.prototype, "setItem");
  render(<App />);
  expect(await screen.findByRole("link", { name: "Sign in to review this device" })).toHaveAttribute("href", "/v1/auth/login?return_to=%2F%3Fdevice_code%3DABCD-1234");
  expect(useAppShell).not.toHaveBeenCalled(); expect(storage).not.toHaveBeenCalled();
  storage.mockRestore();
});
it("preserves explicit company enrollment through sign-in while discarding credential parameters", async () => {
  window.history.replaceState({}, "", "/?device_code=ABCD-1234&company_device=1&poll_secret=must-not-forward&bearer=must-not-forward");
  render(<App />);
  expect(await screen.findByRole("link", { name: "Sign in to review this device" })).toHaveAttribute("href", "/v1/auth/login?return_to=%2F%3Fdevice_code%3DABCD-1234%26company_device%3D1");
  expect(screen.getByLabelText("Enrollment scope")).toHaveValue("company"); expect(useAppShell).not.toHaveBeenCalled();
});
it("invalid company marker requires an explicit choice instead of downgrade", async () => {
  window.history.replaceState({}, "", "/?device_code=ABCD-1234&company_device=unexpected");
  render(<App />); expect(screen.getByRole("alert")).toHaveTextContent("Choose the intended scope");
  expect(screen.queryByText("Review device request")).toBeNull(); expect(screen.queryByText("Review company device request")).toBeNull();
});
it("retains renewal through sign-in and excludes unrelated secret parameters", async () => {
  window.history.replaceState({}, "", "/?device_code=ABCD-1234&company_device=1&company_renewal=1&poll_secret=secret&bearer=secret");
  render(<App />);
  expect(await screen.findByRole("link", { name: "Sign in to review this device" })).toHaveAttribute("href", "/v1/auth/login?return_to=%2F%3Fdevice_code%3DABCD-1234%26company_device%3D1%26company_renewal%3D1");
  expect(screen.getByRole("heading", { name: "Renew existing company device" })).toBeInTheDocument();
  expect(screen.getByLabelText("Enrollment scope")).toBeDisabled(); expect(useAppShell).not.toHaveBeenCalled();
});
it.each(["company_renewal=unexpected&company_device=1", "company_renewal=1"])("does not downgrade invalid renewal marker %s", marker => {
  window.history.replaceState({}, "", `/?device_code=ABCD-1234&${marker}`);
  render(<App />); expect(screen.getByRole("alert")).toHaveTextContent("Choose the intended scope");
  expect(screen.queryByText("Review device renewal")).toBeNull();
});
it("opens automatic renewal before the workspace and sanitizes the sign-in return URL", async () => {
  const device = "00000000-0000-4000-8000-000000000007";
  window.history.replaceState({}, "", `/?company_device_auto_renewal=${device}&bearer=secret&device_code=ABCD-1234`);
  render(<App />);
  expect(await screen.findByRole("link", { name: "Sign in to review automatic renewal" })).toHaveAttribute("href", `/v1/auth/login?return_to=%2F%3Fcompany_device_auto_renewal%3D${device}`);
  expect(useAppShell).not.toHaveBeenCalled(); expect(screen.queryByText("Review company device request")).toBeNull();
});
it.each(["company_device_auto_renewal=invalid", "company_device_auto_renewal=00000000-0000-0000-0000-000000000000", "company_device_auto_renewal=x&company_device_auto_renewal=y"])("rejects invalid automatic renewal link %s without fallback", marker => {
  window.history.replaceState({}, "", `/?${marker}&device_code=ABCD-1234`); render(<App />);
  expect(screen.getByRole("alert")).toHaveTextContent("Invalid existing device identity");
  expect(screen.queryByText("Review device request")).toBeNull(); expect(useAppShell).not.toHaveBeenCalled();
});
