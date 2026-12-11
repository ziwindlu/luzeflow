import { Alert, Box, Button, Paper, Stack, Typography } from '@mui/material'
import { Fragment, type ReactNode } from 'react'

import { BasePage } from '@/components/base/base-page'

interface PageProps {
  title: string
  refreshing: boolean
  busy: boolean
  refresh: () => void
  readError: string | null
  failure: string | null
  children: ReactNode
}

export function NetworkPage({
  title,
  refreshing,
  busy,
  refresh,
  readError,
  failure,
  children,
}: PageProps) {
  return (
    <BasePage
      title={title}
      header={
        <Button
          size="small"
          aria-label="刷新状态"
          disabled={busy || refreshing}
          onClick={refresh}
        >
          {refreshing ? '刷新中…' : '刷新状态'}
        </Button>
      }
    >
      <Stack spacing={2} sx={{ maxWidth: 820, mx: 'auto' }}>
        {readError && <Alert severity="error">状态读取失败。{readError}</Alert>}
        {failure && <Alert severity="error">{failure}</Alert>}
        {children}
      </Stack>
    </BasePage>
  )
}

export function NetworkPanel({
  title,
  children,
  badge,
}: {
  title: string
  children: ReactNode
  badge?: ReactNode
}) {
  return (
    <Paper
      component="section"
      variant="outlined"
      sx={{ p: { xs: 2, sm: 2.5 }, borderRadius: 2 }}
    >
      <Stack spacing={2}>
        <Stack direction="row" spacing={1.5} sx={{ alignItems: 'center' }}>
          <Typography component="h2" variant="h6">
            {title}
          </Typography>
          {badge}
        </Stack>
        {children}
      </Stack>
    </Paper>
  )
}

export function NetworkDetails({ rows }: { rows: [string, string][] }) {
  return (
    <Box
      component="dl"
      sx={{
        display: 'grid',
        gridTemplateColumns: 'max-content minmax(0, 1fr)',
        columnGap: 3,
        rowGap: 0.75,
        m: 0,
      }}
    >
      {rows.map(([label, value]) => (
        <Fragment key={label}>
          <Typography component="dt" variant="body2" color="text.secondary">
            {label}
          </Typography>
          <Typography
            component="dd"
            variant="body2"
            sx={{ m: 0, overflowWrap: 'anywhere' }}
          >
            {value}
          </Typography>
        </Fragment>
      ))}
    </Box>
  )
}
