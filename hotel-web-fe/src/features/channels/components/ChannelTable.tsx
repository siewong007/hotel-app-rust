import { useMemo } from 'react';
import {
  Box,
  Button,
  Chip,
  IconButton,
  Tooltip,
} from '@mui/material';
import EditIcon from '@mui/icons-material/Edit';
import OpenInNewIcon from '@mui/icons-material/OpenInNew';
import PauseCircleIcon from '@mui/icons-material/PauseCircle';

import { DataTable, type ColumnDef } from '../../../components/data-table/DataTable';
import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { useTranslation } from '../../../i18n/useTranslation';
import { formatStatusLabel } from '../../../utils/formatters';
import { toNumber } from '../../../utils/currency';
import type { BookingChannel } from '../types';

interface Props {
  channels: BookingChannel[];
  canWrite: boolean;
  onOpen: (channel: BookingChannel) => void;
  onEdit: (channel: BookingChannel) => void;
  onDeactivate: (channel: BookingChannel) => void;
}

function commissionSummary(channel: BookingChannel, fallback: string): string {
  if (channel.default_commission_type === 'percentage') {
    return `${toNumber(channel.default_commission_value)}%`;
  }
  if (channel.default_commission_type === 'fixed_amount') {
    return `${toNumber(channel.default_commission_value)} / ${channel.default_commission_scope === 'per_night' ? 'night' : 'booking'}`;
  }
  return fallback;
}

export const ChannelTable = ({ channels, canWrite, onOpen, onEdit, onDeactivate }: Props) => {
  const { t, tOr } = useTranslation('channels');

  const statusChip = (channel: BookingChannel) => (
    <Chip
      size="small"
      label={channel.is_active ? t('status.active') : t('status.inactive')}
      color={channel.is_active ? 'success' : 'default'}
      variant={channel.is_active ? 'filled' : 'outlined'}
    />
  );

  const columns = useMemo<ColumnDef<BookingChannel>[]>(
    () => [
      {
        id: 'name',
        header: t('list.columns.name'),
        accessorFn: (row) => `${row.name}${row.abbreviation ? ` (${row.abbreviation})` : ''}`,
      },
      {
        id: 'channel_type',
        header: t('list.columns.type'),
        accessorFn: (row) => tOr(`types.${row.channel_type}`, formatStatusLabel(row.channel_type)),
      },
      {
        id: 'code',
        header: t('list.columns.code'),
        accessorFn: (row) => row.code ?? '—',
      },
      {
        id: 'commission',
        header: t('list.columns.commission'),
        accessorFn: (row) => commissionSummary(row, t('list.noCommission')),
      },
      {
        id: 'integration',
        header: t('list.columns.integration'),
        accessorFn: (row) =>
          tOr(`integration.${row.integration_mode}`, formatStatusLabel(row.integration_mode)),
      },
      {
        id: 'status',
        header: t('list.columns.status'),
        accessorFn: (row) => (row.is_active ? 1 : 0),
        cell: ({ row }) => statusChip(row.original),
      },
      {
        id: 'actions',
        header: t('list.columns.actions'),
        enableSorting: false,
        meta: { align: 'right', stopRowClick: true },
        cell: ({ row }) => {
          const channel = row.original;
          return (
            <>
              <Tooltip title={t('list.open')}>
                <IconButton size="small" onClick={() => onOpen(channel)}>
                  <OpenInNewIcon fontSize="small" />
                </IconButton>
              </Tooltip>
              {canWrite && (
                <>
                  <Tooltip title={t('list.edit')}>
                    <IconButton size="small" onClick={() => onEdit(channel)}>
                      <EditIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                  {channel.is_active && (
                    <Tooltip title={t('list.deactivate')}>
                      <IconButton size="small" onClick={() => onDeactivate(channel)}>
                        <PauseCircleIcon fontSize="small" />
                      </IconButton>
                    </Tooltip>
                  )}
                </>
              )}
            </>
          );
        },
      },
    ],
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [canWrite, onOpen, onEdit, onDeactivate, t],
  );

  return (
    <DataTable
      data={channels}
      columns={columns}
      getRowId={(row) => String(row.id)}
      tableProps={{ size: 'small' }}
      containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
      getRowProps={() => ({ hover: true })}
      mobileCardFlush
      mobileListProps={{ 'data-testid': 'channel-cards' } as React.ComponentProps<typeof Box>}
      renderMobileCard={(channel) => (
        <MobileCardRow
          title={`${channel.name}${channel.abbreviation ? ` (${channel.abbreviation})` : ''}`}
          subtitle={[
            tOr(`types.${channel.channel_type}`, formatStatusLabel(channel.channel_type)),
            channel.code,
          ]
            .filter(Boolean)
            .join(' · ')}
          meta={`${commissionSummary(channel, t('list.noCommission'))} · ${tOr(
            `integration.${channel.integration_mode}`,
            formatStatusLabel(channel.integration_mode),
          )}`}
          status={statusChip(channel)}
          onClick={() => onOpen(channel)}
          footer={
            canWrite ? (
              <>
                <Button size="small" startIcon={<EditIcon />} onClick={() => onEdit(channel)}>
                  {t('list.edit')}
                </Button>
                {channel.is_active && (
                  <Button
                    size="small"
                    color="warning"
                    startIcon={<PauseCircleIcon />}
                    onClick={() => onDeactivate(channel)}
                  >
                    {t('list.deactivate')}
                  </Button>
                )}
              </>
            ) : undefined
          }
        />
      )}
    />
  );
};
