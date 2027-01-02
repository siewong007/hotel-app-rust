import React, { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import {
  Alert,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  FormControl,
  Grid,
  InputLabel,
  MenuItem,
  Select,
  TextField,
} from '@mui/material';
import { Block as BlockIcon } from '@mui/icons-material';
import { RoomsService } from '../../../../../api';
import type { Room } from '../../../../../types';
import type { RoomBlockType } from '../../../../../types/room.types';
import { addLocalDays, formatLocalDate } from '../../../../../utils/date';
import { emitApiNotification } from '../../../../../utils/apiNotifications';
import { errorMessage } from '../../../../../utils/errorMessage';
import { useTranslation } from '../../../../../i18n/useTranslation';

interface RoomBlockModalProps {
  open: boolean;
  onClose: () => void;
  rooms: Room[];
  initialRoomId?: number | null;
  onSuccess?: () => void | Promise<void>;
}

const BLOCK_TYPE_OPTIONS: RoomBlockType[] = [
  'out_of_order',
  'out_of_service',
  'renovation',
  'management_hold',
];

const RoomBlockModal: React.FC<RoomBlockModalProps> = ({
  open,
  onClose,
  rooms,
  initialRoomId = null,
  onSuccess,
}) => {
  const { t } = useTranslation('rooms');
  const queryClient = useQueryClient();

  const today = formatLocalDate();
  const tomorrow = formatLocalDate(addLocalDays(today, 1));

  const [roomId, setRoomId] = useState<string>(initialRoomId ? String(initialRoomId) : '');
  const [blockType, setBlockType] = useState<RoomBlockType>('out_of_order');
  const [startDate, setStartDate] = useState<string>(today);
  const [endDate, setEndDate] = useState<string>(tomorrow);
  const [reason, setReason] = useState<string>('');
  const [submitError, setSubmitError] = useState<string | null>(null);

  const [seededFor, setSeededFor] = useState<{ open: boolean; initialRoomId: number | null } | null>(null);
  if (!seededFor || seededFor.open !== open || seededFor.initialRoomId !== initialRoomId) {
    setSeededFor({ open, initialRoomId });
    if (open) {
      const nextToday = formatLocalDate();
      setRoomId(initialRoomId ? String(initialRoomId) : rooms[0] ? String(rooms[0].id) : '');
      setBlockType('out_of_order');
      setStartDate(nextToday);
      setEndDate(formatLocalDate(addLocalDays(nextToday, 1)));
      setReason('');
      setSubmitError(null);
    }
  }

  const createMutation = useMutation({
    mutationFn: () =>
      RoomsService.createRoomBlock({
        room_id: Number(roomId),
        block_type: blockType,
        start_date: startDate,
        end_date: endDate,
        reason: reason.trim(),
      }),
    onSuccess: async () => {
      emitApiNotification({ severity: 'success', message: t('blocks.created') });
      await queryClient.invalidateQueries({ queryKey: ['room-blocks'] });
      if (onSuccess) {
        await onSuccess();
      }
      onClose();
    },
    onError: (err) => {
      setSubmitError(errorMessage(err, t('blocks.createFailed')));
    },
  });

  const dateInvalid = Boolean(startDate && endDate && endDate < startDate);
  const canSubmit = Boolean(roomId && startDate && endDate && !dateInvalid && reason.trim() && !createMutation.isPending);

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!canSubmit) return;
    setSubmitError(null);
    createMutation.mutate();
  };

  return (
    <Dialog
      open={open}
      onClose={() => !createMutation.isPending && onClose()}
      maxWidth="sm"
      fullWidth
    >
      <form onSubmit={handleSubmit}>
        <DialogTitle sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
          <BlockIcon color="warning" />
          {t('blocks.modalTitle')}
        </DialogTitle>
        <DialogContent dividers>
          {submitError && (
            <Alert severity="error" sx={{ mb: 2 }}>
              {submitError}
            </Alert>
          )}
          <Grid container spacing={2} sx={{ pt: 0.5 }}>
            <Grid size={{ xs: 12, sm: 6 }}>
              <FormControl fullWidth size="small" required>
                <InputLabel id="room-block-room-label">{t('blocks.roomLabel')}</InputLabel>
                <Select
                  labelId="room-block-room-label"
                  value={roomId}
                  label={t('blocks.roomLabel')}
                  onChange={(e) => setRoomId(String(e.target.value))}
                >
                  {rooms.map((rm) => (
                    <MenuItem key={rm.id} value={String(rm.id)}>
                      {t('blocks.roomOption', { number: rm.room_number, type: rm.room_type })}
                    </MenuItem>
                  ))}
                </Select>
              </FormControl>
            </Grid>
            <Grid size={{ xs: 12, sm: 6 }}>
              <FormControl fullWidth size="small" required>
                <InputLabel id="room-block-type-label">{t('blocks.typeLabel')}</InputLabel>
                <Select
                  labelId="room-block-type-label"
                  value={blockType}
                  label={t('blocks.typeLabel')}
                  onChange={(e) => setBlockType(e.target.value as RoomBlockType)}
                >
                  {BLOCK_TYPE_OPTIONS.map((typeOption) => (
                    <MenuItem key={typeOption} value={typeOption}>
                      {t(`blocks.types.${typeOption}`)}
                    </MenuItem>
                  ))}
                </Select>
              </FormControl>
            </Grid>
            <Grid size={{ xs: 12, sm: 6 }}>
              <TextField
                fullWidth
                size="small"
                required
                type="date"
                label={t('blocks.startDate')}
                value={startDate}
                onChange={(e) => setStartDate(e.target.value)}
                slotProps={{ inputLabel: { shrink: true } }}
              />
            </Grid>
            <Grid size={{ xs: 12, sm: 6 }}>
              <TextField
                fullWidth
                size="small"
                required
                type="date"
                label={t('blocks.endDate')}
                value={endDate}
                error={dateInvalid}
                helperText={dateInvalid ? t('blocks.endDateError') : undefined}
                onChange={(e) => setEndDate(e.target.value)}
                slotProps={{ inputLabel: { shrink: true } }}
              />
            </Grid>
            <Grid size={12}>
              <TextField
                fullWidth
                size="small"
                required
                multiline
                rows={3}
                label={t('blocks.reasonLabel')}
                placeholder={t('blocks.reasonPlaceholder')}
                value={reason}
                onChange={(e) => setReason(e.target.value)}
              />
            </Grid>
          </Grid>
        </DialogContent>
        <DialogActions sx={{ px: 3, py: 2 }}>
          <Button onClick={onClose} disabled={createMutation.isPending}>
            {t('common:actions.cancel')}
          </Button>
          <Button
            type="submit"
            variant="contained"
            color="warning"
            disabled={!canSubmit}
          >
            {createMutation.isPending ? t('common:state.saving') : t('blocks.submit')}
          </Button>
        </DialogActions>
      </form>
    </Dialog>
  );
};

export default RoomBlockModal;
