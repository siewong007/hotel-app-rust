import React, { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Card,
  CardContent,
  Chip,
  Paper,
  Stack,
  Typography,
} from '@mui/material';
import LockOpenIcon from '@mui/icons-material/LockOpen';
import LockOutlinedIcon from '@mui/icons-material/LockOutlined';
import PointOfSaleIcon from '@mui/icons-material/PointOfSale';
import VerifiedOutlinedIcon from '@mui/icons-material/VerifiedOutlined';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  ShiftsService,
  type CashierShift,
  type CloseCashierShiftRequest,
  type OpenCashierShiftRequest,
} from '../../../api/shifts.service';
import { queryKeys } from '../../../api/queryKeys';
import { useAuth } from '../../../auth/AuthContext';
import {
  DataTable,
  EmptyState,
  MobileCardRow,
  StatStrip,
  StatusChip,
  type ColumnDef,
  type StatusTone,
} from '../../../components';
import { useCurrency } from '../../../hooks/useCurrency';
import { useTranslation } from '../../../i18n';
import { formatHotelDate } from '../../../utils/date';
import { addMoney, toMoneyNumber } from '../../../utils/money';
import { CloseCashierDialog, OpenCashierDialog } from './CashierDialogs';

const CASHIER_TONE: Record<string, StatusTone> = {
  open: 'info',
  closed: 'warning',
  verified: 'success',
};

