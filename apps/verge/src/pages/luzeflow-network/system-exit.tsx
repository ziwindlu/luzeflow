import {
  Alert,
  Button,
  Chip,
  MenuItem,
  TextField,
  Typography,
} from '@mui/material'
import { useState } from 'react'
import { Link } from 'react-router'

import { setExit } from './api'
import { confirmExit, currentNode } from './model'
import { NetworkDetails, NetworkPage, NetworkPanel } from './network-page'
import { messageText, useSystemTailscale } from './use-network-status'

const stateLabels = {
  missing: '未安装',
  unavailable: '不可用',
  disconnected: '未连接',
  connected: '已连接',
}

export default function SystemExitPage() {
  const query = useSystemTailscale(true)
  const { data, busy, readError } = query
  const [draft, setDraft] = useState<string | null>(null)
  const connected = data?.state === 'connected'
  const current = data?.currentExit ?? ''
  const node = currentNode(data)
  const selected = draft ?? current
  const candidate = data?.exits.find((item) => item.ip === selected)
  const available = connected && !readError && !busy
  const canApply =
    available && selected !== current && (!selected || candidate?.online)

  async function apply() {
    if (!canApply) return
    const ip = selected || null
    if (
      await query.apply(
        () => setExit(ip),
        (result) => confirmExit(result, ip),
      )
    ) {
      setDraft(null)
    }
  }

  return (
    <NetworkPage
      title="系统 Tailscale 出口"
      refreshing={query.refreshing}
      refresh={query.refresh}
      busy={busy}
      failure={query.failure}
      readError={readError}
    >
      <Button
        component={Link}
        to="/gateway"
        size="small"
        sx={{ alignSelf: 'flex-start' }}
      >
        返回个人网关
      </Button>
      <NetworkPanel
        title="本机连接"
        badge={
          <Chip
            size="small"
            color={connected ? 'success' : 'default'}
            label={data ? stateLabels[data.state] : '等待读取'}
          />
        }
      >
        {data?.message && (
          <Alert severity="warning">{messageText(data.message)}</Alert>
        )}
        <NetworkDetails
          rows={[
            ['Tailscale IP', data?.ips.join(' · ') || '—'],
            [
              '当前系统出口',
              node
                ? `${node.name} · ${node.ip}${node.online ? '' : ' · 离线'}`
                : current || (connected ? '未使用出口节点' : '—'),
            ],
          ]}
        />
      </NetworkPanel>
      <NetworkPanel title="系统出口节点">
        <Typography variant="body2" color="text.secondary">
          应用后，此 Mac 的系统流量将使用所选出口。
        </Typography>
        <TextField
          select
          size="small"
          id="luzeflow-tailscale-exit"
          label="出口节点"
          value={selected}
          disabled={!available}
          slotProps={{
            select: { displayEmpty: true },
            inputLabel: { shrink: true },
          }}
          onChange={(event) => setDraft(event.target.value)}
          helperText={
            connected && !data?.exits.some((exit) => exit.online)
              ? '当前没有在线的出口节点。'
              : undefined
          }
        >
          <MenuItem value="">不使用出口节点</MenuItem>
          {selected && !candidate && (
            <MenuItem value={selected} disabled>
              {selected} · 不可用
            </MenuItem>
          )}
          {data?.exits.map((exit) => (
            <MenuItem key={exit.ip} value={exit.ip} disabled={!exit.online}>
              {exit.name} · {exit.ip}
              {exit.online ? '' : ' · 离线'}
            </MenuItem>
          ))}
        </TextField>
        <Button
          variant="contained"
          disabled={!canApply}
          onClick={apply}
          sx={{ alignSelf: 'flex-start' }}
        >
          {busy ? '正在应用…' : '应用到此 Mac'}
        </Button>
      </NetworkPanel>
    </NetworkPage>
  )
}
