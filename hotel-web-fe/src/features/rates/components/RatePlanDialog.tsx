import { useState } from 'react';
import {
  Box,
  Button,
  Checkbox,
  Chip,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  FormControlLabel,
  FormGroup,
  FormLabel,
  MenuItem,
  Stack,
  TextField,
  Typography,
} from '@mui/material';

import { ResponsiveTabs } from '../../../components';
import { useIsPhone } from '../../../hooks/useIsPhone';

import { useTranslation } from '../../../i18n/useTranslation';
import { formatHotelDate } from '../../../utils/date';
import { ADJUSTMENT_TYPES, DOW_FLAGS, PLAN_TYPES } from '../constants';
import type { RatePlan, RatePlanInput } from '../types';
import ModernDatePicker from '../../../components/common/ModernDatePicker';
import { useResetOnChange } from '../../../hooks/useResetOnChange';

export interface RatePlanDialogProps {
  open: boolean;
  /** Null = create mode; a plan = edit mode. */
  plan: RatePlan | null;
  saving: boolean;
  /** Rendered below the plan fields in edit mode (the room-rate band editor). */
  children?: React.ReactNode;
  onClose(): void;
  onSubmit(input: RatePlanInput): void;
}

interface FormState {
  name: string;
  code: string;
  description: string;
  plan_type: string;
  adjustment_type: string;
  adjustment_value: string;
  valid_from: string;
  valid_to: string;
  days: Record<string, boolean>;
  min_nights: string;
  max_nights: string;
  min_advance_booking: string;
  max_advance_booking: string;
  priority: string;
  blackout_dates: string[];
}

const emptyForm = (): FormState => ({
  name: '',
  code: '',
  description: '',
  plan_type: 'standard',
  adjustment_type: 'override',
  adjustment_value: '',
  valid_from: '',
  valid_to: '',
  days: Object.fromEntries(DOW_FLAGS.map(([flag]) => [flag, true])),
  min_nights: '1',
  max_nights: '',
  min_advance_booking: '0',
  max_advance_booking: '',
  priority: '0',
  blackout_dates: [],
});

const fromPlan = (plan: RatePlan): FormState => ({
  ...emptyForm(),
  name: plan.name,
  code: plan.code,
  description: plan.description ?? '',
  plan_type: plan.plan_type,
  adjustment_type: plan.adjustment_type,
  adjustment_value: plan.adjustment_value ?? '',
  valid_from: plan.valid_from ?? '',
  valid_to: plan.valid_to ?? '',
  days: Object.fromEntries(
    DOW_FLAGS.map(([flag]) => [flag, plan[flag as keyof RatePlan] === true]),
  ),
  min_nights: String(plan.min_nights),
  max_nights: plan.max_nights !== null ? String(plan.max_nights) : '',
  min_advance_booking: String(plan.min_advance_booking),
  max_advance_booking:
    plan.max_advance_booking !== null ? String(plan.max_advance_booking) : '',
  priority: String(plan.priority),
  blackout_dates: [...(plan.blackout_dates ?? [])].sort(),
});

const num = (value: string): number | undefined => {
  const parsed = Number.parseInt(value, 10);
  return Number.isFinite(parsed) ? parsed : undefined;
};

