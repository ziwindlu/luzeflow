import {
  Alert,
  Button,
  Chip,
  MenuItem,
  Stack,
  TextField,
  Typography,
} from '@mui/material'
import { Link, useSearchParams } from 'react-router'
import useSWR from 'swr'

import { gateway } from './luzeflow-network/api'
import { LanFields } from './luzeflow-network/lan-fields'
import PublishingPage from './luzeflow-network/publishing'
import {
  confirmGateway,
  defaultLan,
  subnet,
  egressLabels,
  type GatewayDraft,
  type GatewaySettings,
  gatewayDraft,
  gatewayStart,
  gatewayStop,
} from './luzeflow-network/model'
import {
  NetworkDetails,
  NetworkPage,
  NetworkPanel,
} from './luzeflow-network/network-page'
import SystemExitPage from './luzeflow-network/system-exit'
import {
  messageText,
  useGateway,
  useSystemTailscale,
} from './luzeflow-network/use-network-status'

export default function LuzeflowGatewayPage() {
  const [search] = useSearchParams()
  if (search.get('view') === 'publishing') return <PublishingPage />
  return search.get('view') === 'system-tailscale' ? (
    <SystemExitPage />
  ) : (
    <GatewaySettingsPage />
  )
}

function GatewaySettingsPage() {
  const query = useGateway()
  const { data, readError, busy } = query
  const { data: draft, mutate: setDraft } = useSWR<GatewayDraft | null>(
    'luzeflow_gateway_draft',
    null,
  )
  const form = draft ?? gatewayDraft(data)
  const needsStop = data && (data.enabled || data.recoveryRequired)
  const usesTailscale = (needsStop ? data.egress : form.egress) === 'tailscale'
  const tailscale = useSystemTailscale(usesTailscale)
  const {
    candidates,
    eligible,
    validDns,
    validVlan,
    exit,
    settings,
    lanError,
  } = gatewayStart(form, data, tailscale.readError ? undefined : tailscale.data)
  const vlan = form.mode === 'vlan'
  const locked = busy || Boolean(readError)
  const missingInterface = Boolean(form.interfaceName) && !eligible
  const exitStatus = usesTailscale && (
    <Alert
      severity={exit?.online ? 'info' : 'warning'}
      action={
        <Button
          component={Link}
          to="/gateway?view=system-tailscale"
          size="small"
          color="inherit"
        >
          管理系统出口
        </Button>
      }
    >
      {tailscale.readError ||
        (exit?.online
          ? `网关将沿用系统 Tailscale 客户端的出口 ${exit.name} · ${exit.ip}`
          : '请在本机的 Tailscale 客户端中选择在线出口，或改用系统出口。')}
    </Alert>
  )

  function edit(patch: Partial<GatewayDraft>) {
    void setDraft({ ...form, ...patch }, false)
  }

  async function apply(request: GatewaySettings) {
    if (locked) return
    if (
      await query.apply(
        () => gateway(request),
        (result) => confirmGateway(result, request),
      )
    ) {
      await setDraft(null, false)
    }
  }

  function refresh() {
    void query.refresh()
    if (usesTailscale) void tailscale.refresh()
  }

  return (
    <NetworkPage
      title="个人网关"
      refreshing={query.refreshing || (usesTailscale && tailscale.refreshing)}
      refresh={refresh}
      busy={busy}
      readError={readError}
      failure={query.failure}
    >
      <Stack direction="row" spacing={1} sx={{ flexWrap: 'wrap' }}>
        <Button component={Link} to="/gateway?view=publishing">
          发布本机出口、子网与 Serve
        </Button>
        <Button component={Link} to="/gateway?view=system-tailscale">
          选择上游出口
        </Button>
      </Stack>
      <NetworkPanel
        title="网关状态"
        badge={
          <Chip
            size="small"
            label={
              !data
                ? '等待读取'
                : data.recoveryRequired
                  ? data.lan?.alwaysOn
                    ? '等待重试'
                    : '待回收'
                  : data.enabled
                    ? '已启用'
                    : '已关闭'
            }
            color={
              data?.recoveryRequired
                ? 'warning'
                : data?.enabled
                  ? 'success'
                  : 'default'
            }
          />
        }
      >
        {data && (
          <>
            <NetworkDetails
              rows={[
                ['网关助手', data.helperReady ? '已就绪' : '未就绪'],
                [
                  '配置入口',
                  (data.interfaceName || '—') +
                    (data.vlanId === null ? '' : ` · VLAN ${data.vlanId}`),
                ],
                ['实际入口', data.activeInterface ?? '—'],
                ['配置出口', egressLabels[data.egress]],
                ['实际出口接口', data.egressInterface ?? '—'],
                ['客户端网段', data.subnet],
                ['客户端 DNS', data.dnsServer],
              ]}
            />
            {data.lan && needsStop && (
              <NetworkDetails
                rows={[
                  [
                    'DHCP 地址池',
                    '.' +
                      data.lan.poolStart +
                      ' – .' +
                      data.lan.poolEnd +
                      ' · ' +
                      data.lan.leaseHours +
                      ' 小时',
                  ],
                  ['搜索域', data.lan.searchDomain || '—'],
                  ['尾网 SOCKS5', String(data.lan.tailnetPort ?? '—')],
                  ['公网 SOCKS5', String(data.lan.publicPort ?? '—')],
                  ['本机 DNS 端口', String(data.lan.dnsPort ?? '—')],
                  ['运行方式', data.lan.alwaysOn ? '常驻' : '随桌面会话'],
                ]}
              />
            )}
            {!data.helperReady && (
              <Alert severity="warning">
                请确认管理员已为当前版本安装并授权网关助手，再刷新状态。
              </Alert>
            )}
            {data.message && (
              <Alert severity="warning">{messageText(data.message)}</Alert>
            )}
            {needsStop && exitStatus}
            {needsStop && (
              <Button
                variant="outlined"
                disabled={locked}
                onClick={() => apply(gatewayStop(data))}
                sx={{ alignSelf: 'flex-start' }}
              >
                {busy
                  ? '正在回收…'
                  : data.recoveryRequired
                    ? data.lan?.alwaysOn
                      ? '停止常驻网关'
                      : '重试回收'
                    : '关闭网关'}
              </Button>
            )}
          </>
        )}
      </NetworkPanel>
      {data && !needsStop && (
        <NetworkPanel title="网关配置">
          <Typography variant="body2" color="text.secondary">
            {!form.lan &&
              '网关地址 192.168.55.1，DHCP 地址池 192.168.55.20–192.168.55.199。'}
            {form.mode === 'bridge'
              ? '请选择已有雷电网桥，确保该链路仅有一个 DHCP 服务。'
              : vlan
                ? '启用前，请在交换机上配置父口标签和下游端口 VLAN。'
                : '请将专用网口直连下游设备，或接入已隔离的交换机端口。'}
          </Typography>
          <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
            <TextField
              select
              fullWidth
              size="small"
              id="luzeflow-gateway-mode"
              label="接入方式"
              value={form.mode}
              disabled={locked}
              onChange={(event) => {
                const mode = event.target.value as GatewayDraft['mode']
                if (mode === 'bridge')
                  edit({
                    mode,
                    interfaceName: 'bridge0',
                    subnet: form.lan ? form.subnet : '192.168.2.0/24',
                    lan: form.lan ?? defaultLan,
                  })
                else
                  edit({
                    mode,
                    interfaceName: '',
                    subnet: form.lan ? form.subnet : subnet,
                  })
              }}
            >
              <MenuItem value="direct">已有专用网卡</MenuItem>
              <MenuItem value="bridge">已有雷电网桥</MenuItem>
              <MenuItem value="vlan">创建 VLAN</MenuItem>
            </TextField>
            <TextField
              select
              fullWidth
              size="small"
              id="luzeflow-gateway-interface"
              label={
                vlan
                  ? 'VLAN 父网卡'
                  : form.mode === 'bridge'
                    ? '雷电网桥'
                    : '专用网卡'
              }
              value={form.interfaceName}
              disabled={locked || !candidates.length}
              error={missingInterface}
              helperText={
                missingInterface
                  ? '原网卡已不可用，请重新选择。'
                  : !candidates.length
                    ? '未发现符合条件的网卡。'
                    : undefined
              }
              slotProps={{
                select: { displayEmpty: true },
                inputLabel: { shrink: true },
              }}
              onChange={(event) => edit({ interfaceName: event.target.value })}
            >
              <MenuItem value="" disabled>
                请选择网卡
              </MenuItem>
              {missingInterface && (
                <MenuItem value={form.interfaceName} disabled>
                  {form.interfaceName}
                </MenuItem>
              )}
              {candidates.map((item) => (
                <MenuItem key={item.name} value={item.name}>
                  {item.label && item.label !== item.name
                    ? `${item.label} · ${item.name}`
                    : item.name}
                </MenuItem>
              ))}
            </TextField>
          </Stack>
          {vlan && (
            <TextField
              size="small"
              id="luzeflow-gateway-vlan"
              label="VLAN ID"
              value={form.vlan}
              disabled={locked}
              error={Boolean(form.vlan) && !validVlan}
              helperText={!validVlan ? '请输入 1 至 4094 的整数。' : undefined}
              slotProps={{ htmlInput: { inputMode: 'numeric' } }}
              onChange={(event) => edit({ vlan: event.target.value })}
            />
          )}
          <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
            <TextField
              select
              fullWidth
              size="small"
              id="luzeflow-gateway-egress"
              label="网关出口"
              value={form.egress}
              disabled={locked}
              onChange={(event) =>
                edit({
                  egress:
                    event.target.value === 'tailscale'
                      ? 'tailscale'
                      : 'internet',
                })
              }
            >
              <MenuItem value="internet">{egressLabels.internet}</MenuItem>
              <MenuItem value="tailscale">{egressLabels.tailscale}</MenuItem>
            </TextField>
            <TextField
              fullWidth
              size="small"
              id="luzeflow-gateway-dns"
              label="客户端 DNS（IPv4）"
              value={
                form.lan?.dnsPort
                  ? form.subnet.trim().slice(0, -4) + '1'
                  : form.dns
              }
              disabled={locked || Boolean(form.lan?.dnsPort)}
              error={!validDns}
              helperText={
                !validDns ? '请输入可经网关访问的 IPv4 DNS 地址。' : undefined
              }
              onChange={(event) => edit({ dns: event.target.value })}
            />
          </Stack>
          <LanFields
            form={form}
            edit={edit}
            locked={locked}
            problem={lanError}
          />
          {exitStatus}
          <Stack direction="row" spacing={1}>
            <Button
              variant="contained"
              disabled={locked || !settings}
              onClick={() => settings && apply(settings)}
            >
              {busy ? '正在启用…' : '启用网关'}
            </Button>
            {draft && (
              <Button disabled={busy} onClick={() => setDraft(null, false)}>
                放弃草稿
              </Button>
            )}
          </Stack>
        </NetworkPanel>
      )}
    </NetworkPage>
  )
}
