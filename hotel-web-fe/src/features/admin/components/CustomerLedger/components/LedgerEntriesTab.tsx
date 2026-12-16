// "Ledger entries" tab body of the detail pane: search/status toolbar plus the
// paginated entries table with per-row actions.

import React, { useMemo } from 'react';
import {
  Box,
  Typography,
  TablePagination,
  TextField,
  Button,
  Chip,
  IconButton,
  InputAdornment,
  Stack,
  LinearProgress,
  Tooltip,
} from '@mui/material';
import {
  Close as CloseIcon,
  Edit as EditIcon,
  Payment as PaymentIcon,
  Print as PrintIcon,
  PictureAsPdf as PictureAsPdfIcon,
  Search as SearchIcon,
  Block as VoidIcon,
  OpenInNew as OpenInNewIcon,
} from '@mui/icons-material';
import type { OnChangeFn, SortingState } from '@tanstack/react-table';
import type { CustomerLedger, CustomerLedgerPayment } from '../../../../../types';
import type { EntryStatusFilter } from '../types';
import { formatDateForDisplay, getLedgerUiStatus, isLedgerVoided } from '../helpers';
import { LedgerStatusBadge } from '../StatusPill';
import { isPositiveMoney, toMoneyNumber } from '../../../../../utils/money';
import { LogoLoader } from '../../../../../components';
import { useIsPhone } from '../../../../../hooks/useIsPhone';
import { DataTable, type ColumnDef } from '../../../../../components/data-table/DataTable';
import { MobileCardRow } from '../../../../../components/data-table/MobileCardRow';
import { ActionsMenu } from '../../../../../components/common/ActionsMenu';
import { useTranslation } from '../../../../../i18n';
import type { SortPreset } from '../../../../../utils/sorting';

interface LedgerEntriesTabProps {
  search: string;
  onSearchChange: (value: string) => void;
  statusFilter: EntryStatusFilter;
  onStatusFilterChange: (value: EntryStatusFilter) => void;
  loading: boolean;
  entries: CustomerLedger[];
  entryCount: number;
  payments: Record<number, CustomerLedgerPayment[]>;
  total: number;
  page: number;
  onPageChange: (page: number) => void;
  pageSize: number;
  onPageSizeChange: (size: number) => void;
  sorting: SortingState;
  onSortingChange: OnChangeFn<SortingState>;
  defaultSorting: SortingState;
  loadingInvoice: boolean;
  onRecordPayment: (entry: CustomerLedger) => void;
  onViewInvoice: (entry: CustomerLedger) => void;
  onEdit: (entry: CustomerLedger) => void;
  onPrintReceipt: (entry: CustomerLedger) => void;
  onDownloadReceiptPdf?: (entry: CustomerLedger) => void;
  onVoid: (entry: CustomerLedger) => void;
  formatCurrency: (value: number) => string;
}

// Allow recording a payment whenever there is still an outstanding balance
// (and the entry isn't voided). Keyed off the balance-driven UI status so a
// settled entry locks at zero balance but automatically reopens — the action
// reappears — the moment its balance returns.
// Invoice-backed (booking) entries record payments inside the invoice itself,
// so the standalone Record Payment action is only offered for manual entries
// that have no invoice to collect against.
const canRecordPayment = (ledger: CustomerLedger) => {
  if (ledger.booking_id) return false;
  const uiStatus = getLedgerUiStatus(ledger);
  return uiStatus !== 'paid' && uiStatus !== 'voided';
};
const canViewInvoice = (ledger: CustomerLedger) => !!ledger.booking_id;
const canVoid = (ledger: CustomerLedger) => !isLedgerVoided(ledger);

const ENTRY_STATUS_OPTIONS = [
  { key: 'all', labelKey: 'common:field.all' },
  { key: 'draft', labelKey: 'status:ledger.draft' },
  { key: 'uninvoiced', labelKey: 'status:ledger.uninvoiced' },
  { key: 'outstanding', labelKey: 'status:ledger.outstanding' },
  { key: 'invoiced', labelKey: 'status:ledger.invoiced' },
  { key: 'paid', labelKey: 'status:ledger.paid' },
  { key: 'overdue', labelKey: 'status:ledger.overdue' },
  { key: 'voided', labelKey: 'status:ledger.voided' },
] as const;

