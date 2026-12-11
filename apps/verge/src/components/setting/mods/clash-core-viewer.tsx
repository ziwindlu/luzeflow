import RestartAltRounded from '@mui/icons-material/RestartAltRounded'
import { Button, DialogContentText, Stack } from '@mui/material'
import { useLockFn } from 'ahooks'
import { type Ref, useImperativeHandle, useState } from 'react'
import { useTranslation } from 'react-i18next'

import { BaseDialog, type DialogRef } from '@/components/base'
import { useClash } from '@/hooks/use-clash'
import { restartCore } from '@/services/cmds'
import { showNotice } from '@/services/notice-service'

export function ClashCoreViewer({ ref }: { ref?: Ref<DialogRef> }) {
  const { t } = useTranslation()
  const { version, mutateVersion } = useClash()
  const [open, setOpen] = useState(false)
  const [restarting, setRestarting] = useState(false)

  useImperativeHandle(ref, () => ({
    open: () => setOpen(true),
    close: () => setOpen(false),
  }))

  const onRestart = useLockFn(async () => {
    setRestarting(true)
    try {
      await restartCore()
      await mutateVersion()
      showNotice.success(
        t('settings.feedback.notifications.clash.restartSuccess'),
      )
    } catch (error) {
      showNotice.error(error)
    } finally {
      setRestarting(false)
    }
  })

  return (
    <BaseDialog
      open={open}
      title="Clash Meta 内核"
      disableOk
      cancelBtn={t('shared.actions.close')}
      onClose={() => setOpen(false)}
      onCancel={() => setOpen(false)}
    >
      <Stack spacing={2} sx={{ minWidth: 270, alignItems: 'flex-start' }}>
        <DialogContentText>{version}</DialogContentText>
        <Button
          variant="contained"
          startIcon={<RestartAltRounded />}
          loading={restarting}
          onClick={onRestart}
        >
          {t('shared.actions.restart')}
        </Button>
      </Stack>
    </BaseDialog>
  )
}
