import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Card,
  CardContent,
  Chip,
  Divider,
  FormControl,
  Grid,
  IconButton,
  InputLabel,
  MenuItem,
  Select,
  Stack,
  Tab,
  Tabs,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  Alarm as WakeupIcon,
  CancelOutlined as CancelIcon,
  RoomService as ConciergeIcon,
  Send as SendIcon,
} from '@mui/icons-material';
import { GuestPortalDashboardService } from '../../api/guestPortalDashboard.service';
import type {
  GuestConciergePriority,
  GuestConciergeRequestType,
  GuestPortalBookingSummary,
  GuestServiceRequest,
  GuestWakeupCall,
} from '../../../../types/guestPortal.types';
import { LogoLoader } from '../../../../components';
import { addLocalDays, formatHotelDateTime, formatLocalDate } from '../../../../utils/date';
import { formatStatusLabel } from '../../../../utils/formatters';
import { guestErrorMessage } from '../../utils/feedback';
import { useTranslation } from '../../../../i18n';

interface GuestConciergePanelProps {
  token: string;
  bookings: GuestPortalBookingSummary[];
}

const REQUEST_TYPES: GuestConciergeRequestType[] = [
  'amenities',
  'housekeeping',
  'extra_towels',
  'room_service',
  'maintenance',
  'transport',
  'luggage',
  'late_checkout',
  'other',
];

const PRIORITIES: GuestConciergePriority[] = ['low', 'normal', 'high', 'urgent'];

const ACTIVE_CONCIERGE_STATUSES = new Set([
  'confirmed',
  'checked_in',
  'auto_checked_in',
  'late_checkout',
  'pending',
  'pending_payment',
  'pending_confirmation',
]);

