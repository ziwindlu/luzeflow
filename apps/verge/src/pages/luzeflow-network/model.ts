export interface TailscaleStatus {
  state: 'missing' | 'unavailable' | 'disconnected' | 'connected'
  ips: string[]
  exits: { name: string; ip: string; online: boolean }[]
  currentExit: string | null
  message: string | null
}

export function currentNode(status?: TailscaleStatus) {
  return status?.exits.find((node) => node.ip === status.currentExit)
}

export function confirmExit(status: TailscaleStatus, ip: string | null) {
  if (status.state === 'connected' && status.currentExit === ip) return null
  return status.message || 'Tailscale 回读的系统出口与本次选择不一致。'
}

export const subnet = '192.168.55.0/24'
export const egressLabels = {
  internet: '系统出口',
  tailscale: '沿用系统 Tailscale 出口',
}

export interface GatewayLan {
  poolStart: number
  poolEnd: number
  leaseHours: number
  searchDomain: string
  tailnetPort: number | null
  publicPort: number | null
  dnsPort: number | null
  alwaysOn: boolean
}

export const defaultLan: GatewayLan = {
  poolStart: 50,
  poolEnd: 150,
  leaseHours: 12,
  searchDomain: '',
  tailnetPort: null,
  publicPort: null,
  dnsPort: null,
  alwaysOn: false,
}

export interface GatewaySettings {
  lan?: GatewayLan
  enabled: boolean
  interfaceName: string
  subnet: string
  vlanId: number | null
  egress: keyof typeof egressLabels
  dnsServer: string
}

export interface GatewayStatus extends GatewaySettings {
  interfaces: {
    name: string
    label: string
    dedicated: boolean
    supportsVlan: boolean
  }[]
  helperReady: boolean
  recoveryRequired: boolean
  activeInterface: string | null
  egressInterface: string | null
  message: string | null
}

export interface GatewayDraft {
  mode: 'direct' | 'vlan' | 'bridge'
  subnet: string
  lan?: GatewayLan
  interfaceName: string
  vlan: string
  egress: GatewaySettings['egress']
  dns: string
}

export function gatewayDraft(status?: GatewayStatus): GatewayDraft {
  return {
    mode:
      status?.interfaceName === 'bridge0'
        ? 'bridge'
        : status?.vlanId != null
          ? 'vlan'
          : 'direct',
    subnet: status?.subnet ?? subnet,
    lan: status?.lan,
    interfaceName: status?.interfaceName ?? '',
    vlan: status?.vlanId?.toString() ?? '',
    egress: status?.egress ?? 'internet',
    dns: status?.dnsServer ?? '1.1.1.1',
  }
}

function validClientDns(ip: string) {
  const octets = ip.split('.')
  return (
    octets.length === 4 &&
    octets.every((s) => /^(0|[1-9]\d{0,2})$/.test(s) && Number(s) <= 255) &&
    Number(octets[0]) > 0 &&
    Number(octets[0]) < 224 &&
    octets[0] !== '127' &&
    !ip.startsWith('169.254.')
  )
}

function checkLan(
  network: string,
  lan: GatewayLan,
  egress: GatewaySettings['egress'],
) {
  const [a, b] = network.split('.').map(Number)
  if (
    !network.endsWith('.0/24') ||
    !validClientDns(network.slice(0, -3)) ||
    !(a === 10 || (a === 192 && b === 168) || (a === 172 && b >= 16 && b <= 31))
  )
    return '请填写私有 IPv4 /24 网段，例如 192.168.2.0/24。'
  if (
    ![lan.poolStart, lan.poolEnd, lan.leaseHours].every(Number.isInteger) ||
    lan.poolStart < 2 ||
    lan.poolEnd > 254 ||
    lan.poolEnd < lan.poolStart ||
    lan.leaseHours < 1 ||
    lan.leaseHours > 24
  )
    return '地址池尾号为 2 至 254，起点须小于或等于终点，租期为 1 至 24 小时。'
  if (
    lan.searchDomain &&
    (lan.searchDomain.length > 120 ||
      lan.searchDomain
        .split('.')
        .some((s) => !/^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/i.test(s)))
  )
    return '请检查 DNS 搜索域。'
  const ports = [lan.dnsPort, lan.tailnetPort, lan.publicPort]
  if (
    ports.some(
      (p) => p != null && (!Number.isInteger(p) || p < 1024 || p > 65535),
    ) ||
    (lan.dnsPort != null &&
      (lan.dnsPort === lan.tailnetPort || lan.dnsPort === lan.publicPort))
  )
    return '本机端口范围为 1024 至 65535，DNS 与 SOCKS5 端口须分开。'
  if (egress === 'tailscale' && (lan.alwaysOn || ports.some((p) => p != null)))
    return '沿用系统 Tailscale 出口时请关闭常驻与本机分流。'
  return null
}

