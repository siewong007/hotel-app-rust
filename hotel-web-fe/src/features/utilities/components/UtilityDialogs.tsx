import React, { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Checkbox,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  FormControlLabel,
  Grid,
  IconButton,
  MenuItem,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import DeleteOutlinedIcon from '@mui/icons-material/DeleteOutlined';
import type {
  CreateBillRequest,
  CreateMeterRequest,
  CreateTariffRequest,
  PayBillRequest,
  RecordReadingRequest,
  TariffTier,
  UtilityBill,
  UtilityMeter,
  UtilityMeterReading,
  UtilityTariff,
} from '../../../api/utilities.service';
import type { Room } from '../../../types';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n';
import { formatLocalDate } from '../../../utils/date';
import { addMoney, toMoneyNumber } from '../../../utils/money';
import { createIdempotencyKey, getIdempotencyAttempt, type IdempotencyAttempt } from '../../../utils/idempotency';
import {
  BILL_STATUSES,
  UTILITY_SCOPES,
  UTILITY_TYPES,
  UTILITY_UNITS,
  fromDateTimeLocalInput,
  toDateTimeLocalInput,
} from '../constants';

// ---------------------------------------------------------------------------
// Meter Form Dialog
// ---------------------------------------------------------------------------

interface MeterFormDialogProps {
  open: boolean;
  meter: UtilityMeter | null;
  rooms: Room[];
  tariffs: UtilityTariff[];
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (payload: CreateMeterRequest) => Promise<void>;
}

const MeterFormBody: React.FC<Omit<MeterFormDialogProps, 'open'>> = ({
  meter,
  rooms,
  tariffs,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t, tOr } = useTranslation('utilities');
  const [meterNumber, setMeterNumber] = useState(meter?.meter_number ?? '');
  const [name, setName] = useState(meter?.name ?? '');
  const [utilityType, setUtilityType] = useState(meter?.utility_type ?? 'electricity');
  const [unit, setUnit] = useState(meter?.unit ?? 'kWh');
  const [scope, setScope] = useState(meter?.scope ?? 'property');
  const [roomId, setRoomId] = useState(meter?.room_id ? String(meter.room_id) : '');
  const [floor, setFloor] = useState(meter?.floor !== null && meter?.floor !== undefined ? String(meter.floor) : '');
  const [location, setLocation] = useState(meter?.location ?? '');
  const [providerName, setProviderName] = useState(meter?.provider_name ?? '');
  const [providerAccount, setProviderAccount] = useState(meter?.provider_account ?? '');
  const [tariffId, setTariffId] = useState(meter?.tariff_id ? String(meter.tariff_id) : '');
  const [maxDailyUsage, setMaxDailyUsage] = useState(
    meter?.max_daily_usage !== null && meter?.max_daily_usage !== undefined
      ? String(meter.max_daily_usage)
      : '',
  );
  const [vacantThreshold, setVacantThreshold] = useState(
    meter?.vacant_threshold !== null && meter?.vacant_threshold !== undefined
      ? String(meter.vacant_threshold)
      : '',
  );
  const [isActive, setIsActive] = useState(meter?.is_active ?? true);
  const [notes, setNotes] = useState(meter?.notes ?? '');
  const [validationError, setValidationError] = useState<string | null>(null);

  const handleSave = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!meterNumber.trim() || !name.trim()) {
      setValidationError(t('errors.requiredFields'));
      return;
    }
    if (scope === 'room' && !roomId) {
      setValidationError(t('errors.roomRequired'));
      return;
    }
    setValidationError(null);
    await onSubmit({
      meter_number: meterNumber.trim(),
      name: name.trim(),
      utility_type: utilityType,
      unit,
      scope,
      room_id: roomId ? Number(roomId) : null,
      floor: floor.trim() ? Number(floor) : null,
      location: location.trim() || null,
      provider_name: providerName.trim() || null,
      provider_account: providerAccount.trim() || null,
      tariff_id: tariffId ? Number(tariffId) : null,
      max_daily_usage: maxDailyUsage.trim() || null,
      vacant_threshold: vacantThreshold.trim() || null,
      is_active: isActive,
      notes: notes.trim() || null,
    });
  };

  return (
    <form onSubmit={(e) => void handleSave(e)}>
      <DialogTitle>{meter ? t('meters.edit') : t('meters.add')}</DialogTitle>
      <DialogContent dividers>
        {(validationError || error) && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {validationError || error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          <Grid size={{ xs: 12, sm: 5 }}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('meters.fields.meterNumber')}
              value={meterNumber}
              onChange={(e) => setMeterNumber(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 7 }}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('meters.fields.name')}
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('meters.fields.utilityType')}
              value={utilityType}
              onChange={(e) => setUtilityType(e.target.value)}
            >
              {UTILITY_TYPES.map((item) => (
                <MenuItem key={item} value={item}>
                  {tOr(`types.${item}`, item)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('meters.fields.unit')}
              value={unit}
              onChange={(e) => setUnit(e.target.value)}
            >
              {UTILITY_UNITS.map((item) => (
                <MenuItem key={item} value={item}>
                  {tOr(`units.${item}`, item)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('meters.fields.scope')}
              value={scope}
              onChange={(e) => setScope(e.target.value)}
            >
              {UTILITY_SCOPES.map((item) => (
                <MenuItem key={item} value={item}>
                  {tOr(`scopes.${item}`, item)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              select
              fullWidth
              size="small"
              required={scope === 'room'}
              label={t('meters.fields.room')}
              value={roomId}
              onChange={(e) => setRoomId(e.target.value)}
            >
              <MenuItem value="">{t('common:field.none')}</MenuItem>
              {rooms.map((room) => (
                <MenuItem key={room.id} value={String(room.id)}>
                  {`${room.room_number} · ${room.room_type}`}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('meters.fields.tariff')}
              value={tariffId}
              onChange={(e) => setTariffId(e.target.value)}
            >
              <MenuItem value="">{t('common:field.none')}</MenuItem>
              {tariffs.map((tariff) => (
                <MenuItem key={tariff.id} value={String(tariff.id)}>
                  {`${tariff.code} · ${tariff.name}`}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              label={t('meters.fields.floor')}
              value={floor}
              onChange={(e) => setFloor(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 8 }}>
            <TextField
              fullWidth
              size="small"
              label={t('meters.fields.location')}
              value={location}
              onChange={(e) => setLocation(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              label={t('meters.fields.providerName')}
              value={providerName}
              onChange={(e) => setProviderName(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              label={t('meters.fields.providerAccount')}
              value={providerAccount}
              onChange={(e) => setProviderAccount(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('meters.fields.maxDailyUsage')}
              value={maxDailyUsage}
              onChange={(e) => setMaxDailyUsage(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('meters.fields.vacantThreshold')}
              value={vacantThreshold}
              onChange={(e) => setVacantThreshold(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <FormControlLabel
              control={<Checkbox checked={isActive} onChange={(e) => setIsActive(e.target.checked)} />}
              label={t('meters.fields.isActive')}
            />
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('meters.fields.notes')}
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

export const MeterFormDialog: React.FC<MeterFormDialogProps> = ({ open, meter, ...rest }) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={open} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="sm">
      {open && <MeterFormBody key={meter?.id ?? 'new'} meter={meter} {...rest} />}
    </Dialog>
  );
};

// ---------------------------------------------------------------------------
// Record Reading Dialog (auto-idempotency key)
// ---------------------------------------------------------------------------

interface RecordReadingDialogProps {
  open: boolean;
  meters: UtilityMeter[];
  initialMeterId: number | null;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (meterId: number, payload: RecordReadingRequest) => Promise<void>;
}

const RecordReadingBody: React.FC<Omit<RecordReadingDialogProps, 'open'>> = ({
  meters,
  initialMeterId,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t } = useTranslation('utilities');
  const [meterId, setMeterId] = useState(
    initialMeterId ? String(initialMeterId) : meters[0]?.id ? String(meters[0].id) : '',
  );
  const [readingValue, setReadingValue] = useState('');
  const [readingAt, setReadingAt] = useState(toDateTimeLocalInput());
  const [photoUrl, setPhotoUrl] = useState('');
  const [notes, setNotes] = useState('');
  const [attempt, setAttempt] = useState<IdempotencyAttempt>(() => ({
    fingerprint: '',
    key: createIdempotencyKey(),
  }));
  const [validationError, setValidationError] = useState<string | null>(null);

  const selectedMeter = useMemo(
    () => meters.find((m) => String(m.id) === meterId) ?? null,
    [meterId, meters],
  );

  const handleSave = async (event: React.FormEvent) => {
    event.preventDefault();
    const id = Number.parseInt(meterId, 10);
    const numValue = Number(readingValue);
    if (!Number.isFinite(id) || !readingValue.trim() || !Number.isFinite(numValue) || numValue < 0) {
      setValidationError(t('errors.requiredFields'));
      return;
    }
    setValidationError(null);
    const fingerprint = `${id}|${readingValue.trim()}|${readingAt}`;
    const nextAttempt = getIdempotencyAttempt(attempt, fingerprint);
    setAttempt(nextAttempt);
    await onSubmit(id, {
      reading_value: readingValue.trim(),
      reading_at: fromDateTimeLocalInput(readingAt),
      photo_url: photoUrl.trim() || null,
      notes: notes.trim() || null,
      idempotency_key: nextAttempt.key,
    });
  };

  return (
    <form onSubmit={(e) => void handleSave(e)}>
      <DialogTitle>{t('readings.recordTitle')}</DialogTitle>
      <DialogContent dividers>
        {(validationError || error) && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {validationError || error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          <Grid size={12}>
            <TextField
              select
              required
              fullWidth
              size="small"
              label={t('readings.fields.meter')}
              value={meterId}
              onChange={(e) => setMeterId(e.target.value)}
            >
              {meters.map((m) => (
                <MenuItem key={m.id} value={String(m.id)}>
                  {`${m.meter_number} · ${m.name} (${m.unit})`}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          {selectedMeter?.latest_reading_value !== null && selectedMeter?.latest_reading_value !== undefined && (
            <Grid size={12}>
              <Alert severity="info">
                {`${t('readings.cols.previousReading')}: ${selectedMeter.latest_reading_value} ${selectedMeter.unit}`}
              </Alert>
            </Grid>
          )}
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.001' } }}
              label={t('readings.fields.readingValue')}
              value={readingValue}
              onChange={(e) => setReadingValue(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              type="datetime-local"
              slotProps={{ inputLabel: { shrink: true } }}
              label={t('readings.fields.readingAt')}
              value={readingAt}
              onChange={(e) => setReadingAt(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              size="small"
              label={t('readings.fields.photoUrl')}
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
              label={t('readings.fields.notes')}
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

export const RecordReadingDialog: React.FC<RecordReadingDialogProps> = ({
  open,
  initialMeterId,
  ...rest
}) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={open} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="sm">
      {open && (
        <RecordReadingBody
          key={initialMeterId ?? 'pick'}
          initialMeterId={initialMeterId}
          {...rest}
        />
      )}
    </Dialog>
  );
};

// ---------------------------------------------------------------------------
// Acknowledge Anomaly Dialog
// ---------------------------------------------------------------------------

interface AcknowledgeAnomalyDialogProps {
  reading: UtilityMeterReading | null;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (id: number, notes: string | null) => Promise<void>;
}

export const AcknowledgeAnomalyDialog: React.FC<AcknowledgeAnomalyDialogProps> = ({
  reading,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t } = useTranslation('utilities');
  const [notes, setNotes] = useState('');

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!reading) return;
    await onSubmit(reading.id, notes.trim() || null);
    setNotes('');
  };

  return (
    <Dialog open={Boolean(reading)} onClose={onClose} fullWidth maxWidth="xs">
      <form onSubmit={(e) => void handleSubmit(e)}>
        <DialogTitle>{t('anomalies.acknowledgeTitle')}</DialogTitle>
        <DialogContent dividers>
          {error && (
            <Alert severity="error" sx={{ mb: 2 }}>
              {error}
            </Alert>
          )}
          {reading && (
            <Stack spacing={1.5}>
              <Typography variant="body2" sx={{ fontWeight: 700 }}>
                {`${reading.meter_number} · ${reading.meter_name}`}
              </Typography>
              <TextField
                fullWidth
                multiline
                minRows={2}
                size="small"
                label={t('anomalies.acknowledgeNotes')}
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
            {saving ? t('common:actions.saving') : t('anomalies.acknowledge')}
          </Button>
        </DialogActions>
      </form>
    </Dialog>
  );
};

// ---------------------------------------------------------------------------
// Bill Form Dialog
// ---------------------------------------------------------------------------

interface BillFormDialogProps {
  open: boolean;
  bill: UtilityBill | null;
  meters: UtilityMeter[];
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (payload: CreateBillRequest & { status?: string }) => Promise<void>;
}

const BillFormBody: React.FC<Omit<BillFormDialogProps, 'open'>> = ({
  bill,
  meters,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t, tOr } = useTranslation('utilities');
  const [billCode, setBillCode] = useState(bill?.bill_code ?? '');
  const [utilityType, setUtilityType] = useState(bill?.utility_type ?? 'electricity');
  const [providerName, setProviderName] = useState(bill?.provider_name ?? '');
  const [invoiceNumber, setInvoiceNumber] = useState(bill?.invoice_number ?? '');
  const [periodStart, setPeriodStart] = useState(bill?.period_start.slice(0, 10) ?? formatLocalDate());
  const [periodEnd, setPeriodEnd] = useState(bill?.period_end.slice(0, 10) ?? formatLocalDate());
  const [billedConsumption, setBilledConsumption] = useState(
    bill?.billed_consumption !== null && bill?.billed_consumption !== undefined
      ? String(bill.billed_consumption)
      : '',
  );
  const [unit, setUnit] = useState(bill?.unit ?? 'kWh');
  const [subtotalAmount, setSubtotalAmount] = useState(bill ? String(bill.subtotal_amount) : '');
  const [taxAmount, setTaxAmount] = useState(bill ? String(bill.tax_amount) : '0');
  const [currency, setCurrency] = useState(bill?.currency ?? 'MYR');
  const [dueDate, setDueDate] = useState(bill?.due_date.slice(0, 10) ?? formatLocalDate());
  const [meterIds, setMeterIds] = useState<number[]>(bill?.meter_ids ?? []);
  const [status, setStatus] = useState(bill?.status ?? 'pending');
  const [notes, setNotes] = useState(bill?.notes ?? '');
  const [validationError, setValidationError] = useState<string | null>(null);

  const calculatedTotal = useMemo(
    () => addMoney(toMoneyNumber(subtotalAmount), toMoneyNumber(taxAmount)),
    [subtotalAmount, taxAmount],
  );

  const handleSave = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!providerName.trim() || !periodStart || !periodEnd || !dueDate || !subtotalAmount.trim()) {
      setValidationError(t('errors.requiredFields'));
      return;
    }
    if (periodEnd < periodStart) {
      setValidationError(t('errors.invalidPeriod'));
      return;
    }
    setValidationError(null);
    await onSubmit({
      bill_code: bill ? undefined : billCode.trim() || null,
      utility_type: utilityType,
      provider_name: providerName.trim(),
      invoice_number: invoiceNumber.trim() || null,
      period_start: periodStart,
      period_end: periodEnd,
      billed_consumption: billedConsumption.trim() || null,
      unit: unit || null,
      subtotal_amount: subtotalAmount.trim(),
      tax_amount: taxAmount.trim() || '0',
      currency: currency.trim().toUpperCase() || null,
      due_date: dueDate,
      meter_ids: meterIds,
      notes: notes.trim() || null,
      ...(bill ? { status } : {}),
    });
  };

  return (
    <form onSubmit={(e) => void handleSave(e)}>
      <DialogTitle>{bill ? t('bills.edit') : t('bills.add')}</DialogTitle>
      <DialogContent dividers>
        {(validationError || error) && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {validationError || error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          {!bill && (
            <Grid size={{ xs: 12, sm: 4 }}>
              <TextField
                fullWidth
                size="small"
                label={t('bills.fields.billCode')}
                value={billCode}
                onChange={(e) => setBillCode(e.target.value)}
              />
            </Grid>
          )}
          <Grid size={{ xs: 12, sm: bill ? 6 : 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('bills.fields.utilityType')}
              value={utilityType}
              onChange={(e) => setUtilityType(e.target.value)}
            >
              {UTILITY_TYPES.map((item) => (
                <MenuItem key={item} value={item}>
                  {tOr(`types.${item}`, item)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: bill ? 6 : 4 }}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('bills.fields.providerName')}
              value={providerName}
              onChange={(e) => setProviderName(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              label={t('bills.fields.invoiceNumber')}
              value={invoiceNumber}
              onChange={(e) => setInvoiceNumber(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="date"
              slotProps={{ inputLabel: { shrink: true } }}
              label={t('bills.fields.periodStart')}
              value={periodStart}
              onChange={(e) => setPeriodStart(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="date"
              slotProps={{ inputLabel: { shrink: true } }}
              label={t('bills.fields.periodEnd')}
              value={periodEnd}
              onChange={(e) => setPeriodEnd(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('bills.fields.billedConsumption')}
              value={billedConsumption}
              onChange={(e) => setBilledConsumption(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('bills.fields.unit')}
              value={unit}
              onChange={(e) => setUnit(e.target.value)}
            >
              {UTILITY_UNITS.map((item) => (
                <MenuItem key={item} value={item}>
                  {tOr(`units.${item}`, item)}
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
              slotProps={{ inputLabel: { shrink: true } }}
              label={t('bills.fields.dueDate')}
              value={dueDate}
              onChange={(e) => setDueDate(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('bills.fields.subtotalAmount')}
              value={subtotalAmount}
              onChange={(e) => setSubtotalAmount(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('bills.fields.taxAmount')}
              value={taxAmount}
              onChange={(e) => setTaxAmount(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              label={t('bills.fields.totalPreview')}
              value={`${currency || 'MYR'} ${calculatedTotal.toFixed(2)}`}
              slotProps={{ input: { readOnly: true } }}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: bill ? 6 : 12 }}>
            <TextField
              select
              fullWidth
              size="small"
              slotProps={{
                select: {
                  multiple: true,
                  renderValue: (selected) =>
                    t('bills.linkedMetersCount', {
                      count: Array.isArray(selected) ? selected.length : 0,
                    }),
                },
              }}
              label={t('bills.fields.linkedMeters')}
              value={meterIds}
              onChange={(e) => {
                const val = e.target.value;
                setMeterIds(
                  typeof val === 'string'
                    ? val.split(',').filter(Boolean).map(Number)
                    : (val as number[]),
                );
              }}
            >
              {meters.map((m) => (
                <MenuItem key={m.id} value={m.id}>
                  <Checkbox checked={meterIds.includes(m.id)} size="small" />
                  {`${m.meter_number} · ${m.name}`}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          {bill && (
            <Grid size={{ xs: 12, sm: 6 }}>
              <TextField
                select
                fullWidth
                size="small"
                label={t('bills.fields.status')}
                value={status}
                onChange={(e) => setStatus(e.target.value)}
              >
                {BILL_STATUSES.map((st) => (
                  <MenuItem
                    key={st}
                    value={st}
                    disabled={st !== bill.status && st !== 'cancelled'}
                  >
                    {tOr(`billStatuses.${st}`, st)}
                  </MenuItem>
                ))}
              </TextField>
            </Grid>
          )}
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              label={t('bills.fields.currency')}
              value={currency}
              onChange={(e) => setCurrency(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 8 }}>
            <TextField
              fullWidth
              size="small"
              label={t('bills.fields.notes')}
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

export const BillFormDialog: React.FC<BillFormDialogProps> = ({ open, bill, ...rest }) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={open} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="md">
      {open && <BillFormBody key={bill?.id ?? 'new'} bill={bill} {...rest} />}
    </Dialog>
  );
};

// ---------------------------------------------------------------------------
// Pay Bill Dialog
// ---------------------------------------------------------------------------

interface PayBillDialogProps {
  bill: UtilityBill | null;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (id: number, payload: PayBillRequest) => Promise<void>;
}

export const PayBillDialog: React.FC<PayBillDialogProps> = ({
  bill,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t } = useTranslation('utilities');
  const [paymentReference, setPaymentReference] = useState('');
  const [paidAt, setPaidAt] = useState(toDateTimeLocalInput());

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!bill) return;
    await onSubmit(bill.id, {
      payment_reference: paymentReference.trim() || null,
      paid_at: fromDateTimeLocalInput(paidAt),
    });
    setPaymentReference('');
  };

  return (
    <Dialog open={Boolean(bill)} onClose={onClose} fullWidth maxWidth="xs">
      <form onSubmit={(e) => void handleSubmit(e)}>
        <DialogTitle>{t('bills.payTitle')}</DialogTitle>
        <DialogContent dividers>
          {error && (
            <Alert severity="error" sx={{ mb: 2 }}>
              {error}
            </Alert>
          )}
          {bill && (
            <Stack spacing={2}>
              <Typography variant="body2" sx={{ fontWeight: 700 }}>
                {`${bill.bill_code} · ${bill.provider_name}`}
              </Typography>
              <TextField
                fullWidth
                size="small"
                label={t('bills.paymentReference')}
                value={paymentReference}
                onChange={(e) => setPaymentReference(e.target.value)}
              />
              <TextField
                fullWidth
                size="small"
                type="datetime-local"
                slotProps={{ inputLabel: { shrink: true } }}
                label={t('bills.paidAt')}
                value={paidAt}
                onChange={(e) => setPaidAt(e.target.value)}
              />
            </Stack>
          )}
        </DialogContent>
        <DialogActions>
          <Button onClick={onClose} disabled={saving}>
            {t('common:actions.cancel')}
          </Button>
          <Button type="submit" variant="contained" color="success" disabled={saving}>
            {saving ? t('common:actions.saving') : t('bills.pay')}
          </Button>
        </DialogActions>
      </form>
    </Dialog>
  );
};

// ---------------------------------------------------------------------------
// Tariff Form Dialog (with Progressive Slab Builder)
// ---------------------------------------------------------------------------

interface TierDraft {
  up_to: string;
  rate_per_unit: string;
}

interface TariffFormDialogProps {
  open: boolean;
  tariff: UtilityTariff | null;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (payload: CreateTariffRequest) => Promise<void>;
}

const TariffFormBody: React.FC<Omit<TariffFormDialogProps, 'open'>> = ({
  tariff,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t, tOr } = useTranslation('utilities');
  const [code, setCode] = useState(tariff?.code ?? '');
  const [name, setName] = useState(tariff?.name ?? '');
  const [utilityType, setUtilityType] = useState(tariff?.utility_type ?? 'electricity');
  const [unit, setUnit] = useState(tariff?.unit ?? 'kWh');
  const [ratePerUnit, setRatePerUnit] = useState(tariff ? String(tariff.rate_per_unit) : '');
  const [fixedMonthlyCharge, setFixedMonthlyCharge] = useState(
    tariff ? String(tariff.fixed_monthly_charge) : '0',
  );
  const [taxRate, setTaxRate] = useState(tariff ? String(tariff.tax_rate) : '0');
  const [currency, setCurrency] = useState(tariff?.currency ?? 'MYR');
  const [effectiveFrom, setEffectiveFrom] = useState(
    tariff?.effective_from.slice(0, 10) ?? formatLocalDate(),
  );
  const [effectiveTo, setEffectiveTo] = useState(tariff?.effective_to?.slice(0, 10) ?? '');
  const [isActive, setIsActive] = useState(tariff?.is_active ?? true);
  const [notes, setNotes] = useState(tariff?.notes ?? '');
  const [tiers, setTiers] = useState<TierDraft[]>(() =>
    Array.isArray(tariff?.tier_config_json)
      ? tariff.tier_config_json.map((item) => ({
          up_to: item.up_to === null || item.up_to === undefined ? '' : String(item.up_to),
          rate_per_unit: String(item.rate_per_unit ?? ''),
        }))
      : [],
  );
  const [validationError, setValidationError] = useState<string | null>(null);

  const handleSave = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!code.trim() || !name.trim() || !ratePerUnit.trim() || !effectiveFrom) {
      setValidationError(t('errors.requiredFields'));
      return;
    }
    if (effectiveTo && effectiveTo < effectiveFrom) {
      setValidationError(t('errors.invalidPeriod'));
      return;
    }

    const parsedTiers: TariffTier[] = [];
    let prevBound = 0;
    let sawUnbounded = false;
    for (const tier of tiers) {
      if (sawUnbounded) {
        setValidationError(t('errors.invalidTiers'));
        return;
      }
      const rate = Number(tier.rate_per_unit);
      if (!tier.rate_per_unit.trim() || !Number.isFinite(rate) || rate < 0) {
        setValidationError(t('errors.invalidTiers'));
        return;
      }
      if (tier.up_to.trim() === '') {
        sawUnbounded = true;
        parsedTiers.push({ up_to: null, rate_per_unit: rate });
      } else {
        const upTo = Number(tier.up_to);
        if (!Number.isFinite(upTo) || upTo <= 0 || upTo <= prevBound) {
          setValidationError(t('errors.invalidTiers'));
          return;
        }
        prevBound = upTo;
        parsedTiers.push({ up_to: upTo, rate_per_unit: rate });
      }
    }

    setValidationError(null);
    await onSubmit({
      code: code.trim(),
      name: name.trim(),
      utility_type: utilityType,
      unit,
      rate_per_unit: ratePerUnit.trim(),
      fixed_monthly_charge: fixedMonthlyCharge.trim() || '0',
      tax_rate: taxRate.trim() || '0',
      currency: currency.trim().toUpperCase() || null,
      effective_from: effectiveFrom,
      effective_to: effectiveTo || null,
      tier_config_json: parsedTiers,
      is_active: isActive,
      notes: notes.trim() || null,
    });
  };

  return (
    <form onSubmit={(e) => void handleSave(e)}>
      <DialogTitle>{tariff ? t('tariffs.edit') : t('tariffs.add')}</DialogTitle>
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
              label={t('tariffs.fields.code')}
              value={code}
              onChange={(e) => setCode(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 8 }}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('tariffs.fields.name')}
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('tariffs.fields.utilityType')}
              value={utilityType}
              onChange={(e) => setUtilityType(e.target.value)}
            >
              {UTILITY_TYPES.map((item) => (
                <MenuItem key={item} value={item}>
                  {tOr(`types.${item}`, item)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('tariffs.fields.unit')}
              value={unit}
              onChange={(e) => setUnit(e.target.value)}
            >
              {UTILITY_UNITS.map((item) => (
                <MenuItem key={item} value={item}>
                  {tOr(`units.${item}`, item)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.0001' } }}
              label={t('tariffs.fields.ratePerUnit')}
              value={ratePerUnit}
              onChange={(e) => setRatePerUnit(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('tariffs.fields.fixedMonthlyCharge')}
              value={fixedMonthlyCharge}
              onChange={(e) => setFixedMonthlyCharge(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, max: 1, step: '0.001' } }}
              label={t('tariffs.fields.taxRate')}
              value={taxRate}
              onChange={(e) => setTaxRate(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              label={t('tariffs.fields.currency')}
              value={currency}
              onChange={(e) => setCurrency(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 6 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="date"
              slotProps={{ inputLabel: { shrink: true } }}
              label={t('tariffs.fields.effectiveFrom')}
              value={effectiveFrom}
              onChange={(e) => setEffectiveFrom(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 6, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              type="date"
              slotProps={{ inputLabel: { shrink: true } }}
              label={t('tariffs.fields.effectiveTo')}
              value={effectiveTo}
              onChange={(e) => setEffectiveTo(e.target.value)}
            />
          </Grid>

          <Grid size={12}>
            <Box
              sx={{
                p: 1.5,
                borderRadius: 1.5,
                border: '1px solid var(--hotel-border-subtle)',
              }}
            >
              <Stack direction="row" sx={{ justifyContent: 'space-between', alignItems: 'center', mb: 1 }}>
                <Box>
                  <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                    {t('tariffs.tieredSlabs')}
                  </Typography>
                  <Typography variant="caption" color="text.secondary">
                    {t('tariffs.tierUnboundedHint')}
                  </Typography>
                </Box>
                <Button
                  size="small"
                  startIcon={<AddIcon />}
                  onClick={() =>
                    setTiers((prev) => [...prev, { up_to: '', rate_per_unit: ratePerUnit || '0' }])
                  }
                >
                  {t('tariffs.addTier')}
                </Button>
              </Stack>

              {tiers.length === 0 ? (
                <Typography variant="caption" color="text.secondary">
                  {t('tariffs.flatRate')}
                </Typography>
              ) : (
                <Stack spacing={1}>
                  {tiers.map((tier, idx) => (
                    <Stack key={idx} direction="row" spacing={1} sx={{ alignItems: 'center' }}>
                      <TextField
                        size="small"
                        type="number"
                        slotProps={{ htmlInput: { min: 1, step: '0.01' } }}
                        label={t('tariffs.tierUpTo')}
                        value={tier.up_to}
                        onChange={(e) =>
                          setTiers((prev) =>
                            prev.map((row, i) => (i === idx ? { ...row, up_to: e.target.value } : row)),
                          )
                        }
                        sx={{ flex: 1 }}
                      />
                      <TextField
                        required
                        size="small"
                        type="number"
                        slotProps={{ htmlInput: { min: 0, step: '0.0001' } }}
                        label={t('tariffs.tierRate')}
                        value={tier.rate_per_unit}
                        onChange={(e) =>
                          setTiers((prev) =>
                            prev.map((row, i) =>
                              i === idx ? { ...row, rate_per_unit: e.target.value } : row,
                            ),
                          )
                        }
                        sx={{ flex: 1 }}
                      />
                      <IconButton
                        size="small"
                        color="error"
                        aria-label={t('tariffs.removeTier')}
                        onClick={() => setTiers((prev) => prev.filter((_, i) => i !== idx))}
                      >
                        <DeleteOutlinedIcon fontSize="small" />
                      </IconButton>
                    </Stack>
                  ))}
                </Stack>
              )}
            </Box>
          </Grid>

          <Grid size={12}>
            <FormControlLabel
              control={<Checkbox checked={isActive} onChange={(e) => setIsActive(e.target.checked)} />}
              label={t('tariffs.fields.isActive')}
            />
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('tariffs.fields.notes')}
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

export const TariffFormDialog: React.FC<TariffFormDialogProps> = ({ open, tariff, ...rest }) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={open} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="sm">
      {open && <TariffFormBody key={tariff?.id ?? 'new'} tariff={tariff} {...rest} />}
    </Dialog>
  );
};
