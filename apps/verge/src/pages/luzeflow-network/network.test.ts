import { invoke } from '@tauri-apps/api/core'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { MemoryRouter } from 'react-router'
import { SWRConfig } from 'swr'
import { describe, expect, it, vi } from 'vitest'

import GatewayPage from '../luzeflow-gateway'

import { gateway, readGateway, readSystemTailscale, setExit } from './api'
import {
  confirmExit,
  confirmGateway,
  defaultLan,
  gatewayDraft,
  gatewayStart,
  gatewayStop,
  subnet,
  type GatewayStatus,
  type TailscaleStatus,
} from './model'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

const stopped: GatewayStatus = {
  enabled: false,
  recoveryRequired: false,
  helperReady: true,
  subnet,
  interfaceName: 'en7',
  vlanId: null,
  egress: 'internet',
  dnsServer: '1.1.1.1',
  interfaces: [
    { name: 'en7', label: 'USB LAN', dedicated: true, supportsVlan: false },
    { name: 'en8', label: 'Ethernet', dedicated: false, supportsVlan: true },
  ],
  activeInterface: null,
  egressInterface: null,
  message: null,
}
const connected: TailscaleStatus = {
  state: 'connected',
  ips: ['100.64.0.1'],
  currentExit: '100.64.0.2',
  message: null,
  exits: [
    { name: '节点 A', ip: '100.64.0.2', online: true },
    { name: '节点 B', ip: '100.64.0.3', online: false },
  ],
}
const direct = gatewayDraft(stopped)
const tagged = {
  ...direct,
  mode: 'vlan' as const,
  interfaceName: 'en8',
  vlan: '42',
  egress: 'tailscale' as const,
}
const stoppedWithTailscale: GatewayStatus = { ...stopped, egress: 'tailscale' }
const systemExitRoute = '/gateway?view=system-tailscale'

function renderGateway(
  status: GatewayStatus,
  tailscale?: TailscaleStatus,
  {
    route = '/gateway',
    exitReadError,
  }: { route?: string; exitReadError?: Error } = {},
) {
  return renderToStaticMarkup(
    createElement(
      SWRConfig,
      {
        value: {
          fallback: { luzeflow_gateway: status },
          provider: () =>
            new Map([
              [
                'luzeflow_gateway_tailscale_status',
                { data: tailscale, error: exitReadError },
              ],
            ]),
        },
      },
      createElement(
        MemoryRouter,
        { initialEntries: [route] },
        createElement(GatewayPage),
      ),
    ),
  )
}

