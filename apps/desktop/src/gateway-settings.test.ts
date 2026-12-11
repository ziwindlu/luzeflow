import { invoke } from "@tauri-apps/api/core";
import { type ComponentProps, createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { createBridgeResource } from "./bridge-resource";
import { Gateway } from "./Gateway";
import {
  type GatewaySettings,
  type GatewayStatus,
  gatewayApplyError,
  gatewayDraftFromStatus,
  gatewayStopSettings,
  readGateway,
  updateGateway,
  validateGatewayDraft,
} from "./gateway-settings";
import type { TailscaleStatus } from "./workbench";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const stopped: GatewayStatus = {
  enabled: false,
  interfaceName: "en7",
  subnet: "192.168.55.0/24",
  vlanId: null,
  egress: "internet",
  dnsServer: "1.1.1.1",
  recoveryRequired: false,
  helperReady: true,
  interfaces: [
    { name: "en7", label: "USB LAN", dedicated: true, supportsVlan: false },
    { name: "en8", label: "Ethernet", dedicated: false, supportsVlan: true },
  ],
  activeInterface: null,
  egressInterface: null,
  message: null,
};
const vlanSettings = {
  enabled: true,
  interfaceName: "en8",
  subnet: "192.168.55.0/24",
  vlanId: 42,
  egress: "tailscale",
  dnsServer: "10.0.0.53",
} satisfies GatewaySettings;
const running: GatewayStatus = {
  ...stopped,
  ...vlanSettings,
  activeInterface: "vlan3",
  egressInterface: "utun4",
};
const connected: TailscaleStatus = {
  state: "connected",
  ips: ["100.64.0.1"],
  exits: [
    { name: "主出口", ip: "100.64.0.2", online: true },
    { name: "离线出口", ip: "100.64.0.3", online: false },
  ],
  currentExit: "100.64.0.2",
  message: null,
};

function renderGateway(props: Partial<ComponentProps<typeof Gateway>> = {}) {
  return renderToStaticMarkup(
    createElement(Gateway, {
      status: stopped,
      draft: null,
      setDraft: vi.fn(),
      available: true,
      busy: false,
      tailscaleStatus: null,
      onTailscale: vi.fn(),
      apply: vi.fn(),
      ...props,
    }),
  );
}

const startDisabled = /<button[^>]*disabled[^>]*>启用网关<\/button>/;
const stopDisabled = /<button[^>]*disabled[^>]*>关闭网关<\/button>/;

describe("gateway form", () => {
  const direct = gatewayDraftFromStatus(stopped);
  const vlan = gatewayDraftFromStatus(running);
  const validate = (draft: typeof direct) =>
    validateGatewayDraft(draft, stopped.interfaces);

  it("requires an explicit eligible interface for each mode", () => {
    expect(validate(gatewayDraftFromStatus(null)).settings).toBeNull();
    expect(validate({ ...direct, interfaceName: "en8" }).settings).toBeNull();
    expect(validate({ ...vlan, interfaceName: "en7" }).settings).toBeNull();
    expect(validate({ ...direct, vlanId: "4095" }).settings).toEqual({
      enabled: true,
      interfaceName: "en7",
      subnet: "192.168.55.0/24",
      vlanId: null,
      egress: "internet",
      dnsServer: "1.1.1.1",
    });
  });

  it.each(["1", "4094"])("accepts VLAN boundary %s", (vlanId) => {
    expect(
      validate({ ...vlan, vlanId, dnsServer: " 10.0.0.53 " }).settings,
    ).toEqual({ ...vlanSettings, vlanId: Number(vlanId) });
  });

  it.each(["", "0", "4095", "-1", "2.5", "1e2"])(
    "rejects VLAN %j",
    (vlanId) => {
      expect(validate({ ...vlan, vlanId }).settings).toBeNull();
    },
  );

  it.each([
    "",
    "::1",
    "1.1.1",
    "256.1.1.1",
    "01.1.1.1",
    "0.1.2.3",
    "127.0.0.53",
    "169.254.1.1",
    "192.168.55.1",
    "224.0.0.1",
    "255.255.255.255",
  ])("rejects invalid or unusable DHCP DNS %j", (dnsServer) => {
    expect(validate({ ...direct, dnsServer }).settings).toBeNull();
  });
});

describe("gateway screen", () => {
  it("keeps the installation steps scoped to a missing helper", () => {
    const markup = renderGateway({
      status: { ...stopped, helperReady: false },
    });
    expect(markup).toMatch(/make preview-app.*sudo make gateway-install/);
    expect(markup).toMatch(startDisabled);
    expect(markup).toContain("192.168.55.20–192.168.55.199");
    expect(markup).toContain('<code class="technical">192.168.55.1</code>');
    expect(renderGateway()).not.toContain("sudo make gateway-install");
    expect(renderGateway({ status: null })).not.toContain(
      "sudo make gateway-install",
    );
  });

  it("preserves the draft across read-only polls and follows readback after discard", async () => {
    const ipc = vi.mocked(invoke).mockClear();
    ipc.mockResolvedValueOnce(stopped).mockResolvedValueOnce({
      ...stopped,
      interfaceName: "en8",
      vlanId: 8,
      dnsServer: "8.8.8.8",
      interfaces: [stopped.interfaces[1]],
    });
    const resource = createBridgeResource(readGateway);
    await resource.read();
    const draft = {
      ...gatewayDraftFromStatus(resource.getState().data),
      dnsServer: "9.9.9.9",
    };
    expect(
      renderGateway({ status: resource.getState().data, draft }),
    ).toContain("草稿未应用");

    await resource.read();
    const status = resource.getState().data;
    const edited = renderGateway({ status, draft });
    expect(edited).toContain("<code>8.8.8.8</code>");
    expect(edited).toMatch(/id="gateway-dns"[^>]*value="9\.9\.9\.9"/);
    expect(edited).toContain("en7 · 不可用");
    expect(edited).toMatch(startDisabled);
    const discarded = renderGateway({ status });
    expect(discarded).toMatch(/id="gateway-dns"[^>]*value="8\.8\.8\.8"/);
    expect(discarded).not.toContain("草稿未应用");
    expect(discarded).not.toMatch(startDisabled);
    expect(ipc.mock.calls).toEqual([
      ["gateway", { settings: null }],
      ["gateway", { settings: null }],
    ]);
  });

  it("requires the selected Tailscale exit to be online and links to its page", () => {
    const draft = gatewayDraftFromStatus({ ...stopped, egress: "tailscale" });
    for (const tailscaleStatus of [
      null,
      { ...connected, state: "disconnected" as const },
      { ...connected, currentExit: null },
      { ...connected, currentExit: "100.64.0.3" },
      { ...connected, currentExit: "100.64.0.4" },
    ]) {
      const markup = renderGateway({ draft, tailscaleStatus });
      expect(markup).toMatch(startDisabled);
      expect(markup).toContain("前往 Tailscale");
    }
    const ready = renderGateway({ draft, tailscaleStatus: connected });
    expect(ready).toContain("本机在线出口节点为 主出口");
    expect(ready).not.toMatch(startDisabled);
    expect(renderGateway()).not.toMatch(startDisabled);
  });

  it("blocks both actions while busy or disconnected from the gateway", () => {
    for (const blocked of [{ busy: true }, { available: false }]) {
      expect(renderGateway(blocked)).toMatch(startDisabled);
      expect(renderGateway({ ...blocked, status: running })).toMatch(
        stopDisabled,
      );
    }
  });

  it("can stop the running configuration after losing the interface and exit, with an invalid draft", async () => {
    const status = { ...running, interfaces: [] };
    const draft = { ...gatewayDraftFromStatus(stopped), dnsServer: "" };
    const markup = renderGateway({ status, draft });
    expect(markup).toContain("先关闭网关，再启用草稿配置");
    expect(markup).toMatch(/<button[^>]*>关闭网关<\/button>/);
    expect(markup).not.toMatch(stopDisabled);

    const settings = gatewayStopSettings(status);
    vi.mocked(invoke).mockResolvedValueOnce(stopped);
    await updateGateway(settings);
    expect(invoke).toHaveBeenLastCalledWith("gateway", {
      settings: { ...vlanSettings, enabled: false },
    });
  });

  it("shows the active dedicated port when it is no longer eligible for a new start", () => {
    const markup = renderGateway({
      status: {
        ...stopped,
        enabled: true,
        activeInterface: "en7",
        interfaces: [{ ...stopped.interfaces[0], dedicated: false }],
      },
    });
    expect(markup).toContain("en7 · 使用中");
    expect(markup).not.toContain("所选网卡已不可用");
  });

  it("defaults a missing recovery flag to false for reads and writes", async () => {
    const legacy: Partial<GatewayStatus> = { ...stopped };
    delete legacy.recoveryRequired;
    vi.mocked(invoke)
      .mockResolvedValueOnce(legacy)
      .mockResolvedValueOnce(legacy);
    expect(await readGateway()).toEqual(stopped);
    expect(await updateGateway(gatewayStopSettings(stopped))).toEqual(stopped);
  });

  it.each([false, true])(
    "prioritizes pending cleanup when enabled is %s",
    async (enabled) => {
      const pending = {
        ...running,
        enabled,
        recoveryRequired: true,
        message: "上次清理留下 VLAN 接口。",
        helperReady: false,
        interfaces: [],
      };
      const draft = {
        ...gatewayDraftFromStatus(stopped),
        dnsServer: "invalid",
      };
      const markup = renderGateway({ status: pending, draft });
      expect(markup).toContain("待清理");
      expect(markup).toContain(pending.message);
      expect(markup).toMatch(
        /<button(?![^>]*disabled)[^>]*>重试清理<\/button>/,
      );
      expect(markup).not.toMatch(/>启用网关<\/button>/);
      expect(markup).toMatch(/id="gateway-dns"[^>]*value="invalid"/);

      const retry = gatewayStopSettings(pending);
      vi.mocked(invoke)
        .mockResolvedValueOnce(pending)
        .mockResolvedValueOnce(stopped);
      expect(gatewayApplyError(await updateGateway(retry), retry)).toBe(
        pending.message,
      );
      expect(invoke).toHaveBeenLastCalledWith("gateway", {
        settings: { ...vlanSettings, enabled: false },
      });
      expect(gatewayApplyError(await updateGateway(retry), retry)).toBeNull();
      expect(renderGateway({ status: stopped, draft })).toMatch(
        /id="gateway-dns"[^>]*value="invalid"/,
      );
    },
  );

  it("confirms the configuration returned by an explicit start and reports a failed stop", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(running);
    const result = await updateGateway(vlanSettings);
    expect(invoke).toHaveBeenLastCalledWith("gateway", {
      settings: vlanSettings,
    });
    expect(gatewayApplyError(result, vlanSettings)).toBeNull();
    expect(gatewayApplyError(stopped, vlanSettings)).toBe("未能启用网关。");
    expect(gatewayApplyError({ ...result, vlanId: 7 }, vlanSettings)).toBe(
      "未能启用网关。",
    );
    const stop = gatewayStopSettings(result);
    expect(gatewayApplyError({ ...result, message: "回收失败" }, stop)).toBe(
      "回收失败",
    );
    expect(gatewayApplyError(stopped, stop)).toBeNull();
  });
});