export const CashierTab: React.FC = () => {
  const { t } = useTranslation('operations');
  const { hasPermission } = useAuth();
  const canCreate = hasPermission('payments:create');
  const canVerify = hasPermission('payments:manage');
  const { format: formatCurrency } = useCurrency();
  const queryClient = useQueryClient();

  const [openModal, setOpenModal] = useState(false);
  const [closingShift, setClosingShift] = useState<CashierShift | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);

  const { data: currentData } = useQuery({
    queryKey: queryKeys.shifts.cashierCurrent(),
    queryFn: () => ShiftsService.getCurrentCashierShift(),
  });

  const { data: listData, isLoading, error } = useQuery({
    queryKey: queryKeys.shifts.cashierList({ page_size: 50 }),
    queryFn: () => ShiftsService.listCashierShifts({ page_size: 50 }),
  });

  const activeShift = currentData?.shift ?? null;
  const shifts = listData?.items ?? [];

  const invalidate = () => queryClient.invalidateQueries({ queryKey: queryKeys.shifts.all });

  const openMutation = useMutation({
    mutationFn: (payload: OpenCashierShiftRequest) => ShiftsService.openCashierShift(payload),
    onSuccess: async () => {
      await invalidate();
      setOpenModal(false);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const closeMutation = useMutation({
    mutationFn: ({ id, payload }: { id: number; payload: CloseCashierShiftRequest }) =>
      ShiftsService.closeCashierShift(id, payload),
    onSuccess: async () => {
      await invalidate();
      setClosingShift(null);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const { mutate: verifyMutate } = useMutation({
    mutationFn: (id: number) => ShiftsService.verifyCashierShift(id),
    onSuccess: invalidate,
  });

  const activeSummaryKpis = useMemo(() => {
    if (!activeShift) return [];
    const drawerTotal = addMoney(activeShift.opening_float, activeShift.expected_cash);
    return [
      {
        key: 'float',
        label: t('shifts.cashier.openingFloat'),
        value: formatCurrency(toMoneyNumber(activeShift.opening_float)),
      },
      {
        key: 'cash',
        label: t('shifts.cashier.expectedCash'),
        value: formatCurrency(toMoneyNumber(activeShift.expected_cash)),
        hint: `${t('shifts.cashier.expectedDrawerTotal')}: ${formatCurrency(drawerTotal)}`,
        color: 'var(--hotel-success)',
      },
      {
        key: 'card',
        label: t('shifts.cashier.expectedCard'),
        value: formatCurrency(toMoneyNumber(activeShift.expected_card)),
        color: 'var(--hotel-info)',
      },
      {
        key: 'bank',
        label: t('shifts.cashier.expectedBank'),
        value: formatCurrency(toMoneyNumber(activeShift.expected_bank_transfer)),
        color: 'var(--hotel-primary)',
      },
    ];
  }, [activeShift, formatCurrency, t]);

  const columns = useMemo<ColumnDef<CashierShift>[]>(
    () => [
      {
        accessorKey: 'shift_date',
        header: t('shifts.cashier.cols.shift'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {`${formatHotelDate(row.original.shift_date)} · ${t(`shifts.shiftNames.${row.original.shift_name}`)}`}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {row.original.drawer_code}
            </Typography>
          </Box>
        ),
      },
      {
        accessorKey: 'cashier_name',
        header: t('shifts.cashier.cols.cashier'),
        cell: ({ row }) => row.original.cashier_name || `#${row.original.cashier_user_id}`,
      },
      {
        accessorKey: 'opening_float',
        header: t('shifts.cashier.cols.float'),
        cell: ({ row }) => formatCurrency(toMoneyNumber(row.original.opening_float)),
      },
      {
        accessorKey: 'expected_cash',
        header: t('shifts.cashier.cols.expectedCash'),
        cell: ({ row }) => formatCurrency(toMoneyNumber(row.original.expected_cash)),
      },
      {
        id: 'non_cash',
        header: t('shifts.cashier.cols.expectedNonCash'),
        cell: ({ row }) =>
          `${formatCurrency(toMoneyNumber(row.original.expected_card))} / ${formatCurrency(toMoneyNumber(row.original.expected_bank_transfer))} / ${formatCurrency(toMoneyNumber(row.original.expected_other))}`,
      },
      {
        accessorKey: 'counted_cash',
        header: t('shifts.cashier.cols.counted'),
        cell: ({ row }) =>
          row.original.counted_cash !== null
            ? formatCurrency(toMoneyNumber(row.original.counted_cash))
            : '—',
      },
      {
        accessorKey: 'cash_variance',
        header: t('shifts.cashier.cols.variance'),
        cell: ({ row }) => {
          if (row.original.cash_variance === null) return '—';
          const variance = toMoneyNumber(row.original.cash_variance);
          return (
            <Chip
              size="small"
              color={variance === 0 ? 'success' : 'warning'}
              label={formatCurrency(variance)}
            />
          );
        },
      },
      {
        accessorKey: 'status',
        header: t('shifts.cashier.cols.status'),
        cell: ({ row }) => (
          <Stack spacing={0.25}>
            <StatusChip
              status={row.original.status}
              label={t(`shifts.cashier.statuses.${row.original.status}`)}
              tone={CASHIER_TONE[row.original.status] ?? 'neutral'}
            />
            {row.original.verified_by_name && (
              <Typography variant="caption" color="text.secondary">
                {`${t('shifts.cashier.verifiedBy')}: ${row.original.verified_by_name}`}
              </Typography>
            )}
          </Stack>
        ),
      },
      {
        id: 'actions',
        header: t('common.actions'),
        cell: ({ row }) => (
          <Stack direction="row" spacing={1}>
            {canCreate && row.original.status === 'open' && (
              <Button
                size="small"
                variant="outlined"
                startIcon={<LockOutlinedIcon />}
                onClick={() => {
                  setModalError(null);
                  setClosingShift(row.original);
                }}
              >
                {t('shifts.cashier.closeShift')}
              </Button>
            )}
            {canVerify && row.original.status === 'closed' && (
              <Button
                size="small"
                variant="contained"
                color="success"
                startIcon={<VerifiedOutlinedIcon />}
                onClick={() => verifyMutate(row.original.id)}
              >
                {t('shifts.cashier.verifyShift')}
              </Button>
            )}
          </Stack>
        ),
      },
    ],
    [canCreate, canVerify, formatCurrency, t, verifyMutate],
  );

  return (
    <Box>
      {error && (
        <Alert severity="error" sx={{ mb: 2 }}>
          {(error as Error).message}
        </Alert>
      )}

      <Card sx={{ mb: 2.5 }}>
        <CardContent>
          <Stack
            direction={{ xs: 'column', sm: 'row' }}
            spacing={1.5}
            sx={{ justifyContent: 'space-between', alignItems: { sm: 'center' }, mb: activeShift ? 2 : 0 }}
          >
            <Box>
              <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
                {t('shifts.cashier.activeDrawer')}
              </Typography>
              {activeShift ? (
                <Typography variant="body2" color="text.secondary">
                  {`${activeShift.drawer_code} · ${formatHotelDate(activeShift.shift_date)} · ${t(`shifts.shiftNames.${activeShift.shift_name}`)}`}
                </Typography>
              ) : (
                <Typography variant="body2" color="text.secondary">
                  {t('shifts.cashier.noOpenShift')}
                </Typography>
              )}
            </Box>
            <Stack direction="row" spacing={1}>
              {canCreate && !activeShift && (
                <Button
                  variant="contained"
                  startIcon={<LockOpenIcon />}
                  onClick={() => {
                    setModalError(null);
                    setOpenModal(true);
                  }}
                >
                  {t('shifts.cashier.openShift')}
                </Button>
              )}
              {canCreate && activeShift && (
                <Button
                  variant="contained"
                  color="warning"
                  startIcon={<LockOutlinedIcon />}
                  onClick={() => {
                    setModalError(null);
                    setClosingShift(activeShift);
                  }}
                >
                  {t('shifts.cashier.closeShift')}
                </Button>
              )}
            </Stack>
          </Stack>
          {activeShift && <StatStrip items={activeSummaryKpis} />}
        </CardContent>
      </Card>

      <Paper sx={{ p: 0 }}>
        <DataTable
          data={shifts}
          columns={columns}
          loading={isLoading}
          enablePagination
          pageSize={15}
          emptyMessage={<EmptyState icon={<PointOfSaleIcon />} title={t('shifts.cashier.empty')} />}
          mobileCardFlush
          renderMobileCard={(item) => (
            <MobileCardRow
              title={`${formatHotelDate(item.shift_date)} · ${item.drawer_code}`}
              subtitle={item.cashier_name || `#${item.cashier_user_id}`}
              status={
                <StatusChip
                  status={item.status}
                  label={t(`shifts.cashier.statuses.${item.status}`)}
                  tone={CASHIER_TONE[item.status] ?? 'neutral'}
                />
              }
              meta={`${t('shifts.cashier.cols.float')}: ${formatCurrency(toMoneyNumber(item.opening_float))} · ${t('shifts.cashier.cols.expectedCash')}: ${formatCurrency(toMoneyNumber(item.expected_cash))}`}
            />
          )}
        />
      </Paper>

      <OpenCashierDialog
        open={openModal}
        saving={openMutation.isPending}
        error={modalError}
        onClose={() => setOpenModal(false)}
        onSubmit={async (payload) => {
          await openMutation.mutateAsync(payload);
        }}
      />

      <CloseCashierDialog
        shift={closingShift}
        saving={closeMutation.isPending}
        error={modalError}
        onClose={() => setClosingShift(null)}
        onSubmit={async (id, payload) => {
          await closeMutation.mutateAsync({ id, payload });
        }}
      />
    </Box>
  );
};
