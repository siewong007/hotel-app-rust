import React, { useMemo } from 'react';
import { Box, Card, CardContent, CardHeader, Typography } from '@mui/material';

import { DataTable, type ColumnDef } from '../../../components/data-table/DataTable';
import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { formatCurrency } from '../../../utils/currency';
import { formatStatusLabel } from '../../../utils/formatters';
import { useTranslation } from '../../../i18n';
import type { RevenueChannelMix } from '../types';

interface ChannelMixTableProps {
  channels: RevenueChannelMix[];
}

/** Booking-creation-date attribution: which channels produced the revenue. */
const ChannelMixTable: React.FC<ChannelMixTableProps> = ({ channels }) => {
  const { t, tOr } = useTranslation('revenue');

  const columns = useMemo<ColumnDef<RevenueChannelMix>[]>(
    () => [
      {
        accessorKey: 'channel_name',
        header: t('channels.colChannel'),
      },
      {
        id: 'channel_type',
        header: t('common:field.type'),
        accessorFn: (row) =>
          tOr(`channelTypes.${row.channel_type}`, formatStatusLabel(row.channel_type)),
      },
      {
        accessorKey: 'bookings',
        header: t('channels.colBookings'),
        meta: { align: 'right' },
      },
      {
        id: 'net_revenue',
        header: t('channels.colNetRevenue'),
        accessorFn: (row) => Number.parseFloat(row.net_revenue) || 0,
        meta: { align: 'right' },
        cell: ({ row }) =>
          formatCurrency(Number.parseFloat(row.original.net_revenue) || 0),
      },
      {
        id: 'share_pct',
        header: t('channels.colShare'),
        accessorFn: (row) => Number.parseFloat(row.share_pct) || 0,
        meta: { align: 'right' },
        cell: ({ row }) =>
          `${(Number.parseFloat(row.original.share_pct) || 0).toFixed(1)}%`,
      },
    ],
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [t],
  );

  return (
    <Card>
      <CardHeader title={t('channels.title')} subheader={t('channels.subtitle')} />
      <CardContent sx={{ px: { xs: 0, sm: 2 }, '&:last-child': { pb: { xs: 1, sm: 2 } } }}>
        <DataTable
          data={channels}
          columns={columns}
          getRowId={(row) => String(row.channel_id ?? 'direct')}
          tableProps={{ size: 'small' }}
          containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
          emptyMessage={
            <Typography color="text.secondary" sx={{ px: 2 }}>
              {t('channels.empty')}
            </Typography>
          }
          mobileCardFlush
          renderMobileCard={(channel) => (
            <MobileCardRow
              title={channel.channel_name}
              subtitle={tOr(
                `channelTypes.${channel.channel_type}`,
                formatStatusLabel(channel.channel_type),
              )}
              wrapSubtitle
              meta={t('channels.mobileMeta', {
                count: channel.bookings,
                revenue: formatCurrency(Number.parseFloat(channel.net_revenue) || 0),
              })}
              wrapMeta
              status={
                <Typography variant="body2" sx={{ fontWeight: 700 }}>
                  {(Number.parseFloat(channel.share_pct) || 0).toFixed(1)}%
                </Typography>
              }
            />
          )}
        />
      </CardContent>
    </Card>
  );
};

export default ChannelMixTable;
