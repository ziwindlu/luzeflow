import {
  Alert,
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogContentText,
  DialogTitle,
  LinearProgress,
  Stack,
  Tab,
  Table,
  TableBody,
  TableCell,
  TableContainer,
  TableHead,
  TableRow,
  Tabs,
  TextField,
  Typography,
} from '@mui/material'
import { invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useRef, useState } from 'react'

import { BasePage } from '@/components/base/base-page'

type Family = 'IPv4' | 'IPv6'

interface SystemRoute {
  family: Family
  destination: string
  gateway: string
  flags: string
  interface: string
  expires: string | null
  managedCidr: string | null
}

type Edit =
  | { action: 'add' }
  | { action: 'delete'; destination: string; gateway: string; device: string }

const octet = '(25[0-5]|2[0-4][0-9]|1[0-9]{2}|[1-9]?[0-9])'
const ipv4 = `${octet}(\\.${octet}){3}`
const cidr = `${ipv4}/([1-9]|[12][0-9]|3[0-2])`

export default function LuzeflowRoutesPage() {
  const [routes, setRoutes] = useState<SystemRoute[] | null>(null)
  const [family, setFamily] = useState<Family>('IPv4')
  const [edit, setEdit] = useState<Edit | null>(null)
  const [destination, setDestination] = useState('')
  const [gateway, setGateway] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')
  const active = useRef(false)

  const refresh = useCallback(async () => {
    if (active.current) return
    active.current = true
    setBusy(true)
    setError('')
    setNotice('')
    try {
      setRoutes(await invoke<SystemRoute[]>('luzeflow_list_routes'))
    } catch (cause) {
      setRoutes(null)
      setError(String(cause))
    } finally {
      active.current = false
      setBusy(false)
    }
  }, [])

  useEffect(() => {
    void refresh()
  }, [refresh])

  async function apply() {
    if (!edit || active.current) return
    const adding = edit.action === 'add'
    const target = adding
      ? { destination, gateway }
      : {
          destination: edit.destination,
          gateway: edit.gateway,
        }
    active.current = true
    setBusy(true)
    setEdit(null)
    setError('')
    setNotice('')
    try {
      const command = adding
        ? 'luzeflow_add_ipv4_route'
        : 'luzeflow_delete_ipv4_route'
      setRoutes(await invoke<SystemRoute[]>(command, target))
      setFamily('IPv4')
      setNotice(
        `内核已确认${adding ? '新增' : '删除'} ${target.destination} → ${target.gateway}`,
      )
      if (adding) {
        setDestination('')
        setGateway('')
      }
    } catch (cause) {
      let detail = String(cause)
      try {
        setRoutes(await invoke<SystemRoute[]>('luzeflow_list_routes'))
      } catch (readError) {
        setRoutes(null)
        detail += `。刷新失败：${String(readError)}`
      }
      setError(detail)
    } finally {
      active.current = false
      setBusy(false)
    }
  }

  const rows = routes?.filter((row) => row.family === family) ?? []
  return (
    <BasePage
      title="系统路由表"
      contentStyle={{
        height: '100%',
        display: 'flex',
        flexDirection: 'column',
      }}
      header={
        <Stack direction="row" spacing={1}>
          <Button size="small" disabled={busy} onClick={() => void refresh()}>
            刷新
          </Button>
          <Button
            size="small"
            variant="contained"
            disabled={busy || !routes}
            onClick={() => setEdit({ action: 'add' })}
          >
            新增 IPv4 路由
          </Button>
        </Stack>
      }
    >
      {error && <Alert severity="error">{error}</Alert>}
      {notice && <Alert severity="success">{notice}</Alert>}
      {busy && <LinearProgress aria-label="正在读取或更新系统路由" />}
      <Tabs
        value={family}
        aria-label="路由地址族"
        onChange={(_, value: Family) => setFamily(value)}
      >
        {(['IPv4', 'IPv6'] as const).map((item) => (
          <Tab key={item} value={item} label={item} />
        ))}
      </Tabs>
      <TableContainer sx={{ flex: 1, minHeight: 0 }}>
        <Table stickyHeader size="small" aria-label={`${family} 内核路由`}>
          <TableHead>
            <TableRow>
              {[
                '目标',
                '网关',
                '标志',
                '接口',
                '有效期',
                ...(family === 'IPv4' ? ['操作'] : []),
              ].map((label) => (
                <TableCell key={label}>{label}</TableCell>
              ))}
            </TableRow>
          </TableHead>
          <TableBody>
            {rows.map((row) => {
              const managed = row.managedCidr
              return (
                <TableRow
                  key={[
                    row.family,
                    row.destination,
                    row.gateway,
                    row.interface,
                    row.flags,
                  ].join('|')}
                >
                  <TableCell>{managed ?? row.destination}</TableCell>
                  <TableCell>{row.gateway}</TableCell>
                  <TableCell>{row.flags}</TableCell>
                  <TableCell>{row.interface}</TableCell>
                  <TableCell>{row.expires ?? '—'}</TableCell>
                  {family === 'IPv4' && (
                    <TableCell>
                      {managed && (
                        <Button
                          size="small"
                          color="error"
                          disabled={busy}
                          aria-label={`删除 ${managed} 经 ${row.gateway} 的静态路由`}
                          onClick={() =>
                            setEdit({
                              action: 'delete',
                              destination: managed,
                              gateway: row.gateway,
                              device: row.interface,
                            })
                          }
                        >
                          删除
                        </Button>
                      )}
                    </TableCell>
                  )}
                </TableRow>
              )
            })}
          </TableBody>
        </Table>
        {routes && rows.length === 0 && (
          <Typography sx={{ p: 2 }} color="text.secondary">
            当前没有 {family} 路由
          </Typography>
        )}
      </TableContainer>
      <Dialog
        open={edit !== null}
        onClose={() => setEdit(null)}
        fullWidth
        maxWidth="xs"
        aria-labelledby="static-route-title"
      >
        <Box
          component="form"
          onSubmit={(event) => {
            event.preventDefault()
            void apply()
          }}
        >
          <DialogTitle id="static-route-title">
            {edit?.action === 'delete'
              ? '删除 IPv4 静态路由'
              : '新增 IPv4 静态路由'}
          </DialogTitle>
          <DialogContent>
            {edit?.action === 'delete' ? (
              <DialogContentText>
                目标 {edit.destination}，网关 {edit.gateway}，接口 {edit.device}
                。确认后将请求 macOS 管理员授权。
              </DialogContentText>
            ) : (
              <Stack spacing={2} sx={{ pt: 1 }}>
                <TextField
                  required
                  label="目标 IPv4 CIDR"
                  placeholder="192.0.2.0/24"
                  value={destination}
                  onChange={(event) => setDestination(event.target.value)}
                  slotProps={{
                    htmlInput: {
                      pattern: cidr,
                      maxLength: 18,
                      title: '输入 IPv4 网络地址和 1 至 32 的前缀长度',
                    },
                  }}
                />
                <TextField
                  required
                  label="IPv4 网关"
                  placeholder="192.168.1.1"
                  value={gateway}
                  onChange={(event) => setGateway(event.target.value)}
                  slotProps={{
                    htmlInput: {
                      pattern: ipv4,
                      maxLength: 15,
                      title: '输入点分十进制 IPv4 地址',
                    },
                  }}
                />
                <DialogContentText>
                  确认后将请求 macOS
                  管理员授权。此页仅可删除在此添加的静态路由。
                </DialogContentText>
              </Stack>
            )}
          </DialogContent>
          <DialogActions>
            <Button onClick={() => setEdit(null)}>取消</Button>
            <Button
              type="submit"
              variant="contained"
              color={edit?.action === 'delete' ? 'error' : 'primary'}
            >
              {edit?.action === 'delete' ? '授权删除' : '授权新增'}
            </Button>
          </DialogActions>
        </Box>
      </Dialog>
    </BasePage>
  )
}
