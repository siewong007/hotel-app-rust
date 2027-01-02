import React, { useMemo, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Alert,
  Box,
  Button,
  Chip,
  FormControl,
  IconButton,
  InputLabel,
  MenuItem,
  Paper,
  Select,
  Stack,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  Add as AddIcon,
  Block as BlockIcon,
  DeleteOutlined as DeleteIcon,
  LockOpen as ReleaseIcon,
} from '@mui/icons-material';
import { RoomsService } from '../../../../../api';
import type { RoomBlockStatus, RoomBlockType, RoomBlockWithDetails } from '../../../../../types/room.types';
import { DataTable, type ColumnDef } from '../../../../../components';
import { formatHotelDate } from '../../../../../utils/date';
import { formatStatusLabel } from '../../../../../utils/formatters';
import { emitApiNotification } from '../../../../../utils/apiNotifications';
import { errorMessage } from '../../../../../utils/errorMessage';
import { useTranslation } from '../../../../../i18n/useTranslation';

interface RoomBlocksPanelProps {
  canManage: boolean;
  onOpenCreateBlock: (roomId?: number | null) => void;
  onBlocksChanged?: () => void | Promise<void>;
}

const BLOCK_TYPE_LABEL_KEYS: Record<RoomBlockType, string> = {
  out_of_order: 'blocks.types.out_of_order',
  out_of_service: 'blocks.types.out_of_service',
  renovation: 'blocks.types.renovation',
  management_hold: 'blocks.types.management_hold',
};

