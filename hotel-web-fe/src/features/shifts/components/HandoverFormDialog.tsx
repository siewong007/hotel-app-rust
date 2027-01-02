import React, { useState } from 'react';
import {
  Alert,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  FormControlLabel,
  Grid,
  MenuItem,
  Switch,
  TextField,
} from '@mui/material';
import type { CreateHandoverRequest, ShiftHandover } from '../../../api/shifts.service';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n';
import { formatLocalDate } from '../../../utils/date';

export const SHIFT_NAMES = ['morning', 'afternoon', 'night'] as const;
export const HANDOVER_CATEGORIES = [
  'general',
  'vip',
  'arrival',
  'departure',
  'maintenance',
  'billing',
  'urgent',
] as const;
export const HANDOVER_PRIORITIES = ['low', 'normal', 'high', 'urgent'] as const;

interface HandoverFormDialogProps {
  open: boolean;
  handover: ShiftHandover | null;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (payload: CreateHandoverRequest) => Promise<void>;
}

const HandoverFormBody: React.FC<Omit<HandoverFormDialogProps, 'open'>> = ({
  handover,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t } = useTranslation('operations');

  const [shiftDate, setShiftDate] = useState(
    handover ? handover.shift_date.slice(0, 10) : formatLocalDate(),
  );
  const [shiftName, setShiftName] = useState(handover?.shift_name ?? 'morning');
  const [category, setCategory] = useState(handover?.category ?? 'general');
  const [priority, setPriority] = useState(handover?.priority ?? 'normal');
  const [title, setTitle] = useState(handover?.title ?? '');
  const [body, setBody] = useState(handover?.body ?? '');
  const [roomId, setRoomId] = useState(handover?.room_id ? String(handover.room_id) : '');
  const [bookingId, setBookingId] = useState(
    handover?.booking_id ? String(handover.booking_id) : '',
  );
  const [isPinned, setIsPinned] = useState(handover?.is_pinned ?? false);
  const [validationError, setValidationError] = useState<string | null>(null);

  const handleSave = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!title.trim() || !body.trim()) {
      setValidationError(t('shifts.errors.titleBodyRequired'));
      return;
    }
    setValidationError(null);
    const parsedRoom = roomId.trim() ? Number.parseInt(roomId.trim(), 10) : null;
    const parsedBooking = bookingId.trim() ? Number.parseInt(bookingId.trim(), 10) : null;

    await onSubmit({
      shift_date: shiftDate || undefined,
      shift_name: shiftName,
      category,
      priority,
      title: title.trim(),
      body: body.trim(),
      room_id: parsedRoom && Number.isFinite(parsedRoom) ? parsedRoom : null,
      booking_id: parsedBooking && Number.isFinite(parsedBooking) ? parsedBooking : null,
      is_pinned: isPinned,
    });
  };

  return (
    <form onSubmit={(e) => void handleSave(e)}>
      <DialogTitle>
        {handover ? t('shifts.handover.editNote') : t('shifts.handover.newNote')}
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
              fullWidth
              size="small"
              type="date"
              label={t('shifts.handover.fields.shiftDate')}
              slotProps={{ inputLabel: { shrink: true } }}
              value={shiftDate}
              onChange={(e) => setShiftDate(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('shifts.handover.fields.shiftName')}
              value={shiftName}
              onChange={(e) => setShiftName(e.target.value)}
            >
              {SHIFT_NAMES.map((shift) => (
                <MenuItem key={shift} value={shift}>
                  {t(`shifts.shiftNames.${shift}`)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('shifts.handover.fields.category')}
              value={category}
              onChange={(e) => setCategory(e.target.value)}
            >
              {HANDOVER_CATEGORIES.map((cat) => (
                <MenuItem key={cat} value={cat}>
                  {t(`shifts.handover.categories.${cat}`)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('shifts.handover.fields.priority')}
              value={priority}
              onChange={(e) => setPriority(e.target.value)}
            >
              {HANDOVER_PRIORITIES.map((prio) => (
                <MenuItem key={prio} value={prio}>
                  {t(`shifts.handover.priorities.${prio}`)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={12}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('shifts.handover.fields.title')}
              value={title}
              onChange={(e) => setTitle(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <TextField
              required
              fullWidth
              multiline
              minRows={3}
              size="small"
              label={t('shifts.handover.fields.body')}
              value={body}
              onChange={(e) => setBody(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              label={t('shifts.handover.fields.room')}
              value={roomId}
              onChange={(e) => setRoomId(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              label={t('shifts.handover.fields.booking')}
              value={bookingId}
              onChange={(e) => setBookingId(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <FormControlLabel
              control={<Switch checked={isPinned} onChange={(e) => setIsPinned(e.target.checked)} />}
              label={t('shifts.handover.fields.isPinned')}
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

export const HandoverFormDialog: React.FC<HandoverFormDialogProps> = ({
  open,
  handover,
  ...rest
}) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={open} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="sm">
      {open && <HandoverFormBody key={handover?.id ?? 'new'} handover={handover} {...rest} />}
    </Dialog>
  );
};
