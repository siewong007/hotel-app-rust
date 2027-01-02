import React, { useCallback, useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Container,
  IconButton,
  Paper,
  Stack,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import DeleteOutlinedIcon from '@mui/icons-material/DeleteOutlined';
import EditOutlinedIcon from '@mui/icons-material/EditOutlined';
import Inventory2OutlinedIcon from '@mui/icons-material/Inventory2Outlined';
import LocalShippingOutlinedIcon from '@mui/icons-material/LocalShippingOutlined';
import PersonCheckIcon from '@mui/icons-material/HowToRegOutlined';
import RefreshIcon from '@mui/icons-material/Refresh';
import RestoreFromTrashOutlinedIcon from '@mui/icons-material/RestoreFromTrashOutlined';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  LostAndFoundService,
  type CreateLostAndFoundRequest,
  type LostAndFoundItem,
} from '../../../api/lostAndFound.service';
import { queryKeys } from '../../../api/queryKeys';
import { useAuth } from '../../../auth/AuthContext';
import {
  BottomSheet,
  DataTable,
  EmptyState,
  LogoLoader,
  MobileCardRow,
  PageHeader,
  ResponsiveTabs,
  StatStrip,
  StatusChip,
  useConfirm,
  type ColumnDef,
  type StatusTone,
} from '../../../components';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n';
import { formatHotelDate } from '../../../utils/date';
import { formatStatusLabel } from '../../../utils/formatters';
import {
  LostAndFoundActionDialog,
  type LostAndFoundDispositionMode,
} from '../components/LostAndFoundActionDialogs';
import {
  LOST_FOUND_CATEGORIES,
  LostAndFoundFormDialog,
} from '../components/LostAndFoundFormDialog';

const LF_STATUS_TONE: Record<string, StatusTone> = {
  stored: 'warning',
  matched: 'info',
  claimed: 'success',
  shipped: 'primary',
  disposed: 'neutral',
};

const LF_STATUS_TABS = ['all', 'stored', 'matched', 'claimed', 'shipped', 'disposed'] as const;

