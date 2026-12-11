import { invoke } from "@tauri-apps/api/core";
import type { createBridgeResource } from "./bridge-resource";
import type { DnsConfig, DnsView } from "./dns-settings";

export type RoutingMode = "rule" | "global" | "direct";

export const NETWORK_SWITCHES = {
  setSystemProxy: { field: "systemProxy", name: "系统代理" },
  setTun: { field: "tun", name: "增强模式（TUN）" },
} as const;

export type NetworkSwitchAction = keyof typeof NETWORK_SWITCHES;
export type NetworkSwitchRequest = {
  action: NetworkSwitchAction;
  enabled: boolean;
};

export type NetworkSwitchStatus = {
  state: "off" | "on" | "recoveryRequired";
  message: string | null;
};

export type ProxyGroup = {
  name: string;
  kind: string;
  selected: string | null;
  options: string[];
  selectable: boolean;
};

export type LogEntry = {
  id: number;
  time: number;
  level: string;
  message: string;
};

export type Snapshot = {
  profile: { name: string; kind: "file" | "url"; canRefresh: boolean } | null;
  running: boolean;
  mixedPort: number;
  systemProxy: NetworkSwitchStatus;
  tun: NetworkSwitchStatus;
  mode: RoutingMode;
  proxyCount: number;
  groups: ProxyGroup[];
  rules: string[];
  userRules: string[];
  subscriptionRules: string[];
  rulesOverridden: boolean;
  dns: DnsView | null;
  logs: LogEntry[];
  lastError: string | null;
};

export type WorkbenchOperation =
  | { action: "importFile"; name: string; yaml: string }
  | { action: "importUrl"; url: string }
  | { action: "refresh" }
  | { action: "start" }
  | { action: "stop" }
  | NetworkSwitchRequest
  | { action: "saveRules"; rules: string[] }
  | { action: "saveUserRules"; rules: string[]; expectedRules: string[] }
  | { action: "resetRules" }
  | { action: "saveDns"; config: DnsConfig }
  | { action: "useProfileDns" }
  | { action: "useCustomDns" }
  | { action: "setMode"; mode: RoutingMode }
  | { action: "selectProxy"; group: string; node: string };

export type WorkbenchRequest =
  | Exclude<WorkbenchOperation, { action: "importFile" }>
  | { action: "importFile"; file: File };

export type SubmitWorkbench = (request: WorkbenchRequest) => Promise<boolean>;

export type TailscaleStatus = {
  state: "missing" | "unavailable" | "disconnected" | "connected";
  ips: string[];
  exits: { name: string; ip: string; online: boolean }[];
  currentExit: string | null;
  message: string | null;
};

export function readWorkbench() {
  return invoke<Snapshot>("workbench", { operation: null });
}

export function updateWorkbench(operation: WorkbenchOperation) {
  return invoke<Snapshot>("workbench", { operation });
}

export async function applyNetworkSwitch(
  resource: ReturnType<typeof createBridgeResource<Snapshot>>,
  operation: NetworkSwitchRequest,
) {
  const { field, name } = NETWORK_SWITCHES[operation.action];
  const expected = operation.enabled ? "on" : "off";
  const applied = await resource.mutate({
    label: `${operation.enabled ? "开启" : "恢复"}${name}`,
    request: () => updateWorkbench(operation),
    success: `已核对${name}状态。`,
    check: (snapshot) => {
      const status = snapshot[field];
      if (status?.state === expected) {
        return null;
      }
      return (
        status?.message ||
        `${name}尚未确认${operation.enabled ? "开启" : "关闭"}。`
      );
    },
  });
  if (!applied) {
    await resource.read();
  }
  return applied;
}

export function readTailscale() {
  return invoke<TailscaleStatus>("tailscale_status");
}

export function setTailscaleExit(ip: string | null) {
  return invoke<TailscaleStatus>("tailscale_set_exit", { ip });
}

export const MODE_LABELS: Record<RoutingMode, string> = {
  rule: "规则",
  global: "全局",
  direct: "直连",
};

export const MAX_YAML_BYTES = 8 * 1024 * 1024;

export async function readYamlFile(file: Pick<File, "size" | "arrayBuffer">) {
  if (file.size > MAX_YAML_BYTES) {
    throw new Error("YAML 文件超过 8 MiB，请选择较小的文件。");
  }

  const bytes = await file.arrayBuffer();
  let yaml: string;
  try {
    yaml = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(
      bytes,
    );
  } catch {
    throw new Error("文件编码无效，请选择 UTF-8 编码的 YAML 文件。");
  }

  if (!yaml.trim()) {
    throw new Error("YAML 文件为空。");
  }
  return yaml;
}

export function parseSubscriptionUrl(input: string): string | null {
  const url = input.trim();
  if (!/^https?:\/\//i.test(url) || /\s/.test(url)) {
    return null;
  }
  try {
    return new URL(url).hostname ? url : null;
  } catch {
    return null;
  }
}

const COMMA_PAYLOAD_TYPES = new Set([
  "NOT",
  "OR",
  "AND",
  "SUB-RULE",
  "DOMAIN-REGEX",
  "PROCESS-NAME-REGEX",
  "PROCESS-PATH-REGEX",
]);

export function parseRules(text: string): {
  rules: string[];
  error: string | null;
} {
  const rules: string[] = [];
  for (const [index, raw] of text.split(/\r\n?|\n/).entries()) {
    const rule = raw.trim();
    if (!rule) {
      continue;
    }

    const parts = rule.split(",").map((part) => part.trim());
    const type = parts[0].toUpperCase();
    if (COMMA_PAYLOAD_TYPES.has(type) && parts.length >= 3) {
      const payload = parts.slice(1, -1).join(",");
      parts.splice(1, parts.length - 2, payload);
    }
    const validLength =
      type === "MATCH" ? parts.length === 2 : parts.length >= 3;
    if (
      !/^[A-Z][A-Z0-9_-]*$/.test(type) ||
      !validLength ||
      parts.some((part) => !part)
    ) {
      return {
        rules: [],
        error: `第 ${index + 1} 行格式有误。请检查规则类型、匹配条件和出站目标。`,
      };
    }
    rules.push(rule);
  }
  return { rules, error: null };
}

export function redactUrls(text: string): string {
  return text.replace(/\bhttps?:\/\/[^\s<>"'`]+/gi, "〈地址已隐藏〉");
}

export function logLevel(level: string): string {
  const normalized = level.trim().toLowerCase();
  return normalized === "warning" ? "warn" : normalized || "unknown";
}

export function filterLogs(logs: LogEntry[], query: string, level: string) {
  const search = query.trim().toLowerCase();
  return logs
    .map((log) => ({
      ...log,
      level: logLevel(log.level),
      message: redactUrls(log.message),
    }))
    .filter(
      (log) =>
        (!level || log.level === level) &&
        (log.message.toLowerCase().includes(search) ||
          log.level.includes(search)),
    )
    .sort((left, right) => right.time - left.time || right.id - left.id);
}
