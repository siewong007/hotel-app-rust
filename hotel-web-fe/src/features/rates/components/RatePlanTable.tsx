import { useMemo } from 'react';
import {
  Box,
  Chip,
  IconButton,
  Switch,
  Tooltip,
  Typography,
} from '@mui/material';
import DeleteOutlineIcon from '@mui/icons-material/DeleteOutlined';
import EditOutlinedIcon from '@mui/icons-material/EditOutlined';
import EventBusyOutlinedIcon from '@mui/icons-material/EventBusyOutlined';

import { DataTable, type ColumnDef } from '../../../components/data-table/DataTable';
import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { useTranslation } from '../../../i18n/useTranslation';
import { DOW_FLAGS } from '../constants';
import type { RatePlan } from '../types';
import { formatHotelDate } from '../../../utils/date';

export interface RatePlanTableProps {
  plans: RatePlan[];
  canManage: boolean;
  onEdit(plan: RatePlan): void;
  onManageRestrictions?(plan: RatePlan): void;
  onToggleActive(plan: RatePlan, active: boolean): void;
  onDelete(plan: RatePlan): void;
}

const dowChips = (plan: RatePlan, t: (key: string) => string) =>
  DOW_FLAGS.filter(([flag]) => plan[flag as keyof RatePlan] === true).map(
    ([, dayKey]) => t(`days.${dayKey}`),
  );

