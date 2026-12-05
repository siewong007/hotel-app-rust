import { useMemo } from 'react';
import { Box, Chip, IconButton, Stack, Switch, Tooltip } from '@mui/material';
import DeleteIcon from '@mui/icons-material/Delete';
import EditIcon from '@mui/icons-material/Edit';

import { DataTable, type ColumnDef } from '../../../components/data-table/DataTable';
import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { useTranslation } from '../../../i18n/useTranslation';
import { formatStatusLabel } from '../../../utils/formatters';
import { useRatePlans, useRateRoomTypes } from '../../rates/hooks/useRatePlans';
import { PERCENT_RULE_TYPES } from '../constants';
import { toNumber } from '../../../utils/currency';
import type { ChannelPricingRule } from '../types';

interface Props {
  rules: ChannelPricingRule[];
  canWrite: boolean;
  canManage: boolean;
  onEdit: (rule: ChannelPricingRule) => void;
  onToggleActive: (rule: ChannelPricingRule, active: boolean) => void;
  onDelete: (rule: ChannelPricingRule) => void;
}

export const PricingRulesTable = ({
  rules,
  canWrite,
  canManage,
  onEdit,
  onToggleActive,
  onDelete,
}: Props) => {
  const { t, tOr } = useTranslation('channels');
  const roomTypes = useRateRoomTypes();
  const plans = useRatePlans();

  const roomTypeName = (id: number | null) =>
    id === null
      ? t('rules.scopeAllRooms')
      : (roomTypes.data?.find((rt) => rt.id === id)?.name ?? `#${id}`);
  const planName = (id: number | null) =>
    id === null
      ? t('rules.scopeAnyPlan')
      : (plans.data?.find((plan) => plan.id === id)?.name ?? `#${id}`);

  const valueLabel = (rule: ChannelPricingRule) => {
    const value = toNumber(rule.value);
    return PERCENT_RULE_TYPES.has(rule.rule_type) ? `${value}%` : String(value);
  };

  const columns = useMemo<ColumnDef<ChannelPricingRule>[]>(
    () => [
      {
        id: 'type',
        header: t('rules.columns.type'),
        accessorFn: (row) => tOr(`ruleTypes.${row.rule_type}`, formatStatusLabel(row.rule_type)),
      },
      {
        id: 'value',
        header: t('rules.columns.value'),
        accessorFn: (row) => valueLabel(row),
      },
      {
        id: 'roomType',
        header: t('rules.columns.roomType'),
        accessorFn: (row) => roomTypeName(row.room_type_id),
      },
      {
        id: 'ratePlan',
        header: t('rules.columns.ratePlan'),
        accessorFn: (row) => planName(row.rate_plan_id),
      },
      {
        id: 'window',
        header: t('rules.columns.window'),
        accessorFn: (row) => `${row.effective_from} → ${row.effective_to ?? t('rules.openEnded')}`,
      },
      {
        id: 'bounds',
        header: t('rules.columns.bounds'),
        accessorFn: (row) =>
          row.min_price !== null || row.max_price !== null
            ? `${row.min_price ?? '—'} / ${row.max_price ?? '—'}`
            : '—',
      },
      {
        accessorKey: 'priority',
        header: t('rules.columns.priority'),
      },
      {
        id: 'status',
        header: t('rules.columns.status'),
        accessorFn: (row) => (row.is_active ? 1 : 0),
        cell: ({ row }) => (
          <Chip
            size="small"
            label={row.original.is_active ? t('status.active') : t('status.inactive')}
            color={row.original.is_active ? 'success' : 'default'}
            variant={row.original.is_active ? 'filled' : 'outlined'}
          />
        ),
      },
      {
        id: 'actions',
        header: t('rules.columns.actions'),
        enableSorting: false,
        meta: { align: 'right', stopRowClick: true },
        cell: ({ row }) => {
          const rule = row.original;
          return (
            <>
              {canWrite && (
                <>
                  <Tooltip title={t('list.edit')}>
                    <IconButton size="small" onClick={() => onEdit(rule)}>
                      <EditIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                  <Tooltip title={rule.is_active ? t('rules.disable') : t('rules.enable')}>
                    <Switch
                      size="small"
                      checked={rule.is_active}
                      onChange={(event) => onToggleActive(rule, event.target.checked)}
                    />
                  </Tooltip>
                </>
              )}
              {canManage && (
                <Tooltip title={t('common:actions.delete')}>
                  <IconButton size="small" onClick={() => onDelete(rule)}>
                    <DeleteIcon fontSize="small" />
                  </IconButton>
                </Tooltip>
              )}
            </>
          );
        },
      },
    ],
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [canWrite, canManage, onEdit, onToggleActive, onDelete, plans.data, roomTypes.data, t],
  );

  return (
    <DataTable
      data={rules}
      columns={columns}
      getRowId={(row) => String(row.id)}
      tableProps={{ size: 'small' }}
      containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
      getRowProps={() => ({ hover: true })}
      mobileCardFlush
      renderMobileCard={(rule) => {
        const bounds =
          rule.min_price !== null || rule.max_price !== null
            ? ` · ${t('rules.columns.bounds')}: ${rule.min_price ?? '—'}/${rule.max_price ?? '—'}`
            : '';
        return (
          <MobileCardRow
            title={`${tOr(`ruleTypes.${rule.rule_type}`, formatStatusLabel(rule.rule_type))} · ${valueLabel(rule)}`}
            subtitle={`${roomTypeName(rule.room_type_id)} · ${planName(rule.rate_plan_id)}`}
            wrapSubtitle
            meta={`${rule.effective_from} → ${rule.effective_to ?? t('rules.openEnded')}${bounds} · ${t('rules.columns.priority')}: ${rule.priority}`}
            wrapMeta
            onClick={canWrite ? () => onEdit(rule) : undefined}
            status={
              <Chip
                size="small"
                label={rule.is_active ? t('status.active') : t('status.inactive')}
                color={rule.is_active ? 'success' : 'default'}
                variant={rule.is_active ? 'filled' : 'outlined'}
              />
            }
            footer={
              canWrite || canManage ? (
                <Stack direction="row" spacing={0.5} sx={{ alignItems: 'center', width: '100%' }}>
                  {canWrite && (
                    <>
                      <Switch
                        size="small"
                        checked={rule.is_active}
                        onChange={(event) => onToggleActive(rule, event.target.checked)}
                        slotProps={{ input: { 'aria-label': rule.is_active ? t('rules.disable') : t('rules.enable') } }}
                      />
                      <IconButton
                        size="small"
                        aria-label={t('list.edit')}
                        onClick={() => onEdit(rule)}
                        sx={{ minWidth: 44, minHeight: 44 }}
                      >
                        <EditIcon fontSize="small" />
                      </IconButton>
                    </>
                  )}
                  {canManage && (
                    <IconButton
                      size="small"
                      aria-label={t('common:actions.delete')}
                      onClick={() => onDelete(rule)}
                      sx={{ minWidth: 44, minHeight: 44 }}
                    >
                      <DeleteIcon fontSize="small" />
                    </IconButton>
                  )}
                </Stack>
              ) : undefined
            }
          />
        );
      }}
    />
  );
};