const RoomBlocksPanel: React.FC<RoomBlocksPanelProps> = ({
  canManage,
  onOpenCreateBlock,
  onBlocksChanged,
}) => {
  const { t } = useTranslation('rooms');
  const queryClient = useQueryClient();

  const [statusFilter, setStatusFilter] = useState<'all' | RoomBlockStatus>('active');
  const [typeFilter, setTypeFilter] = useState<'all' | RoomBlockType>('all');

  const queryParams = useMemo(
    () => ({
      ...(statusFilter !== 'all' ? { status: statusFilter } : {}),
      ...(typeFilter !== 'all' ? { block_type: typeFilter } : {}),
    }),
    [statusFilter, typeFilter],
  );

  const blocksQuery = useQuery({
    queryKey: ['room-blocks', queryParams],
    queryFn: () =>
      typeof RoomsService?.listRoomBlocks === 'function'
        ? RoomsService.listRoomBlocks(queryParams)
        : Promise.resolve([] as RoomBlockWithDetails[]),
  });

  const invalidate = async () => {
    await queryClient.invalidateQueries({ queryKey: ['room-blocks'] });
    if (onBlocksChanged) {
      await onBlocksChanged();
    }
  };

  const releaseMutation = useMutation({
    mutationFn: (blockId: number) => RoomsService.releaseRoomBlock(blockId),
    onSuccess: async () => {
      emitApiNotification({ severity: 'success', message: t('blocks.released') });
      await invalidate();
    },
    onError: (err) => {
      emitApiNotification({
        severity: 'error',
        message: errorMessage(err, t('blocks.releaseFailed')),
      });
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (blockId: number) => RoomsService.deleteRoomBlock(blockId),
    onSuccess: async () => {
      emitApiNotification({ severity: 'success', message: t('blocks.deleted') });
      await invalidate();
    },
    onError: (err) => {
      emitApiNotification({
        severity: 'error',
        message: errorMessage(err, t('blocks.deleteFailed')),
      });
    },
  });

  const rows = blocksQuery.data ?? [];

  const columns = useMemo<ColumnDef<RoomBlockWithDetails>[]>(() => [
    {
      id: 'room',
      header: t('blocks.colRoom'),
      accessorFn: (row) => row.room_number,
      meta: { sortKind: 'alphanumeric' },
      cell: ({ row }) => (
        <Box>
          <Typography variant="body2" sx={{ fontWeight: 700 }}>
            {row.original.room_number}
          </Typography>
          <Typography variant="caption" color="text.secondary">
            {row.original.room_type}
          </Typography>
        </Box>
      ),
    },
    {
      id: 'block_type',
      header: t('blocks.colType'),
      accessorKey: 'block_type',
      cell: ({ row }) => {
        const typeKey = BLOCK_TYPE_LABEL_KEYS[row.original.block_type as RoomBlockType];
        return (
          <Chip
            size="small"
            color={row.original.block_type === 'out_of_order' ? 'error' : 'warning'}
            variant="outlined"
            label={typeKey ? t(typeKey) : formatStatusLabel(row.original.block_type)}
          />
        );
      },
    },
    {
      id: 'dates',
      header: t('blocks.colDates'),
      accessorFn: (row) => row.start_date,
      meta: { sortKind: 'date' },
      cell: ({ row }) => (
        <Typography variant="body2">
          {formatHotelDate(row.original.start_date)} – {formatHotelDate(row.original.end_date)}
        </Typography>
      ),
    },
    {
      id: 'reason',
      header: t('blocks.colReason'),
      accessorKey: 'reason',
      cell: ({ row }) => (
        <Typography variant="body2" sx={{ maxWidth: 280, whiteSpace: 'normal' }}>
          {row.original.reason}
        </Typography>
      ),
    },
    {
      id: 'status',
      header: t('blocks.colStatus'),
      accessorKey: 'status',
      meta: { sortKind: 'status' },
      cell: ({ row }) => (
        <Chip
          size="small"
          color={row.original.status === 'active' ? 'warning' : 'success'}
          label={row.original.status === 'active' ? t('blocks.statusActive') : t('blocks.statusReleased')}
        />
      ),
    },
    {
      id: 'actor',
      header: t('blocks.colActor'),
      accessorFn: (row) => row.created_by_name || '',
      cell: ({ row }) => (
        <Typography variant="caption" color="text.secondary">
          {row.original.status === 'released' && row.original.released_by_name
            ? t('blocks.releasedBy', { name: row.original.released_by_name })
            : row.original.created_by_name || '—'}
        </Typography>
      ),
    },
    {
      id: 'actions',
      header: t('blocks.colActions'),
      enableSorting: false,
      cell: ({ row }) => {
        const block = row.original;
        const busy = releaseMutation.isPending || deleteMutation.isPending;
        return (
          <Stack direction="row" spacing={0.5}>
            {canManage && block.status === 'active' && (
              <Tooltip title={t('blocks.releaseAction')} arrow>
                <span>
                  <Button
                    size="small"
                    variant="outlined"
                    color="success"
                    startIcon={<ReleaseIcon fontSize="small" />}
                    disabled={busy}
                    onClick={() => releaseMutation.mutate(block.id)}
                  >
                    {t('blocks.releaseButton')}
                  </Button>
                </span>
              </Tooltip>
            )}
            {canManage && (
              <Tooltip title={t('blocks.deleteAction')} arrow>
                <span>
                  <IconButton
                    size="small"
                    color="error"
                    aria-label={t('blocks.deleteAction')}
                    disabled={busy}
                    onClick={() => deleteMutation.mutate(block.id)}
                  >
                    <DeleteIcon fontSize="small" />
                  </IconButton>
                </span>
              </Tooltip>
            )}
          </Stack>
        );
      },
    },
  ], [canManage, deleteMutation, releaseMutation, t]);

  return (
    <Paper
      elevation={0}
      sx={{
        mt: 2.5,
        p: { xs: 1.5, md: 2.5 },
        border: '1px solid var(--hotel-border)',
        borderRadius: 3,
        bgcolor: 'background.paper',
      }}
      data-testid="room-blocks-panel"
    >
      <Stack
        direction={{ xs: 'column', sm: 'row' }}
        spacing={1.5}
        sx={{ justifyContent: 'space-between', alignItems: { xs: 'stretch', sm: 'center' }, mb: 2 }}
      >
        <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
          <BlockIcon color="warning" />
          <Box>
            <Typography variant="h6" sx={{ fontWeight: 800, lineHeight: 1.2 }}>
              {t('blocks.panelTitle')}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {t('blocks.panelSubtitle')}
            </Typography>
          </Box>
        </Stack>

        <Stack direction="row" spacing={1} useFlexGap sx={{ flexWrap: 'wrap', alignItems: 'center' }}>
          <FormControl size="small" sx={{ minWidth: 130 }}>
            <InputLabel id="blocks-status-filter-label">{t('blocks.filterStatus')}</InputLabel>
            <Select
              labelId="blocks-status-filter-label"
              value={statusFilter}
              label={t('blocks.filterStatus')}
              onChange={(e) => setStatusFilter(e.target.value as 'all' | RoomBlockStatus)}
            >
              <MenuItem value="active">{t('blocks.statusActive')}</MenuItem>
              <MenuItem value="released">{t('blocks.statusReleased')}</MenuItem>
              <MenuItem value="all">{t('blocks.filterAll')}</MenuItem>
            </Select>
          </FormControl>

          <FormControl size="small" sx={{ minWidth: 160 }}>
            <InputLabel id="blocks-type-filter-label">{t('blocks.filterType')}</InputLabel>
            <Select
              labelId="blocks-type-filter-label"
              value={typeFilter}
              label={t('blocks.filterType')}
              onChange={(e) => setTypeFilter(e.target.value as 'all' | RoomBlockType)}
            >
              <MenuItem value="all">{t('blocks.filterAll')}</MenuItem>
              <MenuItem value="out_of_order">{t('blocks.types.out_of_order')}</MenuItem>
              <MenuItem value="out_of_service">{t('blocks.types.out_of_service')}</MenuItem>
              <MenuItem value="renovation">{t('blocks.types.renovation')}</MenuItem>
              <MenuItem value="management_hold">{t('blocks.types.management_hold')}</MenuItem>
            </Select>
          </FormControl>

          {canManage && (
            <Button
              variant="contained"
              color="warning"
              startIcon={<AddIcon />}
              onClick={() => onOpenCreateBlock(null)}
            >
              {t('blocks.newButton')}
            </Button>
          )}
        </Stack>
      </Stack>

      {blocksQuery.error ? (
        <Alert severity="error">{t('blocks.loadFailed')}</Alert>
      ) : (
        <DataTable
          data={rows}
          columns={columns}
          loading={blocksQuery.isPending}
          emptyMessage={t('blocks.empty')}
          pageSize={10}
        />
      )}
    </Paper>
  );
};

export default RoomBlocksPanel;
