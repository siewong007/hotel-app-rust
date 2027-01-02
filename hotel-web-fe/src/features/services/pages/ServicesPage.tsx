import React, { useCallback, useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Chip,
  Container,
  FormControlLabel,
  IconButton,
  MenuItem,
  Paper,
  Snackbar,
  Stack,
  Switch,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import DeleteOutlinedIcon from '@mui/icons-material/DeleteOutlined';
import EditOutlinedIcon from '@mui/icons-material/EditOutlined';
import RefreshIcon from '@mui/icons-material/Refresh';
import RoomServiceIcon from '@mui/icons-material/RoomService';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  ServicesService,
  type CreateServiceInput,
  type ServiceCatalogItem,
} from '../../../api/services.service';
import { queryKeys } from '../../../api/queryKeys';
import { useAuth } from '../../../auth/AuthContext';
import {
  BottomSheet,
  DataTable,
  EmptyState,
  LogoLoader,
  MobileCardRow,
  PageHeader,
  StatStrip,
  StatusChip,
  useConfirm,
  type ColumnDef,
} from '../../../components';
import { useCurrency } from '../../../hooks/useCurrency';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n';
import { formatStatusLabel } from '../../../utils/formatters';
import { toMoneyNumber } from '../../../utils/money';
import { SERVICE_CATEGORIES, ServiceFormDialog } from '../components/ServiceFormDialog';

