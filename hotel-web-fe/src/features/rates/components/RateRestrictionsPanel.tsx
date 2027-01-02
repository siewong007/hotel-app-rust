import { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Checkbox,
  Chip,
  FormControlLabel,
  FormGroup,
  IconButton,
  MenuItem,
  Paper,
  Skeleton,
  Stack,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import DeleteOutlineIcon from '@mui/icons-material/DeleteOutlined';
import EditOutlinedIcon from '@mui/icons-material/EditOutlined';

import EmptyState from '../../../components/common/EmptyState';
import ModernDatePicker from '../../../components/common/ModernDatePicker';
import { DataTable, type ColumnDef } from '../../../components/data-table/DataTable';
import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { useTranslation } from '../../../i18n/useTranslation';
import { errorMessage } from '../../../utils';
import { addLocalDays, formatHotelDate, formatLocalDate, parseLocalDate } from '../../../utils/date';
import {
  useRatePlanRestrictions,
  useRateRestrictionMutations,
} from '../hooks/useRateRestrictions';
import type {
  RatePlan,
  RatePlanRestriction,
  RateRestrictionUpsertItem,
} from '../types';

const MAX_BULK_DATES = 366;

export interface RateRestrictionsPanelProps {
  plans: RatePlan[];
  selectedPlanId: number | null;
  onSelectPlan(planId: number): void;
  canManage: boolean;
}

interface EditorState {
  fromDate: string;
  toDate: string;
  stopSell: boolean;
  closedToArrival: boolean;
  closedToDeparture: boolean;
  minStayOverride: string;
  maxStayOverride: string;
  notes: string;
}

const initialEditorState = (): EditorState => ({
  fromDate: formatLocalDate(),
  toDate: '',
  stopSell: false,
  closedToArrival: false,
  closedToDeparture: false,
  minStayOverride: '',
  maxStayOverride: '',
  notes: '',
});

function expandDateRange(fromDate: string, toDate: string): string[] {
  const end = toDate || fromDate;
  if (!fromDate || end < fromDate) return [];
  const dates: string[] = [];
  let cursor = parseLocalDate(fromDate);
  while (dates.length <= MAX_BULK_DATES) {
    const formatted = formatLocalDate(cursor);
    if (formatted > end) break;
    dates.push(formatted);
    cursor = addLocalDays(cursor, 1);
  }
  return dates;
}

function parsePositiveInt(raw: string): number | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const parsed = Number.parseInt(trimmed, 10);
  return Number.isFinite(parsed) ? parsed : Number.NaN;
}

