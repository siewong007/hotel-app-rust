import ConfirmationNumberOutlinedIcon from '@mui/icons-material/ConfirmationNumberOutlined';
import LayersOutlinedIcon from '@mui/icons-material/LayersOutlined';
import {
  Box,
  Button,
  Chip,
  Stack,
  TablePagination,
  Typography,
} from '@mui/material';
import { useMemo } from 'react';
import EmptyState from '../../../components/common/EmptyState';
import { DataTable, type ColumnDef } from '../../../components/data-table/DataTable';
import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { useTranslation } from '../../../i18n';
import type { VoucherBatch } from '../types';
import { formatCurrencyAmount, formatPromotionDate, voucherKindLabel } from '../utils';

interface VoucherBatchTableProps {
  batches: VoucherBatch[];
  total: number;
  page: number;
  pageSize: number;
  isLoading: boolean;
  onViewVouchers: (batch: VoucherBatch) => void;
  onPageChange: (page: number) => void;
  onPageSizeChange: (pageSize: number) => void;
}

export function VoucherBatchTable({
  batches,
  total,
  page,
  pageSize,
  isLoading,
  onViewVouchers,
  onPageChange,
  onPageSizeChange,
}: VoucherBatchTableProps) {
  const { t, tOr } = useTranslation('promotions');

  const columns = useMemo<ColumnDef<VoucherBatch>[]>(
    () => [
      {
        accessorKey: 'batch_code',
        header: t('batches.colBatch'),
        cell: ({ row }) => (
          <Stack spacing={0.25}>
            <Typography variant="body2" sx={{ fontWeight: 700, fontFamily: 'monospace' }}>
              {row.original.batch_code}
            </Typography>
            <Typography variant="caption" sx={{ color: 'text.secondary' }}>
              {row.original.prefix} · {formatPromotionDate(row.original.created_at) ?? '—'}
            </Typography>
          </Stack>
        ),
      },
      {
        accessorKey: 'promotion_name',
        header: t('vouchers.colOffer'),
        cell: ({ row }) => (
          <Stack spacing={0.25}>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {row.original.promotion_name}
            </Typography>
            <Typography variant="caption" sx={{ color: 'text.secondary' }}>
              {row.original.promotion_slug}
            </Typography>
          </Stack>
        ),
      },
      {
        id: 'kind',
        header: t('vouchers.colKindBalance'),
        accessorFn: (row) => row.voucher_kind,
        cell: ({ row }) => (
          <Stack spacing={0.25}>
            <Chip
              size="small"
              variant="outlined"
              label={voucherKindLabel(row.original.voucher_kind, tOr)}
            />
            {row.original.initial_value != null ? (
              <Typography variant="caption" sx={{ fontWeight: 600 }}>
                {formatCurrencyAmount(row.original.initial_value, row.original.currency)}
              </Typography>
            ) : null}
          </Stack>
        ),
      },
      {
        id: 'counts',
        header: t('batches.colCounts'),
        accessorFn: (row) => row.issued_count,
        cell: ({ row }) => {
          const b = row.original;
          return (
            <Stack direction="row" spacing={0.75} useFlexGap sx={{ flexWrap: 'wrap' }}>
              <Chip size="small" label={t('batches.issuedBadge', { count: b.issued_count })} />
              <Chip
                size="small"
                variant="outlined"
                color="success"
                label={t('batches.availableBadge', { count: b.available_count })}
              />
              {b.redeemed_count > 0 ? (
                <Chip
                  size="small"
                  variant="outlined"
                  label={t('batches.redeemedBadge', { count: b.redeemed_count })}
                />
              ) : null}
              {b.revoked_count > 0 ? (
                <Chip
                  size="small"
                  variant="outlined"
                  color="error"
                  label={t('batches.revokedBadge', { count: b.revoked_count })}
                />
              ) : null}
            </Stack>
          );
        },
      },
      {
        accessorKey: 'expires_at',
        header: t('vouchers.colExpires'),
        cell: ({ row }) => (
          <Typography variant="body2">
            {formatPromotionDate(row.original.expires_at) ?? t('vouchers.noExpiry')}
          </Typography>
        ),
      },
      {
        id: 'actions',
        header: t('vouchers.colActions'),
        enableSorting: false,
        meta: { align: 'right', stopRowClick: true },
        cell: ({ row }) => (
          <Button
            size="small"
            variant="outlined"
            startIcon={<ConfirmationNumberOutlinedIcon />}
            onClick={() => onViewVouchers(row.original)}
          >
            {t('campaigns.viewVouchers')}
          </Button>
        ),
      },
    ],
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [onViewVouchers, t],
  );

  return (
    <>
      <DataTable
        data={batches}
        columns={columns}
        loading={isLoading}
        loadingRowCount={4}
        getRowId={(row) => String(row.id)}
        tableProps={{ size: 'small', sx: { minWidth: 880 } }}
        containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
        emptyMessage={
          <EmptyState
            icon={<LayersOutlinedIcon />}
            title={t('batches.empty')}
            description={t('batches.emptyHint')}
          />
        }
        mobileCardFlush
        renderMobileCard={(batch) => (
          <MobileCardRow
            title={batch.batch_code}
            subtitle={`${batch.promotion_name} · ${voucherKindLabel(batch.voucher_kind, tOr)}`}
            wrapSubtitle
            meta={t('batches.mobileMeta', {
              issued: batch.issued_count,
              available: batch.available_count,
              redeemed: batch.redeemed_count,
            })}
            status={
              <Button
                size="small"
                variant="outlined"
                onClick={() => onViewVouchers(batch)}
              >
                {t('campaigns.viewVouchers')}
              </Button>
            }
          />
        )}
      />
      <TablePagination
        component="div"
        count={total}
        page={page}
        rowsPerPage={pageSize}
        rowsPerPageOptions={[10, 25, 50]}
        onPageChange={(_, nextPage) => onPageChange(nextPage)}
        onRowsPerPageChange={(event) => onPageSizeChange(Number(event.target.value))}
      />
    </>
  );
}
