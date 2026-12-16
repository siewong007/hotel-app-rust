import React, { useMemo } from 'react';
import {
  Box,
  Button,
  Checkbox,
  Chip,
  FormControlLabel,
  IconButton,
  MenuItem,
  Paper,
  Stack,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import CheckCircleOutlinedIcon from '@mui/icons-material/CheckCircleOutlined';
import DeleteOutlinedIcon from '@mui/icons-material/DeleteOutlined';
import EditOutlinedIcon from '@mui/icons-material/EditOutlined';
import ElectricMeterIcon from '@mui/icons-material/ElectricMeter';
import PaidOutlinedIcon from '@mui/icons-material/PaidOutlined';
import ReceiptLongIcon from '@mui/icons-material/ReceiptLong';
import SpeedIcon from '@mui/icons-material/Speed';
import TuneIcon from '@mui/icons-material/Tune';
import VerifiedOutlinedIcon from '@mui/icons-material/VerifiedOutlined';
import type {
  UtilityBill,
  UtilityMeter,
  UtilityMeterReading,
  UtilityTariff,
} from '../../../api/utilities.service';
import {
  DataTable,
  EmptyState,
  MobileCardRow,
  StatusChip,
  type ColumnDef,
} from '../../../components';
import { useCurrency } from '../../../hooks/useCurrency';
import { useTranslation } from '../../../i18n';
import { formatHotelDate, formatHotelDateTime } from '../../../utils/date';
import { toMoneyNumber } from '../../../utils/money';
import {
  BILL_STATUSES,
  BILL_STATUS_TONE,
  UTILITY_SCOPES,
  UTILITY_TYPES,
} from '../constants';

// ---------------------------------------------------------------------------
// Meters Tab
// ---------------------------------------------------------------------------

interface MetersTabProps {
  meters: UtilityMeter[];
  loading: boolean;
  canWrite: boolean;
  canManage: boolean;
  search: string;
  typeFilter: string;
  scopeFilter: string;
  onSearchChange: (val: string) => void;
  onTypeFilterChange: (val: string) => void;
  onScopeFilterChange: (val: string) => void;
  onCreate: () => void;
  onEdit: (meter: UtilityMeter) => void;
  onDelete: (meter: UtilityMeter) => void;
  onQuickRecordReading: (meter: UtilityMeter) => void;
}

export const MetersTab: React.FC<MetersTabProps> = ({
  meters,
  loading,
  canWrite,
  canManage,
  search,
  typeFilter,
  scopeFilter,
  onSearchChange,
  onTypeFilterChange,
  onScopeFilterChange,
  onCreate,
  onEdit,
  onDelete,
  onQuickRecordReading,
}) => {
  const { t, tOr } = useTranslation('utilities');

  const columns = useMemo<ColumnDef<UtilityMeter>[]>(
    () => [
      {
        accessorKey: 'meter_number',
        header: t('meters.cols.meterNumber'),
        cell: ({ row }) => (
          <Typography variant="body2" sx={{ fontFamily: 'monospace', fontWeight: 700 }}>
            {row.original.meter_number}
          </Typography>
        ),
      },
      {
        accessorKey: 'name',
        header: t('meters.cols.name'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {row.original.name}
            </Typography>
            {row.original.provider_name && (
              <Typography variant="caption" color="text.secondary">
                {row.original.provider_name}
              </Typography>
            )}
          </Box>
        ),
      },
      {
        accessorKey: 'utility_type',
        header: t('meters.cols.type'),
        cell: ({ row }) => (
          <Stack direction="row" spacing={0.75} sx={{ alignItems: 'center' }}>
            <Chip
              size="small"
              label={tOr(`types.${row.original.utility_type}`, row.original.utility_type)}
              variant="outlined"
            />
            <Typography variant="caption" color="text.secondary">
              {row.original.unit}
            </Typography>
          </Stack>
        ),
      },
      {
        id: 'scope',
        header: t('meters.cols.scopeLocation'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2">
              {tOr(`scopes.${row.original.scope}`, row.original.scope)}
              {row.original.room_number ? ` · ${row.original.room_number}` : ''}
            </Typography>
            {row.original.location && (
              <Typography variant="caption" color="text.secondary">
                {row.original.location}
              </Typography>
            )}
          </Box>
        ),
      },
      {
        id: 'tariff',
        header: t('meters.cols.tariff'),
        cell: ({ row }) =>
          row.original.tariff_code
            ? `${row.original.tariff_code} · ${row.original.tariff_name ?? ''}`
            : '—',
      },
      {
        id: 'latest',
        header: t('meters.cols.latestReading'),
        cell: ({ row }) =>
          row.original.latest_reading_value !== null ? (
            <Box>
              <Typography variant="body2" sx={{ fontWeight: 600 }}>
                {`${row.original.latest_reading_value} ${row.original.unit}`}
              </Typography>
              {row.original.latest_reading_at && (
                <Typography variant="caption" color="text.secondary">
                  {formatHotelDateTime(row.original.latest_reading_at)}
                </Typography>
              )}
            </Box>
          ) : (
            '—'
          ),
      },
      {
        accessorKey: 'is_active',
        header: t('meters.cols.status'),
        cell: ({ row }) => (
          <StatusChip
            status={row.original.is_active ? 'active' : 'inactive'}
            label={row.original.is_active ? t('meters.active') : t('meters.inactive')}
            tone={row.original.is_active ? 'success' : 'neutral'}
          />
        ),
      },
      ...(canWrite || canManage
        ? [
            {
              id: 'actions',
              header: t('common:field.actions'),
              cell: ({ row }) => (
                <Stack direction="row" spacing={0.5} sx={{ alignItems: 'center' }}>
                  {canWrite && (
                    <Button
                      size="small"
                      variant="outlined"
                      onClick={() => onQuickRecordReading(row.original)}
                    >
                      {t('meters.recordReading')}
                    </Button>
                  )}
                  {canWrite && (
                    <Tooltip title={t('common:actions.edit')}>
                      <IconButton
                        size="small"
                        aria-label={t('common:actions.edit')}
                        onClick={() => onEdit(row.original)}
                      >
                        <EditOutlinedIcon fontSize="small" />
                      </IconButton>
                    </Tooltip>
                  )}
                  {canManage && (
                    <Tooltip title={t('common:actions.delete')}>
                      <IconButton
                        size="small"
                        color="error"
                        aria-label={t('common:actions.delete')}
                        onClick={() => onDelete(row.original)}
                      >
                        <DeleteOutlinedIcon fontSize="small" />
                      </IconButton>
                    </Tooltip>
                  )}
                </Stack>
              ),
            } satisfies ColumnDef<UtilityMeter>,
          ]
        : []),
    ],
    [canManage, canWrite, onDelete, onEdit, onQuickRecordReading, t, tOr],
  );

  return (
    <Stack spacing={2}>
      <Paper sx={{ p: 2 }}>
        <Stack direction={{ xs: 'column', md: 'row' }} spacing={1.5} sx={{ alignItems: { md: 'center' } }}>
          <TextField
            size="small"
            placeholder={t('meters.searchPlaceholder')}
            value={search}
            onChange={(e) => onSearchChange(e.target.value)}
            sx={{ flex: 1 }}
          />
          <TextField
            select
            size="small"
            label={t('meters.fields.utilityType')}
            value={typeFilter}
            onChange={(e) => onTypeFilterChange(e.target.value)}
            sx={{ minWidth: 160 }}
          >
            <MenuItem value="all">{t('meters.allTypes')}</MenuItem>
            {UTILITY_TYPES.map((item) => (
              <MenuItem key={item} value={item}>
                {tOr(`types.${item}`, item)}
              </MenuItem>
            ))}
          </TextField>
          <TextField
            select
            size="small"
            label={t('meters.fields.scope')}
            value={scopeFilter}
            onChange={(e) => onScopeFilterChange(e.target.value)}
            sx={{ minWidth: 140 }}
          >
            <MenuItem value="all">{t('meters.allScopes')}</MenuItem>
            {UTILITY_SCOPES.map((item) => (
              <MenuItem key={item} value={item}>
                {tOr(`scopes.${item}`, item)}
              </MenuItem>
            ))}
          </TextField>
          {canWrite && (
            <Button startIcon={<AddIcon />} variant="contained" onClick={onCreate}>
              {t('meters.add')}
            </Button>
          )}
        </Stack>
      </Paper>

      <DataTable
        data={meters}
        columns={columns}
        loading={loading}
        enablePagination
        pageSize={15}
        emptyMessage={<EmptyState icon={<ElectricMeterIcon />} title={t('meters.empty')} />}
        mobileCardFlush
        renderMobileCard={(item) => (
          <MobileCardRow
            title={`${item.meter_number} · ${item.name}`}
            subtitle={`${tOr(`types.${item.utility_type}`, item.utility_type)} · ${tOr(`scopes.${item.scope}`, item.scope)}${item.room_number ? ` · ${item.room_number}` : ''}`}
            status={
              <StatusChip
                status={item.is_active ? 'active' : 'inactive'}
                label={item.is_active ? t('meters.active') : t('meters.inactive')}
                tone={item.is_active ? 'success' : 'neutral'}
              />
            }
            meta={
              item.latest_reading_value !== null
                ? `${item.latest_reading_value} ${item.unit}`
                : undefined
            }
            onClick={canWrite ? () => onQuickRecordReading(item) : undefined}
          />
        )}
      />
    </Stack>
  );
};

// ---------------------------------------------------------------------------
// Readings & Anomalies Tab
// ---------------------------------------------------------------------------

interface ReadingsTabProps {
  readings: UtilityMeterReading[];
  meters: UtilityMeter[];
  loading: boolean;
  canWrite: boolean;
  meterFilter: string;
  anomaliesOnly: boolean;
  unacknowledgedOnly: boolean;
  fromDate: string;
  toDate: string;
  onMeterFilterChange: (val: string) => void;
  onAnomaliesOnlyChange: (val: boolean) => void;
  onUnacknowledgedOnlyChange: (val: boolean) => void;
  onFromDateChange: (val: string) => void;
  onToDateChange: (val: string) => void;
  onRecordReading: () => void;
  onAcknowledge: (reading: UtilityMeterReading) => void;
}

export const ReadingsTab: React.FC<ReadingsTabProps> = ({
  readings,
  meters,
  loading,
  canWrite,
  meterFilter,
  anomaliesOnly,
  unacknowledgedOnly,
  fromDate,
  toDate,
  onMeterFilterChange,
  onAnomaliesOnlyChange,
  onUnacknowledgedOnlyChange,
  onFromDateChange,
  onToDateChange,
  onRecordReading,
  onAcknowledge,
}) => {
  const { t, tOr } = useTranslation('utilities');
  const { format: formatCurrency } = useCurrency();

  const columns = useMemo<ColumnDef<UtilityMeterReading>[]>(
    () => [
      {
        accessorKey: 'reading_at',
        header: t('readings.cols.recordedAt'),
        cell: ({ row }) => formatHotelDateTime(row.original.reading_at),
      },
      {
        id: 'meter',
        header: t('readings.cols.meter'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {row.original.meter_name}
            </Typography>
            <Typography variant="caption" sx={{ fontFamily: 'monospace' }} color="text.secondary">
              {row.original.meter_number}
              {row.original.room_number ? ` · ${row.original.room_number}` : ''}
            </Typography>
          </Box>
        ),
      },
      {
        accessorKey: 'reading_value',
        header: t('readings.cols.readingValue'),
        cell: ({ row }) => `${row.original.reading_value} ${row.original.unit}`,
      },
      {
        accessorKey: 'previous_reading',
        header: t('readings.cols.previousReading'),
        cell: ({ row }) =>
          row.original.previous_reading !== null
            ? `${row.original.previous_reading} ${row.original.unit}`
            : '—',
      },
      {
        accessorKey: 'consumption',
        header: t('readings.cols.consumption'),
        cell: ({ row }) =>
          row.original.consumption !== null ? (
            <Typography variant="body2" sx={{ fontWeight: 700 }}>
              {`${row.original.consumption} ${row.original.unit}`}
            </Typography>
          ) : (
            '—'
          ),
      },
      {
        accessorKey: 'estimated_cost',
        header: t('readings.cols.estimatedCost'),
        cell: ({ row }) =>
          row.original.estimated_cost !== null
            ? formatCurrency(toMoneyNumber(row.original.estimated_cost))
            : '—',
      },
      {
        id: 'anomaly',
        header: t('readings.cols.anomaly'),
        cell: ({ row }) => {
          if (!row.original.is_anomaly) {
            return (
              <StatusChip status="normal" label={t('anomalies.normal')} tone="success" />
            );
          }
          const reasonKey = row.original.anomaly_reason ?? 'spike_vs_avg';
          return (
            <Stack spacing={0.5} sx={{ alignItems: 'flex-start' }}>
              <Chip
                size="small"
                color="error"
                label={tOr(`anomalies.${reasonKey}`, reasonKey)}
              />
              <Typography variant="caption" color="text.secondary">
                {row.original.anomaly_acknowledged_at
                  ? t('anomalies.acknowledged')
                  : t('anomalies.unacknowledged')}
              </Typography>
            </Stack>
          );
        },
      },
      ...(canWrite
        ? [
            {
              id: 'actions',
              header: t('common:field.actions'),
              cell: ({ row }) =>
                row.original.is_anomaly && !row.original.anomaly_acknowledged_at ? (
                  <Button
                    size="small"
                    variant="outlined"
                    color="warning"
                    startIcon={<CheckCircleOutlinedIcon />}
                    onClick={() => onAcknowledge(row.original)}
                  >
                    {t('anomalies.acknowledge')}
                  </Button>
                ) : null,
            } satisfies ColumnDef<UtilityMeterReading>,
          ]
        : []),
    ],
    [canWrite, formatCurrency, onAcknowledge, t, tOr],
  );

  return (
    <Stack spacing={2}>
      <Paper sx={{ p: 2 }}>
        <Stack direction={{ xs: 'column', lg: 'row' }} spacing={1.5} sx={{ alignItems: { lg: 'center' } }}>
          <TextField
            select
            size="small"
            label={t('readings.meterFilter')}
            value={meterFilter}
            onChange={(e) => onMeterFilterChange(e.target.value)}
            sx={{ minWidth: 200 }}
          >
            <MenuItem value="all">{t('readings.allMeters')}</MenuItem>
            {meters.map((m) => (
              <MenuItem key={m.id} value={String(m.id)}>
                {`${m.meter_number} · ${m.name}`}
              </MenuItem>
            ))}
          </TextField>
          <TextField
            size="small"
            type="date"
            slotProps={{ inputLabel: { shrink: true } }}
            label={t('readings.from')}
            value={fromDate}
            onChange={(e) => onFromDateChange(e.target.value)}
          />
          <TextField
            size="small"
            type="date"
            slotProps={{ inputLabel: { shrink: true } }}
            label={t('readings.to')}
            value={toDate}
            onChange={(e) => onToDateChange(e.target.value)}
          />
          <FormControlLabel
            control={
              <Checkbox
                checked={anomaliesOnly}
                onChange={(e) => onAnomaliesOnlyChange(e.target.checked)}
              />
            }
            label={t('readings.anomaliesOnly')}
          />
          <FormControlLabel
            control={
              <Checkbox
                checked={unacknowledgedOnly}
                onChange={(e) => onUnacknowledgedOnlyChange(e.target.checked)}
              />
            }
            label={t('readings.unacknowledgedOnly')}
          />
          {canWrite && (
            <Button startIcon={<AddIcon />} variant="contained" onClick={onRecordReading}>
              {t('readings.recordTitle')}
            </Button>
          )}
        </Stack>
      </Paper>

      <DataTable
        data={readings}
        columns={columns}
        loading={loading}
        enablePagination
        pageSize={15}
        emptyMessage={<EmptyState icon={<SpeedIcon />} title={t('readings.empty')} />}
        mobileCardFlush
        renderMobileCard={(item) => (
          <MobileCardRow
            title={`${item.meter_number} · ${item.reading_value} ${item.unit}`}
            subtitle={formatHotelDateTime(item.reading_at)}
            status={
              item.is_anomaly ? (
                <StatusChip
                  status={item.anomaly_reason ?? 'anomaly'}
                  label={tOr(`anomalies.${item.anomaly_reason ?? 'spike_vs_avg'}`, item.anomaly_reason ?? '')}
                  tone={item.anomaly_acknowledged_at ? 'warning' : 'error'}
                />
              ) : (
                <StatusChip status="normal" label={t('anomalies.normal')} tone="success" />
              )
            }
            meta={
              item.consumption !== null
                ? `${t('readings.cols.consumption')}: ${item.consumption} ${item.unit}`
                : undefined
            }
            onClick={
              canWrite && item.is_anomaly && !item.anomaly_acknowledged_at
                ? () => onAcknowledge(item)
                : undefined
            }
          />
        )}
      />
    </Stack>
  );
};

// ---------------------------------------------------------------------------
// Bills Tab
// ---------------------------------------------------------------------------

interface BillsTabProps {
  bills: UtilityBill[];
  loading: boolean;
  canWrite: boolean;
  canManage: boolean;
  search: string;
  statusFilter: string;
  onSearchChange: (val: string) => void;
  onStatusFilterChange: (val: string) => void;
  onCreate: () => void;
  onEdit: (bill: UtilityBill) => void;
  onDelete: (bill: UtilityBill) => void;
  onApprove: (bill: UtilityBill) => void;
  onPay: (bill: UtilityBill) => void;
}

export const BillsTab: React.FC<BillsTabProps> = ({
  bills,
  loading,
  canWrite,
  canManage,
  search,
  statusFilter,
  onSearchChange,
  onStatusFilterChange,
  onCreate,
  onEdit,
  onDelete,
  onApprove,
  onPay,
}) => {
  const { t, tOr } = useTranslation('utilities');
  const { format: formatCurrency } = useCurrency();

  const columns = useMemo<ColumnDef<UtilityBill>[]>(
    () => [
      {
        accessorKey: 'bill_code',
        header: t('bills.cols.billCode'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2" sx={{ fontFamily: 'monospace', fontWeight: 700 }}>
              {row.original.bill_code}
            </Typography>
            {row.original.invoice_number && (
              <Typography variant="caption" color="text.secondary">
                {row.original.invoice_number}
              </Typography>
            )}
          </Box>
        ),
      },
      {
        accessorKey: 'provider_name',
        header: t('bills.cols.provider'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {row.original.provider_name}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {tOr(`types.${row.original.utility_type}`, row.original.utility_type)}
              {row.original.meter_ids.length > 0
                ? ` · ${t('bills.linkedMetersCount', { count: row.original.meter_ids.length })}`
                : ''}
            </Typography>
          </Box>
        ),
      },
      {
        id: 'period',
        header: t('bills.cols.period'),
        cell: ({ row }) =>
          `${formatHotelDate(row.original.period_start)} → ${formatHotelDate(row.original.period_end)}`,
      },
      {
        accessorKey: 'total_amount',
        header: t('bills.cols.amounts'),
        cell: ({ row }) => (
          <Typography variant="body2" sx={{ fontWeight: 700 }}>
            {formatCurrency(toMoneyNumber(row.original.total_amount))}
          </Typography>
        ),
      },
      {
        accessorKey: 'due_date',
        header: t('bills.cols.dueDate'),
        cell: ({ row }) => formatHotelDate(row.original.due_date),
      },
      {
        accessorKey: 'status',
        header: t('bills.cols.status'),
        cell: ({ row }) => (
          <StatusChip
            status={row.original.status}
            label={tOr(`billStatuses.${row.original.status}`, row.original.status)}
            tone={BILL_STATUS_TONE[row.original.status] ?? 'neutral'}
          />
        ),
      },
      ...(canWrite || canManage
        ? [
            {
              id: 'actions',
              header: t('common:field.actions'),
              cell: ({ row }) => {
                const status = row.original.status;
                return (
                  <Stack direction="row" spacing={0.5} sx={{ alignItems: 'center' }}>
                    {canManage && (status === 'pending' || status === 'overdue') && (
                      <Tooltip title={t('bills.approve')}>
                        <IconButton
                          size="small"
                          color="info"
                          aria-label={t('bills.approve')}
                          onClick={() => onApprove(row.original)}
                        >
                          <VerifiedOutlinedIcon fontSize="small" />
                        </IconButton>
                      </Tooltip>
                    )}
                    {canManage && status !== 'paid' && status !== 'cancelled' && (
                      <Tooltip title={t('bills.pay')}>
                        <IconButton
                          size="small"
                          color="success"
                          aria-label={t('bills.pay')}
                          onClick={() => onPay(row.original)}
                        >
                          <PaidOutlinedIcon fontSize="small" />
                        </IconButton>
                      </Tooltip>
                    )}
                    {canWrite && status !== 'paid' && status !== 'cancelled' && (
                      <Tooltip title={t('common:actions.edit')}>
                        <IconButton
                          size="small"
                          aria-label={t('common:actions.edit')}
                          onClick={() => onEdit(row.original)}
                        >
                          <EditOutlinedIcon fontSize="small" />
                        </IconButton>
                      </Tooltip>
                    )}
                    {canManage && status !== 'paid' && (
                      <Tooltip title={t('common:actions.delete')}>
                        <IconButton
                          size="small"
                          color="error"
                          aria-label={t('common:actions.delete')}
                          onClick={() => onDelete(row.original)}
                        >
                          <DeleteOutlinedIcon fontSize="small" />
                        </IconButton>
                      </Tooltip>
                    )}
                  </Stack>
                );
              },
            } satisfies ColumnDef<UtilityBill>,
          ]
        : []),
    ],
    [canManage, canWrite, formatCurrency, onApprove, onDelete, onEdit, onPay, t, tOr],
  );

  return (
    <Stack spacing={2}>
      <Paper sx={{ p: 2 }}>
        <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5} sx={{ alignItems: { sm: 'center' } }}>
          <TextField
            size="small"
            placeholder={t('bills.searchPlaceholder')}
            value={search}
            onChange={(e) => onSearchChange(e.target.value)}
            sx={{ flex: 1 }}
          />
          <TextField
            select
            size="small"
            label={t('bills.fields.status')}
            value={statusFilter}
            onChange={(e) => onStatusFilterChange(e.target.value)}
            sx={{ minWidth: 160 }}
          >
            <MenuItem value="all">{t('bills.allStatuses')}</MenuItem>
            {BILL_STATUSES.map((st) => (
              <MenuItem key={st} value={st}>
                {tOr(`billStatuses.${st}`, st)}
              </MenuItem>
            ))}
          </TextField>
          {canWrite && (
            <Button startIcon={<AddIcon />} variant="contained" onClick={onCreate}>
              {t('bills.add')}
            </Button>
          )}
        </Stack>
      </Paper>

      <DataTable
        data={bills}
        columns={columns}
        loading={loading}
        enablePagination
        pageSize={15}
        emptyMessage={<EmptyState icon={<ReceiptLongIcon />} title={t('bills.empty')} />}
        mobileCardFlush
        renderMobileCard={(item) => (
          <MobileCardRow
            title={`${item.bill_code} · ${item.provider_name}`}
            subtitle={`${formatHotelDate(item.period_start)} → ${formatHotelDate(item.period_end)}`}
            status={
              <StatusChip
                status={item.status}
                label={tOr(`billStatuses.${item.status}`, item.status)}
                tone={BILL_STATUS_TONE[item.status] ?? 'neutral'}
              />
            }
            meta={formatCurrency(toMoneyNumber(item.total_amount))}
            onClick={canWrite && item.status !== 'paid' ? () => onEdit(item) : undefined}
          />
        )}
      />
    </Stack>
  );
};

