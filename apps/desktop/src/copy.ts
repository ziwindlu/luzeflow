export const PRODUCT_NAME = "Luzeflow";
export const LICENSE = "GPL-3.0-only";
export const KERNEL_NAME = "Clash Meta";
export const KERNEL_ENGINE = "Clash Meta 内核";
export const INSPECT_NAME = "授权 HTTPS 检视";
export const GATEWAY_NAME = "手动 DHCP 网关";
export const GATEWAY_SUBNET = "192.168.55.0/24";
export const CONTROL_PLANE_HOST = "127.0.0.1";
export const CONTROL_PLANE_PORT = 9780;
export const CONTROL_PLANE_ADDRESS = `${CONTROL_PLANE_HOST}:${CONTROL_PLANE_PORT}`;

export const PORTS = {
  mixed: 7890,
  kernelApi: 9090,
  inspect: 9782,
  control: CONTROL_PLANE_PORT,
} as const;

export const COPY = {
  windowHeading: PRODUCT_NAME,
  unimportedNotice:
    "尚未导入订阅。系统代理、TUN、授权 HTTPS 检视与手动 DHCP 网关均保持关闭，这不是内核错误。",
  overview: {
    title: "概览",
    kernelLabel: "内核",
    kernel: `${KERNEL_ENGINE}：不可用`,
    mixedLabel: "mixed",
    mixedPort: `mixed 端口 ${PORTS.mixed}：不可用`,
    kernelApiLabel: "内核 API",
    kernelApi: `内核 API ${PORTS.kernelApi}：不可用`,
    systemProxyLabel: "系统代理",
    systemProxy: "系统代理：关闭",
    tunLabel: "TUN",
    tun: "TUN：关闭",
    inspectLabel: INSPECT_NAME,
    inspect: `${INSPECT_NAME}：关闭`,
    gatewayLabel: "网关",
    gateway: "网关：关闭",
    controlPlaneLabel: "控制面",
    controlPlane: `控制面 ${CONTROL_PLANE_ADDRESS}`,
    controlPlaneChecking: "控制面状态：检查中",
    controlPlaneOk: "控制面状态：可用",
    controlPlaneUnavailable: "控制面状态：不可用",
  },
  subscription: {
    title: "订阅",
    empty: "暂无订阅。稍后可从本地文件导入。",
  },
  nodes: {
    title: "节点",
    empty: "暂无节点。导入订阅后将在此列出。",
  },
  inspect: {
    title: INSPECT_NAME,
    status: "默认关闭",
    allowlist: "主机允许列表为空",
    note: "未授权主机不会被解密。",
    port: `检视端口 ${PORTS.inspect}`,
  },
  gateway: {
    title: "网关",
    name: GATEWAY_NAME,
    status: "关闭",
    summary: `${GATEWAY_NAME}：关闭`,
    subnet: `子网 ${GATEWAY_SUBNET}`,
    note: "不自动创建 bridge0，也不创建 Wi-Fi 热点。",
  },
  about: {
    title: "关于",
    product: PRODUCT_NAME,
    license: `许可证 ${LICENSE}`,
    sidecar: `${KERNEL_NAME} sidecar 版本：尚未接入`,
  },
} as const;

export function userVisibleText(): string {
  return collectStrings({
    PRODUCT_NAME,
    LICENSE,
    KERNEL_NAME,
    KERNEL_ENGINE,
    INSPECT_NAME,
    GATEWAY_NAME,
    GATEWAY_SUBNET,
    CONTROL_PLANE_ADDRESS,
    PORTS,
    COPY,
  }).join("\n");
}

function collectStrings(value: unknown): string[] {
  if (typeof value === "string" || typeof value === "number") {
    return [String(value)];
  }
  if (Array.isArray(value)) {
    return value.flatMap(collectStrings);
  }
  if (value && typeof value === "object") {
    return Object.values(value).flatMap(collectStrings);
  }
  return [];
}
