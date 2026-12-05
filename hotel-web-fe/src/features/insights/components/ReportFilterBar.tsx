import { Box, Button, MenuItem, TextField } from '@mui/material';
import { useTranslation } from '../../../i18n';
import type { ReportCatalogEntry, ReportQueryParams } from '../types';

export interface ReportFilterBarProps {
  report: ReportCatalogEntry;
  value: ReportQueryParams;
  onChange: (next: ReportQueryParams) => void;
  onRun: () => void;
  loading?: boolean;
}

/** Options matching the shift report's shift codes. */
const SHIFT_OPTIONS = ['', 'morning', 'evening', 'night'] as const;

/**
 * Shared filter bar: always date range; renders only the extra params the
 * selected report's catalog entry declares.
 */
export function ReportFilterBar({ report, value, onChange, onRun, loading }: ReportFilterBarProps) {
  const { t } = useTranslation('insights');
  const has = (p: string) => report.params.includes(p);
  const set = (patch: Partial<ReportQueryParams>) => onChange({ ...value, ...patch });

  return (
    <Box
      sx={{
        display: { xs: 'grid', sm: 'flex' },
        gridTemplateColumns: { xs: 'repeat(2, minmax(0, 1fr))' },
        gap: 1.5,
        flexWrap: { sm: 'wrap' },
        alignItems: 'center',
        mb: 2,
      }}
    >
      <TextField
        label={t('common:time.startDate')}
        type="date"
        size="small"
        fullWidth
        sx={{ width: { sm: 'auto' } }}
        value={value.startDate}
        onChange={(e) => set({ startDate: e.target.value })}
        slotProps={{ inputLabel: { shrink: true } }}
      />
      <TextField
        label={t('common:time.endDate')}
        type="date"
        size="small"
        fullWidth
        sx={{ width: { sm: 'auto' } }}
        value={value.endDate}
        onChange={(e) => set({ endDate: e.target.value })}
        slotProps={{ inputLabel: { shrink: true } }}
      />
      {has('shift') && (
        <TextField
          select
          label={t('filters.shift')}
          size="small"
          fullWidth
          sx={{ gridColumn: { xs: '1 / -1', sm: 'auto' }, width: { sm: 'auto' }, minWidth: { sm: 120 } }}
          value={value.shift ?? ''}
          onChange={(e) => set({ shift: e.target.value || undefined })}
        >
          {SHIFT_OPTIONS.map((s) => (
            <MenuItem key={s} value={s}>
              {s ? t(`filters.shifts.${s}`) : t('filters.allShifts')}
            </MenuItem>
          ))}
        </TextField>
      )}
      {has('drawer') && (
        <TextField
          label={t('filters.drawer')}
          size="small"
          fullWidth
          sx={{ gridColumn: { xs: '1 / -1', sm: 'auto' }, width: { sm: 120 } }}
          value={value.drawer ?? ''}
          onChange={(e) => set({ drawer: e.target.value || undefined })}
        />
      )}
      {has('company_name') && (
        <TextField
          label={t('filters.company')}
          size="small"
          fullWidth
          sx={{ gridColumn: { xs: '1 / -1', sm: 'auto' }, width: { sm: 'auto' } }}
          value={value.companyName ?? ''}
          onChange={(e) => set({ companyName: e.target.value || undefined })}
        />
      )}
      {has('room_type') && (
        <TextField
          label={t('filters.roomType')}
          size="small"
          fullWidth
          sx={{ gridColumn: { xs: '1 / -1', sm: 'auto' }, width: { sm: 140 } }}
          value={value.roomType ?? ''}
          onChange={(e) => set({ roomType: e.target.value || undefined })}
        />
      )}
      <Button
        variant="contained"
        onClick={onRun}
        disabled={loading}
        sx={{ gridColumn: { xs: '1 / -1', sm: 'auto' }, minHeight: 40 }}
      >
        {t('filters.run')}
      </Button>
    </Box>
  );
}
