import { getBaseConfig } from 'tauri-plugin-mihomo-api'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  getProfiles,
  getProxyView,
  getRuntimeConfig,
  setProxyChain,
} from '@/services/cmds'
import type { ProxyGroupView, ProxyViewV1 } from '@/types/proxy-view'

import {
  planIsActive,
  readChainPlans,
  readChainRuntime,
  writeChainPlan,
  type ChainPlan,
} from './proxy-chain-plans'

vi.mock('tauri-plugin-mihomo-api', () => ({
  getBaseConfig: vi.fn(),
}))
vi.mock('@/services/cmds', () => ({
  getProfiles: vi.fn(),
  getProxyView: vi.fn(),
  getRuntimeConfig: vi.fn(),
  setProxyChain: vi.fn(),
}))

describe('native proxy chain', () => {
  beforeEach(() => {
    vi.resetAllMocks()
    const entries = new Map<string, string>()
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => entries.get(key) ?? null,
      setItem: (key: string, value: string) => entries.set(key, value),
      removeItem: (key: string) => entries.delete(key),
    })
  })
  afterEach(() => vi.unstubAllGlobals())

  const plan: ChainPlan = {
    name: '办公',
    mode: 'rule',
    group: 'Work',
    nodes: ['A', 'B', 'C'],
  }
  it('stores multiple named plans per subscription and can reload, update or delete one independently', () => {
    writeChainPlan('first', plan.name, plan)
    writeChainPlan('first', '移动', { ...plan, name: '移动' })
    writeChainPlan('second', plan.name, { ...plan, nodes: ['X', 'Y'] })
    writeChainPlan('first', plan.name, { ...plan, nodes: ['C', 'A'] })
    expect(
      readChainPlans('first').map(({ name, nodes }) => [name, nodes]),
    ).toEqual([
      ['办公', ['C', 'A']],
      ['移动', ['A', 'B', 'C']],
    ])
    expect(() =>
      writeChainPlan('first', plan.name, { ...plan, nodes: ['A', 'A'] }),
    ).toThrow()
    writeChainPlan('first', plan.name, null)
    expect(readChainPlans('first').map(({ name }) => name)).toEqual(['移动'])
    expect(readChainPlans('second')[0].nodes).toEqual(['X', 'Y'])
    expect(setProxyChain).not.toHaveBeenCalled()
  })

  it('checks live hops, mode, selected exit and active profile before reporting an applied plan', async () => {
    const group: ProxyGroupView = {
      name: 'Work',
      type: 'Selector',
      now: 'chain',
      members: [{ kind: 'node', name: 'chain', recordId: 'chain' }],
      history: [],
      udp: false,
      xudp: false,
      tfo: false,
      mptcp: false,
      smux: false,
    }
    const view: ProxyViewV1 = {
      schemaVersion: 1,
      orderSource: 'runtime',
      providerState: 'ready',
      global: null,
      direct: null,
      groups: [group],
      records: {
        chain: { name: 'chain', recordId: 'chain', dialerProxy: 'chain · 1' },
        hop: { name: 'chain · 1', recordId: 'hop', dialerProxy: 'A' },
      } as unknown as ProxyViewV1['records'],
      standalone: ['hop'],
      providers: [],
    }
    vi.mocked(getProxyView).mockResolvedValue(view)
    vi.mocked(getBaseConfig).mockResolvedValue({ mode: 'rule' } as Awaited<
      ReturnType<typeof getBaseConfig>
    >)
    vi.mocked(getProfiles).mockResolvedValue({
      current: 'first',
      items: [
        {
          uid: 'first',
          type: null,
          name: null,
          file: null,
          updated: null,
          proxy_chains: {
            Work: { name: 'chain', nodes: plan.nodes, previous: null },
          },
        },
      ],
    })
    vi.mocked(getRuntimeConfig).mockResolvedValue({
      proxies: [
        { name: 'A' },
        { name: 'B', 'dialer-proxy': 'A' },
        { name: 'C', 'dialer-proxy': 'B' },
      ],
    } as unknown as IConfigData)
    writeChainPlan('first', plan.name, plan)
    const saved = readChainPlans('first')[0]
    const live = await readChainRuntime('first')
    expect(planIsActive(saved, live)).toBe(true)
    expect(planIsActive(saved, { ...live, mode: 'direct' })).toBe(false)
    expect(
      planIsActive(saved, {
        ...live,
        view: { ...view, groups: [{ ...group, now: 'A' }] },
      }),
    ).toBe(false)
    expect(planIsActive({ ...saved, nodes: ['B', 'A', 'C'] }, live)).toBe(false)
    vi.mocked(getProfiles).mockResolvedValue({ current: 'first' })
    const restarted = await readChainRuntime('first')
    expect(planIsActive(saved, restarted)).toBe(false)
    expect(restarted.active).toBeUndefined()
    expect(readChainPlans('first')).toEqual([plan])
    vi.mocked(getProfiles).mockResolvedValue({ current: 'second' })
    await expect(readChainRuntime('first')).rejects.toThrow('当前订阅')
    vi.mocked(getProxyView).mockRejectedValue(new Error('offline'))
    await expect(readChainRuntime('second')).rejects.toThrow('offline')
  })
})
