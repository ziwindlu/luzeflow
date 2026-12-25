import { Alert, Button, Typography } from '@mui/material'

import { BaseLoading, BasePage } from '@/components/base'
import { RulesEditorViewer } from '@/components/profile/rules-editor-viewer'
import { useProfiles } from '@/hooks/use-profiles'
import {
  useAppRefreshers,
  useClashConfigData,
} from '@/providers/app-data-context'
import { showNotice } from '@/services/notice-service'

export default function LuzeflowRulesPage() {
  const { current, profiles, isLoading, error, mutateProfiles } = useProfiles()
  const { clashConfig } = useClashConfigData()
  const { refreshRules } = useAppRefreshers()
  const mode = clashConfig?.mode?.toLowerCase()
  const hasItem = (uid: string) =>
    profiles?.items?.some((item) => item?.uid === uid)
  const rulesUid =
    current?.option?.rules || (hasItem('Rules') ? 'Rules' : undefined)
  const groupsUid =
    current?.option?.groups || (hasItem('Groups') ? 'Groups' : '')
  const mergeUid = current?.option?.merge || ''

  return (
    <BasePage
      title="自定义规则"
      header={
        current && (
          <Typography variant="body2" color="text.secondary">
            当前订阅 · {current.name || current.uid}
          </Typography>
        )
      }
      contentStyle={{
        display: 'flex',
        flexDirection: 'column',
        height: '100%',
      }}
    >
      {error && !current ? (
        <Alert
          severity="error"
          action={<Button onClick={() => void mutateProfiles()}>重试</Button>}
        >
          无法读取当前订阅
        </Alert>
      ) : !profiles && isLoading ? (
        <BaseLoading />
      ) : !current?.uid ? (
        <Alert severity="info">请先启用一个订阅，再编辑它的自定义规则。</Alert>
      ) : !rulesUid ? (
        <Alert severity="warning">当前订阅没有关联的规则文件。</Alert>
      ) : (
        <>
          {(mode === 'global' || mode === 'direct') && (
            <Alert severity="info">
              当前为{mode === 'direct' ? '直连' : '全局'}
              模式。保存的分流规则将在规则模式下参与匹配。
            </Alert>
          )}
          {!current.option?.rules && (
            <Alert severity="info">此订阅使用共享规则文件 Rules。</Alert>
          )}
          <RulesEditorViewer
            key={JSON.stringify([current.uid, rulesUid, groupsUid, mergeUid])}
            open
            inline
            profileUid={current.uid}
            property={rulesUid}
            groupsUid={groupsUid}
            mergeUid={mergeUid}
            onSave={() => void refreshRules().catch(showNotice.error)}
          />
        </>
      )}
    </BasePage>
  )
}
