import React, { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Card,
  Chip,
  CircularProgress,
  Collapse,
  IconButton,
  Tooltip,
  Typography,
} from '@mui/material';
import RefreshIcon from '@mui/icons-material/Refresh';

import { useJobFailures, useSystemHealth } from './hooks';
import { JobsTable } from './JobsTable';
import type { JobRunRow } from './types';
import { DataTable, LogoLoader, type ColumnDef } from '../../../components';
import PageHeader from '../../../components/common/PageHeader';
import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { useTranslation } from '../../../i18n';
import { formatHotelDateTime } from '../../../utils/date';

const JobsPage: React.FC = () => {
  const { t } = useTranslation('admin');
  const [expandedFailureId, setExpandedFailureId] = useState<string | number | null>(null);
  const health = useSystemHealth();
  const failures = useJobFailures(health.data?.job_runs_enabled ?? true);

  const isPending = health.isPending || failures.isPending;

  const failureColumns = useMemo<ColumnDef<JobRunRow, unknown>[]>(
    () => [
      {
        id: 'created_at',
        header: t('jobs.col.when'),
        accessorFn: (row) => row.created_at,
        cell: (info) => (
          <Box component="span" sx={{ whiteSpace: 'nowrap' }}>
            {formatHotelDateTime(info.row.original.created_at)}
          </Box>
        ),
      },
      {
        id: 'job_name',
        header: t('jobs.col.job'),
        accessorFn: (row) => row.job_name,
        cell: (info) => <Chip size="small" label={info.row.original.job_name} variant="outlined" />,
      },
      {
        id: 'error',
        header: t('jobs.col.error'),
        accessorFn: (row) => row.error ?? '',
        cell: (info) => (
          <Typography variant="body2" color="error.main">
            {info.row.original.error ?? '—'}
          </Typography>
        ),
      },
      {
        id: 'duration_ms',
        header: t('jobs.col.duration'),
        accessorFn: (row) => row.duration_ms ?? -1,
        meta: { align: 'right' },
        cell: (info) =>
          info.row.original.duration_ms !== null ? `${info.row.original.duration_ms}ms` : '—',
      },
    ],
    [t],
  );

  return (
    <Box sx={{ p: { xs: 0, sm: 3 } }}>
      <PageHeader
        title={t('jobs.title')}
        subtitle={t('jobs.subtitle')}
        sx={{ mb: 2 }}
        actions={
          <Tooltip title={t('common:actions.refresh')}>
            <span>
              <IconButton
                onClick={() => {
                  health.refetch();
                  failures.refetch();
                }}
                disabled={health.isFetching || failures.isFetching}
                aria-label={t('jobs.refresh')}
              >
                {health.isFetching || failures.isFetching ? (
                  <CircularProgress size={18} />
                ) : (
                  <RefreshIcon />
                )}
              </IconButton>
            </span>
          </Tooltip>
        }
      />

      {health.isError && (
        <Alert severity="error" sx={{ mb: 2 }}>
          {t('jobs.loadError')}
        </Alert>
      )}

      {isPending ? (
        <LogoLoader variant="page" />
      ) : health.data && !health.data.job_runs_enabled ? (
        <Alert severity="info">
          {t('jobs.notInstalledStart')}
          <code>job_runs</code>
          {t('jobs.notInstalledEnd')}
        </Alert>
      ) : (
        <>
          {health.data && health.data.jobs.length > 0 && (
            <Card variant="outlined" sx={{ mb: 3 }}>
              <JobsTable jobs={health.data.jobs} />
            </Card>
          )}

          <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 1 }}>
            {t('jobs.recentFailures')}
          </Typography>
          {failures.data && failures.data.length === 0 ? (
            <Alert severity="success">{t('jobs.noFailures')}</Alert>
          ) : (
            <DataTable<JobRunRow>
              data={failures.data ?? []}
              columns={failureColumns}
              emptyMessage={t('jobs.noFailures')}
              getRowId={(row) => String(row.id)}
              tableProps={{ size: 'small' }}
              containerProps={{ sx: { border: '1px solid var(--hotel-border)', borderRadius: 1 } }}
              mobileCardFlush
              renderMobileCard={(run) => {
                const isExpanded = expandedFailureId === run.id;
                return (
                  <MobileCardRow
                    title={run.job_name}
                    subtitle={formatHotelDateTime(run.created_at)}
                    wrapSubtitle
                    meta={
                      run.error
                        ? `${run.error} · ${run.duration_ms !== null ? `${run.duration_ms}ms` : '—'}`
                        : run.duration_ms !== null
                          ? `${run.duration_ms}ms`
                          : '—'
                    }
                    wrapMeta
                    onClick={
                      run.error
                        ? () => setExpandedFailureId(isExpanded ? null : run.id)
                        : undefined
                    }
                    footer={
                      run.error ? (
                        <Collapse in={isExpanded} unmountOnExit sx={{ width: '100%' }}>
                          <Typography
                            variant="caption"
                            color="error.main"
                            sx={{
                              display: 'block',
                              fontFamily: 'monospace',
                              overflowWrap: 'anywhere',
                              pt: 0.5,
                            }}
                          >
                            {run.error}
                          </Typography>
                        </Collapse>
                      ) : undefined
                    }
                  />
                );
              }}
            />
          )}
        </>
      )}
    </Box>
  );
};

export default JobsPage;