const LedgerEntriesTab: React.FC<LedgerEntriesTabProps> = ({
  search,
  onSearchChange,
  statusFilter,
  onStatusFilterChange,
  loading,
  entries,
  entryCount,
  payments,
  total,
  page,
  onPageChange,
  pageSize,
  onPageSizeChange,
  sorting,
  onSortingChange,
  defaultSorting,
  loadingInvoice,
  onRecordPayment,
  onViewInvoice,
  onEdit,
  onPrintReceipt,
  onDownloadReceiptPdf,
  onVoid,
  formatCurrency,
}) => {
  const isPhone = useIsPhone();
  const { t } = useTranslation('finance');

  const columns = useMemo<ColumnDef<CustomerLedger>[]>(
    () => [
      {
        id: 'description',
        accessorKey: 'description',
        header: t('common:field.description'),
        meta: { sortKind: 'text' },
        cell: ({ row }) => {
          const entry = row.original;
          const receiptNumber = (payments[entry.id] || [])
            .map((payment) => payment.receipt_number)
            .filter(Boolean)[0];
          return (
            <>
              <Typography sx={{ fontWeight: 600, fontSize: 12.5, lineHeight: 1.3 }}>
                {entry.description}
              </Typography>
              <Typography
                sx={{
                  fontSize: 10.5,
                  color: 'text.secondary',
                  mt: 0.25,
                  fontFamily: '"JetBrains Mono", ui-monospace, monospace',
                }}
              >
                {entry.folio_number || `#${entry.id}`}
                {entry.room_number ? ` / Room ${entry.room_number}` : ''}
                {entry.expense_type ? ` / ${entry.expense_type}` : ''}
                {receiptNumber ? ` / Receipt ${receiptNumber}` : ''}
              </Typography>
            </>
          );
        },
      },
      {
        id: 'posting_date',
        header: t('ledger.field.stayLedgerDate'),
        accessorFn: (entry) => entry.posting_date || entry.created_at,
        meta: { sortKind: 'date' },
        cell: ({ row }) => (
          <Typography sx={{ color: 'text.secondary', fontSize: 11.5, whiteSpace: 'nowrap' }}>
            {formatDateForDisplay(row.original.posting_date || row.original.created_at)}
          </Typography>
        ),
      },
      {
        id: 'invoice_number',
        header: t('ledger.field.invoiceNumber'),
        accessorFn: (entry) => entry.invoice_number ?? '',
        meta: { sortKind: 'alphanumeric' },
        cell: ({ row }) => (
          <Typography
            sx={{
              color: row.original.invoice_number ? 'text.primary' : 'text.disabled',
              fontSize: 11.5,
            }}
          >
            {row.original.invoice_number || t('ledger.notInvoiced')}
          </Typography>
        ),
      },
      {
        id: 'status',
        header: t('common:field.status'),
        accessorFn: (entry) => getLedgerUiStatus(entry),
        meta: { sortKind: 'status' },
        cell: ({ row }) => <LedgerStatusBadge status={getLedgerUiStatus(row.original)} />,
      },
      {
        id: 'amount',
        header: t('common:field.amount'),
        accessorFn: (entry) => toMoneyNumber(entry.amount),
        meta: { align: 'right', sortKind: 'number' },
        cell: ({ row }) => (
          <Typography
            sx={{
              fontFamily: '"JetBrains Mono", ui-monospace, monospace',
              fontVariantNumeric: 'tabular-nums',
              fontWeight: 700,
              fontSize: 12,
              whiteSpace: 'nowrap',
            }}
          >
            {formatCurrency(toMoneyNumber(row.original.amount))}
          </Typography>
        ),
      },
      {
        id: 'paid_amount',
        header: t('ledger.col.paid'),
        accessorFn: (entry) => toMoneyNumber(entry.paid_amount),
        meta: { align: 'right', sortKind: 'number' },
        cell: ({ row }) => {
          const paid = toMoneyNumber(row.original.paid_amount);
          return (
            <Typography
              sx={{
                fontFamily: '"JetBrains Mono", ui-monospace, monospace',
                fontVariantNumeric: 'tabular-nums',
                fontWeight: 700,
                fontSize: 12,
                whiteSpace: 'nowrap',
                color: isPositiveMoney(paid) ? 'success.main' : 'text.secondary',
              }}
            >
              {formatCurrency(paid)}
            </Typography>
          );
        },
      },
      {
        id: 'balance_due',
        header: t('ledger.col.balance'),
        accessorFn: (entry) => toMoneyNumber(entry.balance_due),
        meta: { align: 'right', sortKind: 'number' },
        cell: ({ row }) => {
          const balance = toMoneyNumber(row.original.balance_due);
          return (
            <Typography
              sx={{
                fontFamily: '"JetBrains Mono", ui-monospace, monospace',
                fontVariantNumeric: 'tabular-nums',
                fontWeight: 700,
                fontSize: 12,
                whiteSpace: 'nowrap',
                color: isPositiveMoney(balance) ? 'error.main' : 'success.main',
              }}
            >
              {formatCurrency(balance)}
            </Typography>
          );
        },
      },
      {
        id: 'actions',
        header: '',
        enableSorting: false,
        meta: { stopRowClick: true },
        cell: ({ row }) => {
          const entry = row.original;
          return (
            <Box
              className="ledger-row-actions"
              sx={{
                display: 'inline-flex',
                gap: 0.25,
                opacity: { xs: 1, md: 0 },
                transition: 'opacity 120ms',
                '& .MuiIconButton-root': { p: 0.375 },
              }}
            >
              {canRecordPayment(entry) && (
                <Tooltip title={t('ledger.payment.record')} arrow>
                  <IconButton
                    size="small"
                    color="success"
                    aria-label={t('ledger.payment.record')}
                    onClick={() => onRecordPayment(entry)}
                  >
                    <PaymentIcon sx={{ fontSize: 16 }} />
                  </IconButton>
                </Tooltip>
              )}
              {canViewInvoice(entry) && (
                <Tooltip title={t('ledger.entries.viewInvoice')} arrow>
                  <span>
                    <IconButton
                      size="small"
                      aria-label={t('ledger.entries.viewInvoice')}
                      onClick={() => onViewInvoice(entry)}
                      disabled={loadingInvoice}
                    >
                      <OpenInNewIcon sx={{ fontSize: 16 }} />
                    </IconButton>
                  </span>
                </Tooltip>
              )}
              <Tooltip title={t('ledger.entries.editEntry')} arrow>
                <IconButton
                  size="small"
                  aria-label={t('ledger.entries.editEntry')}
                  onClick={() => onEdit(entry)}
                >
                  <EditIcon sx={{ fontSize: 16 }} />
                </IconButton>
              </Tooltip>
              <Tooltip title={t('ledger.entries.printReceipt')} arrow>
                <IconButton
                  size="small"
                  aria-label={t('ledger.entries.printReceipt')}
                  onClick={() => onPrintReceipt(entry)}
                >
                  <PrintIcon sx={{ fontSize: 16 }} />
                </IconButton>
              </Tooltip>
              {onDownloadReceiptPdf && (
                <Tooltip title={t('common:actions.downloadPdf')} arrow>
                  <IconButton
                    size="small"
                    aria-label={t('common:actions.downloadPdf')}
                    onClick={() => onDownloadReceiptPdf(entry)}
                  >
                    <PictureAsPdfIcon sx={{ fontSize: 16 }} />
                  </IconButton>
                </Tooltip>
              )}
              {canVoid(entry) && (
                <Tooltip title={t('ledger.entries.voidEntry')} arrow>
                  <IconButton
                    size="small"
                    aria-label={t('ledger.entries.voidEntry')}
                    color="error"
                    onClick={() => onVoid(entry)}
                  >
                    <VoidIcon sx={{ fontSize: 16 }} />
                  </IconButton>
                </Tooltip>
              )}
            </Box>
          );
        },
      },
    ],
    [formatCurrency, loadingInvoice, onDownloadReceiptPdf, onEdit, onPrintReceipt, onRecordPayment, onViewInvoice, onVoid, payments, t],
  );

  // Phone card footer: Record Payment keeps a dedicated button; the other
  // four row actions collapse into the shared ActionsMenu (BottomSheet on
  // phone). The same condition gates map to `hidden`/`disabled`/`destructive`
  // so nothing is offered that the desktop row would hide.
  const sortPresets = useMemo<SortPreset[]>(
    () => [
      {
        id: 'newest',
        label: t('ledgerSort.presets.newest'),
        sorting: defaultSorting,
      },
      {
        id: 'largest-balance',
        label: t('ledgerSort.presets.largestBalance'),
        sorting: [
          { id: 'balance_due', desc: true },
          { id: 'due_date', desc: false },
        ],
      },
      {
        id: 'due-soonest',
        label: t('ledgerSort.presets.dueSoonest'),
        sorting: [
          { id: 'due_date', desc: false },
          { id: 'balance_due', desc: true },
        ],
      },
      {
        id: 'status-amount',
        label: t('ledgerSort.presets.statusAmount'),
        sorting: [
          { id: 'status', desc: false },
          { id: 'amount', desc: true },
        ],
      },
    ],
    [defaultSorting, t],
  );

  const entryCardFooter = (entry: CustomerLedger, busy: boolean) => (
    <>
      {canRecordPayment(entry) && (
        <Button
          size="small"
          variant="contained"
          color="success"
          startIcon={<PaymentIcon sx={{ fontSize: 16 }} />}
          onClick={() => onRecordPayment(entry)}
          sx={{ textTransform: 'none', fontWeight: 600 }}
        >
          {t('ledger.entries.pay')}
        </Button>
      )}
      <ActionsMenu
        title={entry.description}
        triggerLabel={t('ledger.entries.actionsFor', { ref: entry.folio_number || `entry ${entry.id}` })}
        actions={[
          {
            id: 'view-invoice',
            label: t('ledger.entries.viewInvoice'),
            icon: <OpenInNewIcon fontSize="small" />,
            onClick: () => onViewInvoice(entry),
            disabled: busy,
            hidden: !canViewInvoice(entry),
          },
          {
            id: 'edit',
            label: t('ledger.entries.editEntry'),
            icon: <EditIcon fontSize="small" />,
            onClick: () => onEdit(entry),
          },
          {
            id: 'print',
            label: t('ledger.entries.printReceipt'),
            icon: <PrintIcon fontSize="small" />,
            onClick: () => onPrintReceipt(entry),
          },
          ...(onDownloadReceiptPdf
            ? [
                {
                  id: 'download-pdf',
                  label: t('common:actions.downloadPdf'),
                  icon: <PictureAsPdfIcon fontSize="small" />,
                  onClick: () => onDownloadReceiptPdf(entry),
                },
              ]
            : []),
          {
            id: 'void',
            label: t('ledger.entries.voidEntry'),
            icon: <VoidIcon fontSize="small" />,
            onClick: () => onVoid(entry),
            destructive: true,
            hidden: !canVoid(entry),
          },
        ]}
      />
    </>
  );

  const paginationEl = (
    <TablePagination
      component="div"
      count={total}
      page={page}
      onPageChange={(_, nextPage) => onPageChange(nextPage)}
      rowsPerPage={pageSize}
      rowsPerPageOptions={[10, 25, 50, 100]}
      onRowsPerPageChange={(event) => {
        onPageSizeChange(parseInt(event.target.value, 10));
      }}
      labelRowsPerPage={t('ledger.entries.perPage')}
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
  );

  return (
    <>
      {/* Toolbar: search + status segment */}
      <Box
        sx={{
          px: 1.5,
          py: 1,
          display: 'flex',
          alignItems: 'center',
          gap: 0.75,
          flexWrap: 'wrap',
          bgcolor: 'action.hover',
          borderBottom: '1px solid',
          borderColor: 'divider',
        }}
      >
        <TextField
          size="small"
          placeholder={t('ledger.entries.searchPlaceholder')}
          value={search}
          onChange={(e) => onSearchChange(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Escape' && search) {
              e.preventDefault();
              onSearchChange('');
            }
          }}
          slotProps={{
            input: {
              startAdornment: (
                <InputAdornment position="start">
                  <SearchIcon fontSize="small" sx={{ color: 'text.secondary' }} />
                </InputAdornment>
              ),
              endAdornment: search ? (
                <InputAdornment position="end">
                  <IconButton
                    size="small"
                    aria-label={t('ledger.entries.clearSearchAria')}
                    onClick={() => onSearchChange('')}
                    sx={{ p: 0.25 }}
                  >
                    <CloseIcon sx={{ fontSize: 14 }} />
                  </IconButton>
                </InputAdornment>
              ) : undefined,
              sx: { fontSize: 12 },
            },
          }}
          sx={{
            width: { xs: '100%', sm: 290 },
            flex: { sm: '1 1 275px' },
            maxWidth: { sm: 340 },
            bgcolor: 'background.paper',
          }}
        />
        {isPhone ? (
          // Phone: the 7 status filters become one horizontally scrollable
          // chip row (same pattern as BookingFiltersBar's chipsRow).
          <Stack
            direction="row"
            spacing={0.75}
            useFlexGap
            sx={{
              width: '100%',
              flexWrap: 'nowrap',
              overflowX: 'auto',
              mx: -1.5,
              px: 1.5,
              scrollbarWidth: 'none',
              '&::-webkit-scrollbar': { display: 'none' },
              '& .MuiChip-root': { flexShrink: 0 },
            }}
          >
            {ENTRY_STATUS_OPTIONS.map(s => (
              <Chip
                key={s.key}
                size="small"
                label={t(s.labelKey)}
                onClick={() => onStatusFilterChange(s.key as EntryStatusFilter)}
                variant={statusFilter === s.key ? 'filled' : 'outlined'}
                sx={{
                  height: 26,
                  fontSize: 11.5,
                  fontWeight: 600,
                  bgcolor: statusFilter === s.key ? 'text.primary' : 'background.paper',
                  color: statusFilter === s.key ? 'background.paper' : 'text.secondary',
                  borderColor: 'divider',
                  '&:hover, &:focus, &.Mui-focusVisible': {
                    bgcolor: statusFilter === s.key ? 'text.primary' : 'action.hover',
                    color: statusFilter === s.key ? 'background.paper' : 'text.primary',
                  },
                }}
              />
            ))}
          </Stack>
        ) : (
          <Box
            sx={{
              display: 'inline-flex',
              flexWrap: 'wrap',
              bgcolor: 'background.paper',
              border: '1px solid',
              borderColor: 'divider',
              borderRadius: 1,
              p: 0.25,
            }}
          >
            {ENTRY_STATUS_OPTIONS.map(s => (
              <Button
                key={s.key}
                size="small"
                onClick={() => onStatusFilterChange(s.key as EntryStatusFilter)}
                sx={{
                  minWidth: 0,
                  px: 0.7,
                  py: 0.25,
                  fontSize: 11,
                  fontWeight: 600,
                  color: statusFilter === s.key ? 'background.paper' : 'text.secondary',
                  bgcolor: statusFilter === s.key ? 'text.primary' : 'transparent',
                  borderRadius: 0.75,
                  '&:hover, &:focus, &.Mui-focusVisible': {
                    bgcolor: statusFilter === s.key ? 'text.primary' : 'action.hover',
                    color: statusFilter === s.key ? 'background.paper' : 'text.primary',
                  },
                }}
              >
                {t(s.labelKey)}
              </Button>
            ))}
          </Box>
        )}
      </Box>
      {loading && <LinearProgress sx={{ height: 2 }} />}
      {entries.length === 0 && loading ? (
        <LogoLoader variant="page" minHeight={160} />
      ) : entries.length === 0 ? (
        <Box sx={{ py: 8, px: 4, textAlign: 'center' }}>
          <Typography variant="body2" sx={{
            color: "text.secondary"
          }}>
            {entryCount === 0
              ? t('ledger.entries.emptyNone')
              : t('ledger.entries.emptyNoMatch')}
          </Typography>
        </Box>
      ) : (
        <Box>
          <DataTable
            data={entries}
            columns={columns}
            getRowId={(entry) => String(entry.id)}
            manualSorting
            sorting={sorting}
            onSortingChange={onSortingChange}
            defaultSorting={defaultSorting}
            sortPresets={sortPresets}
            showSortBar="always"
            tableProps={{
              size: 'small',
              stickyHeader: true,
              sx: {
                minWidth: 620,
                '& .MuiTableCell-root': { px: 0.75 },
                '& thead .MuiTableCell-root': {
                  fontSize: 10,
                  fontWeight: 700,
                  color: 'text.secondary',
                  letterSpacing: 0.5,
                  textTransform: 'uppercase',
                  bgcolor: 'action.hover',
                  py: 1,
                },
              },
            }}
            containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
            getRowProps={(entry) => ({
              hover: true,
              sx: {
                '&:hover .ledger-row-actions, &:focus-within .ledger-row-actions': { opacity: 1 },
                opacity: isLedgerVoided(entry) ? 0.6 : 1,
              },
            })}
            mobileCardFlush
            renderMobileCard={(entry) => {
              const balance = toMoneyNumber(entry.balance_due);
              const paid = toMoneyNumber(entry.paid_amount);
              const voided = isLedgerVoided(entry);
              const uiStatus = getLedgerUiStatus(entry);
              return (
                <Box sx={{ opacity: voided ? 0.6 : 1 }}>
                  <MobileCardRow
                    title={entry.description}
                    subtitle={`${entry.folio_number || `#${entry.id}`}${entry.room_number ? ` · ${t('ledger.roomWithNumber', { number: entry.room_number })}` : ''} · ${formatDateForDisplay(entry.posting_date || entry.created_at)}`}
                    wrapSubtitle
                    meta={`${entry.invoice_number || t('ledger.notInvoiced')} · ${isPositiveMoney(balance) ? t('ledger.metaDue', { amount: formatCurrency(balance) }) : t('ledger.metaPaid', { amount: formatCurrency(paid) })}`}
                    wrapMeta
                    status={<LedgerStatusBadge status={uiStatus} />}
                    footer={entryCardFooter(entry, loadingInvoice)}
                  />
                </Box>
              );
            }}
          />
          {paginationEl}
        </Box>
      )}
    </>
  );
};

export default LedgerEntriesTab;