export const RatePlanDialog = ({
  open,
  plan,
  saving,
  children,
  onClose,
  onSubmit,
}: RatePlanDialogProps) => {
  const { t } = useTranslation('rates');
  const isPhone = useIsPhone();
  const [form, setForm] = useState<FormState>(emptyForm);
  const [blackoutDraft, setBlackoutDraft] = useState('');
  const [phoneSection, setPhoneSection] = useState<'settings' | 'bands'>('settings');
  useResetOnChange([open, plan], () => {
    if (open) {
      setForm(plan ? fromPlan(plan) : emptyForm());
      setBlackoutDraft('');
      setPhoneSection('settings');
    }
  });

  const set = (patch: Partial<FormState>) =>
    setForm((current) => ({ ...current, ...patch }));

  const addBlackoutDate = () => {
    const trimmed = blackoutDraft.trim();
    if (!trimmed) return;
    if (!form.blackout_dates.includes(trimmed)) {
      set({ blackout_dates: [...form.blackout_dates, trimmed].sort() });
    }
    setBlackoutDraft('');
  };

  const removeBlackoutDate = (date: string) => {
    set({
      blackout_dates: form.blackout_dates.filter((d) => d !== date),
    });
  };

  const valid =
    form.name.trim().length > 0 &&
    form.code.trim().length > 0 &&
    (!form.valid_from || !form.valid_to || form.valid_from <= form.valid_to);

  const submit = () => {
    const input: RatePlanInput = {
      name: form.name.trim(),
      code: form.code.trim(),
      description: form.description.trim() || undefined,
      plan_type: form.plan_type,
      adjustment_type: form.adjustment_type,
      adjustment_value:
        form.adjustment_value === ''
          ? undefined
          : Number.parseFloat(form.adjustment_value),
      valid_from: form.valid_from || undefined,
      valid_to: form.valid_to || undefined,
      min_nights: num(form.min_nights),
      max_nights: num(form.max_nights),
      min_advance_booking: num(form.min_advance_booking),
      max_advance_booking: num(form.max_advance_booking),
      priority: num(form.priority),
      blackout_dates: form.blackout_dates,
      ...Object.fromEntries(
        DOW_FLAGS.map(([flag]) => [flag, form.days[flag] ?? true]),
      ),
    };
    onSubmit(input);
  };

  const showPhoneTabs = isPhone && Boolean(plan && children);

  const fieldsBlock = (
    <>
        <Box sx={{ display: 'grid', gap: 2, gridTemplateColumns: { xs: '1fr', sm: '1fr 1fr' } }}>
          <TextField
            label={t('planDialog.name')}
            value={form.name}
            onChange={(event) => set({ name: event.target.value })}
            required
            fullWidth
          />
          <TextField
            label={t('planDialog.code')}
            value={form.code}
            onChange={(event) =>
              set({ code: event.target.value.toUpperCase() })
            }
            required
            fullWidth
            helperText={t('planDialog.codeHint')}
          />
          <TextField
            label={t('common:field.description')}
            value={form.description}
            onChange={(event) => set({ description: event.target.value })}
            fullWidth
            sx={{ gridColumn: '1 / -1' }}
          />
          <TextField
            select
            label={t('planDialog.planType')}
            value={form.plan_type}
            onChange={(event) => set({ plan_type: event.target.value })}
            fullWidth
          >
            {PLAN_TYPES.map((type) => (
              <MenuItem key={type} value={type}>
                {t(`planTypes.${type}`)}
              </MenuItem>
            ))}
          </TextField>
          <TextField
            select
            label={t('planDialog.adjustmentType')}
            value={form.adjustment_type}
            onChange={(event) => set({ adjustment_type: event.target.value })}
            fullWidth
          >
            {ADJUSTMENT_TYPES.map((type) => (
              <MenuItem key={type} value={type}>
                {t(`adjustmentTypes.${type}`)}
              </MenuItem>
            ))}
          </TextField>
          <TextField
            label={t('planDialog.adjustmentValue')}
            type="number"
            value={form.adjustment_value}
            onChange={(event) => set({ adjustment_value: event.target.value })}
            fullWidth
          />
          <TextField
            label={t('planDialog.priority')}
            type="number"
            value={form.priority}
            onChange={(event) => set({ priority: event.target.value })}
            helperText={t('planDialog.priorityHint')}
            fullWidth
          />
          <ModernDatePicker
            label={t('planDialog.validFrom')}
            value={form.valid_from}
            onChange={(value) => set({ valid_from: value })}
          />
          <ModernDatePicker
            label={t('planDialog.validTo')}
            value={form.valid_to}
            onChange={(value) => set({ valid_to: value })}
            error={Boolean(
              form.valid_from && form.valid_to && form.valid_from > form.valid_to,
            )}
            helperText={
              form.valid_from && form.valid_to && form.valid_from > form.valid_to
                ? t('planDialog.validToError')
                : undefined
            }
          />
          <TextField
            label={t('planDialog.minNights')}
            type="number"
            value={form.min_nights}
            onChange={(event) => set({ min_nights: event.target.value })}
            fullWidth
          />
          <TextField
            label={t('planDialog.maxNights')}
            type="number"
            value={form.max_nights}
            onChange={(event) => set({ max_nights: event.target.value })}
            fullWidth
          />
          <TextField
            label={t('planDialog.minAdvance')}
            type="number"
            value={form.min_advance_booking}
            onChange={(event) =>
              set({ min_advance_booking: event.target.value })
            }
            fullWidth
          />
          <TextField
            label={t('planDialog.maxAdvance')}
            type="number"
            value={form.max_advance_booking}
            onChange={(event) =>
              set({ max_advance_booking: event.target.value })
            }
            fullWidth
          />
          <Box sx={{ gridColumn: '1 / -1', display: 'grid', gap: 1 }}>
            <FormLabel component="legend">{t('planDialog.blackout')}</FormLabel>
            <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1} sx={{ alignItems: { sm: 'center' } }}>
              <Box sx={{ flex: 1, maxWidth: { sm: 260 } }}>
                <ModernDatePicker
                  label={t('planDialog.blackoutDateLabel')}
                  value={blackoutDraft}
                  onChange={setBlackoutDraft}
                />
              </Box>
              <Button
                variant="outlined"
                onClick={addBlackoutDate}
                disabled={!blackoutDraft.trim()}
              >
                {t('planDialog.addBlackout')}
              </Button>
            </Stack>
            <Typography variant="caption" color="text.secondary">
              {t('planDialog.blackoutHint')}
            </Typography>
            {form.blackout_dates.length > 0 ? (
              <Box sx={{ display: 'flex', flexWrap: 'wrap', gap: 0.75, pt: 0.5 }}>
                {form.blackout_dates.map((date) => (
                  <Chip
                    key={date}
                    size="small"
                    label={formatHotelDate(date, date)}
                    onDelete={() => removeBlackoutDate(date)}
                  />
                ))}
              </Box>
            ) : (
              <Typography variant="caption" color="text.secondary">
                {t('planDialog.noBlackouts')}
              </Typography>
            )}
          </Box>
        </Box>
        <FormLabel component="legend" sx={{ mt: 2, mb: 0.5 }}>
          {t('planDialog.appliesOn')}
        </FormLabel>
        <FormGroup row>
          {DOW_FLAGS.map(([flag, dayKey]) => (
            <FormControlLabel
              key={flag}
              control={
                <Checkbox
                  size="small"
                  checked={form.days[flag] ?? true}
                  onChange={(event) =>
                    set({
                      days: { ...form.days, [flag]: event.target.checked },
                    })
                  }
                />
              }
              label={t(`days.${dayKey}`)}
            />
          ))}
        </FormGroup>
    </>
  );

  return (
    <Dialog open={open} onClose={onClose} maxWidth="md" fullWidth>
      <DialogTitle>{plan ? t('planDialog.editTitle', { name: plan.name }) : t('planDialog.newTitle')}</DialogTitle>
      <DialogContent dividers>
        {showPhoneTabs && (
          <Box sx={{ mb: 2 }}>
            <ResponsiveTabs
              tabs={[
                { value: 'settings', label: t('plans.colPlan') },
                { value: 'bands', label: t('bands.title') },
              ]}
              value={phoneSection}
              onChange={(v) => setPhoneSection(v as 'settings' | 'bands')}
              ariaLabel={t('plans.colPlan')}
              phoneMode="scroll"
            />
          </Box>
        )}
        {(!showPhoneTabs || phoneSection === 'settings') && fieldsBlock}
        {plan && children && (!showPhoneTabs || phoneSection === 'bands') && (
          <Box sx={{ mt: showPhoneTabs ? 0 : 3, pt: showPhoneTabs ? 0 : 2, borderTop: showPhoneTabs ? 0 : 1, borderColor: 'divider' }}>
            {children}
          </Box>
        )}
      </DialogContent>
      <DialogActions sx={{ px: { xs: 2, sm: 3 }, pb: { xs: 'calc(16px + var(--sab, 0px))', sm: 2 } }}>
        <Button onClick={onClose}>{t('common:actions.cancel')}</Button>
        <Button
          variant="contained"
          onClick={submit}
          disabled={!valid || saving}
        >
          {plan ? t('planDialog.submitEdit') : t('planDialog.submitCreate')}
        </Button>
      </DialogActions>
    </Dialog>
  );
};
