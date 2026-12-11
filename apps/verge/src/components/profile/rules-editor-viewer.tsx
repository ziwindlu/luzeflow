import {
  DragDropProvider,
  type DragOverEvent,
  KeyboardSensor,
  PointerSensor,
  type DragEndEvent,
} from '@dnd-kit/react'
import { isSortable, isSortableOperation } from '@dnd-kit/react/sortable'
import {
  VerticalAlignBottomRounded,
  VerticalAlignTopRounded,
} from '@mui/icons-material'
import {
  Alert,
  Autocomplete,
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  List,
  ListItem,
  ListItemText,
  TextField,
  styled,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'

import {
  BaseSearchBox,
  MonacoEditor,
  SortableItem,
  Switch,
  VirtualList,
} from '@/components/base'
import { RuleItem } from '@/components/profile/rule-item'
import { readProfileFile } from '@/services/cmds'
import { showNotice } from '@/services/notice-service'
import { useThemeMode } from '@/services/states'
import type { TranslationKey } from '@/types/generated/i18n-keys'
import type { MonacoEditorInstance } from '@/types/monaco'
import { MONACO_FONT_FAMILY } from '@/utils/font-family'
import getSystem from '@/utils/get-system'
import { isValidIpCidr } from '@/utils/network'
import { parseYamlSafe } from '@/utils/yaml'

import {
  moveRule,
  parseRuleSequences,
  replaceRule,
  saveRuleEdits,
  serializeRuleSequences,
} from './rules-editor-model'

interface Props {
  groupsUid: string
  mergeUid: string
  profileUid: string
  property: string
  open: boolean
  inline?: boolean
  onClose?: () => void
  onSave?: (prev?: string, curr?: string) => void
}

const portValidator = (value: string): boolean => {
  return new RegExp(
    '^(?:[1-9]\\d{0,3}|[1-5]\\d{4}|6[0-4]\\d{3}|65[0-4]\\d{2}|655[0-2]\\d|6553[0-5])$',
  ).test(value)
}

const rules: {
  name: string
  required?: boolean
  example?: string
  noResolve?: boolean
  validator?: (value: string) => boolean
}[] = [
  {
    name: 'DOMAIN',
    example: 'example.com',
  },
  {
    name: 'DOMAIN-SUFFIX',
    example: 'example.com',
  },
  {
    name: 'DOMAIN-KEYWORD',
    example: 'example',
  },
  {
    name: 'DOMAIN-REGEX',
    example: 'example.*',
  },
  {
    name: 'GEOSITE',
    example: 'youtube',
  },
  {
    name: 'GEOIP',
    example: 'CN',
    noResolve: true,
  },
  {
    name: 'SRC-GEOIP',
    example: 'CN',
  },
  {
    name: 'IP-ASN',
    example: '13335',
    noResolve: true,
    validator: (value) => (+value ? true : false),
  },
  {
    name: 'SRC-IP-ASN',
    example: '9808',
    validator: (value) => (+value ? true : false),
  },
  {
    name: 'IP-CIDR',
    example: '127.0.0.0/8',
    noResolve: true,
    validator: isValidIpCidr,
  },
  {
    name: 'IP-CIDR6',
    example: '2620:0:2d0:200::7/32',
    noResolve: true,
    validator: isValidIpCidr,
  },
  {
    name: 'SRC-IP-CIDR',
    example: '192.168.1.201/32',
    validator: isValidIpCidr,
  },
  {
    name: 'IP-SUFFIX',
    example: '8.8.8.8/24',
    noResolve: true,
    validator: isValidIpCidr,
  },
  {
    name: 'SRC-IP-SUFFIX',
    example: '192.168.1.201/8',
    validator: isValidIpCidr,
  },
  {
    name: 'SRC-PORT',
    example: '7777',
    validator: (value) => portValidator(value),
  },
  {
    name: 'DST-PORT',
    example: '80',
    validator: (value) => portValidator(value),
  },
  {
    name: 'IN-PORT',
    example: '7890',
    validator: (value) => portValidator(value),
  },
  {
    name: 'DSCP',
    example: '4',
  },
  {
    name: 'PROCESS-NAME',
    example: getSystem() === 'windows' ? 'chrome.exe' : 'curl',
  },
  {
    name: 'PROCESS-PATH',
    example:
      getSystem() === 'windows'
        ? 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe'
        : '/usr/bin/wget',
  },
  {
    name: 'PROCESS-NAME-REGEX',
    example: '.*telegram.*',
  },
  {
    name: 'PROCESS-PATH-REGEX',
    example:
      getSystem() === 'windows' ? '(?i).*Application\\chrome.*' : '.*bin/wget',
  },
  {
    name: 'NETWORK',
    example: 'udp',
    validator: (value) => ['tcp', 'udp'].includes(value),
  },
  {
    name: 'UID',
    example: '1001',
    validator: (value) => (+value ? true : false),
  },
  {
    name: 'IN-TYPE',
    example: 'SOCKS/HTTP',
  },
  {
    name: 'IN-USER',
    example: 'guest',
  },
  {
    name: 'IN-NAME',
    example: 'ss',
  },
  {
    name: 'SUB-RULE',
    example: '(NETWORK,tcp)',
  },
  {
    name: 'RULE-SET',
    example: 'providername',
    noResolve: true,
  },
  {
    name: 'AND',
    example: '((DOMAIN,baidu.com),(NETWORK,UDP))',
  },
  {
    name: 'OR',
    example: '((NETWORK,UDP),(DOMAIN,baidu.com))',
  },
  {
    name: 'NOT',
    example: '((DOMAIN,baidu.com))',
  },
  {
    name: 'MATCH',
    required: false,
  },
]

const RULE_TYPE_LABEL_KEYS: Record<string, string> = Object.fromEntries(
  rules.map((rule) => [
    rule.name,
    `rules.modals.editor.ruleTypes.${rule.name}`,
  ]),
)

const builtinProxyPolicies = ['DIRECT', 'REJECT', 'REJECT-DROP', 'PASS']

const PROXY_POLICY_LABEL_KEYS: Record<string, TranslationKey> =
  builtinProxyPolicies.reduce(
    (acc, policy) => {
      acc[policy] =
        `proxies.components.enums.policies.${policy}` as TranslationKey
      return acc
    },
    {} as Record<string, TranslationKey>,
  )

export const RulesEditorViewer = (props: Props) => {
  const {
    groupsUid,
    mergeUid,
    profileUid,
    property,
    open,
    inline,
    onClose,
    onSave,
  } = props
  const { t } = useTranslation()
  const themeMode = useThemeMode()

  const editorRef = useRef<MonacoEditorInstance | null>(null)

  const [prevData, setPrevData] = useState('')
  const [currData, setCurrData] = useState('')
  const [visualization, setVisualization] = useState(true)
  const [match, setMatch] = useState(() => (_: string) => true)

  const [ruleType, setRuleType] = useState<(typeof rules)[number]>(rules[0])
  const [ruleContent, setRuleContent] = useState('')
  const [noResolve, setNoResolve] = useState(false)
  const [proxyPolicy, setProxyPolicy] = useState(builtinProxyPolicies[0])
  const [proxyPolicyList, setProxyPolicyList] = useState<string[]>([])
  const [ruleList, setRuleList] = useState<string[]>([])
  const [ruleSetList, setRuleSetList] = useState<string[]>([])
  const [subRuleList, setSubRuleList] = useState<string[]>([])

  const [prependSeq, setPrependSeq] = useState<string[]>([])
  const [appendSeq, setAppendSeq] = useState<string[]>([])
  const [deleteSeq, setDeleteSeq] = useState<string[]>([])
  const [ready, setReady] = useState(false)
  const [loadFailed, setLoadFailed] = useState(false)
  const loadController = useRef<AbortController | null>(null)
  const [saving, setSaving] = useState(false)
  const [edit, setEdit] = useState<{
    section: 'prepend' | 'append'
    index: number
    raw: string
  } | null>(null)

  const filteredPrependSeq = useMemo(
    () => prependSeq.flatMap((rule, i) => (match(rule) ? [i] : [])),
    [prependSeq, match],
  )
  const filteredRuleList = useMemo(
    () => ruleList.filter((rule) => match(rule)),
    [ruleList, match],
  )
  const filteredAppendSeq = useMemo(
    () => appendSeq.flatMap((rule, i) => (match(rule) ? [i] : [])),
    [appendSeq, match],
  )

  const renderItem = (index: number): React.ReactNode => {
    const shift = filteredPrependSeq.length > 0 ? 1 : 0
    if (filteredPrependSeq.length > 0 && index === 0) {
      return (
        <>
          {filteredPrependSeq.map((index, itemIndex) => {
            const item = prependSeq[index]
            return (
              <SortableItem
                key={`prepend:${index}:${item}`}
                id={`prepend:${index}:${item}`}
                index={itemIndex}
                group="prepend"
                style={{ margin: '8px 0' }}
              >
                <RuleItem
                  type="prepend"
                  ruleRaw={item}
                  onEdit={() =>
                    setEdit({ section: 'prepend', index, raw: item })
                  }
                  onDelete={() => {
                    setPrependSeq(prependSeq.filter((_, i) => i !== index))
                  }}
                  onAppend={() => {
                    setAppendSeq((prev) =>
                      prev.includes(item) ? prev : [...prev, item],
                    )
                    setPrependSeq(prependSeq.filter((_, i) => i !== index))
                  }}
                />
              </SortableItem>
            )
          })}
        </>
      )
    } else if (index < filteredRuleList.length + shift) {
      const newIndex = index - shift
      return (
        <Box sx={{ margin: '8px 0' }}>
          <RuleItem
            key={filteredRuleList[newIndex]}
            type={
              deleteSeq.includes(filteredRuleList[newIndex])
                ? 'delete'
                : 'original'
            }
            ruleRaw={filteredRuleList[newIndex]}
            onDelete={() => {
              if (deleteSeq.includes(filteredRuleList[newIndex])) {
                setDeleteSeq(
                  deleteSeq.filter((v) => v !== filteredRuleList[newIndex]),
                )
              } else {
                setDeleteSeq((prev) => [...prev, filteredRuleList[newIndex]])
              }
            }}
          />
        </Box>
      )
    } else {
      return (
        <>
          {filteredAppendSeq.map((index, itemIndex) => {
            const item = appendSeq[index]
            return (
              <SortableItem
                key={`append:${index}:${item}`}
                id={`append:${index}:${item}`}
                index={itemIndex}
                group="append"
                style={{ margin: '8px 0' }}
              >
                <RuleItem
                  type="append"
                  ruleRaw={item}
                  onEdit={() =>
                    setEdit({ section: 'append', index, raw: item })
                  }
                  onDelete={() => {
                    setAppendSeq(appendSeq.filter((_, i) => i !== index))
                  }}
                  onPrepend={() => {
                    setPrependSeq((prev) =>
                      prev.includes(item) ? prev : [...prev, item],
                    )
                    setAppendSeq(appendSeq.filter((_, i) => i !== index))
                  }}
                />
              </SortableItem>
            )
          })}
        </>
      )
    }
  }

  const onDragOver = (event: DragOverEvent) => {
    const { operation } = event
    if (!isSortableOperation(operation)) return

    const { source, target } = operation
    if (source?.group !== target?.group) {
      event.preventDefault()
    }
  }
  const onDragEnd = (event: DragEndEvent) => {
    const source = event.operation.source
    if (event.canceled || !isSortable(source)) return

    const { initialGroup, group, initialIndex, index } = source.sortable
    if (initialGroup !== group) return
    const visible = group === 'prepend' ? filteredPrependSeq : filteredAppendSeq
    const from = visible[initialIndex]
    const to = visible[index]
    if (from === undefined || to === undefined) return
    const setSequence = group === 'prepend' ? setPrependSeq : setAppendSeq
    setSequence((list) => moveRule(list, from, to))
  }

  const loadSequences = useCallback((text: string) => {
    const seq = parseRuleSequences(text)
    setPrependSeq(seq.prepend)
    setAppendSeq(seq.append)
    setDeleteSeq(seq.delete)
  }, [])

  const handleVisualizationToggle = () => {
    try {
      if (visualization) {
        setCurrData(
          serializeRuleSequences(currData, {
            prepend: prependSeq,
            append: appendSeq,
            delete: deleteSeq,
          }),
        )
      } else {
        loadSequences(currData)
      }
      setVisualization(!visualization)
    } catch (error) {
      showNotice.error(error)
    }
  }

  const fetchProfile = useCallback(
    async (signal: AbortSignal) => {
      const [data, groupsData, mergeData, globalMergeData] = await Promise.all([
        readProfileFile(profileUid),
        groupsUid ? readProfileFile(groupsUid) : '',
        mergeUid && mergeUid !== 'Merge' ? readProfileFile(mergeUid) : '',
        readProfileFile('Merge'),
      ])
      if (signal.aborted) return

      const rulesObj = parseYamlSafe(data) as { rules: [] } | null

      const originGroupsObj = parseYamlSafe(data) as {
        'proxy-groups': IProxyGroupConfig[]
      } | null
      const originGroups = originGroupsObj?.['proxy-groups'] || []
      const moreGroupsObj = parseYamlSafe(
        groupsData,
      ) as ISeqProfileConfig | null
      const rawPrependGroups = moreGroupsObj?.['prepend']
      const morePrependGroups = Array.isArray(rawPrependGroups)
        ? (rawPrependGroups as IProxyGroupConfig[])
        : []
      const rawAppendGroups = moreGroupsObj?.['append']
      const moreAppendGroups = Array.isArray(rawAppendGroups)
        ? (rawAppendGroups as IProxyGroupConfig[])
        : []
      const rawDeleteGroups = moreGroupsObj?.['delete']
      const moreDeleteGroups: Array<string | { name: string }> = Array.isArray(
        rawDeleteGroups,
      )
        ? (rawDeleteGroups as Array<string | { name: string }>)
        : []
      const groups = morePrependGroups.concat(
        originGroups.filter((group: any) => {
          if (group.name) {
            return !moreDeleteGroups.includes(group.name)
          } else {
            return !moreDeleteGroups.includes(group)
          }
        }),
        moreAppendGroups,
      )

      const originRuleSetObj = parseYamlSafe(data) as {
        'rule-providers': Record<string, unknown>
      } | null
      const originRuleSet = originRuleSetObj?.['rule-providers'] || {}
      const moreRuleSetObj = parseYamlSafe(mergeData) as {
        'rule-providers': Record<string, unknown>
      } | null
      const moreRuleSet = moreRuleSetObj?.['rule-providers'] || {}
      const globalRuleSetObj = parseYamlSafe(globalMergeData) as {
        'rule-providers': Record<string, unknown>
      } | null
      const globalRuleSet = globalRuleSetObj?.['rule-providers'] || {}
      const ruleSet = Object.assign(
        {},
        originRuleSet,
        moreRuleSet,
        globalRuleSet,
      )

      const originSubRuleObj = parseYamlSafe(data) as {
        'sub-rules': Record<string, unknown>
      } | null
      const originSubRule = originSubRuleObj?.['sub-rules'] || {}
      const moreSubRuleObj = parseYamlSafe(mergeData) as {
        'sub-rules': Record<string, unknown>
      } | null
      const moreSubRule = moreSubRuleObj?.['sub-rules'] || {}
      const globalSubRuleObj = parseYamlSafe(globalMergeData) as {
        'sub-rules': Record<string, unknown>
      } | null
      const globalSubRule = globalSubRuleObj?.['sub-rules'] || {}
      const subRule = Object.assign(
        {},
        originSubRule,
        moreSubRule,
        globalSubRule,
      )
      setProxyPolicyList(
        builtinProxyPolicies.concat(groups.map((group: any) => group.name)),
      )
      setRuleSetList(Object.keys(ruleSet))
      setSubRuleList(Object.keys(subRule))
      setRuleList(rulesObj?.rules || [])
    },
    [groupsUid, mergeUid, profileUid],
  )

  const reload = useCallback(() => {
    loadController.current?.abort()
    const controller = new AbortController()
    loadController.current = controller
    setReady(false)
    setLoadFailed(false)
    Promise.all([readProfileFile(property), fetchProfile(controller.signal)])
      .then(([data]) => {
        if (controller.signal.aborted) return
        setPrevData(data)
        setCurrData(data)
        try {
          loadSequences(data)
          setVisualization(true)
        } catch (error) {
          setVisualization(false)
          showNotice.error(error)
        }
        setReady(true)
      })
      .catch((error) => {
        if (controller.signal.aborted) return
        setLoadFailed(true)
        showNotice.error(error)
      })
  }, [property, fetchProfile, loadSequences])

  useEffect(() => {
    if (open) reload()
    return () => loadController.current?.abort()
  }, [open, reload])

  useEffect(() => {
    return () => {
      editorRef.current?.dispose()
      editorRef.current = null
    }
  }, [])

  const validateRule = () => {
    if ((ruleType.required ?? true) && !ruleContent) {
      throw new Error(
        t('rules.modals.editor.form.validation.conditionRequired'),
      )
    }
    if (ruleType.validator && !ruleType.validator(ruleContent)) {
      throw new Error(t('rules.modals.editor.form.validation.invalidRule'))
    }

    const condition = (ruleType.required ?? true) ? ruleContent : ''
    return `${ruleType.name}${condition ? ',' + condition : ''},${proxyPolicy}${
      ruleType.noResolve && noResolve ? ',no-resolve' : ''
    }`
  }

  const handleSave = useLockFn(async () => {
    if (!ready || saving) return
    setSaving(true)
    try {
      const next = await saveRuleEdits(
        property,
        prevData,
        currData,
        visualization
          ? { prepend: prependSeq, append: appendSeq, delete: deleteSeq }
          : undefined,
      )
      setPrevData(next)
      setCurrData(next)
      showNotice.success('shared.feedback.notifications.saved')
      onSave?.(prevData, next)
      if (!inline) onClose?.()
    } catch (err: any) {
      showNotice.error(err)
    } finally {
      setSaving(false)
    }
  })

  const content = (
    <>
      <DialogTitle>
        {
          <Box sx={{ display: 'flex', justifyContent: 'space-between' }}>
            {inline ? null : t('rules.modals.editor.title')}
            <Box>
              <Button
                variant="contained"
                size="small"
                disabled={!ready || saving}
                onClick={handleVisualizationToggle}
              >
                {visualization
                  ? t('shared.editorModes.advanced')
                  : t('shared.editorModes.visualization')}
              </Button>
            </Box>
          </Box>
        }
      </DialogTitle>

      <DialogContent
        inert={saving}
        sx={{
          display: 'flex',
          width: 'auto',
          height: inline ? undefined : 'calc(100vh - 185px)',
          minHeight: 0,
        }}
      >
        {!ready ? (
          <Box>
            {loadFailed ? (
              <Alert
                severity="error"
                action={<Button onClick={reload}>重试</Button>}
              >
                读取订阅规则失败
              </Alert>
            ) : (
              t('shared.statuses.loading')
            )}
          </Box>
        ) : visualization ? (
          <>
            <List
              sx={{
                width: '50%',
                padding: '0 10px',
              }}
            >
              <Item>
                <ListItemText
                  primary={t('rules.modals.editor.form.labels.type')}
                />
                <Autocomplete
                  size="small"
                  sx={{ minWidth: '240px' }}
                  renderInput={(params) => <TextField {...params} />}
                  options={rules}
                  value={ruleType}
                  getOptionLabel={(option) =>
                    t(RULE_TYPE_LABEL_KEYS[option.name] ?? option.name)
                  }
                  renderOption={(props, option) => {
                    const { key, ...optionProps } = props
                    const label = t(
                      RULE_TYPE_LABEL_KEYS[option.name] ?? option.name,
                    )
                    return (
                      <li key={key} {...optionProps} title={label}>
                        {label}
                      </li>
                    )
                  }}
                  onChange={(_, value) => value && setRuleType(value)}
                />
              </Item>
              <Item
                sx={{ display: !(ruleType.required ?? true) ? 'none' : '' }}
              >
                <ListItemText
                  primary={t('rules.modals.editor.form.labels.content')}
                />

                {ruleType.name === 'RULE-SET' && (
                  <Autocomplete
                    size="small"
                    sx={{ minWidth: '240px' }}
                    renderInput={(params) => <TextField {...params} />}
                    options={ruleSetList}
                    value={ruleContent}
                    onChange={(_, value) => value && setRuleContent(value)}
                  />
                )}
                {ruleType.name === 'SUB-RULE' && (
                  <Autocomplete
                    size="small"
                    sx={{ minWidth: '240px' }}
                    renderInput={(params) => <TextField {...params} />}
                    options={subRuleList}
                    value={ruleContent}
                    onChange={(_, value) => value && setRuleContent(value)}
                  />
                )}
                {ruleType.name !== 'RULE-SET' &&
                  ruleType.name !== 'SUB-RULE' && (
                    <TextField
                      autoComplete="new-password"
                      size="small"
                      sx={{ minWidth: '240px' }}
                      value={ruleContent}
                      required={ruleType.required ?? true}
                      error={(ruleType.required ?? true) && !ruleContent}
                      placeholder={ruleType.example}
                      onChange={(e) => setRuleContent(e.target.value)}
                    />
                  )}
              </Item>
              <Item>
                <ListItemText
                  primary={t('rules.modals.editor.form.labels.proxyPolicy')}
                />
                <Autocomplete
                  size="small"
                  sx={{ minWidth: '240px' }}
                  renderInput={(params) => <TextField {...params} />}
                  options={proxyPolicyList}
                  value={proxyPolicy}
                  getOptionLabel={(option) =>
                    t(PROXY_POLICY_LABEL_KEYS[option] ?? option)
                  }
                  renderOption={(props, option) => {
                    const { key, ...optionProps } = props
                    const label = t(PROXY_POLICY_LABEL_KEYS[option] ?? option)
                    return (
                      <li key={key} {...optionProps} title={label}>
                        {label}
                      </li>
                    )
                  }}
                  onChange={(_, value) => value && setProxyPolicy(value)}
                />
              </Item>
              {ruleType.noResolve && (
                <Item>
                  <ListItemText
                    primary={t('rules.modals.editor.form.toggles.noResolve')}
                  />
                  <Switch
                    checked={noResolve}
                    onChange={() => setNoResolve(!noResolve)}
                  />
                </Item>
              )}
              <Item>
                <Button
                  fullWidth
                  variant="contained"
                  startIcon={<VerticalAlignTopRounded />}
                  onClick={() => {
                    try {
                      const raw = validateRule()
                      if (prependSeq.includes(raw)) return
                      setPrependSeq([raw, ...prependSeq])
                    } catch (err: any) {
                      showNotice.error(err)
                    }
                  }}
                >
                  {t('rules.modals.editor.form.actions.prependRule')}
                </Button>
              </Item>
              <Item>
                <Button
                  fullWidth
                  variant="contained"
                  startIcon={<VerticalAlignBottomRounded />}
                  onClick={() => {
                    try {
                      const raw = validateRule()
                      if (appendSeq.includes(raw)) return
                      setAppendSeq([...appendSeq, raw])
                    } catch (err: any) {
                      showNotice.error(err)
                    }
                  }}
                >
                  {t('rules.modals.editor.form.actions.appendRule')}
                </Button>
              </Item>
            </List>

            <List
              sx={{
                width: '50%',
                padding: '0 10px',
              }}
            >
              <BaseSearchBox onSearch={(match) => setMatch(() => match)} />
              <DragDropProvider
                sensors={[PointerSensor, KeyboardSensor]}
                onDragOver={onDragOver}
                onDragEnd={onDragEnd}
              >
                <VirtualList
                  count={
                    filteredRuleList.length +
                    (filteredPrependSeq.length > 0 ? 1 : 0) +
                    (filteredAppendSeq.length > 0 ? 1 : 0)
                  }
                  estimateSize={56}
                  renderItem={renderItem}
                  style={{ height: 'calc(100% - 24px)', marginTop: '8px' }}
                />
              </DragDropProvider>
            </List>
          </>
        ) : (
          <MonacoEditor
            height="100%"
            language="yaml"
            value={currData}
            theme={themeMode === 'light' ? 'light' : 'vs-dark'}
            onMount={(editorInstance) => {
              editorRef.current = editorInstance
            }}
            options={{
              tabSize: 2, // 根据语言类型设置缩进大小
              minimap: {
                enabled: document.documentElement.clientWidth >= 1500, // 超过一定宽度显示minimap滚动条
              },
              mouseWheelZoom: true, // 按住Ctrl滚轮调节缩放比例
              quickSuggestions: {
                strings: true, // 字符串类型的建议
                comments: true, // 注释类型的建议
                other: true, // 其他类型的建议
              },
              padding: {
                top: 33, // 顶部padding防止遮挡snippets
              },
              fontFamily: MONACO_FONT_FAMILY,
              fontLigatures: false, // 连字符
              smoothScrolling: true, // 平滑滚动
            }}
            onChange={(value) => setCurrData(value ?? '')}
          />
        )}
      </DialogContent>

      <DialogActions>
        <Button
          disabled={saving}
          onClick={inline ? reload : onClose}
          variant="outlined"
        >
          {inline ? '重新载入' : t('shared.actions.cancel')}
        </Button>

        <Button
          onClick={handleSave}
          disabled={!ready || saving}
          variant="contained"
        >
          {t('shared.actions.save')}
        </Button>
      </DialogActions>
      {edit && (
        <Dialog open onClose={() => setEdit(null)} fullWidth>
          <DialogTitle>编辑规则</DialogTitle>
          <DialogContent>
            <TextField
              autoFocus
              fullWidth
              margin="dense"
              label="Clash 规则"
              value={edit.raw}
              onChange={(e) => setEdit({ ...edit, raw: e.target.value })}
            />
          </DialogContent>
          <DialogActions>
            <Button onClick={() => setEdit(null)}>
              {t('shared.actions.cancel')}
            </Button>
            <Button
              onClick={() => {
                try {
                  if (edit.section === 'prepend')
                    setPrependSeq(replaceRule(prependSeq, edit.index, edit.raw))
                  else
                    setAppendSeq(replaceRule(appendSeq, edit.index, edit.raw))
                  setEdit(null)
                } catch (error) {
                  showNotice.error(error)
                }
              }}
            >
              确定
            </Button>
          </DialogActions>
        </Dialog>
      )}
    </>
  )
  return inline ? (
    <Box
      sx={{ display: 'flex', flexDirection: 'column', flex: 1, minHeight: 0 }}
    >
      {content}
    </Box>
  ) : (
    <Dialog
      open={open}
      onClose={saving ? undefined : onClose}
      maxWidth="xl"
      fullWidth
      disableEnforceFocus={!visualization}
    >
      {content}
    </Dialog>
  )
}

const Item = styled(ListItem)(() => ({
  padding: '5px 2px',
}))
