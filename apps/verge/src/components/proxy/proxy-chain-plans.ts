import { getBaseConfig } from 'tauri-plugin-mihomo-api'

import { getProfiles, getProxyView, getRuntimeConfig } from '@/services/cmds'
import {
  selectChainMembers,
  findCurrentGroupMember,
  hasDialerChain,
  isChainActive,
  type ProxyViewV1,
} from '@/types/proxy-view'

export interface ChainPlan {
  name: string
  mode: 'global' | 'rule'
  group: string
  nodes: string[]
}

export interface ChainRuntime {
  mode: string
  view: ProxyViewV1
  proxies: unknown
  chains: NonNullable<IProfileItem['proxy_chains']>
  active?: ChainPlan
}

function validPlan(value: unknown): value is ChainPlan {
  if (!value || typeof value !== 'object') return false
  const plan = value as Partial<ChainPlan>
  return (
    typeof plan.name === 'string' &&
    !!plan.name.trim() &&
    typeof plan.group === 'string' &&
    !!plan.group &&
    (plan.mode === 'rule' ||
      (plan.mode === 'global' && plan.group === 'GLOBAL')) &&
    Array.isArray(plan.nodes) &&
    plan.nodes.length >= 2 &&
    plan.nodes.every((node) => typeof node === 'string' && !!node) &&
    new Set(plan.nodes).size === plan.nodes.length
  )
}

const plansKey = (uid: string) => `luzeflow.proxy-chain-plans.${uid}`

export function readChainPlans(uid: string): ChainPlan[] {
  const plans: unknown = JSON.parse(localStorage.getItem(plansKey(uid)) ?? '[]')
  if (!Array.isArray(plans) || !plans.every(validPlan))
    throw new Error('无法读取此订阅的代理链方案')
  return plans
}

export function writeChainPlan(
  uid: string,
  name: string,
  plan: ChainPlan | null,
) {
  if (plan && (!validPlan(plan) || plan.name !== name))
    throw new Error('请填写方案名称、目标组和至少两个不同的节点')
  const plans = readChainPlans(uid).filter((entry) => entry.name !== name)
  if (plan) plans.unshift(plan)
  localStorage.setItem(plansKey(uid), JSON.stringify(plans))
  return plans
}

export function planIsActive(plan: ChainPlan, runtime: ChainRuntime) {
  const group =
    plan.mode === 'global'
      ? runtime.view.global
      : runtime.view.groups.find(({ name }) => name === plan.group)
  const chain = runtime.chains[plan.group]
  if (
    !group ||
    !chain ||
    group.name !== plan.group ||
    runtime.mode !== plan.mode ||
    !isChainActive(group, chain) ||
    chain.nodes.length !== plan.nodes.length ||
    !chain.nodes.every((node, i) => node === plan.nodes[i])
  )
    return false
  const selected = findCurrentGroupMember(runtime.view, group)?.member
  return (
    selected?.kind === 'node' &&
    hasDialerChain(runtime.view, selected.node, plan.nodes)
  )
}

export function chainCandidates(
  runtime: Pick<ChainRuntime, 'view' | 'proxies'>,
  mode: ChainPlan['mode'],
  group: string,
) {
  const nodes = selectChainMembers(
    runtime.view,
    mode === 'global' ? 'GLOBAL' : group,
    runtime.proxies,
  ).flatMap(({ member }) => (member.kind === 'node' ? [member.node] : []))
  return [...new Map(nodes.map((node) => [node.recordId, node])).values()]
}

export async function readChainRuntime(uid: string): Promise<ChainRuntime> {
  const [config, view, base, profiles] = await Promise.all([
    getRuntimeConfig(),
    getProxyView(),
    getBaseConfig(),
    getProfiles(),
  ])
  if (profiles.current !== uid || !config || !base?.mode)
    throw new Error('当前订阅或内核运行状态已改变')
  const runtime: ChainRuntime = {
    mode: base.mode.toLowerCase(),
    view,
    chains:
      profiles.items?.find((item) => item.uid === uid)?.proxy_chains ?? {},
    proxies: (config as { proxies?: unknown }).proxies,
  }
  if (runtime.mode === 'global' || runtime.mode === 'rule') {
    for (const [group, chain] of Object.entries(runtime.chains)) {
      const plan = {
        name: '',
        mode: runtime.mode,
        group,
        nodes: chain.nodes,
      } satisfies ChainPlan
      if (planIsActive(plan, runtime)) {
        runtime.active = plan
        break
      }
    }
  }
  return runtime
}