// ---------------------------------------------------------------------------
// Tariffs Tab
// ---------------------------------------------------------------------------

interface TariffsTabProps {
  tariffs: UtilityTariff[];
  loading: boolean;
  canManage: boolean;
  onCreate: () => void;
  onEdit: (tariff: UtilityTariff) => void;
  onDelete: (tariff: UtilityTariff) => void;
}

export const TariffsTab: React.FC<TariffsTabProps> = ({
  tariffs,
  loading,
  canManage,
  onCreate,
  onEdit,
  onDelete,
}) => {
  const { t, tOr } = useTranslation('utilities');
  const { format: formatCurrency } = useCurrency();

  const columns = useMemo<ColumnDef<UtilityTariff>[]>(
    () => [
      {
        accessorKey: 'code',
        header: t('tariffs.cols.code'),
        cell: ({ row }) => (
          <Typography variant="body2" sx={{ fontFamily: 'monospace', fontWeight: 700 }}>
            {row.original.code}
          </Typography>
        ),
      },
      {
        accessorKey: 'name',
        header: t('tariffs.cols.name'),
      },
      {
        accessorKey: 'utility_type',
        header: t('tariffs.cols.utilityType'),
        cell: ({ row }) =>
          `${tOr(`types.${row.original.utility_type}`, row.original.utility_type)} (${row.original.unit})`,
      },
      {
        accessorKey: 'rate_per_unit',
        header: t('tariffs.cols.rate'),
        cell: ({ row }) =>
          `${formatCurrency(toMoneyNumber(row.original.rate_per_unit))} / ${row.original.unit}`,
      },
      {
        id: 'tiers',
        header: t('tariffs.cols.tiers'),
        cell: ({ row }) => {
          const count = Array.isArray(row.original.tier_config_json)
            ? row.original.tier_config_json.length
            : 0;
          return count > 0
            ? t('tariffs.slabCount', { count })
            : t('tariffs.flatRate');
        },
      },
      {
        id: 'window',
        header: t('tariffs.cols.effectiveWindow'),
        cell: ({ row }) =>
          `${formatHotelDate(row.original.effective_from)} → ${row.original.effective_to ? formatHotelDate(row.original.effective_to) : '∞'}`,
      },
      {
        accessorKey: 'is_active',
        header: t('tariffs.cols.status'),
        cell: ({ row }) => (
          <StatusChip
            status={row.original.is_active ? 'active' : 'inactive'}
            label={row.original.is_active ? t('meters.active') : t('meters.inactive')}
            tone={row.original.is_active ? 'success' : 'neutral'}
          />
        ),
      },
      ...(canManage
        ? [
            {
              id: 'actions',
              header: t('common:field.actions'),
              cell: ({ row }) => (
                <Stack direction="row" spacing={0.5}>
                  <Tooltip title={t('common:actions.edit')}>
                    <IconButton
                      size="small"
                      aria-label={t('common:actions.edit')}
                      onClick={() => onEdit(row.original)}
                    >
                      <EditOutlinedIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                  <Tooltip title={t('common:actions.delete')}>
                    <IconButton
                      size="small"
                      color="error"
                      aria-label={t('common:actions.delete')}
                      onClick={() => onDelete(row.original)}
                    >
                      <DeleteOutlinedIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                </Stack>
              ),
            } satisfies ColumnDef<UtilityTariff>,
          ]
        : []),
    ],
    [canManage, formatCurrency, onDelete, onEdit, t, tOr],
  );

  return (
    <Stack spacing={2}>
      {canManage && (
        <Stack direction="row" sx={{ justifyContent: 'flex-end' }}>
          <Button startIcon={<AddIcon />} variant="contained" onClick={onCreate}>
            {t('tariffs.add')}
          </Button>
        </Stack>
      )}

      <DataTable
        data={tariffs}
        columns={columns}
        loading={loading}
        enablePagination
        pageSize={15}
        emptyMessage={<EmptyState icon={<TuneIcon />} title={t('tariffs.empty')} />}
        mobileCardFlush
        renderMobileCard={(item) => (
          <MobileCardRow
            title={`${item.code} · ${item.name}`}
            subtitle={`${tOr(`types.${item.utility_type}`, item.utility_type)} · ${formatCurrency(toMoneyNumber(item.rate_per_unit))}/${item.unit}`}
            status={
              <StatusChip
                status={item.is_active ? 'active' : 'inactive'}
                label={item.is_active ? t('meters.active') : t('meters.inactive')}
                tone={item.is_active ? 'success' : 'neutral'}
              />
            }
            onClick={canManage ? () => onEdit(item) : undefined}
          />
        )}
      />
    </Stack>
  );
};
