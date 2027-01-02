import React, { useMemo, useState } from 'react';
import {
  Alert,
  AlertTitle,
  Button,
  Checkbox,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  FormControlLabel,
  Grid,
  MenuItem,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import type {
  CreateEventRequest,
  CreateLineItemRequest,
  CreateTaskRequest,
  CreateVenueRequest,
  EventLineItem,
  EventTask,
  EventVenue,
  HotelEvent,
  PostEventToLedgerRequest,
} from '../../../api/events.service';
import type { RoomAllotment } from '../../../api/allotments.service';
import type { StaffDirectoryEntry } from '../../../api/users.service';
import type { Company, Guest } from '../../../types';
import { useCurrency } from '../../../hooks/useCurrency';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n';
import { addLocalDays, formatLocalDate } from '../../../utils/date';
import { addMoney, multiplyMoney, toMoneyNumber } from '../../../utils/money';
import {
  EVENT_STATUSES,
  EVENT_TYPES,
  LEDGER_FOLIO_TYPES,
  LINE_ITEM_CATEGORIES,
  SETUP_STYLES,
  TASK_DEPARTMENTS,
  TASK_STATUSES,
  VENUE_STATUSES,
  VENUE_TYPES,
  fromDateTimeLocalInput,
  toDateTimeLocalInput,
} from '../constants';

// ---------------------------------------------------------------------------
// Event Form Dialog (with clear 409 conflict display)
// ---------------------------------------------------------------------------

interface EventFormDialogProps {
  open: boolean;
  event: HotelEvent | null;
  venues: EventVenue[];
  companies: Company[];
  guests: Guest[];
  allotments: RoomAllotment[];
  saving: boolean;
  error: string | null;
  isConflictError?: boolean;
  onClose: () => void;
  onSubmit: (payload: CreateEventRequest) => Promise<void>;
}

const EventFormBody: React.FC<Omit<EventFormDialogProps, 'open'>> = ({
  event,
  venues,
  companies,
  guests,
  allotments,
  saving,
  error,
  isConflictError,
  onClose,
  onSubmit,
}) => {
  const { t, tOr } = useTranslation('events');

  const defaultEnd = useMemo(() => {
    const d = new Date();
    d.setHours(d.getHours() + 3);
    return toDateTimeLocalInput(d.toISOString());
  }, []);

  const [eventCode, setEventCode] = useState(event?.event_code ?? '');
  const [title, setTitle] = useState(event?.title ?? '');
  const [eventType, setEventType] = useState(event?.event_type ?? 'conference');
  const [venueId, setVenueId] = useState(
    event ? String(event.venue_id) : venues[0]?.id ? String(venues[0].id) : '',
  );
  const [startAt, setStartAt] = useState(
    event ? toDateTimeLocalInput(event.start_at) : toDateTimeLocalInput(),
  );
  const [endAt, setEndAt] = useState(
    event ? toDateTimeLocalInput(event.end_at) : defaultEnd,
  );
  const [setupMinutes, setSetupMinutes] = useState(String(event?.setup_minutes ?? 30));
  const [teardownMinutes, setTeardownMinutes] = useState(String(event?.teardown_minutes ?? 30));
  const [expectedAttendees, setExpectedAttendees] = useState(
    String(event?.expected_attendees ?? 20),
  );
  const [guaranteedAttendees, setGuaranteedAttendees] = useState(
    event?.guaranteed_attendees !== null && event?.guaranteed_attendees !== undefined
      ? String(event.guaranteed_attendees)
      : '',
  );
  const [setupStyle, setSetupStyle] = useState(event?.setup_style ?? 'banquet');
  const [status, setStatus] = useState(event?.status ?? 'inquiry');
  const [organizerName, setOrganizerName] = useState(event?.organizer_name ?? '');
  const [organizerEmail, setOrganizerEmail] = useState(event?.organizer_email ?? '');
  const [organizerPhone, setOrganizerPhone] = useState(event?.organizer_phone ?? '');
  const [companyId, setCompanyId] = useState(event?.company_id ? String(event.company_id) : '');
  const [guestId, setGuestId] = useState(event?.guest_id ? String(event.guest_id) : '');
  const [allotmentId, setAllotmentId] = useState(
    event?.allotment_id ? String(event.allotment_id) : '',
  );
  const [venueFee, setVenueFee] = useState(event ? String(event.venue_fee) : '0');
  const [depositAmount, setDepositAmount] = useState(event ? String(event.deposit_amount) : '0');
  const [paidAmount, setPaidAmount] = useState(event ? String(event.paid_amount) : '0');
  const [currency, setCurrency] = useState(event?.currency ?? 'MYR');
  const [isPublic, setIsPublic] = useState(event?.is_public_guest_event ?? false);
  const [publicDescription, setPublicDescription] = useState(event?.public_description ?? '');
  const [avNotes, setAvNotes] = useState(event?.av_notes ?? '');
  const [dietaryNotes, setDietaryNotes] = useState(event?.dietary_notes ?? '');
  const [internalNotes, setInternalNotes] = useState(event?.internal_notes ?? '');
  const [validationError, setValidationError] = useState<string | null>(null);

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    const startIso = fromDateTimeLocalInput(startAt);
    const endIso = fromDateTimeLocalInput(endAt);
    const parsedVenueId = Number.parseInt(venueId, 10);
    if (!title.trim() || !Number.isFinite(parsedVenueId) || !startIso || !endIso) {
      setValidationError(t('errors.requiredFields'));
      return;
    }
    if (endIso <= startIso) {
      setValidationError(t('errors.endBeforeStart'));
      return;
    }
    setValidationError(null);
    await onSubmit({
      event_code: event ? undefined : eventCode.trim() || null,
      title: title.trim(),
      event_type: eventType,
      venue_id: parsedVenueId,
      start_at: startIso,
      end_at: endIso,
      setup_minutes: Number.parseInt(setupMinutes, 10) || 0,
      teardown_minutes: Number.parseInt(teardownMinutes, 10) || 0,
      expected_attendees: Math.max(1, Number.parseInt(expectedAttendees, 10) || 1),
      guaranteed_attendees: guaranteedAttendees.trim()
        ? Number.parseInt(guaranteedAttendees, 10)
        : null,
      setup_style: setupStyle,
      status,
      organizer_name: organizerName.trim() || null,
      organizer_email: organizerEmail.trim() || null,
      organizer_phone: organizerPhone.trim() || null,
      company_id: companyId ? Number(companyId) : null,
      guest_id: guestId ? Number(guestId) : null,
      allotment_id: allotmentId ? Number(allotmentId) : null,
      venue_fee: venueFee.trim() || '0',
      deposit_amount: depositAmount.trim() || '0',
      paid_amount: paidAmount.trim() || '0',
      currency: currency.trim().toUpperCase() || null,
      is_public_guest_event: isPublic,
      public_description: publicDescription.trim() || null,
      av_notes: avNotes.trim() || null,
      dietary_notes: dietaryNotes.trim() || null,
      internal_notes: internalNotes.trim() || null,
    });
  };

  return (
    <form onSubmit={(e) => void handleSave(e)}>
      <DialogTitle>{event ? t('events.edit') : t('events.add')}</DialogTitle>
      <DialogContent dividers>
        {(validationError || error) && (
          <Alert severity="error" sx={{ mb: 2 }} data-testid={isConflictError ? 'event-conflict-alert' : undefined}>
            {isConflictError && <AlertTitle>{t('events.conflictTitle')}</AlertTitle>}
            {validationError || error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          {!event && (
            <Grid size={{ xs: 12, sm: 4 }}>
              <TextField
                fullWidth
                size="small"
                label={t('events.fields.eventCode')}
                value={eventCode}
                onChange={(e) => setEventCode(e.target.value)}
              />
            </Grid>
          )}
          <Grid size={{ xs: 12, sm: event ? 8 : 8 }}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('events.fields.title')}
              value={title}
              onChange={(e) => setTitle(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('events.fields.eventType')}
              value={eventType}
              onChange={(e) => setEventType(e.target.value)}
            >
              {EVENT_TYPES.map((item) => (
                <MenuItem key={item} value={item}>
                  {tOr(`eventTypes.${item}`, item)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              select
              required
              fullWidth
              size="small"
              label={t('events.fields.venue')}
              value={venueId}
              onChange={(e) => setVenueId(e.target.value)}
            >
              {venues.map((v) => (
                <MenuItem key={v.id} value={String(v.id)} disabled={v.status === 'inactive'}>
                  {`${v.code} · ${v.name}`}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 6, sm: 3 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('events.fields.setupStyle')}
              value={setupStyle}
              onChange={(e) => setSetupStyle(e.target.value)}
            >
              {SETUP_STYLES.map((item) => (
                <MenuItem key={item} value={item}>
                  {tOr(`setupStyles.${item}`, item)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 6, sm: 3 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('events.fields.status')}
              value={status}
              onChange={(e) => setStatus(e.target.value)}
            >
              {EVENT_STATUSES.map((item) => (
                <MenuItem key={item} value={item}>
                  {tOr(`statuses.${item}`, item)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="datetime-local"
              slotProps={{ inputLabel: { shrink: true } }}
              label={t('events.fields.startAt')}
              value={startAt}
              onChange={(e) => setStartAt(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="datetime-local"
              slotProps={{ inputLabel: { shrink: true } }}
              label={t('events.fields.endAt')}
              value={endAt}
              onChange={(e) => setEndAt(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 3 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0 } }}
              label={t('events.fields.setupMinutes')}
              value={setupMinutes}
              onChange={(e) => setSetupMinutes(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 3 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0 } }}
              label={t('events.fields.teardownMinutes')}
              value={teardownMinutes}
              onChange={(e) => setTeardownMinutes(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 3 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 1 } }}
              label={t('events.fields.expectedAttendees')}
              value={expectedAttendees}
              onChange={(e) => setExpectedAttendees(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 3 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 1 } }}
              label={t('events.fields.guaranteedAttendees')}
              value={guaranteedAttendees}
              onChange={(e) => setGuaranteedAttendees(e.target.value)}
            />
          </Grid>

          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('events.fields.company')}
              value={companyId}
              onChange={(e) => setCompanyId(e.target.value)}
            >
              <MenuItem value="">{t('common:field.none')}</MenuItem>
              {companies.map((c) => (
                <MenuItem key={c.id} value={String(c.id)}>
                  {c.company_name}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('events.fields.guest')}
              value={guestId}
              onChange={(e) => setGuestId(e.target.value)}
            >
              <MenuItem value="">{t('common:field.none')}</MenuItem>
              {guests.map((g) => (
                <MenuItem key={g.id} value={String(g.id)}>
                  {[g.first_name, g.last_name].filter(Boolean).join(' ') || g.nick_name || `#${g.id}`}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('events.fields.allotment')}
              value={allotmentId}
              onChange={(e) => setAllotmentId(e.target.value)}
            >
              <MenuItem value="">{t('common:field.none')}</MenuItem>
              {allotments.map((a) => (
                <MenuItem key={a.id} value={String(a.id)}>
                  {`${a.allotment_code} · ${a.name}`}
                </MenuItem>
              ))}
            </TextField>
          </Grid>

          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              label={t('events.fields.organizerName')}
              value={organizerName}
              onChange={(e) => setOrganizerName(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="email"
              label={t('events.fields.organizerEmail')}
              value={organizerEmail}
              onChange={(e) => setOrganizerEmail(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              label={t('events.fields.organizerPhone')}
              value={organizerPhone}
              onChange={(e) => setOrganizerPhone(e.target.value)}
            />
          </Grid>

          <Grid size={{ xs: 6, sm: 3 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('events.fields.venueFee')}
              value={venueFee}
              onChange={(e) => setVenueFee(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 3 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('events.fields.depositAmount')}
              value={depositAmount}
              onChange={(e) => setDepositAmount(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 3 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('events.fields.paidAmount')}
              value={paidAmount}
              onChange={(e) => setPaidAmount(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 3 }}>
            <TextField
              fullWidth
              size="small"
              label={t('events.fields.currency')}
              value={currency}
              onChange={(e) => setCurrency(e.target.value)}
            />
          </Grid>

          <Grid size={12}>
            <FormControlLabel
              control={<Checkbox checked={isPublic} onChange={(e) => setIsPublic(e.target.checked)} />}
              label={t('events.fields.isPublicGuestEvent')}
            />
          </Grid>
          {isPublic && (
            <Grid size={12}>
              <TextField
                fullWidth
                multiline
                minRows={2}
                size="small"
                label={t('events.fields.publicDescription')}
                value={publicDescription}
                onChange={(e) => setPublicDescription(e.target.value)}
              />
            </Grid>
          )}
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('events.fields.avNotes')}
              value={avNotes}
              onChange={(e) => setAvNotes(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('events.fields.dietaryNotes')}
              value={dietaryNotes}
              onChange={(e) => setDietaryNotes(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('events.fields.internalNotes')}
              value={internalNotes}
              onChange={(e) => setInternalNotes(e.target.value)}
            />
          </Grid>
        </Grid>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={saving}>
          {t('common:actions.cancel')}
        </Button>
        <Button type="submit" variant="contained" disabled={saving}>
          {saving ? t('common:actions.saving') : t('common:actions.save')}
        </Button>
      </DialogActions>
    </form>
  );
};

export const EventFormDialog: React.FC<EventFormDialogProps> = ({ open, event, ...rest }) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={open} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="md">
      {open && <EventFormBody key={event?.id ?? 'new'} event={event} {...rest} />}
    </Dialog>
  );
};

// ---------------------------------------------------------------------------
// Venue Form Dialog
// ---------------------------------------------------------------------------

interface VenueFormDialogProps {
  open: boolean;
  venue: EventVenue | null;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (payload: CreateVenueRequest) => Promise<void>;
}

const VenueFormBody: React.FC<Omit<VenueFormDialogProps, 'open'>> = ({
  venue,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t, tOr } = useTranslation('events');
  const [code, setCode] = useState(venue?.code ?? '');
  const [name, setName] = useState(venue?.name ?? '');
  const [venueType, setVenueType] = useState(venue?.venue_type ?? 'ballroom');
  const [floor, setFloor] = useState(venue?.floor ?? '');
  const [location, setLocation] = useState(venue?.location ?? '');
  const [areaSqm, setAreaSqm] = useState(
    venue?.area_sqm !== null && venue?.area_sqm !== undefined ? String(venue.area_sqm) : '',
  );
  const [hourlyRate, setHourlyRate] = useState(venue ? String(venue.hourly_rate) : '0');
  const [halfDayRate, setHalfDayRate] = useState(venue ? String(venue.half_day_rate) : '0');
  const [fullDayRate, setFullDayRate] = useState(venue ? String(venue.full_day_rate) : '0');
  const [status, setStatus] = useState(venue?.status ?? 'active');
  const [amenitiesText, setAmenitiesText] = useState(
    Array.isArray(venue?.amenities_json) ? venue.amenities_json.join(', ') : '',
  );
  const [capacities, setCapacities] = useState<Record<string, string>>(() => {
    const initial: Record<string, string> = {};
    for (const style of SETUP_STYLES) {
      const val = venue?.capacities_json?.[style];
      initial[style] = val !== undefined ? String(val) : '';
    }
    return initial;
  });
  const [notes, setNotes] = useState(venue?.notes ?? '');
  const [validationError, setValidationError] = useState<string | null>(null);

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!code.trim() || !name.trim()) {
      setValidationError(t('errors.requiredFields'));
      return;
    }
    setValidationError(null);

    const capacitiesJson: Record<string, number> = {};
    for (const [style, raw] of Object.entries(capacities)) {
      const num = Number.parseInt(raw, 10);
      if (raw.trim() && Number.isFinite(num) && num > 0) {
        capacitiesJson[style] = num;
      }
    }

    const amenitiesJson = amenitiesText
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);

    await onSubmit({
      code: code.trim(),
      name: name.trim(),
      venue_type: venueType,
      floor: floor.trim() || null,
      location: location.trim() || null,
      area_sqm: areaSqm.trim() || null,
      hourly_rate: hourlyRate.trim() || '0',
      half_day_rate: halfDayRate.trim() || '0',
      full_day_rate: fullDayRate.trim() || '0',
      capacities_json: capacitiesJson,
      amenities_json: amenitiesJson,
      status,
      notes: notes.trim() || null,
    });
  };

  return (
    <form onSubmit={(e) => void handleSave(e)}>
      <DialogTitle>{venue ? t('venues.edit') : t('venues.add')}</DialogTitle>
      <DialogContent dividers>
        {(validationError || error) && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {validationError || error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('venues.fields.code')}
              value={code}
              onChange={(e) => setCode(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 8 }}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('venues.fields.name')}
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('venues.fields.venueType')}
              value={venueType}
              onChange={(e) => setVenueType(e.target.value)}
            >
              {VENUE_TYPES.map((item) => (
                <MenuItem key={item} value={item}>
                  {tOr(`venueTypes.${item}`, item)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('venues.fields.status')}
              value={status}
              onChange={(e) => setStatus(e.target.value)}
            >
              {VENUE_STATUSES.map((item) => (
                <MenuItem key={item} value={item}>
                  {tOr(`venueStatuses.${item}`, item)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.1' } }}
              label={t('venues.fields.areaSqm')}
              value={areaSqm}
              onChange={(e) => setAreaSqm(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              label={t('venues.fields.floor')}
              value={floor}
              onChange={(e) => setFloor(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 8 }}>
            <TextField
              fullWidth
              size="small"
              label={t('venues.fields.location')}
              value={location}
              onChange={(e) => setLocation(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('venues.fields.hourlyRate')}
              value={hourlyRate}
              onChange={(e) => setHourlyRate(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('venues.fields.halfDayRate')}
              value={halfDayRate}
              onChange={(e) => setHalfDayRate(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('venues.fields.fullDayRate')}
              value={fullDayRate}
              onChange={(e) => setFullDayRate(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mb: 1 }}>
              {t('venues.capacities')}
            </Typography>
            <Grid container spacing={1}>
              {SETUP_STYLES.map((style) => (
                <Grid key={style} size={{ xs: 6, sm: 4 }}>
                  <TextField
                    fullWidth
                    size="small"
                    type="number"
                    slotProps={{ htmlInput: { min: 0 } }}
                    label={tOr(`setupStyles.${style}`, style)}
                    value={capacities[style] ?? ''}
                    onChange={(e) =>
                      setCapacities((prev) => ({ ...prev, [style]: e.target.value }))
                    }
                  />
                </Grid>
              ))}
            </Grid>
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              size="small"
              placeholder={t('venues.amenitiesPlaceholder')}
              label={t('venues.fields.amenities')}
              value={amenitiesText}
              onChange={(e) => setAmenitiesText(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('venues.fields.notes')}
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
            />
          </Grid>
        </Grid>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={saving}>
          {t('common:actions.cancel')}
        </Button>
        <Button type="submit" variant="contained" disabled={saving}>
          {saving ? t('common:actions.saving') : t('common:actions.save')}
        </Button>
      </DialogActions>
    </form>
  );
};

export const VenueFormDialog: React.FC<VenueFormDialogProps> = ({ open, venue, ...rest }) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={open} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="sm">
      {open && <VenueFormBody key={venue?.id ?? 'new'} venue={venue} {...rest} />}
    </Dialog>
  );
};

// ---------------------------------------------------------------------------
// Line Item Dialog (with live subtotal/tax/total preview)
// ---------------------------------------------------------------------------

interface LineItemDialogProps {
  open: boolean;
  item: EventLineItem | null;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (payload: CreateLineItemRequest) => Promise<void>;
}

const LineItemBody: React.FC<Omit<LineItemDialogProps, 'open'>> = ({
  item,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t, tOr } = useTranslation('events');
  const { format: formatCurrency } = useCurrency();
  const [category, setCategory] = useState(item?.category ?? 'catering');
  const [description, setDescription] = useState(item?.description ?? '');
  const [quantity, setQuantity] = useState(item ? String(item.quantity) : '1');
  const [unitPrice, setUnitPrice] = useState(item ? String(item.unit_price) : '');
  const [taxAmount, setTaxAmount] = useState(item ? String(item.tax_amount) : '0');
  const [notes, setNotes] = useState(item?.notes ?? '');
  const [validationError, setValidationError] = useState<string | null>(null);

  const liveLineSubtotal = useMemo(() => {
    const qty = Number(quantity) || 0;
    return multiplyMoney(toMoneyNumber(unitPrice), qty);
  }, [quantity, unitPrice]);

  const liveLineTotal = useMemo(
    () => addMoney(liveLineSubtotal, toMoneyNumber(taxAmount)),
    [liveLineSubtotal, taxAmount],
  );

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    const qty = Number(quantity);
    if (!description.trim() || !unitPrice.trim() || !Number.isFinite(qty) || qty <= 0) {
      setValidationError(t('errors.requiredFields'));
      return;
    }
    setValidationError(null);
    await onSubmit({
      category,
      description: description.trim(),
      quantity: quantity.trim(),
      unit_price: unitPrice.trim(),
      tax_amount: taxAmount.trim() || '0',
      notes: notes.trim() || null,
    });
  };

  return (
    <form onSubmit={(e) => void handleSave(e)}>
      <DialogTitle>{item ? t('lineItems.edit') : t('lineItems.add')}</DialogTitle>
      <DialogContent dividers>
        {(validationError || error) && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {validationError || error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          <Grid size={{ xs: 12, sm: 5 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('lineItems.fields.category')}
              value={category}
              onChange={(e) => setCategory(e.target.value)}
            >
              {LINE_ITEM_CATEGORIES.map((cat) => (
                <MenuItem key={cat} value={cat}>
                  {tOr(`lineItemCategories.${cat}`, cat)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 7 }}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('lineItems.fields.description')}
              value={description}
              onChange={(e) => setDescription(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 4 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0.01, step: '0.01' } }}
              label={t('lineItems.fields.quantity')}
              value={quantity}
              onChange={(e) => setQuantity(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 4 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('lineItems.fields.unitPrice')}
              value={unitPrice}
              onChange={(e) => setUnitPrice(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('lineItems.fields.taxAmount')}
              value={taxAmount}
              onChange={(e) => setTaxAmount(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <Alert severity="info">
              {t('lineItems.liveTotal', { amount: formatCurrency(liveLineTotal) })}
            </Alert>
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('lineItems.fields.notes')}
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
            />
          </Grid>
        </Grid>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={saving}>
          {t('common:actions.cancel')}
        </Button>
        <Button type="submit" variant="contained" disabled={saving}>
          {saving ? t('common:actions.saving') : t('common:actions.save')}
        </Button>
      </DialogActions>
    </form>
  );
};

export const LineItemDialog: React.FC<LineItemDialogProps> = ({ open, item, ...rest }) => (
  <Dialog open={open} onClose={rest.onClose} fullWidth maxWidth="sm">
    {open && <LineItemBody key={item?.id ?? 'new'} item={item} {...rest} />}
  </Dialog>
);

// ---------------------------------------------------------------------------
// Task Dialog
// ---------------------------------------------------------------------------

interface TaskDialogProps {
  open: boolean;
  task: EventTask | null;
  staff: StaffDirectoryEntry[];
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (payload: CreateTaskRequest) => Promise<void>;
}

const TaskBody: React.FC<Omit<TaskDialogProps, 'open'>> = ({
  task,
  staff,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t, tOr } = useTranslation('events');
  const [title, setTitle] = useState(task?.title ?? '');
  const [department, setDepartment] = useState(task?.department ?? 'banquet');
  const [dueAt, setDueAt] = useState(task?.due_at ? toDateTimeLocalInput(task.due_at) : '');
  const [assignedTo, setAssignedTo] = useState(
    task?.assigned_to ? String(task.assigned_to) : '',
  );
  const [status, setStatus] = useState(task?.status ?? 'pending');
  const [notes, setNotes] = useState(task?.notes ?? '');
  const [validationError, setValidationError] = useState<string | null>(null);

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!title.trim()) {
      setValidationError(t('errors.requiredFields'));
      return;
    }
    setValidationError(null);
    await onSubmit({
      title: title.trim(),
      department,
      due_at: dueAt ? fromDateTimeLocalInput(dueAt) : null,
      assigned_to: assignedTo ? Number(assignedTo) : null,
      status,
      notes: notes.trim() || null,
    });
  };

  return (
    <form onSubmit={(e) => void handleSave(e)}>
      <DialogTitle>{task ? t('tasks.edit') : t('tasks.add')}</DialogTitle>
      <DialogContent dividers>
        {(validationError || error) && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {validationError || error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          <Grid size={12}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('tasks.fields.title')}
              value={title}
              onChange={(e) => setTitle(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('tasks.fields.department')}
              value={department}
              onChange={(e) => setDepartment(e.target.value)}
            >
              {TASK_DEPARTMENTS.map((dept) => (
                <MenuItem key={dept} value={dept}>
                  {tOr(`taskDepartments.${dept}`, dept)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 6 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('tasks.fields.status')}
              value={status}
              onChange={(e) => setStatus(e.target.value)}
            >
              {TASK_STATUSES.map((st) => (
                <MenuItem key={st} value={st}>
                  {tOr(`taskStatuses.${st}`, st)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              type="datetime-local"
              slotProps={{ inputLabel: { shrink: true } }}
              label={t('tasks.fields.dueAt')}
              value={dueAt}
              onChange={(e) => setDueAt(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('tasks.fields.assignedTo')}
              value={assignedTo}
              onChange={(e) => setAssignedTo(e.target.value)}
            >
              <MenuItem value="">{t('common:field.none')}</MenuItem>
              {staff.map((member) => (
                <MenuItem key={member.id} value={String(member.id)}>
                  {member.full_name || member.username}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('tasks.fields.notes')}
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
            />
          </Grid>
        </Grid>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={saving}>
          {t('common:actions.cancel')}
        </Button>
        <Button type="submit" variant="contained" disabled={saving}>
          {saving ? t('common:actions.saving') : t('common:actions.save')}
        </Button>
      </DialogActions>
    </form>
  );
};

export const TaskDialog: React.FC<TaskDialogProps> = ({ open, task, ...rest }) => (
  <Dialog open={open} onClose={rest.onClose} fullWidth maxWidth="sm">
    {open && <TaskBody key={task?.id ?? 'new'} task={task} {...rest} />}
  </Dialog>
);

// ---------------------------------------------------------------------------
// Post to Ledger Dialog
// ---------------------------------------------------------------------------

interface PostToLedgerDialogProps {
  open: boolean;
  event: HotelEvent | null;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (payload: PostEventToLedgerRequest) => Promise<void>;
}

export const PostToLedgerDialog: React.FC<PostToLedgerDialogProps> = ({
  open,
  event,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t, tOr } = useTranslation('events');
  const [folioType, setFolioType] = useState('city_ledger');
  const [dueDate, setDueDate] = useState(formatLocalDate(addLocalDays(new Date(), 30)));
  const [notes, setNotes] = useState('');

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    await onSubmit({
      folio_type: folioType,
      due_date: dueDate || null,
      notes: notes.trim() || null,
    });
  };

  return (
    <Dialog open={open} onClose={onClose} fullWidth maxWidth="xs">
      <form onSubmit={(e) => void handleSubmit(e)}>
        <DialogTitle>{t('events.postToLedgerTitle')}</DialogTitle>
        <DialogContent dividers>
          {error && (
            <Alert severity="error" sx={{ mb: 2 }}>
              {error}
            </Alert>
          )}
          {event && (
            <Stack spacing={2}>
              <Typography variant="body2" sx={{ fontWeight: 700 }}>
                {`${event.event_code} · ${event.title}`}
              </Typography>
              <TextField
                select
                fullWidth
                size="small"
                label={t('detail.folioType')}
                value={folioType}
                onChange={(e) => setFolioType(e.target.value)}
              >
                {LEDGER_FOLIO_TYPES.map((ft) => (
                  <MenuItem key={ft} value={ft}>
                    {tOr(`folioTypes.${ft}`, ft)}
                  </MenuItem>
                ))}
              </TextField>
              <TextField
                fullWidth
                size="small"
                type="date"
                slotProps={{ inputLabel: { shrink: true } }}
                label={t('detail.dueDate')}
                value={dueDate}
                onChange={(e) => setDueDate(e.target.value)}
              />
              <TextField
                fullWidth
                multiline
                minRows={2}
                size="small"
                label={t('detail.postingNotes')}
                value={notes}
                onChange={(e) => setNotes(e.target.value)}
              />
            </Stack>
          )}
        </DialogContent>
        <DialogActions>
          <Button onClick={onClose} disabled={saving}>
            {t('common:actions.cancel')}
          </Button>
          <Button type="submit" variant="contained" disabled={saving}>
            {saving ? t('common:actions.saving') : t('events.postToLedger')}
          </Button>
        </DialogActions>
      </form>
    </Dialog>
  );
};
