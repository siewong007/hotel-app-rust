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
  CreateLostAndFoundRequest,
  LostAndFoundItem,
} from '../../../api/lostAndFound.service';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n';
import { formatLocalDate } from '../../../utils/date';

export const LOST_FOUND_CATEGORIES = [
  'electronics',
  'documents',
  'jewelry',
  'clothing',
  'keys',
  'bags',
  'other',
] as const;

interface LostAndFoundFormDialogProps {
  open: boolean;
  item: LostAndFoundItem | null;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (payload: CreateLostAndFoundRequest) => Promise<void>;
}

const LostAndFoundFormBody: React.FC<Omit<LostAndFoundFormDialogProps, 'open'>> = ({
  item,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t } = useTranslation('operations');

  const [title, setTitle] = useState(item?.title ?? '');
  const [category, setCategory] = useState(item?.category || 'electronics');
  const [description, setDescription] = useState(item?.description ?? '');
  const [foundLocation, setFoundLocation] = useState(item?.found_location ?? '');
  const [storageLocation, setStorageLocation] = useState(item?.storage_location ?? '');
  const [foundDate, setFoundDate] = useState(
    item ? item.found_date.slice(0, 10) : formatLocalDate(),
  );
  const [foundByName, setFoundByName] = useState(item?.found_by_name ?? '');
  const [roomId, setRoomId] = useState(item?.room_id ? String(item.room_id) : '');
  const [bookingId, setBookingId] = useState(item?.booking_id ? String(item.booking_id) : '');
  const [guestId, setGuestId] = useState(item?.guest_id ? String(item.guest_id) : '');
  const [status, setStatus] = useState(item?.status ?? 'stored');
  const [photoUrl, setPhotoUrl] = useState(item?.photo_url ?? '');
  const [notes, setNotes] = useState(item?.notes ?? '');
  const [validationError, setValidationError] = useState<string | null>(null);

  const parseOptionalInt = (raw: string): number | null => {
    const trimmed = raw.trim();
    if (!trimmed) return null;
    const val = Number.parseInt(trimmed, 10);
    return Number.isFinite(val) ? val : null;
  };

  const handleSave = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!title.trim() || !category.trim() || !foundLocation.trim()) {
      setValidationError(t('lostAndFound.errors.requiredFields'));
      return;
    }
    setValidationError(null);

    await onSubmit({
      title: title.trim(),
      category: category.trim(),
      description: description.trim() || null,
      found_location: foundLocation.trim(),
      storage_location: storageLocation.trim() || null,
      found_date: foundDate || undefined,
      found_by_name: foundByName.trim() || null,
      room_id: parseOptionalInt(roomId),
      booking_id: parseOptionalInt(bookingId),
      guest_id: parseOptionalInt(guestId),
      status,
      photo_url: photoUrl.trim() || null,
      notes: notes.trim() || null,
    });
  };

  return (
    <form onSubmit={(e) => void handleSave(e)}>
      <DialogTitle>
        {item ? t('lostAndFound.editItem') : t('lostAndFound.logItem')}
      </DialogTitle>
      <DialogContent dividers>
        {(validationError || error) && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {validationError || error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          <Grid size={{ xs: 12, sm: 7 }}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('lostAndFound.fields.title')}
              value={title}
              onChange={(e) => setTitle(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 5 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('lostAndFound.fields.category')}
              value={category}
              onChange={(e) => setCategory(e.target.value)}
            >
              {LOST_FOUND_CATEGORIES.map((cat) => (
                <MenuItem key={cat} value={cat}>
                  {t(`lostAndFound.categories.${cat}`)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('lostAndFound.fields.foundLocation')}
              value={foundLocation}
              onChange={(e) => setFoundLocation(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              label={t('lostAndFound.fields.storageLocation')}
              value={storageLocation}
              onChange={(e) => setStorageLocation(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="date"
              label={t('lostAndFound.fields.foundDate')}
              slotProps={{ inputLabel: { shrink: true } }}
              value={foundDate}
              onChange={(e) => setFoundDate(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              label={t('lostAndFound.fields.foundByName')}
              value={foundByName}
              onChange={(e) => setFoundByName(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('lostAndFound.fields.status')}
              value={status}
              onChange={(e) => setStatus(e.target.value)}
            >
              <MenuItem value="stored">{t('lostAndFound.statuses.stored')}</MenuItem>
              <MenuItem value="matched">{t('lostAndFound.statuses.matched')}</MenuItem>
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              label={t('lostAndFound.fields.room')}
              value={roomId}
              onChange={(e) => setRoomId(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              label={t('lostAndFound.fields.booking')}
              value={bookingId}
              onChange={(e) => setBookingId(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              label={t('lostAndFound.fields.guest')}
              value={guestId}
              onChange={(e) => setGuestId(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              size="small"
              label={t('lostAndFound.fields.photoUrl')}
              value={photoUrl}
              onChange={(e) => setPhotoUrl(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('lostAndFound.fields.description')}
              value={description}
              onChange={(e) => setDescription(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('lostAndFound.fields.notes')}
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

export const LostAndFoundFormDialog: React.FC<LostAndFoundFormDialogProps> = ({
  open,
  item,
  ...rest
}) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={open} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="sm">
      {open && <LostAndFoundFormBody key={item?.id ?? 'new'} item={item} {...rest} />}
    </Dialog>
  );
};
