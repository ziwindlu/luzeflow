import {
  Alert,
  Autocomplete,
  Box,
  Button,
  Chip,
  MenuItem,
  Stack,
  TextField,
  Typography,
} from '@mui/material'
import { useMemo, useState } from 'react'

import { BaseLoading, BasePage } from '@/components/base'
import { ProxyChain } from '@/components/proxy/proxy-chain'
import {
  chainCandidates,
  planIsActive,
  readChainPlans,
  readChainRuntime,
  writeChainPlan,
  type ChainPlan,
} from '@/components/proxy/proxy-chain-plans'
import { useProfiles } from '@/hooks/use-profiles'
import { setProxyChain } from '@/services/cmds'
import { mutate } from '@/services/mutate'
import { showNotice } from '@/services/notice-service'
import { useQuery } from '@/services/query-client'

function SubscriptionChains({ uid }: { uid: string }) {
  const library = useQuery({
    queryKey: ['luzeflowChainPlans', uid],
    queryFn: () => readChainPlans(uid),
    revalidateOnMount: true,
  })
  const status = useQuery({
    queryKey: ['luzeflowChainRuntime', uid],
    queryFn: () => readChainRuntime(uid),
    revalidateOnMount: true,
    refetchOnWindowFocus: true,
    refetchInterval: 10000,
  })
  const runtime = status.error ? null : status.data
  const plans = library.data ?? []
  const [draft, setDraft] = useState<ChainPlan | null>(null)
  const [nodeSearch, setNodeSearch] = useState('')
  const [busy, setBusy] = useState(false)
  const groups =
    runtime?.view.groups.filter(
      ({ type }) => type === 'Selector' || type === 'URLTest',
    ) ?? []
  const mode = runtime?.mode === 'global' ? 'global' : 'rule'
  const empty: ChainPlan = {
    name: '',
    mode,
    group: mode === 'global' ? 'GLOBAL' : (groups[0]?.name ?? ''),
    nodes: [],
  }
  const plan = draft ?? plans[0] ?? runtime?.active ?? empty
  const candidates = useMemo(
    () => (runtime ? chainCandidates(runtime, plan.mode, plan.group) : []),
    [runtime, plan.mode, plan.group],
  )
  const saved = runtime?.chains[plan.group]
  const changed =
    !saved ||
    saved.nodes.length !== plan.nodes.length ||
    saved.nodes.some((node, i) => node !== plan.nodes[i])
  const selected = plans.find(({ name }) => name === plan.name)
  const modified =
    selected &&
    (plan.mode !== selected.mode ||
      plan.group !== selected.group ||
      plan.nodes.length !== selected.nodes.length ||
      plan.nodes.some((name, i) => name !== selected.nodes[i]))
  const missing = plan.nodes.filter(
    (name) => !candidates.some((node) => node.name === name),
  )
  const active = runtime && planIsActive(plan, runtime)
  const statusText = status.isFetching
    ? '正在核对'
    : !runtime
      ? '运行状态未知'
      : active
        ? '已生效'
        : '未生效'

  const persist = async (next: ChainPlan | null) => {
    try {
      const name = plan.name.trim()
      const list = writeChainPlan(uid, name, next && { ...next, name })
      await library.mutate(list, { revalidate: false })
      setDraft(next ? list[0] : null)
    } catch (error) {
      showNotice.error(error)
    }
  }

  return (
    <Stack spacing={2} sx={{ height: '100%' }}>
      <Stack
        direction="row"
        spacing={1}
        sx={{ alignItems: 'center', flexWrap: 'wrap', rowGap: 1 }}
      >
        <TextField
          select
          size="small"
          label="已保存的方案"
          sx={{ minWidth: 170 }}
          value={selected ? plan.name : ''}
          disabled={busy || library.isPending}
          slotProps={{
            select: { displayEmpty: true },
            inputLabel: { shrink: true },
          }}
          onChange={(e) =>
            setDraft(plans.find(({ name }) => name === e.target.value) ?? empty)
          }
        >
          <MenuItem value="">新方案</MenuItem>
          {plans.map(({ name }) => (
            <MenuItem key={name} value={name}>
              {name}
            </MenuItem>
          ))}
        </TextField>
        <TextField
          size="small"
          label="方案名称"
          value={plan.name}
          disabled={busy}
          onChange={(e) => setDraft({ ...plan, name: e.target.value })}
        />
        <Button
          disabled={
            busy ||
            library.isPending ||
            !plan.name.trim() ||
            !plan.group ||
            plan.nodes.length < 2
          }
          onClick={() => persist(plan)}
        >
          {selected ? '更新方案' : '保存方案'}
        </Button>
        {selected && (
          <Button color="error" disabled={busy} onClick={() => persist(null)}>
            删除方案
          </Button>
        )}
        {modified && (
          <Button disabled={busy} onClick={() => setDraft(selected)}>
            恢复已保存方案
          </Button>
        )}
      </Stack>
      {library.error && <Alert severity="error">保存的方案读取失败</Alert>}
      <Stack
        direction="row"
        spacing={1}
        sx={{ alignItems: 'center', flexWrap: 'wrap', rowGap: 1 }}
      >
        <Chip
          role="status"
          color={active && !status.isFetching ? 'success' : 'default'}
          label={`方案状态 · ${statusText}`}
        />
        <Button
          size="small"
          disabled={busy || status.isFetching}
          onClick={() => void status.refetch().catch(showNotice.error)}
        >
          刷新状态
        </Button>
        {runtime?.active && (
          <Button
            size="small"
            disabled={busy}
            onClick={() => setDraft(runtime.active ?? null)}
          >
            载入运行链 · {runtime.active.nodes.join(' → ')}
          </Button>
        )}
      </Stack>
      {runtime && runtime.mode !== plan.mode && (
        <Alert severity="info">
          内核当前
          {runtime.mode === 'direct'
            ? '直连'
            : runtime.mode === 'global'
              ? '使用全局模式'
              : '使用规则模式'}
          。应用此方案需要先在代理组页面切换到
          {plan.mode === 'global' ? '全局' : '规则'}模式。
        </Alert>
      )}
      {runtime?.mode === plan.mode && missing.length > 0 && (
        <Alert severity="warning">
          当前配置或目标组中缺少节点：{missing.join('、')}
        </Alert>
      )}
      <Box
        sx={{
          display: 'grid',
          gridTemplateColumns: {
            xs: '1fr',
            md: 'minmax(220px, 1fr) minmax(300px, 1.4fr)',
          },
          gap: 2,
          minHeight: 240,
          flex: 1,
        }}
      >
        <Stack spacing={2}>
          <TextField
            select
            size="small"
            label="方案模式"
            disabled={busy}
            value={plan.mode}
            onChange={(e) => {
              const mode = e.target.value === 'global' ? 'global' : 'rule'
              setDraft({
                ...plan,
                mode,
                group: mode === 'global' ? 'GLOBAL' : (groups[0]?.name ?? ''),
              })
            }}
          >
            <MenuItem value="rule">规则</MenuItem>
            <MenuItem value="global">全局</MenuItem>
          </TextField>
          {plan.mode === 'rule' && (
            <TextField
              select
              size="small"
              label="目标代理组"
              disabled={busy}
              value={plan.group}
              onChange={(e) => setDraft({ ...plan, group: e.target.value })}
            >
              {plan.group &&
                !groups.some(({ name }) => name === plan.group) && (
                  <MenuItem disabled value={plan.group}>
                    {plan.group}
                  </MenuItem>
                )}
              {groups.map(({ name }) => (
                <MenuItem key={name} value={name}>
                  {name}
                </MenuItem>
              ))}
            </TextField>
          )}
          <Autocomplete
            value={null}
            inputValue={nodeSearch}
            onInputChange={(_, value, reason) =>
              setNodeSearch(reason === 'input' ? value : '')
            }
            size="small"
            options={candidates}
            getOptionLabel={(node) => node.name}
            getOptionDisabled={(node) => plan.nodes.includes(node.name)}
            disabled={busy || !candidates.length}
            onChange={(_, node) => {
              if (node) setDraft({ ...plan, nodes: [...plan.nodes, node.name] })
            }}
            renderInput={(params) => (
              <TextField
                {...params}
                label="添加节点"
                helperText="按入口、中转、出口的顺序添加，可拖动调整。"
              />
            )}
          />
        </Stack>
        <ProxyChain
          nodes={plan.nodes}
          candidates={new Map(candidates.map((node) => [node.name, node]))}
          onUpdateChain={(nodes) => setDraft({ ...plan, nodes })}
          pending={busy}
          saved={Boolean(saved)}
          changed={changed}
          unavailable={
            !runtime ||
            plan.mode !== runtime.mode ||
            !plan.group ||
            missing.length > 0
          }
          activeNodes={
            saved &&
            runtime &&
            planIsActive({ ...plan, nodes: saved.nodes }, runtime)
              ? saved.nodes
              : undefined
          }
          onExitChainMode={() => setDraft(null)}
          onApply={async (action) => {
            if (busy) return
            if (action === 'delete' && !saved) {
              setDraft({ ...plan, nodes: [] })
              return
            }
            setBusy(true)
            try {
              await mutate(
                async () => {
                  const live = await readChainRuntime(uid)
                  const available = new Set(
                    chainCandidates(live, plan.mode, plan.group).map(
                      (node) => node.name,
                    ),
                  )
                  if (
                    live.mode !== plan.mode ||
                    (typeof action === 'object' &&
                      action.connect.some((name) => !available.has(name)))
                  )
                    throw new Error('代理模式或可用节点已变更，请重新核对方案')
                  return setProxyChain(uid, [plan.group], action)
                },
                {
                  id: 'select-proxy-node:' + plan.group,
                  errorNotice: false,
                  onFulfilled: () => {
                    if (typeof action === 'object')
                      setDraft({ ...plan, nodes: action.connect })
                    if (action === 'delete') setDraft({ ...plan, nodes: [] })
                  },
                },
              )
              await status.refetch()
            } catch (error) {
              showNotice.error(error)
            } finally {
              setBusy(false)
            }
          }}
        />
      </Box>
    </Stack>
  )
}

export default function LuzeflowChainsPage() {
  const { current, isLoading, error, mutateProfiles } = useProfiles()
  return (
    <BasePage
      title="多级代理"
      header={
        current && (
          <Typography variant="body2" color="text.secondary">
            当前订阅 · {current.name || current.uid}
          </Typography>
        )
      }
    >
      {current?.uid ? (
        <SubscriptionChains key={current.uid} uid={current.uid} />
      ) : error ? (
        <Alert
          severity="error"
          action={<Button onClick={() => void mutateProfiles()}>重试</Button>}
        >
          无法读取当前订阅
        </Alert>
      ) : isLoading ? (
        <BaseLoading />
      ) : (
        <Alert severity="info">请先启用一个订阅，再管理它的代理链。</Alert>
      )}
    </BasePage>
  )
}
