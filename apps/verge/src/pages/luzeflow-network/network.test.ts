import { invoke } from '@tauri-apps/api/core'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { MemoryRouter } from 'react-router'
import { SWRConfig } from 'swr'
import { describe, expect, it, vi } from 'vitest'

import GatewayPage from '../luzeflow-gateway'
import TailscalePage from '../luzeflow-tailscale'

import { gateway, readGateway, readTailscale, setExit } from './api'
import {
  confirmExit,
  confirmGateway,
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

describe('gateway requests', () => {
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
    const markup = renderToStaticMarkup(
      createElement(
        SWRConfig,
        { value: { fallback: { luzeflow_gateway: pending } } },
        createElement(MemoryRouter, null, createElement(GatewayPage)),
      ),
    )
    expect(markup).toMatch(/<button\b(?![^>]*disabled)[^>]*>重试回收<\/button>/)
    expect(markup).toContain(pending.message)
    expect(markup).not.toContain('启用网关')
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

describe('Tailscale and refresh', () => {
  it('reads status separately from writes and can explicitly clear the exit', async () => {
    vi.mocked(invoke).mockClear()
    await readGateway()
    await readTailscale()
    await setExit('100.64.0.2')
    await setExit(null)
    expect(vi.mocked(invoke).mock.calls).toEqual([
      ['luzeflow_gateway', { settings: null }],
      ['luzeflow_tailscale_status'],
      ['luzeflow_tailscale_set_exit', { ip: '100.64.0.2' }],
      ['luzeflow_tailscale_set_exit', { ip: null }],
    ])
    expect(confirmExit(connected, '100.64.0.2')).toBeNull()
    expect(confirmExit(connected, null)).toBeTruthy()
    expect(confirmExit({ ...connected, currentExit: null }, null)).toBeNull()
    expect(
      confirmExit(
        { ...connected, state: 'unavailable', currentExit: null },
        null,
      ),
    ).toBeTruthy()
  })

  it('displays the selected exit and local IP separately from the draft', () => {
    const markup = renderToStaticMarkup(
      createElement(
        SWRConfig,
        { value: { fallback: { luzeflow_tailscale_status: connected } } },
        createElement(TailscalePage),
      ),
    )
    expect(markup).toContain('100.64.0.1')
    expect(markup).toContain('节点 A · 100.64.0.2')
    expect(markup).toMatch(/<button\b[^>]*disabled[^>]*>应用到此 Mac<\/button>/)
    expect(markup).toContain('刷新状态')
  })
})
