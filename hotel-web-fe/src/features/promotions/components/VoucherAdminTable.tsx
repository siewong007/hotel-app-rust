import BlockIcon from '@mui/icons-material/Block';
import CheckIcon from '@mui/icons-material/Check';
import ConfirmationNumberOutlinedIcon from '@mui/icons-material/ConfirmationNumberOutlined';
import ContentCopyIcon from '@mui/icons-material/ContentCopy';
import VisibilityOutlinedIcon from '@mui/icons-material/VisibilityOutlined';
import {
  Box,
  Chip,
  IconButton,
  Stack,
  TablePagination,
  Tooltip,
  Typography,
} from '@mui/material';
import { useMemo, useState } from 'react';
import EmptyState from '../../../components/common/EmptyState';
import { DataTable, type ColumnDef } from '../../../components/data-table/DataTable';
import { useTranslation } from '../../../i18n';
import type { Voucher } from '../types';
import {
  formatPromotionDate,
  guestDisplayName,
  relativeExpiryLabel,
  voucherCodeLabel,
  voucherDisplayStatus,
  voucherSourceLabel,
} from '../utils';
import { VoucherStatusChip } from './VoucherStatusChip';

interface VoucherAdminTableProps {
  vouchers: Voucher[];
  total: number;
  page: number;
  pageSize: number;
  isLoading: boolean;
  canManage: boolean;
  isRevoking: boolean;
  onView: (voucher: Voucher) => void;
  onRevoke: (voucherId: number, displayCode: string) => void;
  onPageChange: (page: number) => void;
  onPageSizeChange: (pageSize: number) => void;
}

const SKELETON_ROWS = 5;

function CodeCell({ voucher }: { voucher: Voucher }) {
  const { t } = useTranslation('promotions');
  const [copied, setCopied] = useState(false);
  const label = voucherCodeLabel(voucher);

  const copy = async (event: React.MouseEvent) => {
    event.stopPropagation();
    try {
      await navigator.clipboard.writeText(label);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // Clipboard unavailable (non-secure context) — nothing useful to show.
    }
  };

  return (
    <Stack direction="row" spacing={0.5} sx={{ alignItems: 'center' }}>
      <Chip
        size="small"
        variant="outlined"
        label={label}
        sx={{
          height: 24,
          fontFamily: 'monospace',
          letterSpacing: '0.04em',
          '& .MuiChip-label': { px: 0.75 },
        }}
      />
      <Tooltip title={copied ? t('vouchers.copied') : t('vouchers.copyCode')}>
        <IconButton
          size="small"
          aria-label={copied ? t('vouchers.copied') : t('vouchers.copyCodeAria', { code: label })}
          onClick={copy}
        >
          {copied ? (
            <CheckIcon fontSize="small" color="success" />
          ) : (
            <ContentCopyIcon sx={{ fontSize: 16 }} />
          )}
        </IconButton>
      </Tooltip>
    </Stack>
  );
}

function ExpiryCell({ voucher }: { voucher: Voucher }) {
  const { t } = useTranslation('promotions');
  const expired = voucherDisplayStatus(voucher) === 'expired';
  const relative = relativeExpiryLabel(voucher.expires_at, t);
  return (
    <Box>
      <Typography variant="body2">
        {formatPromotionDate(voucher.expires_at) ?? '—'}
      </Typography>
      {relative ? (
        <Typography
          variant="caption"
          sx={{ color: expired ? 'error.main' : 'text.secondary' }}
        >
          {relative}
        </Typography>
      ) : null}
    </Box>
  );
}

function VoucherCardItem({
  voucher,
  onView,
}: {
  voucher: Voucher;
  onView: (voucher: Voucher) => void;
}) {
  const { t } = useTranslation('promotions');
  return (
    <Box
      onClick={() => onView(voucher)}
      role="button"
      tabIndex={0}
      onKeyDown={(event) => {
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault();
          onView(voucher);
        }
      }}
      sx={{
        p: 2,
        cursor: 'pointer',
        '&:focus-visible': { outline: '2px solid', outlineColor: 'primary.main' },
      }}
    >
      <Stack
        direction="row"
        sx={{ alignItems: 'center', justifyContent: 'space-between', gap: 1 }}
      >
        <CodeCell voucher={voucher} />
        <VoucherStatusChip voucher={voucher} />
      </Stack>
      <Stack spacing={0.25} sx={{ mt: 1.25 }}>
        <Typography variant="body2" sx={{ fontWeight: 600 }}>
          {guestDisplayName(voucher, t)}
        </Typography>
        <Typography variant="caption" sx={{ color: 'text.secondary' }}>
          {voucher.promotion_name}
        </Typography>
        <Typography
          variant="caption"
          sx={{
            color:
              voucherDisplayStatus(voucher) === 'expired'
                ? 'error.main'
                : 'text.secondary',
          }}
        >
          {relativeExpiryLabel(voucher.expires_at, t)}
        </Typography>
      </Stack>
    </Box>
  );
}

