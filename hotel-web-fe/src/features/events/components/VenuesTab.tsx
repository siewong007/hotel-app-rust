import React, { useMemo } from 'react';
import {
  Box,
  Button,
  Chip,
  IconButton,
  MenuItem,
  Paper,
  Stack,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import DeleteOutlinedIcon from '@mui/icons-material/DeleteOutlined';
import EditOutlinedIcon from '@mui/icons-material/EditOutlined';
import MeetingRoomIcon from '@mui/icons-material/MeetingRoom';
import type { EventVenue } from '../../../api/events.service';
import {
  DataTable,
  EmptyState,
  MobileCardRow,
  StatusChip,
  type ColumnDef,
} from '../../../components';
import { useCurrency } from '../../../hooks/useCurrency';
import { useTranslation } from '../../../i18n';
import { toMoneyNumber } from '../../../utils/money';
import { VENUE_STATUSES, VENUE_STATUS_TONE, VENUE_TYPES } from '../constants';

interface VenuesTabProps {
  venues: EventVenue[];
  loading: boolean;
  canManage: boolean;
  search: string;
  typeFilter: string;
  statusFilter: string;
  onSearchChange: (val: string) => void;
  onTypeFilterChange: (val: string) => void;
  onStatusFilterChange: (val: string) => void;
  onCreate: () => void;
  onEdit: (venue: EventVenue) => void;
  onDelete: (venue: EventVenue) => void;
}

export const VenuesTab: React.FC<VenuesTabProps> = ({
  venues,
  loading,
  canManage,
  search,
  typeFilter,
  statusFilter,
  onSearchChange,
  onTypeFilterChange,
  onStatusFilterChange,
  onCreate,
  onEdit,
  onDelete,
}) => {
  const { t, tOr } = useTranslation('events');
  const { format: formatCurrency } = useCurrency();

  const columns = useMemo<ColumnDef<EventVenue>[]>(
    () => [
      {
        accessorKey: 'name',
        header: t('venues.cols.codeName'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2" sx={{ fontWeight: 700 }}>
              {row.original.name}
            </Typography>
            <Typography variant="caption" sx={{ fontFamily: 'monospace' }} color="text.secondary">
              {row.original.code}
            </Typography>
          </Box>
        ),
      },
      {
        accessorKey: 'venue_type',
        header: t('venues.cols.typeLocation'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2">
              {tOr(`venueTypes.${row.original.venue_type}`, row.original.venue_type)}
            </Typography>
            {(row.original.floor || row.original.location) && (
              <Typography variant="caption" color="text.secondary">
                {[row.original.floor, row.original.location].filter(Boolean).join(' · ')}
              </Typography>
            )}
          </Box>
        ),
      },
      {
        accessorKey: 'area_sqm',
        header: t('venues.cols.area'),
        cell: ({ row }) => (row.original.area_sqm ? `${row.original.area_sqm} m²` : '—'),
      },
      {
        id: 'rates',
        header: t('venues.cols.rates'),
        cell: ({ row }) => (
          <Typography variant="caption">
            {`${formatCurrency(toMoneyNumber(row.original.hourly_rate))} / ${formatCurrency(toMoneyNumber(row.original.half_day_rate))} / ${formatCurrency(toMoneyNumber(row.original.full_day_rate))}`}
          </Typography>
        ),
      },
      {
        id: 'capacities',
        header: t('venues.cols.capacities'),
        cell: ({ row }) => {
          const entries = Object.entries(row.original.capacities_json ?? {});
          if (entries.length === 0) return '—';
          return (
            <Stack direction="row" spacing={0.5} useFlexGap sx={{ flexWrap: 'wrap' }}>
              {entries.slice(0, 3).map(([style, cap]) => (
                <Chip
                  key={style}
                  size="small"
                  variant="outlined"
                  label={`${tOr(`setupStyles.${style}`, style)}: ${cap}`}
                />
              ))}
            </Stack>
          );
        },
      },
      {
        accessorKey: 'status',
        header: t('venues.cols.status'),
        cell: ({ row }) => (
          <StatusChip
            status={row.original.status}
            label={tOr(`venueStatuses.${row.original.status}`, row.original.status)}
            tone={VENUE_STATUS_TONE[row.original.status] ?? 'neutral'}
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
            } satisfies ColumnDef<EventVenue>,
          ]
        : []),
    ],
    [canManage, formatCurrency, onDelete, onEdit, t, tOr],
  );

  return (
    <Stack spacing={2}>
      <Paper sx={{ p: 2 }}>
        <Stack direction={{ xs: 'column', md: 'row' }} spacing={1.5} sx={{ alignItems: { md: 'center' } }}>
          <TextField
            size="small"
            placeholder={t('venues.searchPlaceholder')}
            value={search}
            onChange={(e) => onSearchChange(e.target.value)}
            sx={{ flex: 1 }}
          />
          <TextField
            select
            size="small"
            label={t('venues.fields.venueType')}
            value={typeFilter}
            onChange={(e) => onTypeFilterChange(e.target.value)}
            sx={{ minWidth: 165 }}
          >
            <MenuItem value="all">{t('venues.allTypes')}</MenuItem>
            {VENUE_TYPES.map((vt) => (
              <MenuItem key={vt} value={vt}>
                {tOr(`venueTypes.${vt}`, vt)}
              </MenuItem>
            ))}
          </TextField>
          <TextField
            select
            size="small"
            label={t('venues.fields.status')}
            value={statusFilter}
            onChange={(e) => onStatusFilterChange(e.target.value)}
            sx={{ minWidth: 145 }}
          >
            <MenuItem value="all">{t('venues.allStatuses')}</MenuItem>
            {VENUE_STATUSES.map((st) => (
              <MenuItem key={st} value={st}>
                {tOr(`venueStatuses.${st}`, st)}
              </MenuItem>
            ))}
          </TextField>
          {canManage && (
            <Button startIcon={<AddIcon />} variant="contained" onClick={onCreate}>
              {t('venues.add')}
            </Button>
          )}
        </Stack>
      </Paper>

      <DataTable
        data={venues}
        columns={columns}
        loading={loading}
        enablePagination
        pageSize={15}
        emptyMessage={<EmptyState icon={<MeetingRoomIcon />} title={t('venues.empty')} />}
        mobileCardFlush
        renderMobileCard={(item) => (
          <MobileCardRow
            title={`${item.code} · ${item.name}`}
            subtitle={tOr(`venueTypes.${item.venue_type}`, item.venue_type)}
            status={
              <StatusChip
                status={item.status}
                label={tOr(`venueStatuses.${item.status}`, item.status)}
                tone={VENUE_STATUS_TONE[item.status] ?? 'neutral'}
              />
            }
            meta={formatCurrency(toMoneyNumber(item.full_day_rate))}
            onClick={canManage ? () => onEdit(item) : undefined}
          />
        )}
      />
    </Stack>
  );
};
