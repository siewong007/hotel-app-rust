import React, { useState } from 'react';
import {
  Alert,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Grid,
  MenuItem,
  TextField,
} from '@mui/material';
import type {
  ConvertWaitlistRequest,
  CreateWaitlistRequest,
  NotifyWaitlistRequest,
  WaitlistEntry,
} from '../../../api/waitlist.service';
import type { RoomType } from '../../../types';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n';
import { addLocalDays, formatLocalDate } from '../../../utils/date';

interface WaitlistFormDialogProps {
  open: boolean;
  entry: WaitlistEntry | null;
  roomTypes: RoomType[];
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (payload: CreateWaitlistRequest) => Promise<void>;
}

const WaitlistFormBody: React.FC<Omit<WaitlistFormDialogProps, 'open'>> = ({
  entry,
  roomTypes,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t } = useTranslation('operations');

  const [guestName, setGuestName] = useState(entry?.guest_name ?? '');
  const [guestEmail, setGuestEmail] = useState(entry?.guest_email ?? '');
  const [guestPhone, setGuestPhone] = useState(entry?.guest_phone ?? '');
  const [roomTypeId, setRoomTypeId] = useState(
    entry ? String(entry.room_type_id) : roomTypes[0]?.id ? String(roomTypes[0].id) : '',
  );
  const [checkInDate, setCheckInDate] = useState(
    entry ? entry.check_in_date.slice(0, 10) : formatLocalDate(),
  );
  const [checkOutDate, setCheckOutDate] = useState(
    entry ? entry.check_out_date.slice(0, 10) : formatLocalDate(addLocalDays(new Date(), 1)),
  );
  const [adults, setAdults] = useState(entry ? String(entry.adults) : '1');
  const [children, setChildren] = useState(entry ? String(entry.children) : '0');
  const [maxRate, setMaxRate] = useState(
    entry && entry.max_rate !== null ? String(entry.max_rate) : '',
  );
  const [priority, setPriority] = useState(entry ? String(entry.priority) : '0');
  const [notes, setNotes] = useState(entry?.notes ?? '');
  const [validationError, setValidationError] = useState<string | null>(null);

  const handleSave = async (event: React.FormEvent) => {
    event.preventDefault();
    const rtId = Number.parseInt(roomTypeId, 10);
    if (
      !guestName.trim() ||
      !Number.isFinite(rtId) ||
      !checkInDate ||
      !checkOutDate ||
      checkOutDate <= checkInDate
    ) {
      setValidationError(t('waitlist.errors.requiredFields'));
      return;
    }
    setValidationError(null);
    await onSubmit({
      guest_name: guestName.trim(),
      guest_email: guestEmail.trim() || null,
      guest_phone: guestPhone.trim() || null,
      room_type_id: rtId,
      check_in_date: checkInDate,
      check_out_date: checkOutDate,
      adults: Number.parseInt(adults || '1', 10) || 1,
      children: Number.parseInt(children || '0', 10) || 0,
      max_rate: maxRate.trim() ? Number(maxRate).toFixed(2) : null,
      priority: Number.parseInt(priority || '0', 10) || 0,
      notes: notes.trim() || null,
    });
  };

  return (
    <form onSubmit={(e) => void handleSave(e)}>
      <DialogTitle>
        {entry ? t('waitlist.editEntry') : t('waitlist.addEntry')}
      </DialogTitle>
      <DialogContent dividers>
        {(validationError || error) && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {validationError || error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('waitlist.fields.guestName')}
              value={guestName}
              onChange={(e) => setGuestName(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              select
              required
              fullWidth
              size="small"
              label={t('waitlist.fields.roomType')}
              value={roomTypeId}
              onChange={(e) => setRoomTypeId(e.target.value)}
            >
              {roomTypes.map((rt) => (
                <MenuItem key={rt.id} value={String(rt.id)}>
                  {rt.name}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              type="email"
              label={t('waitlist.fields.guestEmail')}
              value={guestEmail}
              onChange={(e) => setGuestEmail(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              label={t('waitlist.fields.guestPhone')}
              value={guestPhone}
              onChange={(e) => setGuestPhone(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="date"
              label={t('waitlist.fields.checkInDate')}
              slotProps={{ inputLabel: { shrink: true } }}
              value={checkInDate}
              onChange={(e) => setCheckInDate(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="date"
              label={t('waitlist.fields.checkOutDate')}
              slotProps={{ inputLabel: { shrink: true } }}
              value={checkOutDate}
              onChange={(e) => setCheckOutDate(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 3 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 1 } }}
              label={t('waitlist.fields.adults')}
              value={adults}
              onChange={(e) => setAdults(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 3 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0 } }}
              label={t('waitlist.fields.children')}
              value={children}
              onChange={(e) => setChildren(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 3 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('waitlist.fields.maxRate')}
              value={maxRate}
              onChange={(e) => setMaxRate(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 3 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              label={t('waitlist.fields.priority')}
              value={priority}
              onChange={(e) => setPriority(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('waitlist.fields.notes')}
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
            />
          </Grid>
        </Grid>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={saving}>
          {t('common.cancel')}
        </Button>
        <Button type="submit" variant="contained" disabled={saving}>
          {saving ? t('common.saving') : t('common.save')}
        </Button>
      </DialogActions>
    </form>
  );
};

export const WaitlistFormDialog: React.FC<WaitlistFormDialogProps> = ({ open, entry, ...rest }) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={open} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="sm">
      {open && <WaitlistFormBody key={entry?.id ?? 'new'} entry={entry} {...rest} />}
    </Dialog>
  );
};

interface WaitlistActionDialogProps {
  entry: WaitlistEntry | null;
  mode: 'notify' | 'convert' | null;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onNotify: (id: number, payload: NotifyWaitlistRequest) => Promise<void>;
  onConvert: (id: number, payload: ConvertWaitlistRequest) => Promise<void>;
}

const WaitlistActionBody: React.FC<{
  entry: WaitlistEntry;
  mode: 'notify' | 'convert';
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onNotify: (id: number, payload: NotifyWaitlistRequest) => Promise<void>;
  onConvert: (id: number, payload: ConvertWaitlistRequest) => Promise<void>;
}> = ({ entry, mode, saving, error, onClose, onNotify, onConvert }) => {
  const { t } = useTranslation('operations');
  const [notes, setNotes] = useState('');
  const [bookingId, setBookingId] = useState('');

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    if (mode === 'notify') {
      await onNotify(entry.id, { notes: notes.trim() || null });
    } else {
      const parsed = bookingId.trim() ? Number.parseInt(bookingId.trim(), 10) : null;
      await onConvert(entry.id, {
        converted_booking_id: parsed && Number.isFinite(parsed) ? parsed : null,
      });
    }
  };

  return (
    <form onSubmit={(e) => void handleSubmit(e)}>
      <DialogTitle>
        {mode === 'notify' ? t('waitlist.actions.notifyTitle') : t('waitlist.actions.convertTitle')}
      </DialogTitle>
      <DialogContent dividers>
        {error && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {error}
          </Alert>
        )}
        {mode === 'notify' ? (
          <TextField
            fullWidth
            multiline
            minRows={2}
            size="small"
            label={t('waitlist.fields.notifyNotes')}
            value={notes}
            onChange={(e) => setNotes(e.target.value)}
          />
        ) : (
          <TextField
            fullWidth
            size="small"
            type="number"
            label={t('waitlist.fields.convertedBookingId')}
            value={bookingId}
            onChange={(e) => setBookingId(e.target.value)}
          />
        )}
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={saving}>
          {t('common.cancel')}
        </Button>
        <Button type="submit" variant="contained" disabled={saving}>
          {saving ? t('common.saving') : t('common.confirm')}
        </Button>
      </DialogActions>
    </form>
  );
};

export const WaitlistActionDialog: React.FC<WaitlistActionDialogProps> = ({
  entry,
  mode,
  ...rest
}) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={Boolean(entry && mode)} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="xs">
      {entry && mode && (
        <WaitlistActionBody key={`${entry.id}-${mode}`} entry={entry} mode={mode} {...rest} />
      )}
    </Dialog>
  );
};