const LostAndFoundPage: React.FC = () => {
  const { t } = useTranslation('operations');
  const { hasPermission } = useAuth();
  const canUpdate = hasPermission('bookings:update') || hasPermission('housekeeping:update');
  const canManage = hasPermission('bookings:manage');
  const isPhone = useIsPhone();
  const confirm = useConfirm();
  const queryClient = useQueryClient();

  const [statusTab, setStatusTab] = useState<string>('all');
  const [search, setSearch] = useState('');
  const [formOpen, setFormOpen] = useState(false);
  const [editing, setEditing] = useState<LostAndFoundItem | null>(null);
  const [actionItem, setActionItem] = useState<LostAndFoundItem | null>(null);
  const [actionMode, setActionMode] = useState<LostAndFoundDispositionMode | null>(null);
  const [mobileSelected, setMobileSelected] = useState<LostAndFoundItem | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);

  const listParams = useMemo(
    () => ({
      status: statusTab !== 'all' ? statusTab : undefined,
      search: search.trim() || undefined,
      page_size: 100,
    }),
    [statusTab, search],
  );

  const { data: summary } = useQuery({
    queryKey: queryKeys.lostAndFound.summary(),
    queryFn: () => LostAndFoundService.getSummary(),
  });

  const { data, isLoading, error, refetch } = useQuery({
    queryKey: queryKeys.lostAndFound.list(listParams),
    queryFn: () => LostAndFoundService.listItems(listParams),
  });

  const items = data?.items ?? [];
  const invalidate = () => queryClient.invalidateQueries({ queryKey: queryKeys.lostAndFound.all });

  const saveMutation = useMutation({
    mutationFn: (payload: CreateLostAndFoundRequest) =>
      editing
        ? LostAndFoundService.updateItem(editing.id, payload)
        : LostAndFoundService.createItem(payload),
    onSuccess: async () => {
      await invalidate();
      setFormOpen(false);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const claimMutation = useMutation({
    mutationFn: ({ id, payload }: { id: number; payload: { claimed_by_name: string; claimed_id_number?: string | null; notes?: string | null } }) =>
      LostAndFoundService.claimItem(id, payload),
    onSuccess: async () => {
      await invalidate();
      setActionItem(null);
      setActionMode(null);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const shipMutation = useMutation({
    mutationFn: ({ id, payload }: { id: number; payload: { shipping_tracking: string; claimed_by_name?: string | null; notes?: string | null } }) =>
      LostAndFoundService.shipItem(id, payload),
    onSuccess: async () => {
      await invalidate();
      setActionItem(null);
      setActionMode(null);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const disposeMutation = useMutation({
    mutationFn: ({ id, payload }: { id: number; payload: { disposal_notes?: string | null } }) =>
      LostAndFoundService.disposeItem(id, payload),
    onSuccess: async () => {
      await invalidate();
      setActionItem(null);
      setActionMode(null);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const { mutateAsync: deleteItemMutate } = useMutation({
    mutationFn: (id: number) => LostAndFoundService.deleteItem(id),
    onSuccess: invalidate,
  });

  const handleDelete = useCallback(
    async (item: LostAndFoundItem) => {
      const ok = await confirm({
        title: t('lostAndFound.actions.confirmDeleteTitle'),
        message: t('lostAndFound.actions.confirmDeleteBody'),
        confirmText: t('common.delete'),
        cancelText: t('common.cancel'),
        severity: 'error',
      });
      if (ok) await deleteItemMutate(item.id);
    },
    [confirm, deleteItemMutate, t],
  );

  const kpis = useMemo(
    () => [
      {
        key: 'active',
        label: t('lostAndFound.kpi.activeUnclaimed'),
        value: summary?.active_unclaimed ?? 0,
        color: 'var(--hotel-warning)',
      },
      {
        key: 'stored',
        label: t('lostAndFound.kpi.stored'),
        value: summary?.stored ?? 0,
      },
      {
        key: 'matched',
        label: t('lostAndFound.kpi.matched'),
        value: summary?.matched ?? 0,
        color: 'var(--hotel-info)',
      },
      {
        key: 'resolved',
        label: t('lostAndFound.kpi.claimedOrShipped'),
        value: (summary?.claimed ?? 0) + (summary?.shipped ?? 0),
        color: 'var(--hotel-success)',
      },
      {
        key: 'aged',
        label: t('lostAndFound.kpi.olderThan30Days'),
        value: summary?.older_than_30_days ?? 0,
        color: 'var(--hotel-error)',
      },
    ],
    [summary, t],
  );

  const categoryLabel = useCallback(
    (cat: string) =>
      LOST_FOUND_CATEGORIES.includes(cat as (typeof LOST_FOUND_CATEGORIES)[number])
        ? t(`lostAndFound.categories.${cat}`)
        : formatStatusLabel(cat),
    [t],
  );

  const columns = useMemo<ColumnDef<LostAndFoundItem>[]>(
    () => [
      {
        accessorKey: 'item_code',
        header: t('lostAndFound.cols.code'),
        cell: ({ row }) => (
          <Typography variant="body2" sx={{ fontFamily: 'monospace', fontWeight: 700 }}>
            {row.original.item_code}
          </Typography>
        ),
      },
      {
        accessorKey: 'title',
        header: t('lostAndFound.cols.item'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {row.original.title}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {categoryLabel(row.original.category)}
            </Typography>
          </Box>
        ),
      },
      {
        accessorKey: 'found_location',
        header: t('lostAndFound.cols.location'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2">{row.original.found_location}</Typography>
            {row.original.storage_location && (
              <Typography variant="caption" color="text.secondary">
                {row.original.storage_location}
              </Typography>
            )}
          </Box>
        ),
      },
      {
        id: 'linked',
        header: t('lostAndFound.cols.linked'),
        cell: ({ row }) => {
          const parts: string[] = [];
          if (row.original.room_number) {
            parts.push(t('common.roomPrefix', { number: row.original.room_number }));
          }
          if (row.original.guest_name) parts.push(row.original.guest_name);
          if (row.original.booking_id) {
            parts.push(t('common.bookingPrefix', { id: row.original.booking_id }));
          }
          return parts.length > 0 ? parts.join(' · ') : '—';
        },
      },
      {
        accessorKey: 'found_date',
        header: t('lostAndFound.cols.foundDate'),
        cell: ({ row }) => formatHotelDate(row.original.found_date),
      },
      {
        accessorKey: 'status',
        header: t('lostAndFound.cols.status'),
        cell: ({ row }) => (
          <StatusChip
            status={row.original.status}
            label={t(`lostAndFound.statuses.${row.original.status}`)}
            tone={LF_STATUS_TONE[row.original.status] ?? 'neutral'}
          />
        ),
      },
      {
        id: 'actions',
        header: t('common.actions'),
        cell: ({ row }) => {
          const isOpen = row.original.status === 'stored' || row.original.status === 'matched';
          return (
            <Stack direction="row" spacing={0.5}>
              {canUpdate && isOpen && (
                <>
                  <Tooltip title={t('lostAndFound.actions.claim')}>
                    <IconButton
                      size="small"
                      color="success"
                      aria-label={t('lostAndFound.actions.claim')}
                      onClick={() => {
                        setModalError(null);
                        setActionItem(row.original);
                        setActionMode('claim');
                      }}
                    >
                      <PersonCheckIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                  <Tooltip title={t('lostAndFound.actions.ship')}>
                    <IconButton
                      size="small"
                      color="primary"
                      aria-label={t('lostAndFound.actions.ship')}
                      onClick={() => {
                        setModalError(null);
                        setActionItem(row.original);
                        setActionMode('ship');
                      }}
                    >
                      <LocalShippingOutlinedIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                </>
              )}
              {canManage && isOpen && (
                <Tooltip title={t('lostAndFound.actions.dispose')}>
                  <IconButton
                    size="small"
                    color="warning"
                    aria-label={t('lostAndFound.actions.dispose')}
                    onClick={() => {
                      setModalError(null);
                      setActionItem(row.original);
                      setActionMode('dispose');
                    }}
                  >
                    <RestoreFromTrashOutlinedIcon fontSize="small" />
                  </IconButton>
                </Tooltip>
              )}
              {canUpdate && (
                <Tooltip title={t('common.edit')}>
                  <IconButton
                    size="small"
                    aria-label={t('common.edit')}
                    onClick={() => {
                      setEditing(row.original);
                      setModalError(null);
                      setFormOpen(true);
                    }}
                  >
                    <EditOutlinedIcon fontSize="small" />
                  </IconButton>
                </Tooltip>
              )}
              {canManage && (
                <Tooltip title={t('common.delete')}>
                  <IconButton
                    size="small"
                    color="error"
                    aria-label={t('common.delete')}
                    onClick={() => void handleDelete(row.original)}
                  >
                    <DeleteOutlinedIcon fontSize="small" />
                  </IconButton>
                </Tooltip>
              )}
            </Stack>
          );
        },
      },
    ],
    [canUpdate, canManage, categoryLabel, handleDelete, t],
  );

  if (isLoading && items.length === 0) {
    return <LogoLoader variant="page" minHeight="60vh" />;
  }

  return (
    <Container maxWidth="xl" sx={{ py: 3 }}>
      <PageHeader
        kicker={t('lostAndFound.kicker')}
        title={t('lostAndFound.title')}
        subtitle={t('lostAndFound.subtitle')}
        actions={
          <Stack direction="row" spacing={1}>
            <Button startIcon={<RefreshIcon />} variant="outlined" onClick={() => void refetch()}>
              {t('common.refresh')}
            </Button>
            {canUpdate && (
              <Button
                startIcon={<AddIcon />}
                variant="contained"
                onClick={() => {
                  setEditing(null);
                  setModalError(null);
                  setFormOpen(true);
                }}
              >
                {t('lostAndFound.logItem')}
              </Button>
            )}
          </Stack>
        }
      />

      {error && (
        <Alert severity="error" sx={{ mb: 2 }}>
          {(error as Error).message}
        </Alert>
      )}

      <StatStrip items={kpis} sx={{ mb: 2.5 }} />

      <ResponsiveTabs
        tabs={LF_STATUS_TABS.map((status) => ({
          value: status,
          label: t(`lostAndFound.tabs.${status}`),
        }))}
        value={statusTab}
        onChange={setStatusTab}
      />

      <Paper sx={{ p: 2, mt: 2, mb: 2 }}>
        <TextField
          fullWidth
          size="small"
          placeholder={t('lostAndFound.searchPlaceholder')}
          value={search}
          onChange={(e) => setSearch(e.target.value)}
        />
      </Paper>

      <DataTable
        data={items}
        columns={columns}
        loading={isLoading}
        enablePagination
        pageSize={15}
        emptyMessage={<EmptyState icon={<Inventory2OutlinedIcon />} title={t('lostAndFound.empty')} />}
        mobileCardFlush
        renderMobileCard={(item) => (
          <MobileCardRow
            title={`${item.item_code} · ${item.title}`}
            subtitle={item.found_location}
            status={
              <StatusChip
                status={item.status}
                label={t(`lostAndFound.statuses.${item.status}`)}
                tone={LF_STATUS_TONE[item.status] ?? 'neutral'}
              />
            }
            meta={`${formatHotelDate(item.found_date)} · ${categoryLabel(item.category)}`}
            onClick={canUpdate ? () => setMobileSelected(item) : undefined}
          />
        )}
      />

      <LostAndFoundFormDialog
        open={formOpen}
        item={editing}
        saving={saveMutation.isPending}
        error={modalError}
        onClose={() => setFormOpen(false)}
        onSubmit={async (payload) => {
          await saveMutation.mutateAsync(payload);
        }}
      />

      <LostAndFoundActionDialog
        item={actionItem}
        mode={actionMode}
        saving={claimMutation.isPending || shipMutation.isPending || disposeMutation.isPending}
        error={modalError}
        onClose={() => {
          setActionItem(null);
          setActionMode(null);
        }}
        onClaim={async (id, payload) => {
          await claimMutation.mutateAsync({ id, payload });
        }}
        onShip={async (id, payload) => {
          await shipMutation.mutateAsync({ id, payload });
        }}
        onDispose={async (id, payload) => {
          await disposeMutation.mutateAsync({ id, payload });
        }}
      />

      {isPhone && (
        <BottomSheet
          open={Boolean(mobileSelected)}
          onClose={() => setMobileSelected(null)}
          title={mobileSelected?.title}
        >
          {mobileSelected && (
            <Stack spacing={1.5}>
              {(mobileSelected.status === 'stored' || mobileSelected.status === 'matched') && (
                <>
                  <Button
                    variant="contained"
                    color="success"
                    fullWidth
                    onClick={() => {
                      const target = mobileSelected;
                      setMobileSelected(null);
                      setModalError(null);
                      setActionItem(target);
                      setActionMode('claim');
                    }}
                  >
                    {t('lostAndFound.actions.claim')}
                  </Button>
                  <Button
                    variant="outlined"
                    fullWidth
                    onClick={() => {
                      const target = mobileSelected;
                      setMobileSelected(null);
                      setModalError(null);
                      setActionItem(target);
                      setActionMode('ship');
                    }}
                  >
                    {t('lostAndFound.actions.ship')}
                  </Button>
                  {canManage && (
                    <Button
                      variant="outlined"
                      color="warning"
                      fullWidth
                      onClick={() => {
                        const target = mobileSelected;
                        setMobileSelected(null);
                        setModalError(null);
                        setActionItem(target);
                        setActionMode('dispose');
                      }}
                    >
                      {t('lostAndFound.actions.dispose')}
                    </Button>
                  )}
                </>
              )}
              <Button
                variant="outlined"
                fullWidth
                onClick={() => {
                  const target = mobileSelected;
                  setMobileSelected(null);
                  setEditing(target);
                  setModalError(null);
                  setFormOpen(true);
                }}
              >
                {t('common.edit')}
              </Button>
            </Stack>
          )}
        </BottomSheet>
      )}
    </Container>
  );
};

export default LostAndFoundPage;
