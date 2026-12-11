import { load } from 'js-yaml'
import { getBaseConfig } from 'tauri-plugin-mihomo-api'

import {
  getProfiles,
  getProxyView,
  getRuntimeConfig,
  getRuntimeProxyChainConfig,
} from '@/services/cmds'
import {
  selectGlobalChainNodes,
  selectRuleChainMembers,
  type ProxyViewV1,
} from '@/types/proxy-view'

import { matchesRuntimeChain } from './proxy-chain-model'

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
  return (
    runtime.mode === plan.mode &&
    group?.name === plan.group &&
    group.now === plan.nodes.at(-1) &&
    matchesRuntimeChain(plan.nodes, runtime.proxies)
  )
}

export function chainCandidates(
  runtime: Pick<ChainRuntime, 'view' | 'proxies'>,
  mode: ChainPlan['mode'],
  group: string,
) {
  if (mode === 'global')
    return selectGlobalChainNodes(runtime.view, runtime.proxies)
  const names = new Set(
    Array.isArray(runtime.proxies)
      ? runtime.proxies.map((proxy) => proxy?.name)
      : [],
  )
  const nodes = selectRuleChainMembers(runtime.view, group).flatMap(
    ({ member }) =>
      member.kind === 'node' &&
      member.node.source.kind === 'core' &&
      names.has(member.node.name)
        ? [member.node]
        : [],
  )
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
    proxies: (config as { proxies?: unknown }).proxies,
  }
  const exit = localStorage.getItem('proxy-chain-exit-node')
  const group = localStorage.getItem('proxy-chain-group')
  const selected =
    runtime.mode === 'global'
      ? view.global
      : view.groups.find((entry) => entry.name === group)
  if (
    group &&
    exit &&
    selected?.name === group &&
    selected.now === exit &&
    (runtime.mode === 'rule' || runtime.mode === 'global')
  ) {
    const data = load(await getRuntimeProxyChainConfig(exit)) as {
      proxies: { name: string }[]
    }
    const plan = {
      name: '',
      mode: runtime.mode,
      group,
      nodes: data.proxies.map((p) => p.name),
    } satisfies ChainPlan
    if (planIsActive(plan, runtime)) runtime.active = plan
  }
  return runtime
}
