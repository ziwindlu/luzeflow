import {
  Alert,
  Button,
  Checkbox,
  FormControlLabel,
  Stack,
  TextField,
  Typography,
} from '@mui/material'
import { invoke } from '@tauri-apps/api/core'
import { useState } from 'react'
import { Link } from 'react-router'
import { NetworkPage, NetworkPanel } from './network-page'
import { useNetworkStatus } from './use-network-status'

interface Endpoint {
  service: string
  port: number
  https: boolean
  backend: number | null
}
interface Published {
  node: string
  exit: boolean
  exitApproved: boolean
  routes: string[]
  services: Endpoint[]
}
type Change =
  | { kind: 'routes'; exit: boolean; routes: string[] }
  | { kind: 'serve'; endpoint: Endpoint; enabled: boolean }
function publishing(
  change: Change | null = null,
  expected: Published | null = null,
) {
  return invoke<Published>('luzeflow_tailscale_publishing', {
    change,
    expected,
  })
}
const read = () => publishing()
const validPort = (s: string) =>
  /^[1-9][0-9]{0,4}$/.test(s) && Number(s) <= 65535

export default function PublishingPage() {
  const query = useNetworkStatus('luzeflow_tailscale_publishing', read)
  const { data, busy, readError } = query
  const [draft, setDraft] = useState<{
    base: Published
    exit: boolean
    routes: string
  } | null>(null)
  const [service, setService] = useState('')
  const [port, setPort] = useState('443')
  const [backend, setBackend] = useState('')
  const [https, setHttps] = useState(true)
  const locked = busy || Boolean(readError)
  const form =
    draft ??
    (data
      ? { base: data, exit: data.exit, routes: data.routes.join(', ') }
      : null)
  async function submit(change: Change, expected: Published) {
    const ok = await query.apply(
      () => publishing(change, expected),
      () => null,
    )
    if (ok && change.kind === 'routes') setDraft(null)
    if (ok && change.kind === 'serve' && change.enabled) setBackend('')
  }
  return (
    <NetworkPage
      title="发布本机 Tailscale 服务"
      refreshing={query.refreshing}
      busy={busy}
      refresh={() => void query.refresh()}
      readError={readError}
      failure={query.failure}
    >
      <Button component={Link} to="/gateway" sx={{ alignSelf: 'flex-start' }}>
        返回个人网关
      </Button>
      {data && form && (
        <>
          <NetworkPanel title="出口与子网路由">
            <Typography variant="body2">
              通过本机 Tailscale CLI
              管理已连接的节点。发布后可能需要在尾网管理后台审批。
            </Typography>
            <Alert severity="info">
              {data.exit
                ? data.exitApproved
                  ? '本机已可用作出口。'
                  : '已申请发布出口，等待可用状态。'
                : '本机未发布出口。'}{' '}
              当前发布的子网为 {data.routes.join('、') || '空'}。
            </Alert>
            <FormControlLabel
              label="将本机发布为 Exit Node"
              control={
                <Checkbox
                  disabled={locked}
                  checked={form.exit}
                  onChange={(_, exit) => setDraft({ ...form, exit })}
                />
              }
            />
            <TextField
              size="small"
              label="发布的全部子网"
              placeholder="10.2.0.0/16"
              helperText="多个 CIDR 用逗号分隔，清空后应用会撤销子网发布。"
              value={form.routes}
              disabled={locked}
              onChange={(e) => setDraft({ ...form, routes: e.target.value })}
            />
            <Stack direction="row" spacing={1}>
              <Button
                variant="contained"
                disabled={!draft || locked}
                onClick={() =>
                  submit(
                    {
                      kind: 'routes',
                      exit: form.exit,
                      routes: form.routes.split(/[,，\s]+/).filter(Boolean),
                    },
                    form.base,
                  )
                }
              >
                应用发布设置
              </Button>
              {draft && (
                <Button disabled={busy} onClick={() => setDraft(null)}>
                  放弃草稿
                </Button>
              )}
            </Stack>
          </NetworkPanel>
          <NetworkPanel title="Tailscale Serve">
            {data.services.map((item) => (
              <Stack
                key={item.service + ':' + item.port}
                direction="row"
                sx={{ alignItems: 'center' }}
                spacing={1}
              >
                <Typography variant="body2" sx={{ flex: 1 }}>
                  {item.service || '本机'} ·{' '}
                  {item.backend ? (item.https ? 'HTTPS' : 'HTTP') : '已有服务'}{' '}
                  {item.port} {item.backend && '→ 127.0.0.1:' + item.backend}
                </Typography>
                {item.backend && (
                  <Button
                    color="error"
                    disabled={locked || Boolean(draft)}
                    onClick={() =>
                      submit(
                        { kind: 'serve', endpoint: item, enabled: false },
                        data,
                      )
                    }
                  >
                    停止发布
                  </Button>
                )}
              </Stack>
            ))}
            <TextField
              size="small"
              label="尾网服务名（可选）"
              value={service}
              placeholder="svc:msg"
              helperText="留空使用本机节点名。填写服务名时需已在尾网定义该服务。"
              disabled={locked}
              onChange={(e) => setService(e.target.value.trim())}
            />
            <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1}>
              <TextField
                size="small"
                label="本机 HTTP 端口"
                value={backend}
                placeholder="11451"
                disabled={locked}
                onChange={(e) => setBackend(e.target.value)}
              />
              <TextField
                size="small"
                label="尾网端口"
                value={port}
                disabled={locked}
                onChange={(e) => setPort(e.target.value)}
              />
              <FormControlLabel
                label="HTTPS"
                control={
                  <Checkbox
                    checked={https}
                    disabled={locked}
                    onChange={(_, on) => {
                      setHttps(on)
                      setPort(on ? '443' : '80')
                    }}
                  />
                }
              />
            </Stack>
            <Button
              sx={{ alignSelf: 'flex-start' }}
              variant="outlined"
              disabled={
                locked ||
                Boolean(draft) ||
                !validPort(backend) ||
                !validPort(port)
              }
              onClick={() =>
                submit(
                  {
                    kind: 'serve',
                    enabled: true,
                    endpoint: {
                      service,
                      port: Number(port),
                      https,
                      backend: Number(backend),
                    },
                  },
                  data,
                )
              }
            >
              发布到尾网
            </Button>
          </NetworkPanel>
        </>
      )}
    </NetworkPage>
  )
}
