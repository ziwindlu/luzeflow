import { getBaseConfig, selectNodeForGroup } from 'tauri-plugin-mihomo-api'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  getProfiles,
  getProxyView,
  getRuntimeConfig,
  getRuntimeProxyChainConfig,
  updateProxyChainConfigInRuntime,
} from '@/services/cmds'
import type { ProxyGroupView, ProxyViewV1 } from '@/types/proxy-view'

import {
  applyProxyChain,
  clearProxyChain,
  matchesRuntimeChain,
} from './proxy-chain-model'
import {
  planIsActive,
  readChainPlans,
  readChainRuntime,
  writeChainPlan,
  type ChainPlan,
} from './proxy-chain-plans'

vi.mock('tauri-plugin-mihomo-api', () => ({
  getBaseConfig: vi.fn(),
  selectNodeForGroup: vi.fn(),
}))
vi.mock('@/services/cmds', () => ({
  getProfiles: vi.fn(),
  getProxyView: vi.fn(),
  getRuntimeConfig: vi.fn(),
  getRuntimeProxyChainConfig: vi.fn(),
  updateProxyChainConfigInRuntime: vi.fn(),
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
    expect(updateProxyChainConfigInRuntime).not.toHaveBeenCalled()
  })

  it('checks live hops, mode, selected exit and active profile before reporting an applied plan', async () => {
    const group: ProxyGroupView = {
      name: 'Work',
      type: 'Selector',
      alive: true,
      now: 'C',
      members: [],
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
      records: {},
      standalone: [],
      providers: [],
    }
    vi.mocked(getProxyView).mockResolvedValue(view)
    vi.mocked(getBaseConfig).mockResolvedValue({ mode: 'rule' } as Awaited<
      ReturnType<typeof getBaseConfig>
    >)
    vi.mocked(getProfiles).mockResolvedValue({ current: 'first' })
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
    await applyProxyChain(saved.group, saved.nodes)
    expect(selectNodeForGroup).toHaveBeenCalledWith('Work', 'C')
    vi.mocked(getRuntimeConfig).mockResolvedValue({} as IConfigData)
    vi.mocked(getRuntimeProxyChainConfig).mockResolvedValue('proxies: []')
    const restarted = await readChainRuntime('first')
    expect(planIsActive(saved, restarted)).toBe(false)
    expect(restarted.active).toBeUndefined()
    expect(readChainPlans('first')).toEqual([plan])
    vi.mocked(getProfiles).mockResolvedValue({ current: 'second' })
    await expect(readChainRuntime('first')).rejects.toThrow('当前订阅')
    vi.mocked(getProxyView).mockRejectedValue(new Error('offline'))
    await expect(readChainRuntime('second')).rejects.toThrow('offline')
  })

  it('sends entry to exit in order and selects the exit only after applying', async () => {
    await applyProxyChain('Work', ['A', 'B', 'C'])
    expect(updateProxyChainConfigInRuntime).toHaveBeenCalledWith([
      'A',
      'B',
      'C',
    ])
    expect(updateProxyChainConfigInRuntime).toHaveBeenCalledBefore(
      vi.mocked(selectNodeForGroup),
    )
    expect(selectNodeForGroup).toHaveBeenCalledWith('Work', 'C')
    expect(localStorage.getItem('proxy-chain-group')).toBe('Work')
    expect(localStorage.getItem('proxy-chain-exit-node')).toBe('C')
    const runtime = [
      { name: 'C', 'dialer-proxy': 'B' },
      { name: 'A' },
      { name: 'B', 'dialer-proxy': 'A' },
    ]
    expect(matchesRuntimeChain(['A', 'B', 'C'], runtime)).toBe(true)
    expect(matchesRuntimeChain(['B', 'A', 'C'], runtime)).toBe(false)
    expect(
      matchesRuntimeChain(['A', 'C'], [{ name: 'A' }, { name: 'C' }]),
    ).toBe(false)
  })

  it('rejects duplicate nodes, short chains and missing groups before any write', async () => {
    for (const [group, names] of [
      ['Work', ['A', 'A']],
      ['Work', ['A']],
      ['', ['A', 'B']],
    ] as const) {
      await expect(applyProxyChain(group, [...names])).rejects.toThrow()
    }
    expect(updateProxyChainConfigInRuntime).not.toHaveBeenCalled()
  })

  it('preserves the draft and previous selection on runtime rejection', async () => {
    localStorage.setItem('proxy-chain-items', 'draft')
    vi.mocked(updateProxyChainConfigInRuntime).mockRejectedValue(
      new Error('busy'),
    )
    await expect(applyProxyChain('GLOBAL', ['A', 'B'])).rejects.toThrow('busy')
    expect(selectNodeForGroup).not.toHaveBeenCalled()
    expect(localStorage.getItem('proxy-chain-exit-node')).toBeNull()
    expect(localStorage.getItem('proxy-chain-items')).toBe('draft')
  })

  it('restores the previous chain when its replacement exit is rejected', async () => {
    localStorage.setItem('proxy-chain-exit-node', 'B')
    vi.mocked(getRuntimeProxyChainConfig).mockResolvedValue(
      'proxies: [{name: A}, {name: B}]',
    )
    vi.mocked(selectNodeForGroup).mockRejectedValue(
      new Error('exit unavailable'),
    )
    await expect(applyProxyChain('GLOBAL', ['A', 'C'])).rejects.toThrow(
      'exit unavailable',
    )
    expect(vi.mocked(updateProxyChainConfigInRuntime).mock.calls).toEqual([
      [['A', 'C']],
      [['A', 'B']],
    ])
    expect(localStorage.getItem('proxy-chain-exit-node')).toBe('B')
  })

  it('reports a failed rollback and clears markers only after native deletion succeeds', async () => {
    vi.mocked(selectNodeForGroup).mockRejectedValue(
      new Error('exit unavailable'),
    )
    vi.mocked(updateProxyChainConfigInRuntime)
      .mockResolvedValueOnce(undefined)
      .mockRejectedValueOnce(new Error('busy'))
    await expect(applyProxyChain('GLOBAL', ['A', 'C'])).rejects.toThrow(
      '恢复原代理链也失败',
    )
    for (const key of ['group', 'exit-node', 'items'])
      localStorage.setItem(`proxy-chain-${key}`, key)
    vi.mocked(updateProxyChainConfigInRuntime).mockRejectedValueOnce(
      new Error('busy'),
    )
    await expect(clearProxyChain()).rejects.toThrow('busy')
    expect(localStorage.getItem('proxy-chain-items')).toBe('items')
    await clearProxyChain()
    expect(updateProxyChainConfigInRuntime).toHaveBeenLastCalledWith(null)
    for (const key of ['group', 'exit-node', 'items'])
      expect(localStorage.getItem(`proxy-chain-${key}`)).toBeNull()
  })
})
