import React, { useState } from 'react';
import {
  Alert,
  AlertTitle,
  Box,
  Button,
  Chip,
  CircularProgress,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Paper,
  TablePagination,
  Tab,
  Tabs,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import CheckCircleOutlineIcon from '@mui/icons-material/CheckCircleOutlined';
import UploadFileOutlinedIcon from '@mui/icons-material/UploadFileOutlined';
import DescriptionOutlinedIcon from '@mui/icons-material/DescriptionOutlined';
import { PaymentApprovalsService, PendingPaymentEntry } from '../../../api';
import { formatCurrency } from '../../../utils/currency';
import { formatStatusLabel } from '../../../utils/formatters';
import { useAuth } from '../../../auth/AuthContext';
import { DataTable, type ColumnDef } from '../../../components/data-table/DataTable';
import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { LogoLoader } from '../../../components';
import PageHeader from '../../../components/common/PageHeader';
import { useIsPhone } from '../../../hooks/useIsPhone';
import {
  useApprovePayment,
  usePendingPayments,
  usePaymentApprovalHistory,
  usePaypalConflictEvents,
  useRejectPayment,
  useRequestPaymentReceipt,
} from '../hooks/usePaymentApprovalsQueries';
import { receiptAsPdf } from '../utils/paymentReceiptPdf';
import { useTranslation, statusLabel } from '../../../i18n';
import { formatHotelDate, formatHotelDateTime } from '../../../utils/date';
import { Link } from '../../../router';
import ApprovePaymentDialog from './ApprovePaymentDialog';
import { canRejectPaymentClaim } from '../utils/paymentApprovals';

const CONFLICT_EVENTS_SHOWN = 10;

function statusColor(status: string): 'default' | 'warning' | 'success' | 'error' {
  switch (status) {
    case 'pending':
    case 'processing':
      return 'warning';
    case 'completed':
      return 'success';
    case 'void':
    case 'failed':
      return 'error';
    default:
      return 'default';
  }
}

const PaymentApprovalsPage: React.FC = () => {
  const { t, tOr } = useTranslation('admin');
  const isPhone = useIsPhone();
  const { hasPermission } = useAuth();
  const [page, setPage] = useState(0);
  const [pageSize, setPageSize] = useState(25);
  const [view, setView] = useState<'pending' | 'history'>('pending');
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<string | null>(null);
  const [receiptTarget, setReceiptTarget] = useState<PendingPaymentEntry | null>(null);
  const [receiptMessage, setReceiptMessage] = useState('');
  const [receiptPreview, setReceiptPreview] = useState<{ url: string; bookingNumber: string; file: Blob } | null>(null);
  const [rejectTarget, setRejectTarget] = useState<PendingPaymentEntry | null>(null);
  const [approveTarget, setApproveTarget] = useState<PendingPaymentEntry | null>(null);
  const [rejectionReason, setRejectionReason] = useState('');

  const pendingQuery = usePendingPayments({ page: page + 1, pageSize });
  const historyQuery = usePaymentApprovalHistory({ page: page + 1, pageSize }, view === 'history');

  const approveMutation = useApprovePayment();
  const rejectMutation = useRejectPayment();
  const receiptMutation = useRequestPaymentReceipt();

  // Same permission this page's own data already requires (payments:read,
  // routes/payments.rs). The banner reads the narrow paypal-conflicts
  // endpoint rather than audit-logs, so approvers without audit:read still
  // see conflicts — previously the banner was invisible to exactly the staff
  // it exists for.
  const canViewConflicts = hasPermission('payments:read');
  // Approvers hold payments:read without audit:read — the link renders only
  // for those who can actually open the log.
  const canReadAudit = hasPermission('audit:read');
  const conflictQuery = usePaypalConflictEvents(canViewConflicts);
  const conflictEvents = conflictQuery.data?.events ?? [];
  const conflictTotal = conflictQuery.data?.total ?? 0;

  const activeQuery = view === 'pending' ? pendingQuery : historyQuery;
  const items = activeQuery.data?.items ?? [];
  const total = activeQuery.data?.total ?? 0;
  const loading = activeQuery.isPending;
  const queryError = activeQuery.error;
  const effectiveError =
    error || (queryError instanceof Error ? queryError.message : null);

  const paginationEl = (
    <TablePagination
      component="div"
      count={total}
      page={page}
      onPageChange={(_, newPage) => setPage(newPage)}
      rowsPerPage={pageSize}
      rowsPerPageOptions={[10, 25, 50, 100]}
      onRowsPerPageChange={(event) => {
        setPageSize(parseInt(event.target.value, 10));
        setPage(0);
      }}
      labelRowsPerPage={t('paymentApprovals.perPage')}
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

  // Approve never fires on one click: it opens a confirmation that shows the
  // guest, booking, amount and whether proof was uploaded.
  const openApproveDialog = (entry: PendingPaymentEntry) => {
    setError(null);
    setSuccess(null);
    setApproveTarget(entry);
  };

  const handleApprove = async (entry: PendingPaymentEntry) => {
    setError(null);
    setSuccess(null);
    try {
      await approveMutation.mutateAsync(entry.id);
      setSuccess(t('paymentApprovals.toast.approved', { ref: entry.booking_number ?? entry.booking_id }));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : t('paymentApprovals.errors.approve'));
    } finally {
      setApproveTarget(null);
    }
  };

  const formatStay = (entry: PendingPaymentEntry) =>
    entry.check_in_date
      ? t('paymentApprovals.stayRange', {
          from: formatHotelDate(entry.check_in_date),
          to: formatHotelDate(entry.check_out_date),
        })
      : '—';

  // In the pending queue, a booking staff already moved on by hand (e.g.
  // confirmed) is highlighted: its claim can still be approved, not rejected.
  const renderBookingStatus = (entry: PendingPaymentEntry) => {
    if (!entry.booking_status) return null;
    const label = statusLabel(t, 'booking', entry.booking_status);
    const handledByStaff = view === 'pending' && !canRejectPaymentClaim(entry.booking_status);
    const chip = (
      <Chip
        size="small"
        label={label}
        variant={handledByStaff ? 'filled' : 'outlined'}
        color={handledByStaff ? 'warning' : 'default'}
      />
    );
    return handledByStaff ? (
      <Tooltip title={t('paymentApprovals.bookingHandledTooltip', { status: label })}>
        {chip}
      </Tooltip>
    ) : chip;
  };

  const renderRejectButton = (entry: PendingPaymentEntry, isBusy: boolean, isPaypal: boolean) => {
    const rejectBlocked = !canRejectPaymentClaim(entry.booking_status);
    const button = (
      <Button
        size="small"
        color="error"
        variant="outlined"
        disabled={isBusy || rejectBlocked}
        onClick={() => openRejectDialog(entry)}
      >
        {isPaypal ? t('paymentApprovals.cancelPaypal') : t('paymentApprovals.reject')}
      </Button>
    );
    if (!rejectBlocked) return button;
    // A disabled button fires no pointer events; the span keeps the tooltip
    // reachable so staff learn why Reject is unavailable.
    return (
      <Tooltip
        title={t('paymentApprovals.rejectBlockedTooltip', {
          status: statusLabel(t, 'booking', entry.booking_status),
        })}
      >
        <span>{button}</span>
      </Tooltip>
    );
  };

  const openReceiptDialog = (entry: PendingPaymentEntry) => {
    setError(null);
    setSuccess(null);
    setReceiptMessage('');
    setReceiptTarget(entry);
  };

  const handleRequestReceipt = async () => {
    if (!receiptTarget) return;
    setError(null);
    setSuccess(null);
    try {
      await receiptMutation.mutateAsync({
        paymentId: receiptTarget.id,
        message: receiptMessage.trim() || undefined,
      });
      setSuccess(t('paymentApprovals.toast.receiptRequested', { ref: receiptTarget.booking_number ?? receiptTarget.booking_id }));
      setReceiptTarget(null);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : t('paymentApprovals.errors.requestReceipt'));
    }
  };

  const openRejectDialog = (entry: PendingPaymentEntry) => {
    setError(null);
    setSuccess(null);
    setRejectionReason('');
    setRejectTarget(entry);
  };

  const handleReject = async () => {
    if (!rejectTarget || !rejectionReason.trim()) return;
    setError(null);
    setSuccess(null);
    try {
      await rejectMutation.mutateAsync({
        paymentId: rejectTarget.id,
        reason: rejectionReason.trim(),
      });
      setSuccess(
        rejectTarget.payment_method === 'paypal'
          ? t('paymentApprovals.toast.paypalCancelled', { ref: rejectTarget.booking_number ?? rejectTarget.booking_id })
          : t('paymentApprovals.toast.rejected', { ref: rejectTarget.booking_number ?? rejectTarget.booking_id }),
      );
      setRejectTarget(null);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : t('paymentApprovals.errors.reject'));
    }
  };

  const handleViewReceipt = async (entry: PendingPaymentEntry) => {
    setError(null);
    try {
      const blob = await PaymentApprovalsService.downloadReceipt(entry.id);
      const pdf = await receiptAsPdf(blob);
      const url = URL.createObjectURL(pdf);
      setReceiptPreview({
        url,
        bookingNumber: entry.booking_number ?? String(entry.booking_id),
        file: blob,
      });
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : t('paymentApprovals.errors.openReceipt'));
    }
  };

  const closeReceiptPreview = () => {
    if (receiptPreview) URL.revokeObjectURL(receiptPreview.url);
    setReceiptPreview(null);
  };

  const downloadReceipt = () => {
    if (!receiptPreview) return;
    const extensionByType: Record<string, string> = {
      'application/pdf': 'pdf',
      'image/jpeg': 'jpg',
      'image/png': 'png',
      'image/webp': 'webp',
    };
    const extension = extensionByType[receiptPreview.file.type] ?? 'bin';
    const url = URL.createObjectURL(receiptPreview.file);
    const link = document.createElement('a');
    link.href = url;
    const safeBookingNumber = receiptPreview.bookingNumber.replace(/[^a-zA-Z0-9_-]/g, '_');
    link.download = `payment-receipt-${safeBookingNumber}.${extension}`;
    document.body.appendChild(link);
    link.click();
    link.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 0);
  };

  return (
    <Box sx={{ p: { xs: 0, md: 3 } }}>
      <PageHeader
        title={t('paymentApprovals.title')}
        subtitle={t('paymentApprovals.subtitle')}
        sx={{ mb: 3 }}
      />
      {canViewConflicts && conflictEvents.length > 0 && (
        <Alert severity="warning" sx={{ mb: 3 }}>
          <AlertTitle>
            {t('paymentApprovals.conflicts.title', { count: conflictTotal })}
          </AlertTitle>
          <Typography variant="body2" sx={{ mb: 1 }}>
            {t('paymentApprovals.conflicts.body')}
          </Typography>
          <Box component="ul" sx={{ m: 0, pl: 2.5 }}>
            {conflictEvents.slice(0, CONFLICT_EVENTS_SHOWN).map((event) => {
              const details = (event.details ?? {}) as Record<string, unknown>;
              const bookingId = details.booking_id;
              const reason = details.reason;
              return (
                <Box component="li" key={event.id}>
                  <Typography variant="body2">
                    {t('paymentApprovals.conflicts.eventLine', { at: formatHotelDateTime(event.created_at), id: event.resource_id ?? '—' })}
                    {typeof bookingId === 'number' || typeof bookingId === 'string'
                      ? `, ${t('paymentApprovals.conflicts.bookingRef', { id: bookingId })}`
                      : ''}
                    {typeof reason === 'string' ? `: ${reason}` : ''}
                  </Typography>
                </Box>
              );
            })}
          </Box>
          {conflictTotal > Math.min(conflictEvents.length, CONFLICT_EVENTS_SHOWN) && (
            <Typography variant="caption" sx={{
              color: "text.secondary"
            }}>
              {t('paymentApprovals.conflicts.showing', { shown: Math.min(conflictEvents.length, CONFLICT_EVENTS_SHOWN), total: conflictTotal })}{' '}
              {canReadAudit ? (
                <Link to="/audit-log?q=paypal">{t('paymentApprovals.conflicts.viewAuditLog')}</Link>
              ) : (
                t('paymentApprovals.conflicts.viewAuditLog')
              )}
            </Typography>
          )}
        </Alert>
      )}
      <Tabs value={view} onChange={(_, value: 'pending' | 'history') => { setView(value); setPage(0); }} sx={{ mb: 2 }}>
        <Tab value="pending" label={t('paymentApprovals.tabs.pending')} />
        <Tab value="history" label={t('paymentApprovals.tabs.history')} />
      </Tabs>
      {effectiveError && (
        <Alert severity="error" sx={{ mb: 2 }} onClose={() => setError(null)}>
          {effectiveError}
        </Alert>
      )}
      {success && (
        <Alert severity="success" sx={{ mb: 2 }} onClose={() => setSuccess(null)}>
          {success}
        </Alert>
      )}
      {loading ? (
        <LogoLoader variant="page" />
      ) : items.length === 0 ? (
        <Alert severity="info">{view === 'pending' ? t('paymentApprovals.empty.pending') : t('paymentApprovals.empty.history')}</Alert>
      ) : (
        <Paper variant="outlined" component="div" sx={{ overflow: 'hidden' }}>
          <DataTable
            data={items}
            getRowId={(entry) => String(entry.id)}
            getRowProps={() => ({ hover: true })}
            containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
            mobileCardFlush
            columns={[
              {
                id: 'booking',
                header: t('paymentApprovals.col.booking'),
                accessorFn: (entry) => entry.booking_number ?? `#${entry.booking_id}`,
              },
              {
                id: 'guest',
                header: t('paymentApprovals.col.guest'),
                accessorFn: (entry) => entry.guest_name ?? '—',
              },
              {
                id: 'stay',
                header: t('paymentApprovals.col.stay'),
                accessorFn: (entry) => formatStay(entry),
                cell: ({ row }) => (
                  <Box component="span" sx={{ whiteSpace: 'nowrap' }}>
                    {formatStay(row.original)}
                  </Box>
                ),
              },
              {
                id: 'room',
                header: t('paymentApprovals.col.room'),
                accessorFn: (entry) => entry.room_number ?? '—',
              },
              {
                id: 'bookingStatus',
                header: t('paymentApprovals.col.bookingStatus'),
                accessorFn: (entry) => entry.booking_status ?? '',
                cell: ({ row }) => renderBookingStatus(row.original) ?? '—',
              },
              {
                id: 'amount',
                header: t('common:field.amount'),
                accessorFn: (entry) => Number(entry.amount) || 0,
                meta: { align: 'right' },
                cell: ({ row }) => formatCurrency(row.original.amount),
              },
              {
                id: 'method',
                header: t('paymentApprovals.col.method'),
                accessorFn: (entry) =>
                  tOr(
                    `finance:ledger.paymentMethod.${entry.payment_method}`,
                    formatStatusLabel(entry.payment_method),
                  ),
              },
              {
                accessorKey: 'created_at',
                header: t('paymentApprovals.col.submitted'),
                cell: ({ row }) => formatHotelDateTime(row.original.created_at),
              },
              {
                accessorKey: 'status',
                header: t('common:field.status'),
                cell: ({ row }) => (
                  <Chip
                    label={statusLabel(t, 'payment', row.original.status)}
                    size="small"
                    color={statusColor(row.original.status)}
                  />
                ),
              },
              ...(view === 'history'
                ? [
                    {
                      accessorKey: 'processed_at',
                      header: t('paymentApprovals.col.reviewed'),
                      cell: ({ row }) => {
                        const entry = row.original;
                        return (
                          <>
                            {entry.processed_at ? formatHotelDateTime(entry.processed_at) : '—'}
                            {entry.processed_by_name ? (
                              <Typography variant="caption" sx={{ display: 'block' }}>
                                {entry.processed_by_name}
                              </Typography>
                            ) : null}
                            {entry.decision_reason ? (
                              <Typography variant="caption" sx={{ display: 'block' }}>
                                {entry.decision_reason}
                              </Typography>
                            ) : null}
                          </>
                        );
                      },
                    } satisfies ColumnDef<PendingPaymentEntry>,
                  ]
                : []),
              {
                id: 'receipt',
                header: t('paymentApprovals.receipt'),
                enableSorting: false,
                cell: ({ row }) =>
                  row.original.receipt_file_available ? (
                    <Button
                      size="small"
                      startIcon={<DescriptionOutlinedIcon />}
                      onClick={() => void handleViewReceipt(row.original)}
                    >
                      {t('common:actions.view')}
                    </Button>
                  ) : (
                    '—'
                  ),
              },
              {
                id: 'actions',
                header: t('common:field.actions'),
                enableSorting: false,
                meta: { align: 'right', stopRowClick: true },
                cell: ({ row }) => {
                  const entry = row.original;
                  const isPaypal = entry.payment_method === 'paypal';
                  const isBusy =
                    (approveMutation.isPending && approveMutation.variables === entry.id) ||
                    (rejectMutation.isPending && rejectMutation.variables?.paymentId === entry.id) ||
                    (receiptMutation.isPending && receiptMutation.variables?.paymentId === entry.id);
                  if (view === 'history') return '—';
                  return (
                    <>
                      {!isPaypal ? (
                        <Button
                          size="small"
                          color="success"
                          variant="outlined"
                          startIcon={
                            isBusy && approveMutation.isPending ? (
                              <CircularProgress size={16} color="inherit" />
                            ) : (
                              <CheckCircleOutlineIcon />
                            )
                          }
                          disabled={isBusy}
                          onClick={() => openApproveDialog(entry)}
                          sx={{ mr: 1 }}
                        >
                          {t('paymentApprovals.approve')}
                        </Button>
                      ) : null}
                      {entry.payment_method === 'bank_transfer' ? (
                        <Button
                          size="small"
                          variant="outlined"
                          startIcon={<UploadFileOutlinedIcon />}
                          disabled={isBusy}
                          onClick={() => openReceiptDialog(entry)}
                          sx={{ mr: 1 }}
                        >
                          {entry.receipt_uploaded
                            ? t('paymentApprovals.receiptUploaded')
                            : entry.receipt_requested
                              ? t('paymentApprovals.requestAgain')
                              : t('paymentApprovals.requestReceipt')}
                        </Button>
                      ) : null}
                      {renderRejectButton(entry, isBusy, isPaypal)}
                    </>
                  );
                },
              },
            ] as ColumnDef<PendingPaymentEntry>[]}
            renderMobileCard={(entry) => {
              const isPaypal = entry.payment_method === 'paypal';
              const isBusy =
                (approveMutation.isPending && approveMutation.variables === entry.id) ||
                (rejectMutation.isPending && rejectMutation.variables?.paymentId === entry.id) ||
                (receiptMutation.isPending && receiptMutation.variables?.paymentId === entry.id);
              return (
                <MobileCardRow
                  title={entry.guest_name ?? entry.booking_number ?? `#${entry.booking_id}`}
                  subtitle={`${entry.booking_number ?? `#${entry.booking_id}`} · ${formatCurrency(entry.amount)} · ${tOr(`finance:ledger.paymentMethod.${entry.payment_method}`, formatStatusLabel(entry.payment_method))}`}
                  wrapSubtitle
                  meta={[
                    formatStay(entry),
                    entry.room_number ? t('paymentApprovals.roomLabel', { room: entry.room_number }) : null,
                    t('paymentApprovals.submittedAt', { at: formatHotelDateTime(entry.created_at) }),
                    view === 'history' && entry.processed_at
                      ? t('paymentApprovals.reviewedAt', { at: formatHotelDateTime(entry.processed_at) })
                      : null,
                  ].filter(Boolean).join(' · ')}
                  wrapMeta
                  onClick={view !== 'history' && !isPaypal ? () => openApproveDialog(entry) : entry.receipt_file_available ? () => void handleViewReceipt(entry) : undefined}
                  status={
                    <Box sx={{ display: 'flex', flexDirection: 'column', alignItems: 'flex-end', gap: 0.5 }}>
                      <Chip label={statusLabel(t, 'payment', entry.status)} size="small" color={statusColor(entry.status)} />
                      {renderBookingStatus(entry)}
                    </Box>
                  }
                  footer={
                    <>
                      {entry.receipt_file_available ? (
                        <Button
                          size="small"
                          startIcon={<DescriptionOutlinedIcon />}
                          onClick={() => void handleViewReceipt(entry)}
                        >
                          {t('paymentApprovals.receipt')}
                        </Button>
                      ) : null}
                      {view !== 'history' ? (
                        <>
                          {!isPaypal ? (
                            <Button
                              size="small"
                              color="success"
                              variant="outlined"
                              startIcon={
                                isBusy && approveMutation.isPending ? (
                                  <CircularProgress size={16} color="inherit" />
                                ) : (
                                  <CheckCircleOutlineIcon />
                                )
                              }
                              disabled={isBusy}
                              onClick={() => openApproveDialog(entry)}
                            >
                              {t('paymentApprovals.approve')}
                            </Button>
                          ) : null}
                          {entry.payment_method === 'bank_transfer' ? (
                            <Button
                              size="small"
                              variant="outlined"
                              startIcon={<UploadFileOutlinedIcon />}
                              disabled={isBusy}
                              onClick={() => openReceiptDialog(entry)}
                            >
                              {entry.receipt_uploaded ? t('paymentApprovals.receiptUploaded') : entry.receipt_requested ? t('paymentApprovals.requestAgain') : t('paymentApprovals.requestReceipt')}
                            </Button>
                          ) : null}
                          {renderRejectButton(entry, isBusy, isPaypal)}
                        </>
                      ) : null}
                    </>
                  }
                />
              );
            }}
          />
          {paginationEl}
        </Paper>
      )}
      <ApprovePaymentDialog
        entry={approveTarget}
        isApproving={approveMutation.isPending}
        onCancel={() => setApproveTarget(null)}
        onConfirm={(entry) => void handleApprove(entry)}
        onViewReceipt={(entry) => void handleViewReceipt(entry)}
      />
      <Dialog open={Boolean(receiptTarget)} onClose={() => setReceiptTarget(null)} maxWidth="sm" fullWidth fullScreen={isPhone}>
        <DialogTitle>{receiptTarget?.receipt_requested ? t('paymentApprovals.receiptDialog.titleAgain') : t('paymentApprovals.receiptDialog.title')}</DialogTitle>
        <DialogContent>
          <Typography sx={{ mb: 2 }}>
            {t('paymentApprovals.receiptDialog.bodyStart')}{' '}
            <strong>{receiptTarget?.booking_number ?? receiptTarget?.booking_id}</strong>{t('paymentApprovals.receiptDialog.bodyEnd')}
          </Typography>
          <TextField
            autoFocus
            fullWidth
            multiline
            minRows={3}
            label={t('paymentApprovals.receiptDialog.messageLabel')}
            placeholder={t('paymentApprovals.receiptDialog.messagePlaceholder')}
            value={receiptMessage}
            onChange={(event) => setReceiptMessage(event.target.value)}
          />
        </DialogContent>
        <DialogActions sx={{ pb: 'calc(12px + var(--sab, 0px))' }}>
          <Button onClick={() => setReceiptTarget(null)}>{t('common:actions.cancel')}</Button>
          <Button
            variant="contained"
            disabled={receiptMutation.isPending}
            onClick={() => void handleRequestReceipt()}
          >
            {receiptTarget?.receipt_requested ? t('paymentApprovals.receiptDialog.sendAgain') : t('paymentApprovals.receiptDialog.send')}
          </Button>
        </DialogActions>
      </Dialog>
      <Dialog open={Boolean(rejectTarget)} onClose={() => !rejectMutation.isPending && setRejectTarget(null)} maxWidth="sm" fullWidth fullScreen={isPhone}>
        <DialogTitle>
          {rejectTarget?.payment_method === 'paypal'
            ? t('paymentApprovals.cancelPaypal')
            : t('paymentApprovals.rejectDialog.title')}
        </DialogTitle>
        <DialogContent>
          {error && rejectTarget ? (
            // Keep the typed reason: show the server's refusal (e.g. the
            // booking was confirmed by hand meanwhile) inside the dialog.
            <Alert severity="error" sx={{ mb: 2 }}>
              {error}
            </Alert>
          ) : null}
          <Typography sx={{ mb: 2 }}>
            {rejectTarget?.payment_method === 'paypal' ? (
              <>
                {t('paymentApprovals.rejectDialog.paypalBodyStart')}{' '}
                <strong>{rejectTarget?.booking_number ?? rejectTarget?.booking_id}</strong>{t('paymentApprovals.rejectDialog.paypalBodyEnd')}
              </>
            ) : (
              <>
                {t('paymentApprovals.rejectDialog.bodyStart')}{' '}
                <strong>{rejectTarget?.booking_number ?? rejectTarget?.booking_id}</strong>{t('paymentApprovals.rejectDialog.bodyEnd')}
              </>
            )}
          </Typography>
          <TextField
            autoFocus
            fullWidth
            required
            multiline
            minRows={3}
            label={rejectTarget?.payment_method === 'paypal' ? t('paymentApprovals.rejectDialog.labelPaypal') : t('paymentApprovals.rejectDialog.labelReject')}
            placeholder={
              rejectTarget?.payment_method === 'paypal'
                ? t('paymentApprovals.rejectDialog.placeholderPaypal')
                : t('paymentApprovals.rejectDialog.placeholderReject')
            }
            value={rejectionReason}
            onChange={(event) => setRejectionReason(event.target.value)}
            helperText={t('paymentApprovals.rejectDialog.charsLeft', { count: 1_000 - rejectionReason.length })}
            disabled={rejectMutation.isPending}
            slotProps={{
              htmlInput: { maxLength: 1_000 }
            }}
          />
        </DialogContent>
        <DialogActions sx={{ pb: 'calc(12px + var(--sab, 0px))' }}>
          <Button onClick={() => setRejectTarget(null)} disabled={rejectMutation.isPending}>{t('common:actions.cancel')}</Button>
          <Button
            color="error"
            variant="contained"
            disabled={!rejectionReason.trim() || rejectMutation.isPending}
            onClick={() => void handleReject()}
          >
            {rejectMutation.isPending
              ? rejectTarget?.payment_method === 'paypal'
                ? t('paymentApprovals.rejectDialog.cancelling')
                : t('paymentApprovals.rejectDialog.rejecting')
              : rejectTarget?.payment_method === 'paypal'
                ? t('paymentApprovals.cancelPaypal')
                : t('paymentApprovals.rejectDialog.submit')}
          </Button>
        </DialogActions>
      </Dialog>
      <Dialog open={Boolean(receiptPreview)} onClose={closeReceiptPreview} maxWidth="md" fullWidth fullScreen={isPhone}>
        <DialogTitle>{t('paymentApprovals.receiptPreview.title', { ref: receiptPreview?.bookingNumber ?? '' })}</DialogTitle>
        <DialogContent dividers sx={{ p: 0, height: isPhone ? undefined : '75vh' }}>
          {receiptPreview ? (
            <Box
              component="iframe"
              sandbox="allow-same-origin"
              referrerPolicy="no-referrer"
              title={t('paymentApprovals.receiptPreview.iframeTitle', { ref: receiptPreview.bookingNumber })}
              src={receiptPreview.url}
              sx={{ border: 0, display: 'block', width: '100%', height: '100%', minHeight: isPhone ? '65vh' : undefined }}
            />
          ) : null}
        </DialogContent>
        <DialogActions sx={{ pb: 'calc(12px + var(--sab, 0px))' }}>
          <Button onClick={downloadReceipt}>{t('common:actions.download')}</Button>
          <Button onClick={closeReceiptPreview}>{t('common:actions.close')}</Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
};

export default PaymentApprovalsPage;