export function VoucherAdminTable({
  vouchers,
  total,
  page,
  pageSize,
  isLoading,
  canManage,
  isRevoking,
  onView,
  onRevoke,
  onPageChange,
  onPageSizeChange,
}: VoucherAdminTableProps) {
  const { t, tOr } = useTranslation('promotions');

  const columns = useMemo<ColumnDef<Voucher>[]>(
    () => [
      {
        id: 'code',
        header: t('vouchers.colVoucher'),
        accessorFn: (row) => voucherCodeLabel(row),
        cell: ({ row }) => <CodeCell voucher={row.original} />,
      },
      {
        accessorKey: 'promotion_name',
        header: t('vouchers.colOffer'),
        cell: ({ row }) => (
          <>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {row.original.promotion_name}
            </Typography>
            <Typography variant="caption" sx={{ color: 'text.secondary' }}>
              {row.original.promotion_slug}
            </Typography>
          </>
        ),
      },
      {
        id: 'guest',
        header: t('vouchers.colGuest'),
        accessorFn: (row) => guestDisplayName(row, t),
        cell: ({ row }) => (
          <Typography variant="body2">{guestDisplayName(row.original, t)}</Typography>
        ),
      },
      {
        id: 'status',
        header: t('vouchers.colStatus'),
        accessorFn: (row) => voucherDisplayStatus(row),
        cell: ({ row }) => <VoucherStatusChip voucher={row.original} />,
      },
      {
        accessorKey: 'expires_at',
        header: t('vouchers.colExpires'),
        cell: ({ row }) => <ExpiryCell voucher={row.original} />,
      },
      {
        id: 'source',
        header: t('vouchers.colSource'),
        accessorFn: (row) => voucherSourceLabel(row.source, tOr),
        cell: ({ row }) => (
          <Typography variant="body2">{voucherSourceLabel(row.original.source, tOr)}</Typography>
        ),
      },
      {
        accessorKey: 'created_at',
        header: t('vouchers.colIssued'),
        cell: ({ row }) => (
          <Typography variant="body2">
            {formatPromotionDate(row.original.created_at) ?? '—'}
          </Typography>
        ),
      },
      {
        id: 'actions',
        header: t('vouchers.colActions'),
        enableSorting: false,
        meta: { align: 'right', stopRowClick: true },
        cell: ({ row }) => {
          const voucher = row.original;
          const displayCode = voucherCodeLabel(voucher);
          const canRevoke =
            canManage &&
            voucher.status === 'available' &&
            voucherDisplayStatus(voucher) !== 'expired';
          return (
            <Stack direction="row" spacing={0.25} sx={{ justifyContent: 'flex-end' }}>
              <Tooltip title={t('vouchers.viewDetails')}>
                <IconButton
                  size="small"
                  aria-label={t('vouchers.viewVoucherAria', { code: displayCode })}
                  onClick={() => onView(voucher)}
                >
                  <VisibilityOutlinedIcon fontSize="small" />
                </IconButton>
              </Tooltip>
              {canRevoke ? (
                <Tooltip title={t('vouchers.revokeVoucher')}>
                  <IconButton
                    size="small"
                    color="error"
                    disabled={isRevoking}
                    aria-label={t('vouchers.revokeVoucher')}
                    onClick={() => onRevoke(voucher.id, displayCode)}
                  >
                    <BlockIcon fontSize="small" />
                  </IconButton>
                </Tooltip>
              ) : null}
            </Stack>
          );
        },
      },
    ],
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [canManage, isRevoking, onRevoke, onView, t],
  );

  return (
    <>
      <DataTable
        data={vouchers}
        columns={columns}
        loading={isLoading}
        loadingRowCount={SKELETON_ROWS}
        getRowId={(row) => String(row.id)}
        tableProps={{ size: 'small', sx: { minWidth: 960 } }}
        containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
        getRowProps={() => ({ hover: true })}
        onRowClick={onView}
        emptyMessage={
          <EmptyState
            icon={<ConfirmationNumberOutlinedIcon />}
            title={t('vouchers.empty')}
            description={t('vouchers.emptyHint')}
          />
        }
        mobileCardFlush
        renderMobileCard={(voucher) => <VoucherCardItem voucher={voucher} onView={onView} />}
      />
      <TablePagination
        component="div"
        count={total}
        page={page}
        rowsPerPage={pageSize}
        rowsPerPageOptions={[10, 25, 50]}
        onPageChange={(_, nextPage) => onPageChange(nextPage)}
        onRowsPerPageChange={(event) => onPageSizeChange(Number(event.target.value))}
        sx={{
          '& .MuiTablePagination-toolbar': {
            flexWrap: { xs: 'wrap', sm: 'nowrap' },
            justifyContent: { xs: 'flex-end', sm: 'normal' },
            px: { xs: 1, sm: 2 },
            gap: 0.5,
          },
          '& .MuiTablePagination-spacer': { display: { xs: 'none', sm: 'block' } },
        }}
      />
    </>
  );
}
