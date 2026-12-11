import { load } from 'js-yaml'
import { selectNodeForGroup } from 'tauri-plugin-mihomo-api'

import {
  getRuntimeProxyChainConfig,
  updateProxyChainConfigInRuntime,
} from '@/services/cmds'
import {
  getRecord,
  rebindNode,
  type ProxyNodeView,
  type ProxyViewV1,
} from '@/types/proxy-view'

export interface ProxyChainItem {
  id: string
  name: string
  recordId?: string
  source?: ProxyNodeView['source']
  type?: string
  delay?: number
}

export const rebindProxyChainItems = (
  items: readonly ProxyChainItem[],
  candidates: readonly ProxyNodeView[],
  proxyView: ProxyViewV1,
): ProxyChainItem[] =>
  items.map((item) => {
    const rebound = rebindNode(candidates, {
      name: item.name,
      source: item.source,
    })
    const record =
      rebound === undefined ? undefined : getRecord(proxyView, rebound.recordId)
    return {
      ...item,
      recordId: rebound?.recordId,
      source: rebound?.source ?? item.source,
      type: rebound?.type ?? item.type,
      delay: record?.history.at(-1)?.delay,
    }
  })

export function matchesRuntimeChain(names: string[], proxies: unknown) {
  if (names.length < 2 || !Array.isArray(proxies)) return false
  const dialers = new Map<string, unknown>()
  for (const proxy of proxies) {
    if (typeof proxy?.name === 'string') {
      dialers.set(proxy.name, proxy['dialer-proxy'])
    }
  }
  return names.every(
    (name, index) =>
      dialers.has(name) && dialers.get(name) === names[index - 1],
  )
}

export async function applyProxyChain(group: string, names: string[]) {
  if (!group || names.length < 2 || new Set(names).size !== names.length) {
    throw new Error('请选择代理组和至少两个不同的节点')
  }
  const previousExit = localStorage.getItem('proxy-chain-exit-node')
  let previous: string[] | null = null
  if (previousExit) {
    const snapshot = load(await getRuntimeProxyChainConfig(previousExit)) as {
      proxies: { name: string }[]
    }
    if (snapshot.proxies.length >= 2) {
      previous = snapshot.proxies.map(({ name }) => name)
    }
  }
  await updateProxyChainConfigInRuntime(names)
  const exit = names[names.length - 1]
  try {
    await selectNodeForGroup(group, exit)
  } catch (selectionError) {
    try {
      await updateProxyChainConfigInRuntime(previous)
    } catch (rollbackError) {
      throw new Error('出口选择失败，恢复原代理链也失败', {
        cause: rollbackError,
      })
    }
    throw selectionError
  }
  localStorage.setItem('proxy-chain-group', group)
  localStorage.setItem('proxy-chain-exit-node', exit)
  localStorage.setItem(
    'proxy-chain-items',
    JSON.stringify(names.map((name) => ({ id: name, name }))),
  )
}

export async function clearProxyChain() {
  await updateProxyChainConfigInRuntime(null)
  localStorage.removeItem('proxy-chain-group')
  localStorage.removeItem('proxy-chain-exit-node')
  localStorage.removeItem('proxy-chain-items')
}
