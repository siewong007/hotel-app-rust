import React, { useMemo } from 'react';
import { Box, Chip, Paper, Tooltip, Typography, alpha, useTheme } from '@mui/material';
import {
  Download as DownloadIcon,
  History as HistoryIcon,
  Shield as ShieldIcon,
  Upload as UploadIcon,
} from '@mui/icons-material';
import { useTranslation } from '../../../../i18n';
import { LogoLoader } from '../../../../components';
import { DataTable, type ColumnDef } from '../../../../components/data-table/DataTable';
import { MobileCardRow } from '../../../../components/data-table/MobileCardRow';
import type { TransferHistoryEntry } from './types';
import { describeHistoryAction, formatNum, formatWhen } from './utils';

interface TransferHistoryListProps {
  entries: TransferHistoryEntry[];
  /** Server query in flight — shows a spinner instead of the empty state. */
  loading?: boolean;
}

const STATUS_KEY: Record<TransferHistoryEntry['status'], string> = {
  success: 'history.statuses.success',
  partial: 'history.statuses.partial',
  failed: 'history.statuses.failed',
  started: 'history.statuses.started',
};

const STATUS_COLOR: Record<TransferHistoryEntry['status'], 'success' | 'warning' | 'error' | 'info'> = {
  success: 'success',
  partial: 'warning',
  failed: 'error',
  started: 'info',
};

const statusChip = (t: (key: string) => string, status: TransferHistoryEntry['status']) => (
  <Chip
    label={t(STATUS_KEY[status])}
    size="small"
    color={STATUS_COLOR[status]}
    sx={{ height: 20, fontSize: 11, fontWeight: 700 }}
  />
);

const typeIcon = (type: TransferHistoryEntry['type']) =>
  type === 'import' ? <UploadIcon /> : type === 'security' ? <ShieldIcon /> : <DownloadIcon />;

const TransferHistoryList: React.FC<TransferHistoryListProps> = ({ entries, loading }) => {
  const theme = useTheme();
  const { t } = useTranslation('dataTransfer');

  const metaLine = (entry: TransferHistoryEntry) =>
    [
      entry.records === undefined ? null : t('history.recordsCount', { count: entry.records }),
      entry.by,
      formatWhen(entry.at),
      entry.jobId ? t('history.jobRef', { id: entry.jobId.slice(0, 8) }) : null,
      entry.error,
    ]
      .filter(Boolean)
      .join(' · ');

  const columns = useMemo<ColumnDef<TransferHistoryEntry>[]>(
    () => [
      {
        id: 'action',
        header: t('history.colAction'),
        accessorFn: (row) => describeHistoryAction(row, t),
        cell: ({ row }) => (
          <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, fontWeight: 700 }}>
            <Box
              sx={{
                width: 26,
                height: 26,
                borderRadius: 1.5,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                bgcolor: alpha(theme.palette.primary.main, 0.1),
                color: 'primary.main',
                '& svg': { fontSize: 16 },
              }}
            >
              {typeIcon(row.original.type)}
            </Box>
            {describeHistoryAction(row.original, t)}
          </Box>
        ),
      },
      {
        id: 'scope',
        header: t('history.colScope'),
        accessorFn: (row) => row.categories ?? '',
        cell: ({ row }) => {
          const entry = row.original;
          return (
            <Box sx={{ maxWidth: 280 }}>
              <Typography variant="body2" sx={{ fontSize: 12.5 }}>
                {entry.categories}
              </Typography>
              {entry.jobId && (
                <Tooltip title={entry.jobId}>
                  <Typography
                    variant="caption"
                    sx={{ color: 'text.secondary', fontFamily: 'monospace' }}
                  >
                    {t('history.jobRef', { id: entry.jobId.slice(0, 8) })}…
                  </Typography>
                </Tooltip>
              )}
              {entry.error && (
                <Typography variant="caption" sx={{ color: 'error.main', display: 'block' }}>
                  {entry.error}
                </Typography>
              )}
            </Box>
          );
        },
      },
      {
        id: 'records',
        header: t('history.colRecords'),
        accessorFn: (row) => row.records ?? -1,
        meta: { align: 'right' },
        cell: ({ row }) =>
          row.original.records === undefined ? '—' : formatNum(row.original.records),
      },
      {
        accessorKey: 'by',
        header: t('history.colBy'),
      },
      {
        accessorKey: 'at',
        header: t('history.colDate'),
        cell: ({ row }) => formatWhen(row.original.at),
      },
      {
        accessorKey: 'status',
        header: t('history.colStatus'),
        cell: ({ row }) => statusChip(t, row.original.status),
      },
    ],
    [t, theme.palette.primary.main],
  );

  return (
    <Paper
      elevation={0}
      sx={{
        borderRadius: 3,
        border: `1px solid ${theme.palette.divider}`,
        bgcolor: 'background.paper',
      }}
    >
      <Box sx={{ p: 2, borderBottom: `1px solid ${theme.palette.divider}` }}>
        <Typography sx={{ fontWeight: 800, fontSize: 15 }}>{t('history.title')}</Typography>
        <Typography variant="body2" sx={{ color: 'text.secondary', fontSize: 12.5 }}>
          {t('history.serverBacked')}
        </Typography>
      </Box>
      {entries.length === 0 ? (
        <Box sx={{ p: 6, textAlign: 'center', color: 'text.secondary' }}>
          {loading ? (
            <LogoLoader variant="inline" />
          ) : (
            <>
              <HistoryIcon sx={{ fontSize: 40, opacity: 0.4, mb: 1 }} />
              <Typography variant="body2">{t('history.empty')}</Typography>
            </>
          )}
        </Box>
      ) : (
        <DataTable
          data={entries}
          columns={columns}
          getRowId={(row) => row.id}
          tableProps={{ size: 'small' }}
          containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
          getRowProps={() => ({ hover: true })}
          mobileCardFlush
          renderMobileCard={(entry) => (
            <MobileCardRow
              title={describeHistoryAction(entry, t)}
              subtitle={entry.categories}
              meta={metaLine(entry)}
              status={statusChip(t, entry.status)}
            />
          )}
        />
      )}
    </Paper>
  );
};

export default TransferHistoryList;