describe('gateway requests', () => {
  it('only offers the existing bridge in bridge mode and preserves v2 over stop', () => {
    const bridge = {
      ...stopped,
      interfaceName: 'bridge0',
      subnet: '192.168.2.0/24',
      dnsServer: '192.168.2.1',
      interfaces: [
        ...stopped.interfaces,
        {
          name: 'bridge0',
          label: 'Thunderbolt Bridge',
          dedicated: false,
          supportsVlan: false,
        },
      ],
      lan: {
        ...defaultLan,
        searchDomain: 'lab.ts.net',
        dnsPort: 1053,
        tailnetPort: 7890,
        alwaysOn: true,
      },
    }
    const form = gatewayDraft(bridge)
    expect(form.mode).toBe('bridge')
    const request = gatewayStart(form, bridge).settings
    expect(request).toEqual({ ...gatewayStop(bridge), enabled: true })
    expect(
      gatewayStart({ ...form, mode: 'direct' }, bridge).settings,
    ).toBeNull()
    expect(
      gatewayStart({ ...form, subnet: '100.64.0.0/24' }, bridge).settings,
    ).toBeNull()
    expect(
      gatewayStart({ ...form, lan: { ...bridge.lan, poolEnd: 30 } }, bridge)
        .settings,
    ).toBeNull()
    expect(
      gatewayStart({ ...form, egress: 'tailscale' }, bridge, connected)
        .settings,
    ).toBeNull()
    expect(renderGateway(bridge)).toContain('已有雷电网桥')
    expect(renderGateway(bridge)).toContain('尾网 SOCKS5')
    expect(renderGateway({ ...bridge, enabled: true })).toContain('常驻')
  })
  it('requires an eligible port for each mode and a confirmed current exit for Tailscale', () => {
    expect(gatewayStart(direct, stopped).settings?.vlanId).toBeNull()
    expect(
      gatewayStart({ ...direct, interfaceName: 'en8' }, stopped).settings,
    ).toBeNull()
    expect(
      gatewayStart({ ...tagged, interfaceName: 'en7' }, stopped, connected)
        .settings,
    ).toBeNull()
    for (const status of [
      undefined,
      { ...connected, state: 'disconnected' as const },
      { ...connected, currentExit: null },
      { ...connected, currentExit: '100.64.0.3' },
    ])
      expect(gatewayStart(tagged, stopped, status).settings).toBeNull()
    expect(gatewayStart(tagged, stopped, connected).settings).toEqual({
      enabled: true,
      interfaceName: 'en8',
      vlanId: 42,
      egress: 'tailscale',
      dnsServer: '1.1.1.1',
      subnet,
    })
  })

  it('rejects invalid tags and unusable DHCP DNS addresses', () => {
    for (const vlan of ['1', '4094']) {
      expect(
        gatewayStart({ ...tagged, vlan }, stopped, connected).settings?.vlanId,
      ).toBe(Number(vlan))
    }
    for (const vlan of ['', '0', '4095', '-1', '1e2', '2.5']) {
      expect(
        gatewayStart({ ...tagged, vlan }, stopped, connected).settings,
      ).toBeNull()
    }
    for (const dns of [
      '::1',
      '01.0.0.1',
      '10.0.0.256',
      '127.0.0.1',
      '169.254.1.1',
      '192.168.55.1',
      '224.0.0.1',
    ]) {
      expect(gatewayStart({ ...direct, dns }, stopped).settings).toBeNull()
    }
  })

  it('keeps recovery available with no helper, no exit, and no eligible interface', async () => {
    const pending = {
      ...stopped,
      egress: 'tailscale' as const,
      vlanId: 42,
      helperReady: false,
      recoveryRequired: true,
      interfaces: [],
      message: 'VLAN 待回收。',
    }
    const stop = gatewayStop(pending)
    expect(gatewayStart(gatewayDraft(pending), pending).settings).toBeNull()
    expect(confirmGateway(pending, stop)).toBe(pending.message)
    expect(confirmGateway(stopped, stop)).toBeNull()
    const markup = renderGateway(pending)
    expect(markup).toMatch(
      /<button\b(?![^>]*\sdisabled\b)[^>]*>重试回收<\/button>/,
    )
    expect(markup).toContain(pending.message)
    expect(markup).not.toContain('启用网关')
    expect(markup).toContain(`href="${systemExitRoute}"`)
    await gateway(stop)
    expect(invoke).toHaveBeenLastCalledWith('luzeflow_gateway', {
      settings: {
        enabled: false,
        interfaceName: 'en7',
        egress: 'tailscale',
        vlanId: 42,
        dnsServer: '1.1.1.1',
        subnet,
      },
    })
  })

  it('checks the configuration the daemon actually reports', () => {
    const desired = { ...gatewayStop(stopped), enabled: true }
    expect(confirmGateway(stopped, desired)).toBeTruthy()
    expect(
      confirmGateway({ ...stopped, enabled: true, vlanId: 80 }, desired),
    ).toBeTruthy()
    expect(confirmGateway({ ...stopped, enabled: true }, desired)).toBeNull()
  })
})

