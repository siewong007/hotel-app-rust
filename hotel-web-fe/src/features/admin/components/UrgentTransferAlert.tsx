import React from 'react';
import { Badge, Box, Button, Dialog, DialogActions, DialogContent, DialogTitle, Typography } from '@mui/material';
import { keyframes } from '@mui/system';
import PriorityHighIcon from '@mui/icons-material/PriorityHigh';
import { PaymentApprovalsService, PendingPaymentEntry } from '../../../api';
import { useAuth } from '../../../auth/AuthContext';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n';
import { receiptAsPdf } from '../utils/paymentReceiptPdf';
import {
  useApprovePayment,
  useRejectPayment,
  useUrgentTransferClaims,
} from '../hooks/usePaymentApprovalsQueries';
import { UrgentTransferDialogs } from './UrgentTransferDialogs';

const pulse = keyframes`
  0% { box-shadow: 0 0 0 0 rgba(211, 47, 47, 0.7); }
  70% { box-shadow: 0 0 0 10px rgba(211, 47, 47, 0); }
  100% { box-shadow: 0 0 0 0 rgba(211, 47, 47, 0); }
`;

/** "12 min" / "3 h 5 min" / "1 d 2 h" — how long a claim has waited. */
export function formatWaiting(createdAt: string, now: number, t: (key: string, opts?: Record<string, number>) => string): string {
  // Postgres `timestamptz::text` reads "2026-10-13 09:00:00.12+08".
  const iso = createdAt.trim().replace(' ', 'T').replace(/([+-]\d{2})$/, '$1:00');
  const created = new Date(iso).getTime();
  if (Number.isNaN(created)) return '—';
  const minutes = Math.max(0, Math.floor((now - created) / 60_000));
  if (minutes < 60) return t('urgentTransfer.waitingMinutes', { minutes });
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return t('urgentTransfer.waitingHours', { hours, minutes: minutes % 60 });
  return t('urgentTransfer.waitingDays', { days: Math.floor(hours / 24), hours: hours % 24 });
}

/**
 * Reception's urgent alert for guest website bank-transfer claims.
 *
 * Shown to staff holding `payments:approve` on every staff page while any
 * claim is pending. The sticky red bar has no close control; the modal opens
 * on page load and whenever a new claim arrives, and can only be minimised
 * back to the bar (no backdrop/Escape close). Both disappear only once every
 * claim is approved (after confirming receipt) or rejected with a reason —
 * an unanswered claim is auto-released as unpaid.
 */
