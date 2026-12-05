import { useMemo } from 'react';
import { Box, Chip, IconButton, Switch, Tooltip } from '@mui/material';
import DeleteIcon from '@mui/icons-material/Delete';
import EditIcon from '@mui/icons-material/Edit';

import { DataTable, type ColumnDef } from '../../../components/data-table/DataTable';
import { useTranslation } from '../../../i18n/useTranslation';
import { formatStatusLabel } from '../../../utils/formatters';
import { toNumber } from '../../../utils/currency';
import type { ChannelCommissionRule } from '../types';

interface Props {
  rules: ChannelCommissionRule[];
  canWrite: boolean;
  canManage: boolean;
  onEdit: (rule: ChannelCommissionRule) => void;
  onToggleActive: (rule: ChannelCommissionRule, active: boolean) => void;
  onDelete: (rule: ChannelCommissionRule) => void;
}

export const CommissionRulesTable = ({
  rules,
  canWrite,
  canManage,
  onEdit,
  onToggleActive,
  onDelete,
}: Props) => {
  const { t, tOr } = useTranslation('channels');

  const columns = useMemo<ColumnDef<ChannelCommissionRule>[]>(
    () => [
      {
        id: 'type',
        header: t('commission.columns.type'),
        accessorFn: (row) =>
          tOr(`commissionTypes.${row.commission_type}`, formatStatusLabel(row.commission_type)),
      },
      {
        id: 'value',
        header: t('commission.columns.value'),
        accessorFn: (row) =>
          row.commission_type === 'percentage'
            ? `${toNumber(row.value)}%`
            : String(toNumber(row.value)),
      },
      {
        id: 'scope',
        header: t('commission.columns.scope'),
        accessorFn: (row) => tOr(`commissionScopes.${row.scope}`, formatStatusLabel(row.scope)),
      },
      {
        id: 'window',
        header: t('commission.columns.window'),
        accessorFn: (row) => `${row.effective_from} → ${row.effective_to ?? t('rules.openEnded')}`,
      },
      {
        accessorKey: 'priority',
        header: t('commission.columns.priority'),
      },
      {
        id: 'status',
        header: t('commission.columns.status'),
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
        header: t('commission.columns.actions'),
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
                  <Switch
                    size="small"
                    checked={rule.is_active}
                    onChange={(event) => onToggleActive(rule, event.target.checked)}
                  />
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
    [canWrite, canManage, onEdit, onToggleActive, onDelete, t],
  );

  return (
    <DataTable
      data={rules}
      columns={columns}
      getRowId={(row) => String(row.id)}
      tableProps={{ size: 'small' }}
      containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
      getRowProps={() => ({ hover: true })}
    />
  );
};
