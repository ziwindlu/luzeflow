import {
  Alert,
  Checkbox,
  FormControlLabel,
  Stack,
  TextField,
  Typography,
} from '@mui/material'
import { defaultLan, subnet, type GatewayDraft, type GatewayLan } from './model'

export function LanFields({
  form,
  edit,
  locked,
  problem,
}: {
  form: GatewayDraft
  edit: (patch: Partial<GatewayDraft>) => void
  locked: boolean
  problem: string | null
}) {
  const { lan } = form
  const patch = (change: Partial<GatewayLan>) =>
    edit({ lan: { ...defaultLan, ...lan, ...change } })
  return (
    <>
      {form.mode !== 'bridge' && (
        <FormControlLabel
          label="网关 v2 · 自定义网段、分流与常驻"
          control={
            <Checkbox
              checked={Boolean(lan)}
              disabled={locked}
              onChange={(_, on) =>
                edit({ lan: on ? defaultLan : undefined, subnet })
              }
            />
          }
        />
      )}
      {lan && (
        <>
          <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
            <TextField
              fullWidth
              size="small"
              label="私有 IPv4 网段"
              value={form.subnet}
              disabled={locked}
              onChange={(e) => edit({ subnet: e.target.value })}
              helperText="/24 网段的 .1 为网关"
            />
            <TextField
              fullWidth
              size="small"
              label="DHCP 搜索域（可选）"
              value={lan.searchDomain}
              disabled={locked}
              onChange={(e) => patch({ searchDomain: e.target.value.trim() })}
              helperText="例如 example.ts.net"
            />
          </Stack>
          <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
            {(
              [
                ['poolStart', '起始尾号'],
                ['poolEnd', '结束尾号'],
                ['leaseHours', '租期（小时）'],
              ] as const
            ).map(([field, label]) => (
              <TextField
                fullWidth
                size="small"
                key={field}
                label={label}
                type="number"
                value={lan[field] || ''}
                disabled={locked}
                onChange={(e) => patch({ [field]: Number(e.target.value) })}
              />
            ))}
          </Stack>
          <Typography variant="body2">本机分流服务 · 127.0.0.1</Typography>
          <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
            {(
              [
                ['tailnetPort', '尾网 SOCKS5', '100.64.0.0/10'],
                ['publicPort', '公网 SOCKS5', '含 Fake-IP'],
                ['dnsPort', '本机 DNS', '下发网关地址'],
              ] as const
            ).map(([field, label, hint]) => (
              <TextField
                fullWidth
                size="small"
                key={field}
                label={label}
                helperText={hint}
                type="number"
                value={lan[field] ?? ''}
                disabled={locked}
                onChange={(e) =>
                  patch({
                    [field]:
                      e.target.value === '' ? null : Number(e.target.value),
                  })
                }
              />
            ))}
          </Stack>
          <Typography variant="body2" color="text.secondary">
            留空沿用系统转发。尾网填写 userspace Tailscale 的 SOCKS5
            端口，或使用已配置尾网规则的 Clash
            混合端口。内网地址沿用系统路由。使用 Fake-IP 时，请让 DNS
            和公网代理指向同一内核。
          </Typography>
          <FormControlLabel
            label="常驻网关 · 退出桌面后继续运行，开机自动恢复"
            control={
              <Checkbox
                disabled={locked}
                checked={lan.alwaysOn}
                onChange={(_, alwaysOn) => patch({ alwaysOn })}
              />
            }
          />
          {lan.alwaysOn && (
            <Alert severity="info">
              网关助手独立运行。分流所用的本机代理和 DNS 服务也需要持续运行。
            </Alert>
          )}
          {problem && <Alert severity="warning">{problem}</Alert>}
        </>
      )}
    </>
  )
}