const ServicesPage: React.FC = () => {
  const { t } = useTranslation('operations');
  const { hasPermission } = useAuth();
  const canManage = hasPermission('bookings:manage');
  const { format: formatCurrency } = useCurrency();
  const isPhone = useIsPhone();
  const confirm = useConfirm();
  const queryClient = useQueryClient();

  const [search, setSearch] = useState('');
  const [categoryFilter, setCategoryFilter] = useState('all');
  const [activeOnly, setActiveOnly] = useState(false);
  const [guestOnly, setGuestOnly] = useState(false);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<ServiceCatalogItem | null>(null);
  const [mobileSelected, setMobileSelected] = useState<ServiceCatalogItem | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);

  const queryParams = useMemo(
    () => ({
      active_only: activeOnly ? true : undefined,
      guest_selectable: guestOnly ? true : undefined,
      category: categoryFilter !== 'all' ? categoryFilter : undefined,
      search: search.trim() || undefined,
    }),
    [activeOnly, guestOnly, categoryFilter, search],
  );

  const { data: items = [], isLoading, error, refetch } = useQuery({
    queryKey: queryKeys.services.list(queryParams),
    queryFn: () => ServicesService.listServices(queryParams),
  });

  const invalidate = () => queryClient.invalidateQueries({ queryKey: queryKeys.services.all });

  const saveMutation = useMutation({
    mutationFn: async (payload: CreateServiceInput) =>
      editing
        ? ServicesService.updateService(editing.id, payload)
        : ServicesService.createService(payload),
    onSuccess: async () => {
      await invalidate();
      setDialogOpen(false);
      setToast(editing ? t('services.messages.updated') : t('services.messages.created'));
    },
    onError: (err: Error) => {
      setFormError(err.message);
    },
  });

  const { mutate: toggleActiveMutate } = useMutation({
    mutationFn: (item: ServiceCatalogItem) =>
      ServicesService.updateService(item.id, { is_active: !item.is_active }),
    onSuccess: async () => {
      await invalidate();
      setToast(t('services.messages.updated'));
    },
  });

  const { mutateAsync: deleteServiceMutate } = useMutation({
    mutationFn: (id: number) => ServicesService.deleteService(id),
    onSuccess: async (res) => {
      await invalidate();
      setToast(res.deactivated ? t('services.messages.deactivated') : t('services.messages.deleted'));
    },
  });

  const handleOpenCreate = () => {
    setEditing(null);
    setFormError(null);
    setDialogOpen(true);
  };

  const handleOpenEdit = (item: ServiceCatalogItem) => {
    setEditing(item);
    setFormError(null);
    setDialogOpen(true);
  };

  const handleDelete = useCallback(
    async (item: ServiceCatalogItem) => {
      const ok = await confirm({
        title: t('services.confirmDeleteTitle'),
        message: t('services.confirmDeleteBody'),
        confirmText: t('common.confirm'),
        cancelText: t('common.cancel'),
        severity: 'warning',
      });
      if (!ok) return;
      await deleteServiceMutate(item.id);
    },
    [confirm, deleteServiceMutate, t],
  );

  const kpis = useMemo(() => {
    const activeCount = items.filter((item) => item.is_active).length;
    const taxableCount = items.filter((item) => item.is_taxable).length;
    const guestCount = items.filter((item) => item.is_guest_selectable).length;
    return [
      { key: 'total', label: t('services.kpi.total'), value: items.length },
      { key: 'active', label: t('services.kpi.active'), value: activeCount, color: 'var(--hotel-success)' },
      { key: 'taxable', label: t('services.kpi.taxable'), value: taxableCount, color: 'var(--hotel-info)' },
      { key: 'guest', label: t('services.kpi.guestSelectable'), value: guestCount, color: 'var(--hotel-primary)' },
    ];
  }, [items, t]);

  const categoryLabel = useCallback(
    (category: string) =>
      SERVICE_CATEGORIES.includes(category as (typeof SERVICE_CATEGORIES)[number])
        ? t(`services.categories.${category}`)
        : formatStatusLabel(category),
    [t],
  );

  const columns = useMemo<ColumnDef<ServiceCatalogItem>[]>(
    () => [
      {
        accessorKey: 'code',
        header: t('services.cols.code'),
        cell: ({ row }) => (
          <Typography variant="body2" sx={{ fontFamily: 'monospace', fontWeight: 600 }}>
            {row.original.code || '—'}
          </Typography>
        ),
      },
      {
        accessorKey: 'name',
        header: t('services.cols.name'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {row.original.name}
            </Typography>
            {row.original.description && (
              <Typography variant="caption" color="text.secondary" noWrap sx={{ display: 'block', maxWidth: 260 }}>
                {row.original.description}
              </Typography>
            )}
          </Box>
        ),
      },
      {
        accessorKey: 'category',
        header: t('services.cols.category'),
        cell: ({ row }) => <Chip size="small" label={categoryLabel(row.original.category)} />,
      },
      {
        accessorKey: 'department_code',
        header: t('services.cols.department'),
      },
      {
        accessorKey: 'unit_price',
        header: t('services.cols.price'),
        cell: ({ row }) => (
          <Typography variant="body2" sx={{ fontWeight: 600 }}>
            {formatCurrency(toMoneyNumber(row.original.unit_price))}
            {row.original.unit_type ? ` / ${row.original.unit_type}` : ''}
          </Typography>
        ),
      },
      {
        accessorKey: 'tax_rate',
        header: t('services.cols.tax'),
        cell: ({ row }) =>
          row.original.is_taxable ? `${toMoneyNumber(row.original.tax_rate)}%` : t('common.no'),
      },
      {
        accessorKey: 'is_guest_selectable',
        header: t('services.cols.guestSelectable'),
        cell: ({ row }) => (row.original.is_guest_selectable ? t('common.yes') : t('common.no')),
      },
      {
        accessorKey: 'sort_order',
        header: t('services.cols.sortOrder'),
      },
      {
        accessorKey: 'is_active',
        header: t('services.cols.status'),
        cell: ({ row }) => (
          <StatusChip
            status={row.original.is_active ? 'active' : 'closed'}
            label={row.original.is_active ? t('services.kpi.active') : t('services.actions.deactivate')}
            tone={row.original.is_active ? 'success' : 'neutral'}
          />
        ),
      },
      ...(canManage
        ? [
            {
              id: 'actions',
              header: t('common.actions'),
              cell: ({ row }) => (
                <Stack direction="row" spacing={0.5} sx={{ alignItems: 'center' }}>
                  <Switch
                    size="small"
                    checked={row.original.is_active}
                    slotProps={{
                      input: {
                        'aria-label': row.original.is_active
                          ? t('services.actions.deactivate')
                          : t('services.actions.activate'),
                      },
                    }}
                    onChange={() => toggleActiveMutate(row.original)}
                  />
                  <Tooltip title={t('common.edit')}>
                    <IconButton
                      size="small"
                      aria-label={t('common.edit')}
                      onClick={() => handleOpenEdit(row.original)}
                    >
                      <EditOutlinedIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                  <Tooltip title={t('services.actions.deleteOrDeactivate')}>
                    <IconButton
                      size="small"
                      color="error"
                      aria-label={t('services.actions.deleteOrDeactivate')}
                      onClick={() => void handleDelete(row.original)}
                    >
                      <DeleteOutlinedIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                </Stack>
              ),
            } satisfies ColumnDef<ServiceCatalogItem>,
          ]
        : []),
    ],
    [canManage, categoryLabel, formatCurrency, handleDelete, t, toggleActiveMutate],
  );

  if (isLoading && items.length === 0) {
    return <LogoLoader variant="page" minHeight="60vh" />;
  }

  return (
    <Container maxWidth="xl" sx={{ py: 3 }}>
      <PageHeader
        kicker={t('services.kicker')}
        title={t('services.title')}
        subtitle={t('services.subtitle')}
        actions={
          <Stack direction="row" spacing={1}>
            <Button startIcon={<RefreshIcon />} onClick={() => void refetch()} variant="outlined">
              {t('common.refresh')}
            </Button>
            {canManage && (
              <Button startIcon={<AddIcon />} variant="contained" onClick={handleOpenCreate}>
                {t('services.newService')}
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

      <Paper sx={{ p: 2, mb: 2 }}>
        <Stack
          direction={{ xs: 'column', sm: 'row' }}
          spacing={1.5}
          sx={{ alignItems: { sm: 'center' }, flexWrap: 'wrap' }}
        >
          <TextField
            size="small"
            placeholder={t('services.searchPlaceholder')}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            sx={{ minWidth: { xs: '100%', sm: 240 } }}
          />
          <TextField
            select
            size="small"
            label={t('services.categoryFilter')}
            value={categoryFilter}
            onChange={(e) => setCategoryFilter(e.target.value)}
            sx={{ minWidth: 180 }}
          >
            <MenuItem value="all">{t('common.all')}</MenuItem>
            {SERVICE_CATEGORIES.map((cat) => (
              <MenuItem key={cat} value={cat}>
                {t(`services.categories.${cat}`)}
              </MenuItem>
            ))}
          </TextField>
          <FormControlLabel
            control={<Switch checked={activeOnly} onChange={(e) => setActiveOnly(e.target.checked)} />}
            label={t('services.activeOnly')}
          />
          <FormControlLabel
            control={<Switch checked={guestOnly} onChange={(e) => setGuestOnly(e.target.checked)} />}
            label={t('services.guestSelectableOnly')}
          />
        </Stack>
      </Paper>

      <DataTable
        data={items}
        columns={columns}
        loading={isLoading}
        enablePagination
        pageSize={15}
        emptyMessage={
          <EmptyState icon={<RoomServiceIcon />} title={t('services.empty')} />
        }
        mobileCardFlush
        renderMobileCard={(item) => (
          <MobileCardRow
            title={item.name}
            subtitle={categoryLabel(item.category)}
            status={
              <StatusChip
                status={item.is_active ? 'active' : 'closed'}
                label={item.is_active ? t('services.kpi.active') : t('services.actions.deactivate')}
                tone={item.is_active ? 'success' : 'neutral'}
              />
            }
            meta={`${formatCurrency(toMoneyNumber(item.unit_price))} · ${item.department_code}`}
            onClick={canManage ? () => setMobileSelected(item) : undefined}
          />
        )}
      />

      <ServiceFormDialog
        open={dialogOpen}
        service={editing}
        saving={saveMutation.isPending}
        error={formError}
        onClose={() => setDialogOpen(false)}
        onSubmit={async (payload) => {
          await saveMutation.mutateAsync(payload);
        }}
      />

      {isPhone && (
        <BottomSheet
          open={Boolean(mobileSelected)}
          onClose={() => setMobileSelected(null)}
          title={mobileSelected?.name}
        >
          {mobileSelected && (
            <Stack spacing={1.5}>
              <Button
                variant="outlined"
                fullWidth
                onClick={() => {
                  const target = mobileSelected;
                  setMobileSelected(null);
                  handleOpenEdit(target);
                }}
              >
                {t('common.edit')}
              </Button>
              <Button
                variant="outlined"
                fullWidth
                onClick={() => {
                  const target = mobileSelected;
                  setMobileSelected(null);
                  toggleActiveMutate(target);
                }}
              >
                {mobileSelected.is_active
                  ? t('services.actions.deactivate')
                  : t('services.actions.activate')}
              </Button>
              <Button
                variant="outlined"
                color="error"
                fullWidth
                onClick={() => {
                  const target = mobileSelected;
                  setMobileSelected(null);
                  void handleDelete(target);
                }}
              >
                {t('services.actions.deleteOrDeactivate')}
              </Button>
            </Stack>
          )}
        </BottomSheet>
      )}

      <Snackbar
        open={Boolean(toast)}
        autoHideDuration={3500}
        onClose={() => setToast(null)}
        message={toast}
      />
    </Container>
  );
};

export default ServicesPage;