export const RatePlanTable = ({
  plans,
  canManage,
  onEdit,
  onManageRestrictions,
  onToggleActive,
  onDelete,
}: RatePlanTableProps) => {
  const { t } = useTranslation('rates');

  const columns = useMemo<ColumnDef<RatePlan>[]>(() => {
    const base: ColumnDef<RatePlan>[] = [
      {
        accessorKey: 'name',
        header: t('plans.colPlan'),
        cell: ({ row }) => {
          const plan = row.original;
          return (
            <>
              <Typography sx={{ fontWeight: 700 }}>{plan.name}</Typography>
              <Typography variant="caption" color="text.secondary">
                {plan.code}
              </Typography>
            </>
          );
        },
      },
      {
        accessorKey: 'plan_type',
        header: t('plans.colType'),
        cell: ({ row }) => (
          <Chip label={t(`planTypes.${row.original.plan_type}`)} size="small" variant="outlined" />
        ),
      },
      {
        id: 'adjustment',
        header: t('plans.colAdjustment'),
        accessorFn: (row) =>
          row.adjustment_value
            ? `${t(`adjustmentTypes.${row.adjustment_type}`)} ${row.adjustment_value}`
            : t(`adjustmentTypes.${row.adjustment_type}`),
      },
      {
        id: 'validity',
        header: t('plans.colValidity'),
        accessorFn: (row) => row.valid_from ?? '',
        cell: ({ row }) => {
          const plan = row.original;
          const blackouts = plan.blackout_dates ?? [];
          return (
            <Box>
              <Typography variant="body2">
                {plan.valid_from ? formatHotelDate(plan.valid_from) : '—'} →{' '}
                {plan.valid_to ? formatHotelDate(plan.valid_to) : '—'}
              </Typography>
              {blackouts.length > 0 && (
                <Tooltip title={blackouts.map((d) => formatHotelDate(d, d)).join(', ')}>
                  <Chip
                    size="small"
                    color="warning"
                    variant="outlined"
                    label={t('plans.blackoutCount', { count: blackouts.length })}
                    sx={{ mt: 0.5 }}
                  />
                </Tooltip>
              )}
            </Box>
          );
        },
      },
      {
        id: 'days',
        header: t('plans.colDays'),
        enableSorting: false,
        cell: ({ row }) => {
          const days = dowChips(row.original, t);
          return (
            <Box sx={{ display: 'flex', gap: 0.5, flexWrap: 'wrap' }}>
              {days.length === 7 ? (
                <Chip label={t('plans.allDays')} size="small" />
              ) : (
                days.map((day) => <Chip key={day} label={day} size="small" />)
              )}
            </Box>
          );
        },
      },
      {
        accessorKey: 'min_nights',
        header: t('plans.colMinMax'),
        meta: { align: 'right' },
        cell: ({ row }) => (
          <>
            {row.original.min_nights}
            {row.original.max_nights ? ` / ${row.original.max_nights}` : ' / —'}
          </>
        ),
      },
      {
        accessorKey: 'priority',
        header: t('plans.colPriority'),
        meta: { align: 'right' },
      },
      {
        id: 'active',
        header: t('plans.colActive'),
        accessorFn: (row) => (row.is_active ? 1 : 0),
        meta: { align: 'center', stopRowClick: true },
        cell: ({ row }) => {
          const plan = row.original;
          return (
            <Switch
              size="small"
              checked={plan.is_active}
              disabled={!canManage}
              onChange={(event) => onToggleActive(plan, event.target.checked)}
              slotProps={{ input: { 'aria-label': t('plans.toggleAria', { name: plan.name }) } }}
            />
          );
        },
      },
    ];

    if (canManage) {
      base.push({
        id: 'actions',
        header: t('plans.colActions'),
        enableSorting: false,
        meta: { align: 'right', stopRowClick: true },
        cell: ({ row }) => {
          const plan = row.original;
          return (
            <>
              {onManageRestrictions && (
                <Tooltip title={t('plans.restrictionsAction')}>
                  <IconButton
                    size="small"
                    aria-label={t('plans.restrictionsAria', { name: plan.name })}
                    onClick={() => onManageRestrictions(plan)}
                  >
                    <EventBusyOutlinedIcon fontSize="small" />
                  </IconButton>
                </Tooltip>
              )}
              <Tooltip title={t('plans.editPlan')}>
                <IconButton
                  size="small"
                  aria-label={t('plans.editAria', { name: plan.name })}
                  onClick={() => onEdit(plan)}
                >
                  <EditOutlinedIcon fontSize="small" />
                </IconButton>
              </Tooltip>
              <Tooltip title={t('plans.deletePlan')}>
                <IconButton
                  size="small"
                  aria-label={t('plans.deleteAria', { name: plan.name })}
                  onClick={() => onDelete(plan)}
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
  }, [canManage, onDelete, onEdit, onManageRestrictions, onToggleActive, t]);

  return (
    <DataTable
      data={plans}
      columns={columns}
      getRowId={(row) => String(row.id)}
      tableProps={{ size: 'small' }}
      containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
      getRowProps={() => ({ hover: true })}
      mobileCardFlush
      renderMobileCard={(plan) => {
        const days = dowChips(plan, t);
        const blackoutSuffix =
          plan.blackout_dates && plan.blackout_dates.length > 0
            ? ` · ${t('plans.blackoutCount', { count: plan.blackout_dates.length })}`
            : '';
        return (
          <MobileCardRow
            title={plan.name}
            subtitle={`${plan.code} · ${t(`planTypes.${plan.plan_type}`)} · ${plan.adjustment_value ? `${t(`adjustmentTypes.${plan.adjustment_type}`)} ${plan.adjustment_value}` : t(`adjustmentTypes.${plan.adjustment_type}`)}`}
            wrapSubtitle
            meta={`${plan.valid_from ? formatHotelDate(plan.valid_from) : '—'} → ${plan.valid_to ? formatHotelDate(plan.valid_to) : '—'} · ${days.length === 7 ? t('plans.allDays') : days.join(' ')} · ${plan.max_nights ? t('plans.nightsMinMax', { min: plan.min_nights, max: plan.max_nights }) : t('plans.nightsMin', { min: plan.min_nights })}${blackoutSuffix}`}
            wrapMeta
            onClick={canManage ? () => onEdit(plan) : undefined}
            status={
              <Chip
                size="small"
                label={plan.is_active ? t('plans.active') : t('plans.inactive')}
                color={plan.is_active ? 'success' : 'default'}
                variant="outlined"
              />
            }
            footer={
              <>
                <Switch
                  size="small"
                  checked={plan.is_active}
                  disabled={!canManage}
                  onChange={(event) => onToggleActive(plan, event.target.checked)}
                  slotProps={{ input: { 'aria-label': t('plans.toggleAria', { name: plan.name }) } }}
                />
                {canManage ? (
                  <>
                    <Tooltip title={t('plans.editPlan')}>
                      <IconButton
                        size="small"
                        aria-label={t('plans.editAria', { name: plan.name })}
                        onClick={() => onEdit(plan)}
                        sx={{ minWidth: { xs: 44 }, minHeight: { xs: 44 } }}
                      >
                        <EditOutlinedIcon fontSize="small" />
                      </IconButton>
                    </Tooltip>
                    <Tooltip title={t('plans.deletePlan')}>
                      <IconButton
                        size="small"
                        aria-label={t('plans.deleteAria', { name: plan.name })}
                        onClick={() => onDelete(plan)}
                        sx={{ minWidth: { xs: 44 }, minHeight: { xs: 44 } }}
                      >
                        <DeleteOutlineIcon fontSize="small" />
                      </IconButton>
                    </Tooltip>
                  </>
                ) : null}
              </>
            }
          />
        );
      }}
    />
  );
};
