import { useCallback, useEffect, useRef, useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Alert, Box, Button, Chip, Stack, Typography } from '@mui/material';
import { toApiError } from '../../../../api/client';
import {
  availableGroupActions,
  fetchBookingGroup,
  payBookingGroup,
  reactivateBookingGroup,
  runBookingGroupAction,
  type GroupAction,
  type StaffBookingGroup,
  type StaffBookingGroupRoom,
} from '../../api';
import { defaultGroupPayMethod } from '../../utils/groupPayMethods';
import { BookingGroupDialogs } from './BookingGroupDialogs';
import { statusLabel, useTranslation } from '../../../../i18n';
import { useCurrency } from '../../../../hooks/useCurrency';
import { isPositiveMoney, toMoneyNumber } from '../../../../utils/money';

export { availableGroupActions, fetchBookingGroup };
export type { StaffBookingGroup, StaffBookingGroupRoom };

interface BookingGroupSectionProps {
  bookingId: number | string;
  /** Staff with bookings:update — shows lifecycle group action buttons. */
  canManage?: boolean;
  /** Staff with payments:create — shows the group Take payment button (defaults to `canManage`). */
  canPay?: boolean;
  /** Called after a group action succeeds so the caller can refresh the booking. */
  onChanged?: () => void | Promise<void>;
  /** True once this booking is known to belong to a group. */
  onGroup?: (inGroup: boolean) => void;
}

