import { arrayMove } from '@dnd-kit/helpers'
import {
  DragDropProvider,
  KeyboardSensor,
  PointerSensor,
  type DragEndEvent,
} from '@dnd-kit/react'
import { isSortable, useSortable } from '@dnd-kit/react/sortable'
import {
  ArrowDownward,
  Delete as DeleteIcon,
  DragIndicator,
  Link,
  LinkOff,
  WarningRounded,
} from '@mui/icons-material'
import {
  Alert,
  Box,
  Button,
  Chip,
  IconButton,
  Paper,
  Typography,
  keyframes,
  useTheme,
} from '@mui/material'
import * as yaml from 'js-yaml'
import {
  type Ref,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react'
import { useTranslation } from 'react-i18next'
import {
  closeAllConnections,
  selectNodeForGroup,
} from 'tauri-plugin-mihomo-api'

import { TooltipIcon } from '@/components/base'
import { useRuntimeConfig } from '@/hooks/use-clash'
import { useAppRefreshers, useProxiesData } from '@/providers/app-data-context'
import { recordSelectedNode } from '@/services/cmds'
import { showNotice } from '@/services/notice-service'

import {
  applyProxyChain,
  clearProxyChain,
  matchesRuntimeChain,
  rebindProxyChainItems,
  type ProxyChainItem,
} from './proxy-chain-model'
import { chainCandidates, type ChainRuntime } from './proxy-chain-plans'

const chainPointerSensor = PointerSensor.configure({
  activationConstraints: () => undefined,
})

type RuntimeConfigWithProxySequence = IConfigData & { proxies?: unknown }

interface ParsedChainConfig {
  proxies?: Array<{
    name: string
    type: string
    [key: string]: any
  }>
}

interface ProxyChainProps {
  proxyChain: ProxyChainItem[]
  onUpdateChain: (chain: ProxyChainItem[]) => void
  chainConfigData?: string | null
  onMarkUnsavedChanges?: () => void
  mode?: string
  selectedGroup?: string | null
  busy: boolean
  setBusy: (value: boolean) => void
  runtime?: ChainRuntime | null
  refreshStatus?: () => Promise<unknown>
  beforeChange?: (action: 'apply' | 'clear') => Promise<void>
}

interface ProxyChainItemProps {
  id: string
  proxy: ProxyChainItem
  index: number
  isFirst: boolean
  isLast: boolean
  onRemove: (id: string) => void
}

const arrowFadeIn = keyframes`
  from {
    opacity: 0;
    transform: translateY(4px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
`

const toChainItems = (
  parsedConfig: ParsedChainConfig | null | undefined,
): ProxyChainItem[] => {
  const timestamp = Date.now()

  return (
    parsedConfig?.proxies?.map((proxy, index) => ({
      id: `${proxy.name}_${timestamp}_${index}`,
      name: proxy.name,
      type: proxy.type,
      delay: undefined,
    })) || []
  )
}

interface ChainCardProps {
  proxy: ProxyChainItem
  index: number
  isFirst: boolean
  isLast: boolean
  isDragging?: boolean
  isDropping?: boolean
  handleRef?: Ref<HTMLElement> | null
  onRemove?: (id: string) => void
}

const ChainCard = ({
  proxy,
  index,
  isFirst,
  isLast,
  isDragging,
  isDropping,
  handleRef,
  onRemove,
}: ChainCardProps) => {
  const theme = useTheme()
  const { t } = useTranslation()

  const roleLabel = isFirst
    ? t('proxies.page.chain.entryNode')
    : isLast
      ? t('proxies.page.chain.exitNode')
      : undefined

  const roleColor = isFirst
    ? theme.palette.success.main
    : isLast
      ? theme.palette.warning.main
      : undefined

  return (
    <Box
      sx={{
        mb: 0,
        display: 'flex',
        alignItems: 'center',
        p: 1,
        backgroundColor: theme.palette.background.default,
        borderRadius: 1,
        border: roleColor
          ? `1.5px solid ${roleColor}`
          : `1px solid ${theme.palette.divider}`,
        opacity: proxy.recordId === undefined ? 0.55 : undefined,
        transition: 'box-shadow 0.2s, background-color 0.2s',
        boxShadow: isDropping
          ? `0 0 0 2px ${theme.palette.primary.main}66`
          : undefined,
      }}
    >
      <Box
        ref={handleRef}
        sx={{
          display: 'flex',
          alignItems: 'center',
          mr: 1,
          color: theme.palette.text.secondary,
          cursor: isDragging ? 'grabbing' : 'grab',
        }}
      >
        <DragIndicator />
      </Box>

      {roleLabel ? (
        <Chip
          label={roleLabel}
          size="small"
          sx={{
            mr: 1,
            fontWeight: 700,
            color: '#fff',
            backgroundColor: roleColor,
          }}
        />
      ) : (
        <Chip
          label={`${index + 1}`}
          size="small"
          color="primary"
          sx={{ mr: 1, minWidth: 32 }}
        />
      )}

      <Typography
        variant="body2"
        sx={{
          flex: 1,
          fontWeight: 500,
          overflow: 'hidden',
          textOverflow: 'ellipsis',
          whiteSpace: 'nowrap',
        }}
      >
        {proxy.name}
      </Typography>

      {proxy.type && (
        <Chip
          label={proxy.type}
          size="small"
          variant="outlined"
          sx={{ mr: 1 }}
        />
      )}

      {proxy.delay !== undefined && (
        <Chip
          label={
            proxy.delay > 0 ? `${proxy.delay}ms` : t('shared.labels.timeout')
          }
          size="small"
          color={
            proxy.delay > 0 && proxy.delay < 200
              ? 'success'
              : proxy.delay > 0 && proxy.delay < 800
                ? 'warning'
                : 'error'
          }
          sx={{ mr: 1, fontSize: '0.7rem', minWidth: 50 }}
        />
      )}

      {onRemove && (
        <IconButton
          size="small"
          onClick={() => onRemove(proxy.id)}
          sx={{
            color: theme.palette.error.main,
            '&:hover': {
              backgroundColor: theme.palette.error.light + '20',
            },
          }}
        >
          <DeleteIcon fontSize="small" />
        </IconButton>
      )}
    </Box>
  )
}

const SortableProxyChainItem = ({
  id,
  proxy,
  index,
  isFirst,
  isLast,
  onRemove,
}: ProxyChainItemProps) => {
  const theme = useTheme()
  const [element, setElement] = useState<Element | null>(null)
  const handleRef = useRef<HTMLElement | null>(null)
  const { isDragging, isDropping } = useSortable({
    id,
    index,
    element,
    handle: handleRef,
  })

  return (
    <Box
      ref={setElement}
      sx={{
        width: '100%',
        '&[data-dnd-dragging]': {
          height: 'auto',
          boxShadow: 'none !important',
          '.proxy-chain-arrow': {
            display: 'none',
          },
        },
        '& .proxy-chain-arrow': {
          animation: `${arrowFadeIn} 0.25s ease`,
        },
      }}
    >
      <ChainCard
        proxy={proxy}
        index={index}
        isFirst={isFirst}
        isLast={isLast}
        isDragging={isDragging}
        isDropping={isDropping}
        handleRef={handleRef}
        onRemove={onRemove}
      />
      {!isLast && (
        <Box
          className="proxy-chain-arrow"
          sx={{
            display: 'flex',
            justifyContent: 'center',
            py: 0.25,
          }}
        >
          <ArrowDownward
            sx={{
              fontSize: 20,
              color: theme.palette.primary.main,
              opacity: 0.7,
            }}
          />
        </Box>
      )}
    </Box>
  )
}

export const ProxyChain = ({
  proxyChain,
  onUpdateChain,
  chainConfigData,
  onMarkUnsavedChanges,
  mode,
  selectedGroup,
  busy,
  setBusy,
  runtime,
  refreshStatus,
  beforeChange,
}: ProxyChainProps) => {
  const theme = useTheme()
  const { t } = useTranslation()
  const chainWarning = t('proxies.page.chain.warning')
  const { proxyView: sharedView } = useProxiesData()
  const proxyView = runtime === undefined ? sharedView : runtime?.view
  const { refreshProxy } = useAppRefreshers()
  const { data: runtimeConfig, refetch: refreshRuntime } = useRuntimeConfig(
    runtime === undefined,
  )
  const runtimeProxies =
    runtime?.proxies ??
    (runtimeConfig as RuntimeConfigWithProxySequence | null)?.proxies
  const markUnsavedChanges = useCallback(() => {
    onMarkUnsavedChanges?.()
  }, [onMarkUnsavedChanges])

  const candidates = useMemo(() => {
    if (!proxyView || (mode !== 'rule' && mode !== 'global')) return []
    return chainCandidates(
      { view: proxyView, proxies: runtimeProxies },
      mode,
      selectedGroup ?? '',
    )
  }, [mode, proxyView, runtimeProxies, selectedGroup])

  const currentProxyChain = useMemo(
    () =>
      proxyView
        ? rebindProxyChainItems(proxyChain, candidates, proxyView)
        : proxyChain.map((item) => ({
            ...item,
            recordId: undefined,
            delay: undefined,
          })),
    [candidates, proxyChain, proxyView],
  )

  const group =
    mode === 'global'
      ? proxyView?.global
      : proxyView?.groups.find(({ name }) => name === selectedGroup)
  const exit = currentProxyChain.at(-1)?.name
  const savedExit = localStorage.getItem('proxy-chain-exit-node')
  const modeMatches = runtime === undefined || runtime?.mode === mode
  const isConnected = Boolean(
    modeMatches &&
      group &&
      group.now === exit &&
      (runtime ||
        (savedExit === exit &&
          localStorage.getItem('proxy-chain-group') === group.name)) &&
      matchesRuntimeChain(
        currentProxyChain.map(({ name }) => name),
        runtimeProxies,
      ),
  )

  // 监听链的变化，但排除从配置加载的情况
  const chainLengthRef = useRef(currentProxyChain.length)
  useEffect(() => {
    // 只有当链长度发生变化且不是初始加载时，才标记为未保存
    if (
      chainLengthRef.current !== currentProxyChain.length &&
      chainLengthRef.current !== 0
    ) {
      markUnsavedChanges()
    }
    chainLengthRef.current = currentProxyChain.length
  }, [currentProxyChain.length, markUnsavedChanges])

  const handleDragEnd = useCallback(
    (event: DragEndEvent) => {
      const { operation, canceled } = event
      const { source } = operation
      // A drop between cards can have no collision target after optimistic sorting.
      if (busy || canceled || !isSortable(source)) return

      const { index: newIndex, initialIndex: oldIndex } = source.sortable
      if (
        oldIndex < 0 ||
        newIndex < 0 ||
        oldIndex >= currentProxyChain.length ||
        newIndex >= currentProxyChain.length ||
        oldIndex === newIndex
      ) {
        return
      }

      onUpdateChain(arrayMove(currentProxyChain, oldIndex, newIndex))
      markUnsavedChanges()
    },
    [busy, currentProxyChain, onUpdateChain, markUnsavedChanges],
  )

  const handleRemoveProxy = useCallback(
    (id: string) => {
      if (busy) return
      const newChain = currentProxyChain.filter((item) => item.id !== id)
      onUpdateChain(newChain)
      markUnsavedChanges()
    },
    [busy, currentProxyChain, onUpdateChain, markUnsavedChanges],
  )

  const handleClear = async (disconnect: boolean) => {
    if (busy) return
    setBusy(true)
    try {
      await beforeChange?.('clear')
      await clearProxyChain()
      onUpdateChain([])
      if (disconnect && group) {
        const fallback = group.members.some(({ name }) => name === 'DIRECT')
          ? 'DIRECT'
          : currentProxyChain[0]?.name
        if (fallback) {
          await selectNodeForGroup(group.name, fallback)
          await recordSelectedNode(group.name, fallback)
        }
        await closeAllConnections()
      }
    } catch (error) {
      showNotice.error(error)
    } finally {
      await Promise.all([
        refreshStatus ? refreshStatus() : refreshRuntime(),
        refreshProxy(),
      ]).catch(showNotice.error)
      setBusy(false)
    }
  }

  const handleConnect = async () => {
    if (isConnected) return handleClear(true)
    if (busy || !modeMatches || !group || !exit) return
    setBusy(true)
    try {
      await beforeChange?.('apply')
      await applyProxyChain(
        group.name,
        currentProxyChain.map(({ name }) => name),
      )
      await recordSelectedNode(group.name, exit)
    } catch (error) {
      showNotice.error(error)
    } finally {
      await Promise.all([
        refreshStatus ? refreshStatus() : refreshRuntime(),
        refreshProxy(),
      ]).catch(showNotice.error)
      setBusy(false)
    }
  }

  // 处理链式代理配置数据
  useEffect(() => {
    if (chainConfigData) {
      try {
        // JSON is valid YAML, so one parser covers both persisted formats.
        const parsedConfig = yaml.load(chainConfigData) as ParsedChainConfig
        const chainItems = toChainItems(parsedConfig)

        if (chainItems.length > 0) {
          onUpdateChain(chainItems)
        }
      } catch (error) {
        console.error('Failed to process chain config data:', error)
      }
    }
  }, [chainConfigData, onUpdateChain])

  return (
    <Paper
      elevation={1}
      sx={{
        height: '100%',
        p: 2,
        display: 'flex',
        flexDirection: 'column',
      }}
    >
      <Box
        sx={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          mb: 2,
        }}
      >
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.75 }}>
          <Typography variant="h6">{t('proxies.page.chain.header')}</Typography>
          <TooltipIcon
            title={chainWarning}
            icon={WarningRounded}
            color="warning"
            sx={{ p: 0.25 }}
          />
        </Box>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
          {(currentProxyChain.length > 0 ||
            (runtime === undefined ? savedExit : runtime?.active)) && (
            <IconButton
              size="small"
              disabled={busy || runtime === null}
              onClick={() => handleClear(false)}
              sx={{
                color: theme.palette.error.main,
                '&:hover': {
                  backgroundColor: theme.palette.error.light + '20',
                },
              }}
              title={
                runtime === undefined
                  ? t('proxies.page.actions.clearChainConfig')
                  : '清除运行时代理链和当前草稿'
              }
            >
              <DeleteIcon fontSize="small" />
            </IconButton>
          )}
          <Button
            size="small"
            variant="contained"
            startIcon={isConnected ? <LinkOff /> : <Link />}
            onClick={handleConnect}
            disabled={
              busy ||
              !modeMatches ||
              (!isConnected &&
                (currentProxyChain.length < 2 ||
                  currentProxyChain.some(
                    ({ recordId }) => recordId === undefined,
                  ) ||
                  !group))
            }
            color={isConnected ? 'error' : 'success'}
            sx={{
              minWidth: 90,
            }}
            title={
              !isConnected && currentProxyChain.length < 2
                ? t('proxies.page.chain.minimumNodes')
                : undefined
            }
          >
            {busy
              ? t('proxies.page.actions.connecting')
              : isConnected
                ? t('proxies.page.actions.disconnect')
                : t('proxies.page.actions.connect')}
          </Button>
        </Box>
      </Box>

      <Alert
        severity={currentProxyChain.length === 1 ? 'warning' : 'info'}
        sx={{ mb: 2 }}
      >
        {currentProxyChain.length === 1
          ? t('proxies.page.chain.minimumNodesHint')
          : t('proxies.page.chain.instruction')}
      </Alert>

      <Box sx={{ flex: 1, overflow: 'auto' }}>
        {currentProxyChain.length === 0 ? (
          <Box
            sx={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              height: '100%',
              color: theme.palette.text.secondary,
            }}
          >
            <Typography>{t('proxies.page.chain.empty')}</Typography>
          </Box>
        ) : (
          <DragDropProvider
            sensors={[chainPointerSensor, KeyboardSensor]}
            onDragEnd={handleDragEnd}
          >
            <Box sx={{ borderRadius: 1, minHeight: 60, p: 1 }}>
              {currentProxyChain.map((proxy, index) => (
                <SortableProxyChainItem
                  key={proxy.id}
                  id={proxy.id}
                  proxy={proxy}
                  index={index}
                  isFirst={index === 0}
                  isLast={
                    index === currentProxyChain.length - 1 &&
                    currentProxyChain.length > 1
                  }
                  onRemove={handleRemoveProxy}
                />
              ))}
            </Box>
          </DragDropProvider>
        )}
      </Box>
    </Paper>
  )
}
