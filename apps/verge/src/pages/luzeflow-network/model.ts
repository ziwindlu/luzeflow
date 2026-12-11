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
  tailscale: 'Tailscale 出口',
}

export interface GatewaySettings {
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
  mode: 'direct' | 'vlan'
  interfaceName: string
  vlan: string
  egress: GatewaySettings['egress']
  dns: string
}

export function gatewayDraft(status?: GatewayStatus): GatewayDraft {
  return {
    mode: status?.vlanId != null ? 'vlan' : 'direct',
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
    !ip.startsWith('169.254.') &&
    !ip.startsWith('192.168.55.')
  )
}

export function gatewayStart(
  draft: GatewayDraft,
  status?: GatewayStatus,
  tailscale?: TailscaleStatus,
) {
  const vlanMode = draft.mode === 'vlan'
  const candidates = (status?.interfaces ?? []).filter((item) =>
    vlanMode ? item.supportsVlan : item.dedicated,
  )
  const eligible = candidates.some((item) => item.name === draft.interfaceName)
  const tag = draft.vlan.trim()
  const vlanId = vlanMode ? Number(tag) : null
  const validVlan =
    vlanId === null || (/^\d{1,4}$/.test(tag) && vlanId >= 1 && vlanId <= 4094)
  const dnsServer = draft.dns.trim()
  const validDns = validClientDns(dnsServer)
  const exit =
    tailscale?.state === 'connected' ? currentNode(tailscale) : undefined
  const ready =
    status?.helperReady &&
    !status.enabled &&
    !status.recoveryRequired &&
    eligible &&
    validVlan &&
    validDns &&
    (draft.egress === 'internet' || exit?.online)
  const settings: GatewaySettings | null = ready
    ? {
        enabled: true,
        interfaceName: draft.interfaceName,
        vlanId,
        subnet,
        dnsServer,
        egress: draft.egress,
      }
    : null
  return { candidates, eligible, validDns, validVlan, exit, settings }
}

export function gatewayStop(status: GatewayStatus): GatewaySettings {
  const { interfaceName, vlanId, subnet, dnsServer, egress } = status
  return { enabled: false, interfaceName, vlanId, subnet, dnsServer, egress }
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
        status.egress === requested.egress))
  )
    return null
  return status.message || '网关回读的状态与本次操作不一致。'
}
