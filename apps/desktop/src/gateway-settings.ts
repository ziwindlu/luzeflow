import { invoke } from "@tauri-apps/api/core";
import { GATEWAY_SUBNET } from "./copy";

export const GATEWAY_EGRESS_LABELS = {
  internet: "系统出口",
  tailscale: "Tailscale 出口",
} as const;

type GatewayEgress = keyof typeof GATEWAY_EGRESS_LABELS;

export type GatewaySettings = {
  enabled: boolean;
  interfaceName: string;
  subnet: string;
  vlanId?: number | null;
  egress?: GatewayEgress;
  dnsServer?: string;
};

export type GatewayStatus = Required<GatewaySettings> & {
  recoveryRequired: boolean;
  helperReady: boolean;
  interfaces: {
    name: string;
    label: string;
    dedicated: boolean;
    supportsVlan: boolean;
  }[];
  activeInterface: string | null;
  egressInterface: string | null;
  message: string | null;
};

export type GatewayDraft = {
  mode: "existing" | "vlan";
  interfaceName: string;
  vlanId: string;
  egress: GatewayEgress;
  dnsServer: string;
};

const DEFAULT_GATEWAY_DNS = "1.1.1.1";

async function requestGateway(settings: GatewaySettings | null) {
  const status = await invoke<GatewayStatus>("gateway", { settings });
  return { ...status, recoveryRequired: status.recoveryRequired ?? false };
}

export function readGateway() {
  return requestGateway(null);
}

export function updateGateway(settings: GatewaySettings) {
  return requestGateway(settings);
}

export function gatewayDraftFromStatus(
  status: GatewayStatus | null,
): GatewayDraft {
  return {
    mode: status && status.vlanId !== null ? "vlan" : "existing",
    interfaceName: status?.interfaceName ?? "",
    vlanId: status?.vlanId?.toString() ?? "",
    egress: status?.egress ?? "internet",
    dnsServer: status?.dnsServer ?? DEFAULT_GATEWAY_DNS,
  };
}

export function validateGatewayDraft(
  draft: GatewayDraft,
  interfaces: GatewayStatus["interfaces"],
) {
  const candidates = interfaces.filter((network) =>
    draft.mode === "vlan" ? network.supportsVlan : network.dedicated,
  );
  const hasInterface = candidates.some(
    (network) => network.name === draft.interfaceName,
  );
  const vlanText = draft.vlanId.trim();
  const vlanId = draft.mode === "vlan" ? Number(vlanText) : null;
  const validVlan =
    vlanId === null ||
    (/^[0-9]{1,4}$/.test(vlanText) && vlanId >= 1 && vlanId <= 4094);
  const dnsServer = draft.dnsServer.trim();
  const octets = dnsServer.split(".");
  const validDns =
    octets.length === 4 &&
    octets.every(
      (octet) => /^(0|[1-9][0-9]{0,2})$/.test(octet) && Number(octet) <= 255,
    ) &&
    octets[0] !== "0" &&
    octets[0] !== "127" &&
    Number(octets[0]) < 224 &&
    !dnsServer.startsWith("169.254.") &&
    !dnsServer.startsWith("192.168.55.");
  const settings: GatewaySettings | null =
    hasInterface && validVlan && validDns
      ? {
          enabled: true,
          interfaceName: draft.interfaceName,
          subnet: GATEWAY_SUBNET,
          vlanId,
          egress: draft.egress,
          dnsServer,
        }
      : null;
  return { candidates, hasInterface, validVlan, validDns, settings };
}

export function gatewayStopSettings({
  interfaceName,
  subnet,
  vlanId,
  egress,
  dnsServer,
}: GatewayStatus): GatewaySettings {
  return { enabled: false, interfaceName, subnet, vlanId, egress, dnsServer };
}

export function gatewayConfigMatches(
  status: GatewayStatus,
  settings: GatewaySettings,
) {
  return (
    status.interfaceName === settings.interfaceName &&
    status.subnet === settings.subnet &&
    status.vlanId === (settings.vlanId ?? null) &&
    status.egress === (settings.egress ?? "internet") &&
    status.dnsServer === (settings.dnsServer ?? DEFAULT_GATEWAY_DNS)
  );
}

export function gatewayApplyError(
  status: GatewayStatus,
  settings: GatewaySettings,
) {
  if (status.recoveryRequired) {
    return status.message || "网关资源尚待清理，请重试清理。";
  }
  if (
    status.enabled === settings.enabled &&
    (!settings.enabled || gatewayConfigMatches(status, settings))
  ) {
    return null;
  }
  return (
    status.message || (settings.enabled ? "未能启用网关。" : "未能关闭网关。")
  );
}