export const UrgentTransferAlert: React.FC = () => {
  const { t } = useTranslation('admin');
  const { hasPermission } = useAuth();
  const isPhone = useIsPhone();
  const canApprove = hasPermission('payments:approve');
  const query = useUrgentTransferClaims(canApprove);
  const approveMutation = useApprovePayment();
  const rejectMutation = useRejectPayment();

  const items = React.useMemo(() => query.data?.items ?? [], [query.data]);
  const total = query.data?.total ?? items.length;

  const [modalOpen, setModalOpen] = React.useState(false);
  const [approveTarget, setApproveTarget] = React.useState<PendingPaymentEntry | null>(null);
  const [rejectTarget, setRejectTarget] = React.useState<PendingPaymentEntry | null>(null);
  const [reason, setReason] = React.useState('');
  const [error, setError] = React.useState<string | null>(null);
  const [receiptPreview, setReceiptPreview] = React.useState<{ url: string; ref: string } | null>(null);
  const receiptUrlRef = React.useRef<string | null>(null);
  const [now, setNow] = React.useState(() => Date.now());
  const seenIds = React.useRef<Set<number> | null>(null);

  React.useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, []);

  React.useEffect(() => () => {
    if (receiptUrlRef.current) URL.revokeObjectURL(receiptUrlRef.current);
  }, []);

  // Pop the modal on first load with claims, and again whenever a claim
  // that was not there before shows up.
  React.useEffect(() => {
    if (!query.data) return;
    const ids = new Set(items.map((item) => item.id));
    const previous = seenIds.current;
    const hasNew = previous === null ? ids.size > 0 : [...ids].some((id) => !previous.has(id));
    seenIds.current = ids;
    if (hasNew && !isPhone) setModalOpen(true);
    if (ids.size === 0) setModalOpen(false);
  }, [query.data, items, isPhone]);

  if (!canApprove || total === 0) return null;

  const refLabel = (entry: PendingPaymentEntry) => entry.booking_number ?? `#${entry.booking_id}`;

  const closeReceiptPreview = () => {
    if (receiptUrlRef.current) {
      URL.revokeObjectURL(receiptUrlRef.current);
      receiptUrlRef.current = null;
    }
    setReceiptPreview(null);
  };

  const openReceipt = async (entry: PendingPaymentEntry) => {
    setError(null);
    try {
      const rawBlob = await PaymentApprovalsService.downloadReceipt(entry.id);
      const pdfBlob = await receiptAsPdf(rawBlob);
      const url = URL.createObjectURL(pdfBlob);
      if (receiptUrlRef.current) URL.revokeObjectURL(receiptUrlRef.current);
      receiptUrlRef.current = url;
      setReceiptPreview({ url, ref: refLabel(entry) });
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : t('paymentApprovals.errors.openReceipt'));
    }
  };

  const confirmApprove = async (entry: PendingPaymentEntry) => {
    setError(null);
    try {
      await approveMutation.mutateAsync(entry.id);
      setApproveTarget(null);
      await query.refetch();
    } catch (caught) {
      setApproveTarget(null);
      setError(caught instanceof Error ? caught.message : t('paymentApprovals.errors.approve'));
    }
  };

  const confirmReject = async () => {
    if (!rejectTarget || !reason.trim()) return;
    setError(null);
    try {
      await rejectMutation.mutateAsync({ paymentId: rejectTarget.id, reason: reason.trim() });
      setRejectTarget(null);
      setReason('');
      await query.refetch();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : t('paymentApprovals.errors.reject'));
    }
  };

  const busy = approveMutation.isPending || rejectMutation.isPending;

  return (
    <>
      <Box
        role="alert"
        aria-live="assertive"
        data-testid="urgent-transfer-banner"
        sx={{
          bgcolor: (theme) => (theme.palette.mode === 'dark' ? '#991B1B' : 'error.main'),
          color: '#FFFFFF',
          px: { xs: 1.25, sm: 2.5 },
          py: { xs: 0.75, sm: 0.75 },
          display: 'flex',
          alignItems: 'center',
          flexWrap: { xs: 'nowrap', sm: 'wrap' },
          gap: 1,
          animation: `${pulse} 1.6s infinite`,
          '@media (prefers-reduced-motion: reduce)': { animation: 'none' },
        }}
      >
        <Badge
          badgeContent={total}
          max={99}
          sx={{
            '& .MuiBadge-badge': {
              bgcolor: 'common.white',
              color: (theme) => (theme.palette.mode === 'dark' ? '#991B1B' : 'error.main'),
              fontWeight: 700,
            },
          }}
        >
          <PriorityHighIcon />
        </Badge>
        <Typography
          variant="body2"
          sx={{
            fontWeight: 700,
            flex: '1 1 0',
            minWidth: 0,
            ml: { xs: 0.5, sm: 1 },
            overflow: { xs: 'hidden', sm: 'visible' },
            textOverflow: { xs: 'ellipsis', sm: 'clip' },
            whiteSpace: { xs: 'nowrap', sm: 'normal' },
          }}
        >
          {t('urgentTransfer.banner', { count: total })}
        </Typography>
        <Button
          size="small"
          variant="contained"
          onClick={() => setModalOpen(true)}
          sx={{
            bgcolor: 'common.white',
            color: (theme) => (theme.palette.mode === 'dark' ? '#991B1B' : 'error.main'),
            '&:hover': { bgcolor: 'grey.100' },
            flexShrink: 0,
          }}
        >
          {t('urgentTransfer.review')}
        </Button>
      </Box>

      <UrgentTransferDialogs
        items={items}
        total={total}
        now={now}
        isPhone={isPhone}
        modalOpen={modalOpen}
        approveTarget={approveTarget}
        rejectTarget={rejectTarget}
        reason={reason}
        error={error}
        busy={busy}
        isApproving={approveMutation.isPending}
        isRejecting={rejectMutation.isPending}
        refLabel={refLabel}
        formatWaiting={formatWaiting}
        onMinimise={() => setModalOpen(false)}
        onClearError={() => setError(null)}
        onOpenReceipt={(entry) => { void openReceipt(entry); }}
        onSelectApprove={(entry) => {
          setError(null);
          setApproveTarget(entry);
        }}
        onCancelApprove={() => setApproveTarget(null)}
        onConfirmApprove={(entry) => { void confirmApprove(entry); }}
        onSelectReject={(entry) => {
          setError(null);
          setReason('');
          setRejectTarget(entry);
        }}
        onCancelReject={() => setRejectTarget(null)}
        onReasonChange={setReason}
        onConfirmReject={() => { void confirmReject(); }}
      />

      <Dialog open={Boolean(receiptPreview)} onClose={closeReceiptPreview} maxWidth="md" fullWidth>
        <DialogTitle>{t('paymentApprovals.receiptPreview.title', { ref: receiptPreview?.ref ?? '' })}</DialogTitle>
        <DialogContent dividers sx={{ p: 0, height: { xs: 'calc(100dvh - 140px)', sm: '75vh' } }}>
          {receiptPreview ? (
            <Box
              component="iframe"
              sandbox="allow-same-origin"
              referrerPolicy="no-referrer"
              title={t('paymentApprovals.receiptPreview.iframeTitle', { ref: receiptPreview.ref })}
              src={receiptPreview.url}
              sx={{ border: 0, display: 'block', width: '100%', height: '100%' }}
            />
          ) : null}
        </DialogContent>
        <DialogActions>
          <Button onClick={closeReceiptPreview}>{t('common:actions.close')}</Button>
        </DialogActions>
      </Dialog>
    </>
  );
};

export default UrgentTransferAlert;
