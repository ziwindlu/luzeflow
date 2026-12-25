import { useLockFn } from 'ahooks'
import { useState } from 'react'

import { errorDetail } from '@/services/notice-service'
import { useQuery } from '@/services/query-client'

import { readGateway, readSystemTailscale } from './api'

export function messageText(error: unknown) {
  return (errorDetail(error).trim() || '请求失败，请重试。')
    .replace(/\bhttps?:\/\/[^\s<>"'`]+/gi, '〈地址已隐藏〉')
    .slice(0, 500)
}

export function useNetworkStatus<T>(
  key: string,
  read: () => Promise<T>,
  enabled = true,
) {
  const { data, error, isValidating, mutate } = useQuery<T>({
    queryKey: key,
    queryFn: read,
    enabled,
    refetchInterval: 5000,
    revalidateOnMount: true,
    refetchOnWindowFocus: true,
  })
  const [busy, setBusy] = useState(false)
  const [failure, setFailure] = useState<string | null>(null)
  const apply = useLockFn(
    async (write: () => Promise<T>, confirm: (result: T) => string | null) => {
      setBusy(true)
      setFailure(null)
      try {
        // SWR discards older reads that overlap this mutation.
        const result = await mutate(write(), { revalidate: false })
        const problem =
          result === undefined ? '未收到状态回读。' : confirm(result)
        if (problem) throw new Error(problem)
        return true
      } catch (cause) {
        setFailure(messageText(cause))
        await mutate()
        return false
      } finally {
        setBusy(false)
      }
    },
  )
  return {
    data,
    busy,
    failure,
    readError: error == null ? null : messageText(error),
    refreshing: isValidating,
    refresh: () => mutate(),
    apply,
  }
}

export function useGateway() {
  return useNetworkStatus('luzeflow_gateway', readGateway)
}

export function useSystemTailscale(enabled: boolean) {
  return useNetworkStatus(
    'luzeflow_gateway_tailscale_status',
    readSystemTailscale,
    enabled,
  )
}
