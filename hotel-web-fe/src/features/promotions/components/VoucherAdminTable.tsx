import BlockIcon from '@mui/icons-material/Block';
import CheckIcon from '@mui/icons-material/Check';
import ConfirmationNumberOutlinedIcon from '@mui/icons-material/ConfirmationNumberOutlined';
import ContentCopyIcon from '@mui/icons-material/ContentCopy';
import KeyOutlinedIcon from '@mui/icons-material/KeyOutlined';
import VisibilityOutlinedIcon from '@mui/icons-material/VisibilityOutlined';
import {
  Box,
  Checkbox,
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
  formatCurrencyAmount,
  formatPromotionDate,
  guestDisplayName,
  relativeExpiryLabel,
  voucherCodeLabel,
  voucherDisplayStatus,
  voucherKindLabel,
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
  selectedIds?: number[];
  onSelectionChange?: (ids: number[]) => void;
  onView: (voucher: Voucher) => void;
  onReveal?: (voucher: Voucher) => void;
  onRevoke: (voucherId: number, displayCode: string) => void;
  onPageChange: (page: number) => void;
  onPageSizeChange: (pageSize: number) => void;
}

const SKELETON_ROWS = 5;

function CodeCell({
  voucher,
  canManage,
  onReveal,
}: {
  voucher: Voucher;
  canManage: boolean;
  onReveal?: (voucher: Voucher) => void;
}) {
  const { t } = useTranslation('promotions');
  const [copied, setCopied] = useState(false);
  const label = voucherCodeLabel(voucher);
  const rawCode = voucher.code?.trim() || null;

  const copy = async (event: React.MouseEvent) => {
    event.stopPropagation();
    if (!rawCode) {
      if (canManage && onReveal) {
        onReveal(voucher);
      }
      return;
    }
    try {
      await navigator.clipboard.writeText(rawCode);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // Clipboard unavailable (non-secure context).
    }
  };

  const tooltipTitle = rawCode
    ? copied
      ? t('vouchers.copied')
      : t('vouchers.copyCode')
    : t('vouchers.revealAndCopy');

  return (
    <Stack direction="row" spacing={0.5} sx={{ alignItems: 'center' }}>
      <Chip
        size="small"
        variant="outlined"
        label={rawCode ?? label}
        sx={{
          height: 24,
          fontFamily: 'monospace',
          letterSpacing: '0.04em',
          '& .MuiChip-label': { px: 0.75 },
        }}
      />
      {rawCode || (canManage && onReveal) ? (
        <Tooltip title={tooltipTitle}>
          <IconButton
            size="small"
            aria-label={
              rawCode
                ? copied
                  ? t('vouchers.copied')
                  : t('vouchers.copyCodeAria', { code: rawCode })
                : t('vouchers.revealAndCopyAria', { code: label })
            }
            onClick={copy}
          >
            {copied ? (
              <CheckIcon fontSize="small" color="success" />
            ) : rawCode ? (
              <ContentCopyIcon sx={{ fontSize: 16 }} />
            ) : (
              <KeyOutlinedIcon sx={{ fontSize: 16 }} />
            )}
          </IconButton>
        </Tooltip>
      ) : null}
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
  canManage,
  onReveal,
  onView,
}: {
  voucher: Voucher;
  canManage: boolean;
  onReveal?: (voucher: Voucher) => void;
  onView: (voucher: Voucher) => void;
}) {
  const { t, tOr } = useTranslation('promotions');
  const hasBalance =
    voucher.voucher_kind === 'gift_card' ||
    voucher.voucher_kind === 'stored_value' ||
    voucher.initial_value != null;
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
        <CodeCell voucher={voucher} canManage={canManage} onReveal={onReveal} />
        <VoucherStatusChip voucher={voucher} />
      </Stack>
      <Stack spacing={0.25} sx={{ mt: 1.25 }}>
        <Typography variant="body2" sx={{ fontWeight: 600 }}>
          {guestDisplayName(voucher, t)}
        </Typography>
        <Typography variant="caption" sx={{ color: 'text.secondary' }}>
          {voucher.promotion_name} · {voucherKindLabel(voucher.voucher_kind, tOr)}
        </Typography>
        {hasBalance && voucher.remaining_balance != null ? (
          <Typography variant="caption" sx={{ color: 'primary.main', fontWeight: 600 }}>
            {t('vouchers.balanceSummary', {
              remaining: formatCurrencyAmount(
                voucher.remaining_balance,
                voucher.currency || 'USD',
              ),
              initial: formatCurrencyAmount(
                voucher.initial_value ?? voucher.remaining_balance,
                voucher.currency || 'USD',
              ),
            })}
          </Typography>
        ) : null}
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
  selectedIds = [],
  onSelectionChange,
  onView,
  onReveal,
  onRevoke,
  onPageChange,
  onPageSizeChange,
}: VoucherAdminTableProps) {
  const { t, tOr } = useTranslation('promotions');

  const selectable = canManage && Boolean(onSelectionChange);
  const pageIds = useMemo(() => vouchers.map((v) => v.id), [vouchers]);
  const allOnPageSelected =
    pageIds.length > 0 && pageIds.every((id) => selectedIds.includes(id));
  const someOnPageSelected =
    !allOnPageSelected && pageIds.some((id) => selectedIds.includes(id));

  const toggleAllOnPage = () => {
    if (!onSelectionChange) return;
    if (allOnPageSelected) {
      onSelectionChange(selectedIds.filter((id) => !pageIds.includes(id)));
    } else {
      const merged = new Set([...selectedIds, ...pageIds]);
      onSelectionChange(Array.from(merged));
    }
  };

  const toggleOne = (id: number) => {
    if (!onSelectionChange) return;
    if (selectedIds.includes(id)) {
      onSelectionChange(selectedIds.filter((item) => item !== id));
    } else {
      onSelectionChange([...selectedIds, id]);
    }
  };

  const columns = useMemo<ColumnDef<Voucher>[]>(
    () => [
      ...(selectable
        ? [
            {
              id: 'select',
              header: () => (
                <Checkbox
                  size="small"
                  checked={allOnPageSelected}
                  indeterminate={someOnPageSelected}
                  onChange={toggleAllOnPage}
                  slotProps={{ input: { 'aria-label': t('vouchers.selectAllOnPage') } }}
                />
              ),
              enableSorting: false,
              meta: { stopRowClick: true },
              cell: ({ row }: { row: { original: Voucher } }) => (
                <Checkbox
                  size="small"
                  checked={selectedIds.includes(row.original.id)}
                  onClick={(event) => event.stopPropagation()}
                  onChange={() => toggleOne(row.original.id)}
                  slotProps={{
                    input: {
                      'aria-label': t('vouchers.selectVoucherAria', {
                        code: voucherCodeLabel(row.original),
                      }),
                    },
                  }}
                />
              ),
            } as ColumnDef<Voucher>,
          ]
        : []),
      {
        id: 'code',
        header: t('vouchers.colVoucher'),
        accessorFn: (row) => voucherCodeLabel(row),
        cell: ({ row }) => (
          <CodeCell
            voucher={row.original}
            canManage={canManage}
            onReveal={onReveal}
          />
        ),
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
        id: 'kind_balance',
        header: t('vouchers.colKindBalance'),
        accessorFn: (row) => row.voucher_kind ?? 'promo',
        cell: ({ row }) => {
          const v = row.original;
          const kind = v.voucher_kind ?? 'promo';
          const showBalance =
            kind === 'gift_card' ||
            kind === 'stored_value' ||
            v.initial_value != null;
          const uses = v.uses_count ?? 0;
          const maxUses = v.max_uses ?? 1;
          return (
            <Stack spacing={0.25}>
              <Stack direction="row" spacing={0.5} sx={{ alignItems: 'center' }}>
                <Chip
                  size="small"
                  variant="outlined"
                  label={voucherKindLabel(kind, tOr)}
                />
                {maxUses > 1 ? (
                  <Typography variant="caption" sx={{ color: 'text.secondary' }}>
                    {t('vouchers.usesCount', { uses, max: maxUses })}
                  </Typography>
                ) : null}
              </Stack>
              {showBalance && v.remaining_balance != null ? (
                <Typography variant="caption" sx={{ fontWeight: 600 }}>
                  {formatCurrencyAmount(v.remaining_balance, v.currency || 'USD')}
                  {v.initial_value != null
                    ? ` / ${formatCurrencyAmount(v.initial_value, v.currency || 'USD')}`
                    : ''}
                </Typography>
              ) : null}
            </Stack>
          );
        },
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
    [allOnPageSelected, canManage, isRevoking, onReveal, onRevoke, onView, selectable, selectedIds, someOnPageSelected, t],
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
        renderMobileCard={(voucher) => (
          <VoucherCardItem
            voucher={voucher}
            canManage={canManage}
            onReveal={onReveal}
            onView={onView}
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