/** Staff view of the multi-room booking this room belongs to; renders nothing for a single-room booking. */
export function BookingGroupSection({
  bookingId,
  canManage = false,
  canPay = canManage,
  onChanged,
  onGroup,
}: BookingGroupSectionProps) {
  const { t } = useTranslation('bookings');
  const { format: formatCurrency } = useCurrency();
  const queryClient = useQueryClient();
  const [pending, setPending] = useState<GroupAction | null>(null);
  const [reason, setReason] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [payOpen, setPayOpen] = useState(false);
  const [paySnapshotAmount, setPaySnapshotAmount] = useState<number | null>(null);
  const [payMethod, setPayMethod] = useState(defaultGroupPayMethod);
  const [payReference, setPayReference] = useState('');
  const [payNotes, setPayNotes] = useState('');
  const [reactivateOpen, setReactivateOpen] = useState(false);
  const onGroupRef = useRef(onGroup);
  useEffect(() => {
    onGroupRef.current = onGroup;
  }, [onGroup]);

  const groupQuery = useQuery({
    queryKey: ['bookings', 'group', Number(bookingId)],
    queryFn: () => fetchBookingGroup(bookingId),
    enabled: Boolean(bookingId),
  });

  useEffect(() => {
    if (!groupQuery.isFetched) return;
    onGroupRef.current?.(Boolean(groupQuery.data?.group));
  }, [groupQuery.isFetched, groupQuery.data]);

  const invalidateGroupQueries = useCallback(async () => {
    await Promise.all([
      queryClient.invalidateQueries({ queryKey: ['bookings', 'group', Number(bookingId)] }),
      queryClient.invalidateQueries({ queryKey: ['booking-groups'] }),
    ]);
  }, [bookingId, queryClient]);

  const confirm = useCallback(async () => {
    if (!pending) return;
    setBusy(true);
    setError(null);
    try {
      const result = await runBookingGroupAction(bookingId, pending, reason.trim() || undefined);
      setNotice(t(`details.group.actions.${pending}.done`, { count: result.processed.length }));
      setPending(null);
      setReason('');
      await invalidateGroupQueries();
      await onChanged?.();
    } catch (err) {
      setError(toApiError(err, t('details.group.actions.failed')).message);
    } finally {
      setBusy(false);
    }
  }, [bookingId, invalidateGroupQueries, onChanged, pending, reason, t]);

  const value = groupQuery.data ?? null;
  if (!value?.group) return null;

  const { group, rooms } = value;
  const actions = canManage ? availableGroupActions(rooms) : [];
  const liveRooms = rooms.filter((room) => room.status !== 'voided' && room.status !== 'comp_void');
  const owesMoney = value.remaining_balance != null
    ? isPositiveMoney(toMoneyNumber(value.remaining_balance))
    : liveRooms.some((room) =>
        room.status !== 'no_show'
        && !room.is_company_billed
        && ['unpaid', 'unpaid_deposit', 'partial'].includes(room.payment_status),
      );
  const claimOpen = liveRooms.some((room) => room.status === 'pending_confirmation');
  const showPayButton = canPay && owesMoney && !claimOpen;
  const canReactivateGroup = canManage && rooms.length > 0 && rooms.every((room) => room.status === 'voided');
  const refundWarning = liveRooms.some((room) => room.payment_status === 'paid' || room.payment_status === 'partial');

  const takePayment = async () => {
    setBusy(true);
    setError(null);
    try {
      const expectedAmount = paySnapshotAmount != null
        ? paySnapshotAmount.toFixed(2)
        : undefined;
      const result = await payBookingGroup(bookingId, {
        payment_method: payMethod,
        transaction_reference: payReference.trim() || null,
        notes: payNotes.trim() || null,
        ...(expectedAmount !== undefined ? { expected_amount: expectedAmount } : {}),
      });
      setNotice(t('details.group.actions.pay.done', { amount: formatCurrency(toMoneyNumber(result.amount)) }));
      setPayOpen(false);
      setPaySnapshotAmount(null);
      setPayReference('');
      setPayNotes('');
      await invalidateGroupQueries();
      await onChanged?.();
    } catch (err) {
      setError(toApiError(err, t('details.group.actions.failed')).message);
      const refreshed = await groupQuery.refetch();
      const updatedRemaining = refreshed.data?.remaining_balance;
      if (updatedRemaining != null) {
        setPaySnapshotAmount(toMoneyNumber(updatedRemaining));
      }
    } finally {
      setBusy(false);
    }
  };

  const reactivate = async () => {
    setBusy(true);
    setError(null);
    try {
      await reactivateBookingGroup(bookingId);
      setNotice(t('details.group.actions.reactivate.done'));
      setReactivateOpen(false);
      await invalidateGroupQueries();
      await onChanged?.();
    } catch (err) {
      setError(toApiError(err, t('details.group.actions.failed')).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Box data-testid="staff-booking-group" sx={{ p: 2.5, borderBottom: '1px solid', borderColor: 'divider' }}>
      <Typography variant="overline" sx={{ color: 'text.secondary', fontWeight: 900 }}>
        {t('details.group.title', { number: group.group_number })}
      </Typography>
      <Typography variant="body2" sx={{ color: 'text.secondary' }}>
        {t('details.group.summary', { count: group.room_count, total: formatCurrency(toMoneyNumber(group.total_amount)) })}
      </Typography>
      <Stack spacing={1} sx={{ mt: 1 }}>
        {rooms.map((room) => (
          <Stack key={room.booking_id} direction="row" spacing={1} sx={{ justifyContent: 'space-between', alignItems: 'center', opacity: room.status === 'voided' ? 0.6 : 1 }}>
            <Box sx={{ minWidth: 0 }}>
              <Typography sx={{ fontWeight: String(room.booking_id) === String(bookingId) ? 800 : 600 }}>
                {room.booking_number}
                {room.room_number ? ` · ${t('details.roomNumber', { number: room.room_number })}` : ''}
              </Typography>
              <Typography variant="body2" sx={{ color: 'text.secondary' }}>
                {[room.room_type_name, t('details.group.guests', { adults: room.adults, children: room.children }), room.extra_bed_count > 0 ? t('details.group.extraBeds', { count: room.extra_bed_count }) : null].filter(Boolean).join(' · ')}
              </Typography>
            </Box>
            <Stack sx={{ alignItems: 'flex-end' }}>
              <Chip size="small" label={statusLabel(t, 'booking', room.status)} />
              <Typography variant="body2">{formatCurrency(toMoneyNumber(room.total_amount))}</Typography>
            </Stack>
          </Stack>
        ))}
      </Stack>
      {notice && <Alert severity="success" sx={{ mt: 1.5 }} onClose={() => setNotice(null)}>{notice}</Alert>}
      {(actions.length > 0 || showPayButton || canReactivateGroup) && (
        <Stack direction="row" spacing={1} sx={{ mt: 1.5, flexWrap: 'wrap', rowGap: 1 }} data-testid="staff-booking-group-actions">
          {showPayButton && (
            <Button
              size="small"
              variant="contained"
              onClick={() => {
                setError(null);
                setPaySnapshotAmount(value.remaining_balance != null ? toMoneyNumber(value.remaining_balance) : null);
                setPayOpen(true);
              }}
            >
              {t('details.group.actions.pay.button')}
            </Button>
          )}
          {canReactivateGroup && (
            <Button size="small" variant="outlined" onClick={() => { setError(null); setReactivateOpen(true); }}>
              {t('details.group.actions.reactivate.button')}
            </Button>
          )}
          {actions.map((action) => (
            <Button
              key={action}
              size="small"
              variant="outlined"
              color={action === 'cancel' ? 'error' : 'primary'}
              onClick={() => { setError(null); setPending(action); }}
            >
              {t(`details.group.actions.${action}.button`)}
            </Button>
          ))}
        </Stack>
      )}
      <BookingGroupDialogs
        groupNumber={group.group_number}
        pending={pending}
        reason={reason}
        refundWarning={refundWarning}
        payOpen={payOpen}
        payAmount={paySnapshotAmount}
        payMethod={payMethod}
        payReference={payReference}
        payNotes={payNotes}
        reactivateOpen={reactivateOpen}
        busy={busy}
        error={error}
        onClosePending={() => setPending(null)}
        onReasonChange={setReason}
        onConfirmAction={() => { void confirm(); }}
        onClosePay={() => {
          setPayOpen(false);
          setPaySnapshotAmount(null);
          setError(null);
        }}
        onPayMethodChange={setPayMethod}
        onPayReferenceChange={setPayReference}
        onPayNotesChange={setPayNotes}
        onSubmitPay={() => { void takePayment(); }}
        onCloseReactivate={() => setReactivateOpen(false)}
        onConfirmReactivate={() => { void reactivate(); }}
      />
    </Box>
  );
}
