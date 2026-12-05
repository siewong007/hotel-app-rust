import {
  Box,
  Chip,
  IconButton,
  Paper,
  Stack,
  Switch,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  Tooltip,
} from '@mui/material';
import DeleteIcon from '@mui/icons-material/Delete';
import EditIcon from '@mui/icons-material/Edit';

import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { TableScroll } from '../../../components/data-table/TableScroll';
import { useIsPhone } from '../../../hooks/useIsPhone';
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
  const isPhone = useIsPhone();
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

  if (isPhone) {
    return (
      <Paper variant="outlined" sx={{ overflow: 'hidden' }}>
        {rules.map((rule) => {
          const bounds =
            rule.min_price !== null || rule.max_price !== null
              ? ` · ${t('rules.columns.bounds')}: ${rule.min_price ?? '—'}/${rule.max_price ?? '—'}`
              : '';
          return (
            <Box
              key={rule.id}
              sx={{ borderBottom: '1px solid', borderColor: 'divider', '&:last-child': { borderBottom: 0 } }}
            >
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
            </Box>
          );
        })}
      </Paper>
    );
  }

  return (
    <TableScroll stickyFirstColumn>
      <Table size="small">
        <TableHead>
          <TableRow>
            <TableCell>{t('rules.columns.type')}</TableCell>
            <TableCell>{t('rules.columns.value')}</TableCell>
            <TableCell>{t('rules.columns.roomType')}</TableCell>
            <TableCell>{t('rules.columns.ratePlan')}</TableCell>
            <TableCell>{t('rules.columns.window')}</TableCell>
            <TableCell>{t('rules.columns.bounds')}</TableCell>
            <TableCell>{t('rules.columns.priority')}</TableCell>
            <TableCell>{t('rules.columns.status')}</TableCell>
            <TableCell align="right">{t('rules.columns.actions')}</TableCell>
          </TableRow>
        </TableHead>
        <TableBody>
          {rules.map((rule) => (
            <TableRow key={rule.id} hover>
              <TableCell>
                {tOr(`ruleTypes.${rule.rule_type}`, formatStatusLabel(rule.rule_type))}
              </TableCell>
              <TableCell>{valueLabel(rule)}</TableCell>
              <TableCell>{roomTypeName(rule.room_type_id)}</TableCell>
              <TableCell>{planName(rule.rate_plan_id)}</TableCell>
              <TableCell>
                {rule.effective_from} → {rule.effective_to ?? t('rules.openEnded')}
              </TableCell>
              <TableCell>
                {rule.min_price !== null || rule.max_price !== null
                  ? `${rule.min_price ?? '—'} / ${rule.max_price ?? '—'}`
                  : '—'}
              </TableCell>
              <TableCell>{rule.priority}</TableCell>
              <TableCell>
                <Chip
                  size="small"
                  label={rule.is_active ? t('status.active') : t('status.inactive')}
                  color={rule.is_active ? 'success' : 'default'}
                  variant={rule.is_active ? 'filled' : 'outlined'}
                />
              </TableCell>
              <TableCell align="right">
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
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </TableScroll>
  );
};