export const GuestConciergePanel: React.FC<GuestConciergePanelProps> = ({ token, bookings }) => {
  const { t } = useTranslation('guestPortal');

  const eligibleBookings = useMemo(
    () => bookings.filter((b) => ACTIVE_CONCIERGE_STATUSES.has(b.status)),
    [bookings],
  );

  const [tab, setTab] = useState<'requests' | 'wakeup'>('requests');
  const [selectedBookingId, setSelectedBookingId] = useState<string>('');
  const effectiveBookingId = selectedBookingId || (eligibleBookings[0] ? String(eligibleBookings[0].id) : '');

  const canUseConciergeApi =
    typeof GuestPortalDashboardService?.listServiceRequests === 'function' &&
    typeof GuestPortalDashboardService?.listWakeupCalls === 'function';

  const [requests, setRequests] = useState<GuestServiceRequest[]>([]);
  const [wakeupCalls, setWakeupCalls] = useState<GuestWakeupCall[]>([]);
  const [loading, setLoading] = useState<boolean>(canUseConciergeApi);
  const [loadError, setLoadError] = useState<string | null>(null);

  // Service request form
  const [requestType, setRequestType] = useState<GuestConciergeRequestType>('amenities');
  const [priority, setPriority] = useState<GuestConciergePriority>('normal');
  const [subject, setSubject] = useState('');
  const [details, setDetails] = useState('');
  const [submittingRequest, setSubmittingRequest] = useState(false);
  const [requestFeedback, setRequestFeedback] = useState<{ severity: 'success' | 'error'; text: string } | null>(null);

  // Wake-up call form
  const [wakeupDateTime, setWakeupDateTime] = useState<string>(() => {
    const tomorrow = formatLocalDate(addLocalDays(formatLocalDate(), 1));
    return `${tomorrow}T07:00`;
  });
  const [wakeupNotes, setWakeupNotes] = useState('');
  const [submittingWakeup, setSubmittingWakeup] = useState(false);
  const [cancellingId, setCancellingId] = useState<number | null>(null);
  const [wakeupFeedback, setWakeupFeedback] = useState<{ severity: 'success' | 'error'; text: string } | null>(null);

  const fetchConciergeData = useCallback(async () => {
    if (!canUseConciergeApi) return;
    try {
      const [reqList, wakeList] = await Promise.all([
        GuestPortalDashboardService.listServiceRequests(undefined, token),
        GuestPortalDashboardService.listWakeupCalls({ include_cancelled: false }, token),
      ]);
      setRequests(reqList);
      setWakeupCalls(wakeList);
      setLoadError(null);
    } catch (err) {
      setLoadError(guestErrorMessage(err, t('dashboard.concierge.loadFailed')));
    } finally {
      setLoading(false);
    }
  }, [canUseConciergeApi, t, token]);

  useEffect(() => {
    if (!canUseConciergeApi) return undefined;
    let cancelled = false;
    Promise.all([
      GuestPortalDashboardService.listServiceRequests(undefined, token),
      GuestPortalDashboardService.listWakeupCalls({ include_cancelled: false }, token),
    ])
      .then(([reqList, wakeList]) => {
        if (cancelled) return;
        setRequests(reqList);
        setWakeupCalls(wakeList);
        setLoadError(null);
      })
      .catch((err) => {
        if (cancelled) return;
        setLoadError(guestErrorMessage(err, t('dashboard.concierge.loadFailed')));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [canUseConciergeApi, t, token]);

  const handleSubmitRequest = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!effectiveBookingId || !subject.trim() || submittingRequest) return;
    setSubmittingRequest(true);
    setRequestFeedback(null);
    try {
      await GuestPortalDashboardService.createServiceRequest(
        {
          booking_id: Number(effectiveBookingId),
          request_type: requestType,
          priority,
          subject: subject.trim(),
          details: details.trim() || undefined,
        },
        token,
      );
      setSubject('');
      setDetails('');
      setRequestFeedback({ severity: 'success', text: t('dashboard.concierge.requestCreated') });
      await fetchConciergeData();
    } catch (err) {
      setRequestFeedback({
        severity: 'error',
        text: guestErrorMessage(err, t('dashboard.concierge.requestFailed')),
      });
    } finally {
      setSubmittingRequest(false);
    }
  };

  const handleSubmitWakeup = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!effectiveBookingId || !wakeupDateTime || submittingWakeup) return;
    const parsed = new Date(wakeupDateTime);
    if (Number.isNaN(parsed.getTime())) {
      setWakeupFeedback({ severity: 'error', text: t('dashboard.concierge.wakeupInvalidTime') });
      return;
    }
    setSubmittingWakeup(true);
    setWakeupFeedback(null);
    try {
      await GuestPortalDashboardService.createWakeupCall(
        {
          booking_id: Number(effectiveBookingId),
          scheduled_for: parsed.toISOString(),
          notes: wakeupNotes.trim() || undefined,
        },
        token,
      );
      setWakeupNotes('');
      setWakeupFeedback({ severity: 'success', text: t('dashboard.concierge.wakeupCreated') });
      await fetchConciergeData();
    } catch (err) {
      setWakeupFeedback({
        severity: 'error',
        text: guestErrorMessage(err, t('dashboard.concierge.wakeupFailed')),
      });
    } finally {
      setSubmittingWakeup(false);
    }
  };

  const handleCancelWakeup = async (wakeupId: number) => {
    setCancellingId(wakeupId);
    setWakeupFeedback(null);
    try {
      await GuestPortalDashboardService.cancelWakeupCall(wakeupId, token);
      setWakeupFeedback({ severity: 'success', text: t('dashboard.concierge.wakeupCancelled') });
      await fetchConciergeData();
    } catch (err) {
      setWakeupFeedback({
        severity: 'error',
        text: guestErrorMessage(err, t('dashboard.concierge.wakeupCancelFailed')),
      });
    } finally {
      setCancellingId(null);
    }
  };

  if (eligibleBookings.length === 0 && requests.length === 0 && wakeupCalls.length === 0) {
    return null;
  }

  return (
    <Card
      variant="outlined"
      sx={{ mt: 3, borderColor: 'var(--hotel-border)' }}
      data-testid="guest-concierge-panel"
    >
      <CardContent sx={{ p: { xs: 2, sm: 3 } }}>
        <Stack direction="row" spacing={1} sx={{ alignItems: 'center', mb: 1 }}>
          <ConciergeIcon color="primary" />
          <Box>
            <Typography variant="h6" sx={{ fontWeight: 700 }}>
              {t('dashboard.concierge.title')}
            </Typography>
            <Typography variant="body2" color="text.secondary">
              {t('dashboard.concierge.subtitle')}
            </Typography>
          </Box>
        </Stack>

        <Tabs
          value={tab}
          onChange={(_, val) => setTab(val)}
          sx={{ borderBottom: 1, borderColor: 'divider', mb: 2 }}
        >
          <Tab
            value="requests"
            icon={<ConciergeIcon fontSize="small" />}
            iconPosition="start"
            label={t('dashboard.concierge.tabRequests', { count: requests.length })}
          />
          <Tab
            value="wakeup"
            icon={<WakeupIcon fontSize="small" />}
            iconPosition="start"
            label={t('dashboard.concierge.tabWakeup', { count: wakeupCalls.length })}
          />
        </Tabs>

        {loadError && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {loadError}
          </Alert>
        )}

        {loading ? (
          <LogoLoader variant="inline" minHeight={64} />
        ) : tab === 'requests' ? (
          <Stack spacing={2.5}>
            {eligibleBookings.length > 0 && (
              <Box component="form" onSubmit={(e) => void handleSubmitRequest(e)}>
                {requestFeedback && (
                  <Alert
                    severity={requestFeedback.severity}
                    sx={{ mb: 1.5 }}
                    onClose={() => setRequestFeedback(null)}
                  >
                    {requestFeedback.text}
                  </Alert>
                )}
                <Grid container spacing={1.5}>
                  <Grid size={{ xs: 12, sm: 4 }}>
                    <FormControl fullWidth size="small">
                      <InputLabel id="concierge-booking-label">
                        {t('dashboard.concierge.bookingLabel')}
                      </InputLabel>
                      <Select
                        labelId="concierge-booking-label"
                        value={effectiveBookingId}
                        label={t('dashboard.concierge.bookingLabel')}
                        onChange={(e) => setSelectedBookingId(String(e.target.value))}
                      >
                        {eligibleBookings.map((b) => (
                          <MenuItem key={b.id} value={String(b.id)}>
                            {b.booking_number}
                          </MenuItem>
                        ))}
                      </Select>
                    </FormControl>
                  </Grid>
                  <Grid size={{ xs: 12, sm: 4 }}>
                    <FormControl fullWidth size="small">
                      <InputLabel id="concierge-type-label">
                        {t('dashboard.concierge.requestTypeLabel')}
                      </InputLabel>
                      <Select
                        labelId="concierge-type-label"
                        value={requestType}
                        label={t('dashboard.concierge.requestTypeLabel')}
                        onChange={(e) => setRequestType(e.target.value as GuestConciergeRequestType)}
                      >
                        {REQUEST_TYPES.map((rt) => (
                          <MenuItem key={rt} value={rt}>
                            {t(`dashboard.concierge.types.${rt}`)}
                          </MenuItem>
                        ))}
                      </Select>
                    </FormControl>
                  </Grid>
                  <Grid size={{ xs: 12, sm: 4 }}>
                    <FormControl fullWidth size="small">
                      <InputLabel id="concierge-priority-label">
                        {t('dashboard.concierge.priorityLabel')}
                      </InputLabel>
                      <Select
                        labelId="concierge-priority-label"
                        value={priority}
                        label={t('dashboard.concierge.priorityLabel')}
                        onChange={(e) => setPriority(e.target.value as GuestConciergePriority)}
                      >
                        {PRIORITIES.map((p) => (
                          <MenuItem key={p} value={p}>
                            {t(`dashboard.concierge.priorities.${p}`)}
                          </MenuItem>
                        ))}
                      </Select>
                    </FormControl>
                  </Grid>
                  <Grid size={12}>
                    <TextField
                      fullWidth
                      size="small"
                      required
                      label={t('dashboard.concierge.subjectLabel')}
                      placeholder={t('dashboard.concierge.subjectPlaceholder')}
                      value={subject}
                      onChange={(e) => setSubject(e.target.value)}
                    />
                  </Grid>
                  <Grid size={12}>
                    <TextField
                      fullWidth
                      size="small"
                      multiline
                      rows={2}
                      label={t('dashboard.concierge.detailsLabel')}
                      placeholder={t('dashboard.concierge.detailsPlaceholder')}
                      value={details}
                      onChange={(e) => setDetails(e.target.value)}
                    />
                  </Grid>
                  <Grid size={12} sx={{ display: 'flex', justifyContent: 'flex-end' }}>
                    <Button
                      type="submit"
                      variant="contained"
                      startIcon={<SendIcon />}
                      disabled={!effectiveBookingId || !subject.trim() || submittingRequest}
                    >
                      {submittingRequest ? t('common:state.saving') : t('dashboard.concierge.submitRequest')}
                    </Button>
                  </Grid>
                </Grid>
              </Box>
            )}

            <Divider />

            {requests.length === 0 ? (
              <Typography variant="body2" color="text.secondary">
                {t('dashboard.concierge.emptyRequests')}
              </Typography>
            ) : (
              <Stack spacing={1.25}>
                {requests.map((req) => (
                  <Box
                    key={req.id}
                    sx={{
                      p: 1.5,
                      borderRadius: 1.5,
                      border: '1px solid var(--hotel-border-subtle)',
                    }}
                  >
                    <Stack direction="row" spacing={1} sx={{ justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap' }}>
                      <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                        {req.subject}
                      </Typography>
                      <Stack direction="row" spacing={0.75}>
                        <Chip
                          size="small"
                          variant="outlined"
                          label={t(`dashboard.concierge.types.${req.request_type}`)}
                        />
                        <Chip
                          size="small"
                          color={
                            req.status === 'completed'
                              ? 'success'
                              : req.status === 'cancelled'
                                ? 'default'
                                : 'primary'
                          }
                          label={formatStatusLabel(req.status)}
                        />
                      </Stack>
                    </Stack>
                    {req.details && (
                      <Typography variant="body2" color="text.secondary" sx={{ mt: 0.5 }}>
                        {req.details}
                      </Typography>
                    )}
                    <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mt: 0.5 }}>
                      {req.booking_number ? `${req.booking_number} · ` : ''}
                      {formatHotelDateTime(req.created_at)}
                    </Typography>
                  </Box>
                ))}
              </Stack>
            )}
          </Stack>
        ) : (
          <Stack spacing={2.5}>
            {eligibleBookings.length > 0 && (
              <Box component="form" onSubmit={(e) => void handleSubmitWakeup(e)}>
                {wakeupFeedback && (
                  <Alert
                    severity={wakeupFeedback.severity}
                    sx={{ mb: 1.5 }}
                    onClose={() => setWakeupFeedback(null)}
                  >
                    {wakeupFeedback.text}
                  </Alert>
                )}
                <Grid container spacing={1.5}>
                  <Grid size={{ xs: 12, sm: 5 }}>
                    <FormControl fullWidth size="small">
                      <InputLabel id="wakeup-booking-label">
                        {t('dashboard.concierge.bookingLabel')}
                      </InputLabel>
                      <Select
                        labelId="wakeup-booking-label"
                        value={effectiveBookingId}
                        label={t('dashboard.concierge.bookingLabel')}
                        onChange={(e) => setSelectedBookingId(String(e.target.value))}
                      >
                        {eligibleBookings.map((b) => (
                          <MenuItem key={b.id} value={String(b.id)}>
                            {b.booking_number}
                          </MenuItem>
                        ))}
                      </Select>
                    </FormControl>
                  </Grid>
                  <Grid size={{ xs: 12, sm: 7 }}>
                    <TextField
                      fullWidth
                      size="small"
                      required
                      type="datetime-local"
                      label={t('dashboard.concierge.wakeupTimeLabel')}
                      value={wakeupDateTime}
                      onChange={(e) => setWakeupDateTime(e.target.value)}
                      slotProps={{ inputLabel: { shrink: true } }}
                    />
                  </Grid>
                  <Grid size={12}>
                    <TextField
                      fullWidth
                      size="small"
                      label={t('dashboard.concierge.wakeupNotesLabel')}
                      placeholder={t('dashboard.concierge.wakeupNotesPlaceholder')}
                      value={wakeupNotes}
                      onChange={(e) => setWakeupNotes(e.target.value)}
                    />
                  </Grid>
                  <Grid size={12} sx={{ display: 'flex', justifyContent: 'flex-end' }}>
                    <Button
                      type="submit"
                      variant="contained"
                      startIcon={<WakeupIcon />}
                      disabled={!effectiveBookingId || !wakeupDateTime || submittingWakeup}
                    >
                      {submittingWakeup ? t('common:state.saving') : t('dashboard.concierge.scheduleWakeup')}
                    </Button>
                  </Grid>
                </Grid>
              </Box>
            )}

            <Divider />

            {wakeupCalls.length === 0 ? (
              <Typography variant="body2" color="text.secondary">
                {t('dashboard.concierge.emptyWakeup')}
              </Typography>
            ) : (
              <Stack spacing={1.25}>
                {wakeupCalls.map((wc) => (
                  <Box
                    key={wc.id}
                    sx={{
                      p: 1.5,
                      borderRadius: 1.5,
                      border: '1px solid var(--hotel-border-subtle)',
                    }}
                  >
                    <Stack direction="row" spacing={1} sx={{ justifyContent: 'space-between', alignItems: 'center' }}>
                      <Box>
                        <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                          {formatHotelDateTime(wc.scheduled_for)}
                        </Typography>
                        {wc.notes && (
                          <Typography variant="body2" color="text.secondary">
                            {wc.notes}
                          </Typography>
                        )}
                      </Box>
                      <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
                        <Chip
                          size="small"
                          color={wc.status === 'answered' ? 'success' : wc.status === 'cancelled' ? 'default' : 'warning'}
                          label={formatStatusLabel(wc.status)}
                        />
                        {wc.status === 'scheduled' && (
                          <Tooltip title={t('dashboard.concierge.cancelWakeup')} arrow>
                            <IconButton
                              size="small"
                              color="error"
                              aria-label={t('dashboard.concierge.cancelWakeup')}
                              disabled={cancellingId === wc.id}
                              onClick={() => void handleCancelWakeup(wc.id)}
                            >
                              <CancelIcon fontSize="small" />
                            </IconButton>
                          </Tooltip>
                        )}
                      </Stack>
                    </Stack>
                  </Box>
                ))}
              </Stack>
            )}
          </Stack>
        )}
      </CardContent>
    </Card>
  );
};

export default GuestConciergePanel;
