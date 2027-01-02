import React from 'react';
import {
  Box,
  Button,
  CircularProgress,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  FormControl,
  FormControlLabel,
  InputAdornment,
  InputLabel,
  MenuItem,
  Select,
  Switch,
  TextField,
} from '@mui/material';
import type { RoomExtended, RoomTypeExtended } from '../../../../api/rooms.service';
import { useTranslation } from '../../../../i18n/useTranslation';
import { useCurrency } from '../../../../hooks/useCurrency';
import { toMoneyNumber } from '../../../../utils/money';
import { BED_TYPES, C, type RoomFormData } from './types';

interface RoomFormDialogProps {
  open: boolean;
  mode: 'create' | 'edit';
  roomType: RoomTypeExtended | null;
  editingRoom: RoomExtended | null;
  allRooms: RoomExtended[];
  form: RoomFormData;
  loading: boolean;
  onChange: (patch: Partial<RoomFormData>) => void;
  onClose: () => void;
  onSubmit: () => void;
}

export const RoomFormDialog: React.FC<RoomFormDialogProps> = ({
  open,
  mode,
  roomType,
  editingRoom,
  allRooms,
  form,
  loading,
  onChange,
  onClose,
  onSubmit,
}) => {
  const { t } = useTranslation('rooms');
  const { format: formatCurrency, symbol: currencySymbol } = useCurrency();

  const connectingCandidates = allRooms.filter(
    (r) => !editingRoom || String(r.id) !== String(editingRoom.id),
  );

  return (
    <Dialog open={open} onClose={onClose} maxWidth="sm" fullWidth>
      <DialogTitle>
        {mode === 'create'
          ? t('config.addRoomTitle', { name: roomType?.name ?? '' })
          : t('config.editRoomTitle', { room: editingRoom?.room_number ?? '' })}
      </DialogTitle>
      <DialogContent>
        <Box sx={{ display: 'grid', gap: 2, mt: 1 }}>
          <Box sx={{ display: 'grid', gridTemplateColumns: { xs: '1fr', sm: '1fr 1fr' }, gap: 2 }}>
            <TextField
              autoFocus
              label={t('fields.roomNumber')}
              required
              value={form.room_number}
              onChange={(e) => onChange({ room_number: e.target.value })}
              helperText={mode === 'create' ? t('config.roomNumberHelper') : undefined}
            />
            <TextField
              label={t('fields.customPrice')}
              type="number"
              value={form.custom_price}
              onChange={(e) =>
                onChange({ custom_price: e.target.value !== '' ? toMoneyNumber(e.target.value) : '' })
              }
              helperText={
                mode === 'create' && roomType
                  ? t('config.basePriceHelper', { price: formatCurrency(toMoneyNumber(roomType.base_price)) })
                  : t('config.customPriceHelper')
              }
              slotProps={{
                input: { startAdornment: <InputAdornment position="start">{currencySymbol}</InputAdornment> },
              }}
            />
          </Box>

          <Box sx={{ display: 'grid', gridTemplateColumns: { xs: '1fr', sm: '1fr 1fr 1fr' }, gap: 2 }}>
            <TextField
              label={t('fields.floor')}
              type="number"
              value={form.floor}
              onChange={(e) =>
                onChange({ floor: e.target.value !== '' ? Number(e.target.value) : '' })
              }
              slotProps={{ htmlInput: { min: 0 } }}
            />
            <TextField
              label={t('fields.building')}
              value={form.building}
              onChange={(e) => onChange({ building: e.target.value })}
            />
            <TextField
              label={t('fields.wing')}
              value={form.wing}
              onChange={(e) => onChange({ wing: e.target.value })}
            />
          </Box>

          <Box sx={{ display: 'grid', gridTemplateColumns: { xs: '1fr', sm: '1fr 1fr' }, gap: 2 }}>
            <FormControl fullWidth size="medium">
              <InputLabel id="room-form-bed-override-label">{t('fields.bedOverride')}</InputLabel>
              <Select
                labelId="room-form-bed-override-label"
                value={form.bed_override}
                label={t('fields.bedOverride')}
                onChange={(e) => onChange({ bed_override: String(e.target.value) })}
              >
                <MenuItem value="">{t('config.bedDefault')}</MenuItem>
                {BED_TYPES.map((b) => (
                  <MenuItem key={b} value={b}>
                    {b}
                  </MenuItem>
                ))}
              </Select>
            </FormControl>

            <FormControl fullWidth size="medium">
              <InputLabel id="room-form-connecting-label">{t('fields.connectingRoom')}</InputLabel>
              <Select
                labelId="room-form-connecting-label"
                value={form.connecting_room_id === '' ? '' : String(form.connecting_room_id)}
                label={t('fields.connectingRoom')}
                onChange={(e) =>
                  onChange({
                    connecting_room_id: e.target.value !== '' ? Number(e.target.value) : '',
                  })
                }
              >
                <MenuItem value="">{t('config.noConnectingRoom')}</MenuItem>
                {connectingCandidates.map((candidate) => (
                  <MenuItem key={candidate.id} value={String(candidate.id)}>
                    {t('config.connectingRoomOption', {
                      number: candidate.room_number,
                      type: candidate.room_type,
                    })}
                  </MenuItem>
                ))}
              </Select>
            </FormControl>
          </Box>

          <Box sx={{ display: 'grid', gridTemplateColumns: { xs: '1fr', sm: '1fr 1fr' }, gap: 2, alignItems: 'center' }}>
            <FormControlLabel
              control={
                <Switch
                  checked={form.has_view}
                  onChange={(e) => onChange({ has_view: e.target.checked })}
                />
              }
              label={t('config.hasView')}
            />
            {form.has_view && (
              <TextField
                label={t('fields.viewType')}
                value={form.view_type}
                onChange={(e) => onChange({ view_type: e.target.value })}
                placeholder={t('config.viewTypePlaceholder')}
              />
            )}
          </Box>

          <Box sx={{ display: 'flex', gap: 2, flexWrap: 'wrap' }}>
            <FormControlLabel
              control={
                <Switch
                  checked={form.is_accessible}
                  onChange={(e) => onChange({ is_accessible: e.target.checked })}
                />
              }
              label={t('config.wheelchair')}
            />
            <FormControlLabel
              control={
                <Switch
                  checked={form.is_smoking}
                  onChange={(e) => onChange({ is_smoking: e.target.checked })}
                />
              }
              label={t('config.smokingRoom')}
            />
            {mode === 'edit' && (
              <FormControlLabel
                control={
                  <Switch
                    checked={form.is_active}
                    onChange={(e) => onChange({ is_active: e.target.checked })}
                    color="success"
                  />
                }
                label={t('status:generic.active')}
              />
            )}
          </Box>

          <TextField
            label={t('fields.notes')}
            multiline
            rows={2}
            value={form.notes}
            onChange={(e) => onChange({ notes: e.target.value })}
          />
          {mode === 'edit' && (
            <TextField
              label={t('fields.statusNotes')}
              value={form.status_notes}
              onChange={(e) => onChange({ status_notes: e.target.value })}
            />
          )}
        </Box>
      </DialogContent>
      <DialogActions sx={{ px: { xs: 2, sm: 3 }, pb: { xs: 'calc(14px + var(--sab, 0px))', sm: 2 } }}>
        <Button onClick={onClose}>{t('common:actions.cancel')}</Button>
        <Button
          variant="contained"
          onClick={onSubmit}
          disabled={!form.room_number.trim() || loading}
          sx={{ bgcolor: C.emerald, '&:hover': { bgcolor: C.emeraldDeep } }}
        >
          {loading ? (
            <CircularProgress size={20} />
          ) : mode === 'create' ? (
            t('config.addRoomSubmit')
          ) : (
            t('config.saveChanges')
          )}
        </Button>
      </DialogActions>
    </Dialog>
  );
};

export default RoomFormDialog;