describe('system Tailscale gateway egress', () => {
  it('reads the gateway and its optional host exit independently', async () => {
    vi.mocked(invoke).mockClear()
    await readGateway()
    await readSystemTailscale()
    expect(vi.mocked(invoke).mock.calls).toEqual([
      ['luzeflow_gateway', { settings: null }],
      ['luzeflow_gateway_tailscale_status'],
    ])
  })

  it('shows the online exit selected by the system client and enables start', () => {
    const markup = renderGateway(stoppedWithTailscale, connected)
    expect(markup).toContain(
      '网关将沿用系统 Tailscale 客户端的出口 节点 A · 100.64.0.2',
    )
    expect(markup).toMatch(
      /<a\b[^>]*\shref="\/gateway\?view=system-tailscale"[^>]*>管理系统出口<\/a>/,
    )
    expect(markup).toMatch(
      /<button\b(?![^>]*\sdisabled\b)[^>]*>启用网关<\/button>/,
    )
  })

  it.each<[string, TailscaleStatus | undefined]>([
    ['status is pending', undefined],
    ['the client is missing', { ...connected, state: 'missing' }],
    ['the client is unavailable', { ...connected, state: 'unavailable' }],
    ['the client is disconnected', { ...connected, state: 'disconnected' }],
    ['no exit is selected', { ...connected, currentExit: null }],
    [
      'the selected exit is absent',
      { ...connected, currentExit: '100.64.0.4' },
    ],
    [
      'the selected exit is offline',
      { ...connected, currentExit: '100.64.0.3' },
    ],
  ])(
    'blocks start and directs the user to the system client when %s',
    (_, status) => {
      const markup = renderGateway(stoppedWithTailscale, status)
      expect(markup).toContain('请在本机的 Tailscale 客户端中选择在线出口')
      expect(markup).toContain(`href="${systemExitRoute}"`)
      expect(markup).toMatch(
        /<button\b[^>]*\sdisabled\b[^>]*>启用网关<\/button>/,
      )
    },
  )

  it('blocks start if the status read fails after an online result', () => {
    const error = new Error('无法读取系统出口')
    const markup = renderGateway(stoppedWithTailscale, connected, {
      exitReadError: error,
    })
    expect(markup).toContain(error.message)
    expect(markup).toMatch(/<button\b[^>]*\sdisabled\b[^>]*>启用网关<\/button>/)
  })

  it('allows the default system egress to start without a Tailscale exit', () => {
    const markup = renderGateway(stopped)
    expect(markup).toMatch(
      /<button\b(?![^>]*\sdisabled\b)[^>]*>启用网关<\/button>/,
    )
  })

  it('keeps stop available after the running gateway loses its exit', () => {
    const markup = renderGateway(
      { ...stoppedWithTailscale, enabled: true },
      { ...connected, state: 'disconnected' },
    )
    expect(markup).toMatch(
      /<button\b(?![^>]*\sdisabled\b)[^>]*>关闭网关<\/button>/,
    )
  })
})

describe('system Tailscale exit settings', () => {
  it('shows the host IP, current exit and return link at the gateway subpage', () => {
    const markup = renderGateway(stoppedWithTailscale, connected, {
      route: systemExitRoute,
    })
    expect(markup).toContain('系统 Tailscale 出口')
    expect(markup).toContain('100.64.0.1')
    expect(markup).toContain('节点 A · 100.64.0.2')
    expect(markup).toContain('应用后，此 Mac 的系统流量将使用所选出口。')
    expect(markup).toMatch(
      /<button\b[^>]*\sdisabled\b[^>]*>应用到此 Mac<\/button>/,
    )
    expect(markup).toMatch(/<a\b[^>]*\shref="\/gateway"[^>]*>返回个人网关<\/a>/)
  })

  it('applies a selected IP or clears it and confirms the returned exit', async () => {
    const command = vi.mocked(invoke)
    command.mockClear()
    command.mockResolvedValueOnce(connected)
    command.mockResolvedValueOnce({ ...connected, currentExit: null })

    const selected = await setExit('100.64.0.2')
    const cleared = await setExit(null)
    expect(command.mock.calls).toEqual([
      ['luzeflow_tailscale_set_exit', { ip: '100.64.0.2' }],
      ['luzeflow_tailscale_set_exit', { ip: null }],
    ])
    expect(confirmExit(selected, '100.64.0.2')).toBeNull()
    expect(confirmExit(cleared, null)).toBeNull()
  })

  it('rejects a mismatched exit or a disconnected client on readback', () => {
    expect(confirmExit(connected, null)).toBeTruthy()
    const disconnected: TailscaleStatus = {
      ...connected,
      state: 'disconnected',
      currentExit: null,
      message: '系统 Tailscale 客户端已断开',
    }
    expect(confirmExit(disconnected, null)).toBe(disconnected.message)
  })
})