export function gatewayStart(
  draft: GatewayDraft,
  status?: GatewayStatus,
  tailscale?: TailscaleStatus,
) {
  const vlanMode = draft.mode === 'vlan'
  const candidates = (status?.interfaces ?? []).filter((item) =>
    vlanMode
      ? item.supportsVlan
      : draft.mode === 'bridge'
        ? item.name === 'bridge0'
        : item.dedicated,
  )
  const eligible = candidates.some((item) => item.name === draft.interfaceName)
  const tag = draft.vlan.trim()
  const vlanId = vlanMode ? Number(tag) : null
  const validVlan =
    vlanId === null || (/^\d{1,4}$/.test(tag) && vlanId >= 1 && vlanId <= 4094)
  const lan = draft.lan
  const network = lan ? draft.subnet.trim() : subnet
  const lanError = lan
    ? checkLan(network, lan, draft.egress)
    : draft.mode === 'bridge'
      ? '雷电网桥需要网关 v2。'
      : null
  const dnsServer = lan?.dnsPort ? network.slice(0, -4) + '1' : draft.dns.trim()
  const validDns =
    Boolean(lan?.dnsPort) ||
    (validClientDns(dnsServer) && !dnsServer.startsWith(network.slice(0, -4)))
  const exit =
    tailscale?.state === 'connected' ? currentNode(tailscale) : undefined
  const ready =
    status?.helperReady &&
    !status.enabled &&
    !status.recoveryRequired &&
    eligible &&
    !lanError &&
    validVlan &&
    validDns &&
    (draft.egress === 'internet' || exit?.online)
  const settings: GatewaySettings | null = ready
    ? {
        enabled: true,
        interfaceName: draft.interfaceName,
        vlanId,
        subnet: network,
        ...(lan ? { lan } : {}),
        dnsServer,
        egress: draft.egress,
      }
    : null
  return { candidates, eligible, validDns, validVlan, exit, settings, lanError }
}

export function gatewayStop(status: GatewayStatus): GatewaySettings {
  const { interfaceName, vlanId, subnet, dnsServer, egress } = status
  return {
    enabled: false,
    interfaceName,
    vlanId,
    subnet,
    dnsServer,
    egress,
    ...(status.lan ? { lan: status.lan } : {}),
  }
}

export function confirmGateway(
  status: GatewayStatus,
  requested: GatewaySettings,
) {
  if (status.recoveryRequired) return status.message || '网关仍有资源待回收。'
  if (
    status.enabled === requested.enabled &&
    (!requested.enabled ||
      (status.interfaceName === requested.interfaceName &&
        status.vlanId === requested.vlanId &&
        status.subnet === requested.subnet &&
        status.dnsServer === requested.dnsServer &&
        status.egress === requested.egress &&
        Boolean(status.lan) === Boolean(requested.lan) &&
        (Object.keys(defaultLan) as (keyof GatewayLan)[]).every(
          (key) => status.lan?.[key] === requested.lan?.[key],
        )))
  )
    return null
  return status.message || '网关回读的状态与本次操作不一致。'
}
