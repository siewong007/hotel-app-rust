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
  Typography,
} from '@mui/material';
import type {
  CashierShift,
  CloseCashierShiftRequest,
  OpenCashierShiftRequest,
} from '../../../api/shifts.service';
import { useCurrency } from '../../../hooks/useCurrency';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n';
import { formatLocalDate } from '../../../utils/date';
import { addMoney, subtractMoney, toMoneyNumber } from '../../../utils/money';
import { SHIFT_NAMES } from './HandoverFormDialog';

interface OpenCashierDialogProps {
  open: boolean;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (payload: OpenCashierShiftRequest) => Promise<void>;
}

const OpenCashierBody: React.FC<Omit<OpenCashierDialogProps, 'open'>> = ({
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t } = useTranslation('operations');
  const [shiftDate, setShiftDate] = useState(formatLocalDate());
  const [shiftName, setShiftName] = useState('morning');
  const [drawerCode, setDrawerCode] = useState('FRONT_DESK_1');
  const [openingFloat, setOpeningFloat] = useState('200.00');
  const [validationError, setValidationError] = useState<string | null>(null);

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    const parsed = Number(openingFloat);
    if (!Number.isFinite(parsed) || parsed < 0) {
      setValidationError(t('shifts.errors.invalidAmount'));
      return;
    }
    setValidationError(null);
    await onSubmit({
      shift_date: shiftDate || undefined,
      shift_name: shiftName,
      drawer_code: drawerCode.trim() || 'FRONT_DESK_1',
      opening_float: parsed.toFixed(2),
    });
  };

  return (
    <form onSubmit={(e) => void handleSubmit(e)}>
      <DialogTitle>{t('shifts.cashier.openShift')}</DialogTitle>
      <DialogContent dividers>
        {(validationError || error) && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {validationError || error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          <Grid size={12}>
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
          <Grid size={12}>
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
          <Grid size={12}>
            <TextField
              fullWidth
              size="small"
              label={t('shifts.cashier.drawerCode')}
              value={drawerCode}
              onChange={(e) => setDrawerCode(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <TextField
              required
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('shifts.cashier.openingFloat')}
              value={openingFloat}
              onChange={(e) => setOpeningFloat(e.target.value)}
            />
          </Grid>
        </Grid>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={saving}>
          {t('common.cancel')}
        </Button>
        <Button type="submit" variant="contained" disabled={saving}>
          {saving ? t('common.saving') : t('shifts.cashier.openShift')}
        </Button>
      </DialogActions>
    </form>
  );
};

export const OpenCashierDialog: React.FC<OpenCashierDialogProps> = ({ open, ...rest }) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={open} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="xs">
      {open && <OpenCashierBody {...rest} />}
    </Dialog>
  );
};

interface CloseCashierDialogProps {
  shift: CashierShift | null;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (id: number, payload: CloseCashierShiftRequest) => Promise<void>;
}

const CloseCashierBody: React.FC<{
  shift: CashierShift;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (id: number, payload: CloseCashierShiftRequest) => Promise<void>;
}> = ({ shift, saving, error, onClose, onSubmit }) => {
  const { t } = useTranslation('operations');
  const { format: formatCurrency } = useCurrency();
  const expectedTotal = addMoney(shift.opening_float, shift.expected_cash);

  const [countedCash, setCountedCash] = useState(expectedTotal.toFixed(2));
  const [closingNotes, setClosingNotes] = useState('');
  const [validationError, setValidationError] = useState<string | null>(null);

  const parsedCounted = Number(countedCash);
  const projectedVariance = Number.isFinite(parsedCounted)
    ? subtractMoney(parsedCounted, expectedTotal)
    : 0;

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!Number.isFinite(parsedCounted) || parsedCounted < 0) {
      setValidationError(t('shifts.errors.invalidAmount'));
      return;
    }
    setValidationError(null);
    await onSubmit(shift.id, {
      counted_cash: parsedCounted.toFixed(2),
      closing_notes: closingNotes.trim() || null,
    });
  };

  return (
    <form onSubmit={(e) => void handleSubmit(e)}>
      <DialogTitle>{t('shifts.cashier.closeShift')}</DialogTitle>
      <DialogContent dividers>
        {(validationError || error) && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {validationError || error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          <Grid size={12}>
            <Typography variant="body2" color="text.secondary">
              {t('shifts.cashier.expectedDrawerTotal')}
            </Typography>
            <Typography variant="h6" sx={{ fontWeight: 700 }}>
              {formatCurrency(expectedTotal)}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {`${t('shifts.cashier.openingFloat')}: ${formatCurrency(toMoneyNumber(shift.opening_float))} · ${t('shifts.cashier.expectedCash')}: ${formatCurrency(toMoneyNumber(shift.expected_cash))}`}
            </Typography>
          </Grid>
          <Grid size={12}>
            <TextField
              required
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('shifts.cashier.countedCash')}
              value={countedCash}
              onChange={(e) => setCountedCash(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <Alert severity={projectedVariance === 0 ? 'success' : 'warning'}>
              {`${t('shifts.cashier.projectedVariance')}: ${formatCurrency(projectedVariance)}`}
            </Alert>
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('shifts.cashier.closingNotes')}
              value={closingNotes}
              onChange={(e) => setClosingNotes(e.target.value)}
            />
          </Grid>
        </Grid>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={saving}>
          {t('common.cancel')}
        </Button>
        <Button type="submit" variant="contained" disabled={saving}>
          {saving ? t('common.saving') : t('shifts.cashier.closeShift')}
        </Button>
      </DialogActions>
    </form>
  );
};

export const CloseCashierDialog: React.FC<CloseCashierDialogProps> = ({ shift, ...rest }) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={Boolean(shift)} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="xs">
      {shift && <CloseCashierBody key={shift.id} shift={shift} {...rest} />}
    </Dialog>
  );
};
