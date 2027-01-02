import { useState } from 'react';
import {
  Alert,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  FormControlLabel,
  MenuItem,
  Stack,
  Switch,
  TextField,
} from '@mui/material';

import { useIsPhone } from '../../../hooks/useIsPhone';
import { useResetOnChange } from '../../../hooks/useResetOnChange';
import { useTranslation } from '../../../i18n/useTranslation';
import { useRateRoomTypes } from '../../rates/hooks/useRatePlans';
import { useRooms } from '../../rooms/hooks/useRoomQueries';
import { useChannels } from '../hooks/useChannels';
import type { CreateIcalFeedRequest, IcalFeedDirection } from '../types';

interface Props {
  open: boolean;
  initialDirection: IcalFeedDirection;
  saving: boolean;
  errorMessage?: string | null;
  onClose: () => void;
  onSubmit: (input: CreateIcalFeedRequest) => void;
}

interface FormState {
  name: string;
  direction: IcalFeedDirection;
  channelId: string;
  roomTypeId: string;
  roomId: string;
  externalUrl: string;
  isActive: boolean;
}

const emptyForm = (direction: IcalFeedDirection): FormState => ({
  name: '',
  direction,
  channelId: '',
  roomTypeId: '',
  roomId: '',
  externalUrl: '',
  isActive: true,
});

export const IcalFeedDialog = ({
  open,
  initialDirection,
  saving,
  errorMessage,
  onClose,
  onSubmit,
}: Props) => {
  const { t } = useTranslation('channels');
  const isPhone = useIsPhone();
  const [form, setForm] = useState<FormState>(() => emptyForm(initialDirection));

  const channelsQuery = useChannels();
  const roomTypesQuery = useRateRoomTypes();
  const roomsQuery = useRooms(open);

  useResetOnChange([open, initialDirection], () => {
    if (open) setForm(emptyForm(initialDirection));
  });

  const set = (patch: Partial<FormState>) =>
    setForm((current) => ({ ...current, ...patch }));

  const trimmedName = form.name.trim();
  const trimmedUrl = form.externalUrl.trim();
  const valid =
    trimmedName.length > 0 &&
    (form.direction === 'export' || trimmedUrl.length > 0);

  const handleSubmit = () => {
    const payload: CreateIcalFeedRequest = {
      name: trimmedName,
      direction: form.direction,
      channel_id: form.channelId ? Number(form.channelId) : null,
      room_type_id: form.roomTypeId ? Number(form.roomTypeId) : null,
      room_id: form.roomId ? Number(form.roomId) : null,
      is_active: form.isActive,
      ...(form.direction === 'import' ? { external_url: trimmedUrl } : {}),
    };
    onSubmit(payload);
  };

  return (
    <Dialog
      open={open}
      onClose={saving ? undefined : onClose}
      maxWidth="sm"
      fullWidth
      fullScreen={isPhone}
    >
      <DialogTitle>
        {form.direction === 'export'
          ? t('ical.dialog.newExportTitle')
          : t('ical.dialog.newImportTitle')}
      </DialogTitle>
      <DialogContent dividers>
        <Stack spacing={2} sx={{ mt: 0.5 }}>
          {errorMessage ? <Alert severity="error">{errorMessage}</Alert> : null}
          <TextField
            select
            label={t('ical.fields.direction')}
            value={form.direction}
            onChange={(event) =>
              set({ direction: event.target.value as IcalFeedDirection })
            }
            disabled={saving}
            fullWidth
          >
            <MenuItem value="export">{t('ical.directions.export')}</MenuItem>
            <MenuItem value="import">{t('ical.directions.import')}</MenuItem>
          </TextField>

          <TextField
            label={t('ical.fields.name')}
            value={form.name}
            onChange={(event) => set({ name: event.target.value })}
            placeholder={t('ical.fields.namePlaceholder')}
            required
            disabled={saving}
            fullWidth
          />

          {form.direction === 'import' ? (
            <TextField
              label={t('ical.fields.externalUrl')}
              value={form.externalUrl}
              onChange={(event) => set({ externalUrl: event.target.value })}
              placeholder={t('ical.fields.externalUrlPlaceholder')}
              helperText={t('ical.fields.externalUrlHelp')}
              required
              disabled={saving}
              fullWidth
            />
          ) : (
            <Alert severity="info">{t('ical.dialog.exportHint')}</Alert>
          )}

          <TextField
            select
            label={t('ical.fields.channel')}
            value={form.channelId}
            onChange={(event) => set({ channelId: event.target.value })}
            disabled={saving}
            fullWidth
          >
            <MenuItem value="">{t('ical.fields.anyScope')}</MenuItem>
            {(channelsQuery.data ?? []).map((channel) => (
              <MenuItem key={channel.id} value={String(channel.id)}>
                {channel.name}
              </MenuItem>
            ))}
          </TextField>

          <Stack direction={{ xs: 'column', sm: 'row' }} spacing={2}>
            <TextField
              select
              label={t('ical.fields.roomType')}
              value={form.roomTypeId}
              onChange={(event) => set({ roomTypeId: event.target.value })}
              disabled={saving}
              fullWidth
            >
              <MenuItem value="">{t('ical.fields.anyScope')}</MenuItem>
              {(roomTypesQuery.data ?? []).map((rt) => (
                <MenuItem key={rt.id} value={String(rt.id)}>
                  {rt.name}
                </MenuItem>
              ))}
            </TextField>

            <TextField
              select
              label={t('ical.fields.room')}
              value={form.roomId}
              onChange={(event) => set({ roomId: event.target.value })}
              disabled={saving}
              fullWidth
            >
              <MenuItem value="">{t('ical.fields.anyScope')}</MenuItem>
              {(roomsQuery.data ?? []).map((room) => (
                <MenuItem key={room.id} value={String(room.id)}>
                  {room.room_number}
                </MenuItem>
              ))}
            </TextField>
          </Stack>

          <FormControlLabel
            control={
              <Switch
                checked={form.isActive}
                onChange={(event) => set({ isActive: event.target.checked })}
                disabled={saving}
              />
            }
            label={t('fields.active')}
          />
        </Stack>
      </DialogContent>
      <DialogActions
        sx={{ px: { xs: 2, sm: 3 }, pb: { xs: 'calc(16px + var(--sab, 0px))', sm: 2 } }}
      >
        <Button onClick={onClose} disabled={saving}>
          {t('common:actions.cancel')}
        </Button>
        <Button variant="contained" onClick={handleSubmit} disabled={!valid || saving}>
          {t('common:actions.save')}
        </Button>
      </DialogActions>
    </Dialog>
  );
};
