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
  CreateAllotmentRequest,
  PickupAllotmentRequest,
  RoomAllotment,
} from '../../../api/allotments.service';
import type { Company, RoomType } from '../../../types';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n';
import { addLocalDays, formatLocalDate } from '../../../utils/date';

interface AllotmentFormDialogProps {
  open: boolean;
  allotment: RoomAllotment | null;
  roomTypes: RoomType[];
  companies: Company[];
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (payload: CreateAllotmentRequest) => Promise<void>;
}

const AllotmentFormBody: React.FC<Omit<AllotmentFormDialogProps, 'open'>> = ({
  allotment,
  roomTypes,
  companies,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t } = useTranslation('operations');

  const [code, setCode] = useState(allotment?.allotment_code ?? '');
  const [name, setName] = useState(allotment?.name ?? '');
  const [companyId, setCompanyId] = useState(
    allotment?.company_id ? String(allotment.company_id) : '',
  );
  const [roomTypeId, setRoomTypeId] = useState(
    allotment ? String(allotment.room_type_id) : roomTypes[0]?.id ? String(roomTypes[0].id) : '',
  );
  const [startDate, setStartDate] = useState(
    allotment ? allotment.start_date.slice(0, 10) : formatLocalDate(),
  );
  const [endDate, setEndDate] = useState(
    allotment ? allotment.end_date.slice(0, 10) : formatLocalDate(addLocalDays(new Date(), 3)),
  );
  const [roomsBlocked, setRoomsBlocked] = useState(
    allotment ? String(allotment.rooms_blocked) : '5',
  );
  const [cutoffDate, setCutoffDate] = useState(
    allotment ? allotment.cutoff_date.slice(0, 10) : formatLocalDate(),
  );
  const [negotiatedRate, setNegotiatedRate] = useState(
    allotment && allotment.negotiated_rate !== null ? String(allotment.negotiated_rate) : '',
  );
  const [contactName, setContactName] = useState(allotment?.contact_name ?? '');
  const [contactEmail, setContactEmail] = useState(allotment?.contact_email ?? '');
  const [notes, setNotes] = useState(allotment?.notes ?? '');
  const [validationError, setValidationError] = useState<string | null>(null);

  const handleSave = async (event: React.FormEvent) => {
    event.preventDefault();
    const rtId = Number.parseInt(roomTypeId, 10);
    const blocked = Number.parseInt(roomsBlocked, 10);
    if (
      !name.trim() ||
      !Number.isFinite(rtId) ||
      !startDate ||
      !endDate ||
      endDate <= startDate ||
      !Number.isFinite(blocked) ||
      blocked <= 0
    ) {
      setValidationError(t('allotments.errors.requiredFields'));
      return;
    }
    setValidationError(null);
    await onSubmit({
      allotment_code: code.trim() || null,
      name: name.trim(),
      company_id: companyId ? Number.parseInt(companyId, 10) : null,
      room_type_id: rtId,
      start_date: startDate,
      end_date: endDate,
      rooms_blocked: blocked,
      cutoff_date: cutoffDate || null,
      negotiated_rate: negotiatedRate.trim() ? Number(negotiatedRate).toFixed(2) : null,
      contact_name: contactName.trim() || null,
      contact_email: contactEmail.trim() || null,
      notes: notes.trim() || null,
    });
  };

  return (
    <form onSubmit={(e) => void handleSave(e)}>
      <DialogTitle>
        {allotment ? t('allotments.editBlock') : t('allotments.createBlock')}
      </DialogTitle>
      <DialogContent dividers>
        {(validationError || error) && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {validationError || error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          {!allotment && (
            <Grid size={{ xs: 12, sm: 4 }}>
              <TextField
                fullWidth
                size="small"
                label={t('allotments.fields.code')}
                value={code}
                onChange={(e) => setCode(e.target.value)}
              />
            </Grid>
          )}
          <Grid size={{ xs: 12, sm: allotment ? 12 : 8 }}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('allotments.fields.name')}
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('allotments.fields.company')}
              value={companyId}
              onChange={(e) => setCompanyId(e.target.value)}
            >
              <MenuItem value="">{t('common.none')}</MenuItem>
              {companies.map((company) => (
                <MenuItem key={company.id} value={String(company.id)}>
                  {company.company_name}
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
              label={t('allotments.fields.roomType')}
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
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="date"
              label={t('allotments.fields.startDate')}
              slotProps={{ inputLabel: { shrink: true } }}
              value={startDate}
              onChange={(e) => setStartDate(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="date"
              label={t('allotments.fields.endDate')}
              slotProps={{ inputLabel: { shrink: true } }}
              value={endDate}
              onChange={(e) => setEndDate(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="date"
              label={t('allotments.fields.cutoffDate')}
              slotProps={{ inputLabel: { shrink: true } }}
              value={cutoffDate}
              onChange={(e) => setCutoffDate(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 6 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 1 } }}
              label={t('allotments.fields.roomsBlocked')}
              value={roomsBlocked}
              onChange={(e) => setRoomsBlocked(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('allotments.fields.negotiatedRate')}
              value={negotiatedRate}
              onChange={(e) => setNegotiatedRate(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              label={t('allotments.fields.contactName')}
              value={contactName}
              onChange={(e) => setContactName(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              type="email"
              label={t('allotments.fields.contactEmail')}
              value={contactEmail}
              onChange={(e) => setContactEmail(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('allotments.fields.notes')}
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

export const AllotmentFormDialog: React.FC<AllotmentFormDialogProps> = ({
  open,
  allotment,
  ...rest
}) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={open} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="sm">
      {open && <AllotmentFormBody key={allotment?.id ?? 'new'} allotment={allotment} {...rest} />}
    </Dialog>
  );
};

interface PickupAllotmentDialogProps {
  allotment: RoomAllotment | null;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (id: number, payload: PickupAllotmentRequest) => Promise<void>;
}

const PickupAllotmentBody: React.FC<{
  allotment: RoomAllotment;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (id: number, payload: PickupAllotmentRequest) => Promise<void>;
}> = ({ allotment, saving, error, onClose, onSubmit }) => {
  const { t } = useTranslation('operations');
  const [delta, setDelta] = useState('1');

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    const parsed = Number.parseInt(delta, 10);
    await onSubmit(allotment.id, { delta: Number.isFinite(parsed) && parsed > 0 ? parsed : 1 });
  };

  return (
    <form onSubmit={(e) => void handleSubmit(e)}>
      <DialogTitle>{t('allotments.actions.pickupTitle')}</DialogTitle>
      <DialogContent dividers>
        {error && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {error}
          </Alert>
        )}
        <TextField
          required
          fullWidth
          size="small"
          type="number"
          slotProps={{ htmlInput: { min: 1, max: allotment.rooms_remaining } }}
          label={t('allotments.fields.pickupDelta')}
          value={delta}
          onChange={(e) => setDelta(e.target.value)}
        />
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

export const PickupAllotmentDialog: React.FC<PickupAllotmentDialogProps> = ({
  allotment,
  ...rest
}) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={Boolean(allotment)} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="xs">
      {allotment && <PickupAllotmentBody key={allotment.id} allotment={allotment} {...rest} />}
    </Dialog>
  );
};
