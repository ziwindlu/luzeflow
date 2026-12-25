import { invoke } from '@tauri-apps/api/core'

import type { GatewaySettings, GatewayStatus, TailscaleStatus } from './model'

export const readSystemTailscale = () =>
  invoke<TailscaleStatus>('luzeflow_gateway_tailscale_status')

export const setExit = (ip: string | null) =>
  invoke<TailscaleStatus>('luzeflow_tailscale_set_exit', { ip })

export const gateway = (settings: GatewaySettings | null) =>
  invoke<GatewayStatus>('luzeflow_gateway', { settings })

export const readGateway = () => gateway(null)