export const RateRestrictionsPanel = ({
  plans,
  selectedPlanId,
  onSelectPlan,
  canManage,
}: RateRestrictionsPanelProps) => {
  const { t } = useTranslation('rates');
  const activePlanId = selectedPlanId ?? plans[0]?.id ?? null;

  const [filterFrom, setFilterFrom] = useState('');
  const [filterTo, setFilterTo] = useState('');
  const [editor, setEditor] = useState<EditorState>(initialEditorState);
  const [actionError, setActionError] = useState<string | null>(null);

  const filterParams = useMemo(
    () => ({
      ...(filterFrom ? { from_date: filterFrom } : {}),
      ...(filterTo ? { to_date: filterTo } : {}),
    }),
    [filterFrom, filterTo],
  );

  const restrictionsQuery = useRatePlanRestrictions(activePlanId, filterParams);
  const { upsertRestrictions, deleteRestriction } = useRateRestrictionMutations(activePlanId);

  const minStayParsed = parsePositiveInt(editor.minStayOverride);
  const maxStayParsed = parsePositiveInt(editor.maxStayOverride);
  const minStayInvalid =
    minStayParsed !== null && (Number.isNaN(minStayParsed) || minStayParsed < 1);
  const maxStayInvalid =
    maxStayParsed !== null && (Number.isNaN(maxStayParsed) || maxStayParsed < 1);
  const minExceedsMax =
    minStayParsed !== null &&
    maxStayParsed !== null &&
    !Number.isNaN(minStayParsed) &&
    !Number.isNaN(maxStayParsed) &&
    minStayParsed > maxStayParsed;
  const rangeDates = useMemo(
    () => expandDateRange(editor.fromDate, editor.toDate),
    [editor.fromDate, editor.toDate],
  );
  const rangeTooLong = rangeDates.length > MAX_BULK_DATES;
  const dateRangeInvalid =
    !editor.fromDate || (Boolean(editor.toDate) && editor.toDate < editor.fromDate);

  const canSubmit =
    activePlanId !== null &&
    !dateRangeInvalid &&
    !rangeTooLong &&
    rangeDates.length > 0 &&
    !minStayInvalid &&
    !maxStayInvalid &&
    !minExceedsMax &&
    !upsertRestrictions.isPending;

  const handleSave = async () => {
    if (!canSubmit) return;
    setActionError(null);
    const items: RateRestrictionUpsertItem[] = rangeDates.map((date) => ({
      restriction_date: date,
      stop_sell: editor.stopSell,
      closed_to_arrival: editor.closedToArrival,
      closed_to_departure: editor.closedToDeparture,
      min_stay_override: minStayParsed,
      max_stay_override: maxStayParsed,
      notes: editor.notes.trim() || null,
    }));
    try {
      await upsertRestrictions.mutateAsync(items);
    } catch (err) {
      setActionError(errorMessage(err, t('restrictions.saveError')));
    }
  };

  const handleDelete = async (date: string) => {
    setActionError(null);
    try {
      await deleteRestriction.mutateAsync(date);
    } catch (err) {
      setActionError(errorMessage(err, t('restrictions.deleteError')));
    }
  };

  const handleEditRow = (row: RatePlanRestriction) => {
    setEditor({
      fromDate: row.restriction_date,
      toDate: '',
      stopSell: row.stop_sell,
      closedToArrival: row.closed_to_arrival,
      closedToDeparture: row.closed_to_departure,
      minStayOverride: row.min_stay_override !== null ? String(row.min_stay_override) : '',
      maxStayOverride: row.max_stay_override !== null ? String(row.max_stay_override) : '',
      notes: row.notes ?? '',
    });
  };

  const columns = useMemo<ColumnDef<RatePlanRestriction>[]>(() => {
    const base: ColumnDef<RatePlanRestriction>[] = [
      {
        accessorKey: 'restriction_date',
        header: t('restrictions.colDate'),
        cell: ({ row }) => (
          <Typography variant="body2" sx={{ fontWeight: 600 }}>
            {formatHotelDate(row.original.restriction_date, row.original.restriction_date)}
          </Typography>
        ),
      },
      {
        id: 'flags',
        header: t('restrictions.colFlags'),
        enableSorting: false,
        cell: ({ row }) => {
          const item = row.original;
          const hasAny = item.stop_sell || item.closed_to_arrival || item.closed_to_departure;
          if (!hasAny) {
            return (
              <Typography variant="caption" color="text.secondary">
                {t('restrictions.noFlags')}
              </Typography>
            );
          }
          return (
            <Box sx={{ display: 'flex', gap: 0.5, flexWrap: 'wrap' }}>
              {item.stop_sell && (
                <Chip size="small" color="error" label={t('restrictions.stopSell')} />
              )}
              {item.closed_to_arrival && (
                <Chip size="small" color="warning" label={t('restrictions.ctaShort')} />
              )}
              {item.closed_to_departure && (
                <Chip size="small" color="info" label={t('restrictions.ctdShort')} />
              )}
            </Box>
          );
        },
      },
      {
        id: 'stay_override',
        header: t('restrictions.colStay'),
        meta: { align: 'right' },
        cell: ({ row }) => {
          const min = row.original.min_stay_override;
          const max = row.original.max_stay_override;
          return `${min ?? '—'} / ${max ?? '—'}`;
        },
      },
      {
        accessorKey: 'notes',
        header: t('common:field.notes'),
        cell: ({ row }) => row.original.notes || '—',
      },
    ];

    if (canManage) {
      base.push({
        id: 'actions',
        header: t('plans.colActions'),
        enableSorting: false,
        meta: { align: 'right', stopRowClick: true },
        cell: ({ row }) => {
          const item = row.original;
          return (
            <>
              <Tooltip title={t('common:actions.edit')}>
                <IconButton
                  size="small"
                  aria-label={t('restrictions.editAria', { date: item.restriction_date })}
                  onClick={() => handleEditRow(item)}
                >
                  <EditOutlinedIcon fontSize="small" />
                </IconButton>
              </Tooltip>
              <Tooltip title={t('common:actions.delete')}>
                <IconButton
                  size="small"
                  aria-label={t('restrictions.deleteAria', { date: item.restriction_date })}
                  disabled={deleteRestriction.isPending}
                  onClick={() => void handleDelete(item.restriction_date)}
                >
                  <DeleteOutlineIcon fontSize="small" />
                </IconButton>
              </Tooltip>
            </>
          );
        },
      });
    }

    return base;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [canManage, deleteRestriction.isPending, t]);

  if (plans.length === 0) {
    return (
      <EmptyState
        title={t('plans.emptyTitle')}
        description={t('plans.emptyBody')}
      />
    );
  }

  const restrictions = restrictionsQuery.data ?? [];

  return (
    <Box sx={{ display: 'grid', gap: 2 }}>
      {actionError && (
        <Alert severity="error" onClose={() => setActionError(null)}>
          {actionError}
        </Alert>
      )}

      <Paper variant="outlined" sx={{ p: 2, borderRadius: 3 }}>
        <Stack
          direction={{ xs: 'column', sm: 'row' }}
          spacing={1.5}
          sx={{ alignItems: { sm: 'center' } }}
        >
          <TextField
            select
            label={t('restrictions.planLabel')}
            value={activePlanId ?? ''}
            onChange={(e) => onSelectPlan(Number(e.target.value))}
            size="small"
            sx={{ minWidth: { xs: '100%', sm: 240 } }}
          >
            {plans.map((plan) => (
              <MenuItem key={plan.id} value={plan.id}>
                {plan.name} ({plan.code})
              </MenuItem>
            ))}
          </TextField>

          <Box sx={{ minWidth: { xs: '100%', sm: 170 } }}>
            <ModernDatePicker
              label={t('restrictions.filterFrom')}
              value={filterFrom}
              onChange={setFilterFrom}
            />
          </Box>
          <Box sx={{ minWidth: { xs: '100%', sm: 170 } }}>
            <ModernDatePicker
              label={t('restrictions.filterTo')}
              value={filterTo}
              onChange={setFilterTo}
              error={Boolean(filterFrom && filterTo && filterTo < filterFrom)}
            />
          </Box>
          {(filterFrom || filterTo) && (
            <Button
              size="small"
              onClick={() => {
                setFilterFrom('');
                setFilterTo('');
              }}
            >
              {t('common:actions.clear')}
            </Button>
          )}
        </Stack>
      </Paper>

      {canManage && (
        <Paper variant="outlined" sx={{ p: 2, borderRadius: 3, display: 'grid', gap: 2 }}>
          <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
            {t('restrictions.editorTitle')}
          </Typography>
          <Box
            sx={{
              display: 'grid',
              gap: 1.5,
              gridTemplateColumns: { xs: '1fr', sm: 'repeat(2, 1fr)', md: 'repeat(4, 1fr)' },
            }}
          >
            <ModernDatePicker
              label={t('restrictions.dateFrom')}
              value={editor.fromDate}
              onChange={(value) => setEditor((cur) => ({ ...cur, fromDate: value }))}
            />
            <ModernDatePicker
              label={t('restrictions.dateTo')}
              value={editor.toDate}
              onChange={(value) => setEditor((cur) => ({ ...cur, toDate: value }))}
              error={dateRangeInvalid || rangeTooLong}
              helperText={
                rangeTooLong
                  ? t('restrictions.maxRangeError')
                  : dateRangeInvalid && editor.toDate
                    ? t('restrictions.dateOrderError')
                    : t('restrictions.dateToHint')
              }
            />
            <TextField
              label={t('restrictions.minStay')}
              type="number"
              value={editor.minStayOverride}
              onChange={(e) => setEditor((cur) => ({ ...cur, minStayOverride: e.target.value }))}
              error={minStayInvalid || minExceedsMax}
              helperText={
                minExceedsMax
                  ? t('restrictions.minMaxError')
                  : minStayInvalid
                    ? t('restrictions.positiveIntError')
                    : undefined
              }
              slotProps={{ htmlInput: { min: 1 } }}
              fullWidth
            />
            <TextField
              label={t('restrictions.maxStay')}
              type="number"
              value={editor.maxStayOverride}
              onChange={(e) => setEditor((cur) => ({ ...cur, maxStayOverride: e.target.value }))}
              error={maxStayInvalid}
              helperText={maxStayInvalid ? t('restrictions.positiveIntError') : undefined}
              slotProps={{ htmlInput: { min: 1 } }}
              fullWidth
            />
          </Box>

          <FormGroup row>
            <FormControlLabel
              control={
                <Checkbox
                  checked={editor.stopSell}
                  onChange={(e) => setEditor((cur) => ({ ...cur, stopSell: e.target.checked }))}
                />
              }
              label={t('restrictions.stopSell')}
            />
            <FormControlLabel
              control={
                <Checkbox
                  checked={editor.closedToArrival}
                  onChange={(e) =>
                    setEditor((cur) => ({ ...cur, closedToArrival: e.target.checked }))
                  }
                />
              }
              label={t('restrictions.closedToArrival')}
            />
            <FormControlLabel
              control={
                <Checkbox
                  checked={editor.closedToDeparture}
                  onChange={(e) =>
                    setEditor((cur) => ({ ...cur, closedToDeparture: e.target.checked }))
                  }
                />
              }
              label={t('restrictions.closedToDeparture')}
            />
          </FormGroup>

          <Stack
            direction={{ xs: 'column', sm: 'row' }}
            spacing={1.5}
            sx={{ alignItems: { sm: 'center' } }}
          >
            <TextField
              label={t('common:field.notes')}
              value={editor.notes}
              onChange={(e) => setEditor((cur) => ({ ...cur, notes: e.target.value }))}
              size="small"
              fullWidth
            />
            <Button
              variant="contained"
              onClick={() => void handleSave()}
              disabled={!canSubmit}
              sx={{ whiteSpace: 'nowrap' }}
            >
              {upsertRestrictions.isPending
                ? t('common:state.saving')
                : t('restrictions.saveAction')}
            </Button>
          </Stack>
        </Paper>
      )}

      <Paper variant="outlined" sx={{ borderRadius: 3, p: 2 }}>
        {restrictionsQuery.isLoading && <Skeleton variant="rounded" height={200} />}
        {restrictionsQuery.isError && (
          <Alert
            severity="error"
            action={
              <Button color="inherit" size="small" onClick={() => void restrictionsQuery.refetch()}>
                {t('common:state.retry')}
              </Button>
            }
          >
            {t('restrictions.loadError')}
          </Alert>
        )}
        {!restrictionsQuery.isLoading && !restrictionsQuery.isError && (
          <DataTable
            data={restrictions}
            columns={columns}
            getRowId={(row) => String(row.id)}
            tableProps={{ size: 'small' }}
            containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
            emptyMessage={
              <Typography color="text.secondary" sx={{ px: 2, py: 2 }}>
                {t('restrictions.empty')}
              </Typography>
            }
            mobileCardFlush
            renderMobileCard={(item) => (
              <MobileCardRow
                title={formatHotelDate(item.restriction_date, item.restriction_date)}
                subtitle={[
                  item.stop_sell ? t('restrictions.stopSell') : null,
                  item.closed_to_arrival ? t('restrictions.ctaShort') : null,
                  item.closed_to_departure ? t('restrictions.ctdShort') : null,
                ]
                  .filter(Boolean)
                  .join(' · ') || t('restrictions.noFlags')}
                meta={t('restrictions.mobileStayMeta', {
                  min: item.min_stay_override ?? '—',
                  max: item.max_stay_override ?? '—',
                })}
                footer={
                  canManage ? (
                    <>
                      <IconButton
                        size="small"
                        aria-label={t('restrictions.editAria', { date: item.restriction_date })}
                        onClick={() => handleEditRow(item)}
                      >
                        <EditOutlinedIcon fontSize="small" />
                      </IconButton>
                      <IconButton
                        size="small"
                        aria-label={t('restrictions.deleteAria', { date: item.restriction_date })}
                        disabled={deleteRestriction.isPending}
                        onClick={() => void handleDelete(item.restriction_date)}
                      >
                        <DeleteOutlineIcon fontSize="small" />
                      </IconButton>
                    </>
                  ) : undefined
                }
              />
            )}
          />
        )}
      </Paper>
    </Box>
  );
};
