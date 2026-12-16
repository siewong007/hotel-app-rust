import React, { useCallback, useMemo, useState } from 'react';
import { Alert, Button, Container, Paper, Stack } from '@mui/material';
import RefreshIcon from '@mui/icons-material/Refresh';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  UtilitiesService,
  type CreateBillRequest,
  type CreateMeterRequest,
  type CreateTariffRequest,
  type PayBillRequest,
  type RecordReadingRequest,
  type UtilityBill,
  type UtilityMeter,
  type UtilityMeterReading,
  type UtilityTariff,
} from '../../../api/utilities.service';
import { RoomsService } from '../../../api/rooms.service';
import { queryKeys } from '../../../api/queryKeys';
import { useAuth } from '../../../auth/AuthContext';
import {
  LogoLoader,
  PageHeader,
  ResponsiveTabs,
  StatStrip,
  TabPanel,
  useConfirm,
  type ResponsiveTabItem,
} from '../../../components';
import { useCurrency } from '../../../hooks/useCurrency';
import { useTranslation } from '../../../i18n';
import { toMoneyNumber } from '../../../utils/money';
import { UtilityOverviewTab } from '../components/UtilityOverviewTab';
import {
  AcknowledgeAnomalyDialog,
  BillFormDialog,
  MeterFormDialog,
  PayBillDialog,
  RecordReadingDialog,
  TariffFormDialog,
} from '../components/UtilityDialogs';
import { BillsTab, MetersTab, ReadingsTab, TariffsTab } from '../components/UtilitiesTabs';

const TAB_VALUES = ['overview', 'meters', 'readings', 'bills', 'tariffs'] as const;
type UtilityTabValue = (typeof TAB_VALUES)[number];

const UtilitiesPage: React.FC = () => {
  const { t } = useTranslation('utilities');
  const { hasPermission } = useAuth();
  const canWrite = hasPermission('maintenance:write');
  const canManage = hasPermission('maintenance:manage');
  const { format: formatCurrency } = useCurrency();
  const confirm = useConfirm();
  const queryClient = useQueryClient();

  const [tab, setTab] = useState<UtilityTabValue>('overview');
  const [months, setMonths] = useState(6);

  // Filters
  const [meterSearch, setMeterSearch] = useState('');
  const [meterTypeFilter, setMeterTypeFilter] = useState('all');
  const [meterScopeFilter, setMeterScopeFilter] = useState('all');
  const [readingMeterFilter, setReadingMeterFilter] = useState('all');
  const [anomaliesOnly, setAnomaliesOnly] = useState(false);
  const [unacknowledgedOnly, setUnacknowledgedOnly] = useState(false);
  const [readingFrom, setReadingFrom] = useState('');
  const [readingTo, setReadingTo] = useState('');
  const [billSearch, setBillSearch] = useState('');
  const [billStatusFilter, setBillStatusFilter] = useState('all');

  // Dialog states
  const [meterDialogOpen, setMeterDialogOpen] = useState(false);
  const [editingMeter, setEditingMeter] = useState<UtilityMeter | null>(null);
  const [readingDialogOpen, setReadingDialogOpen] = useState(false);
  const [readingInitialMeterId, setReadingInitialMeterId] = useState<number | null>(null);
  const [ackTarget, setAckTarget] = useState<UtilityMeterReading | null>(null);
  const [billDialogOpen, setBillDialogOpen] = useState(false);
  const [editingBill, setEditingBill] = useState<UtilityBill | null>(null);
  const [payTarget, setPayTarget] = useState<UtilityBill | null>(null);
  const [tariffDialogOpen, setTariffDialogOpen] = useState(false);
  const [editingTariff, setEditingTariff] = useState<UtilityTariff | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);

  const meterParams = useMemo(
    () => ({
      utility_type: meterTypeFilter !== 'all' ? meterTypeFilter : undefined,
      scope: meterScopeFilter !== 'all' ? meterScopeFilter : undefined,
      search: meterSearch.trim() || undefined,
    }),
    [meterScopeFilter, meterSearch, meterTypeFilter],
  );

  const readingParams = useMemo(
    () => ({
      meter_id: readingMeterFilter !== 'all' ? Number(readingMeterFilter) : undefined,
      anomalies_only: anomaliesOnly || undefined,
      unacknowledged_only: unacknowledgedOnly || undefined,
      from: readingFrom || undefined,
      to: readingTo || undefined,
    }),
    [anomaliesOnly, readingFrom, readingMeterFilter, readingTo, unacknowledgedOnly],
  );

  const billParams = useMemo(
    () => ({
      status: billStatusFilter !== 'all' ? billStatusFilter : undefined,
      search: billSearch.trim() || undefined,
    }),
    [billSearch, billStatusFilter],
  );

  const analyticsQuery = useQuery({
    queryKey: queryKeys.utilities.analytics(months),
    queryFn: () => UtilitiesService.getAnalytics(months),
  });

  const metersQuery = useQuery({
    queryKey: queryKeys.utilities.meters(meterParams),
    queryFn: () => UtilitiesService.listMeters(meterParams),
  });

  const readingsQuery = useQuery({
    queryKey: queryKeys.utilities.readings(readingParams),
    queryFn: () => UtilitiesService.listReadings(readingParams),
  });

  const billsQuery = useQuery({
    queryKey: queryKeys.utilities.bills(billParams),
    queryFn: () => UtilitiesService.listBills(billParams),
  });

  const tariffsQuery = useQuery({
    queryKey: queryKeys.utilities.tariffs(),
    queryFn: () => UtilitiesService.listTariffs(),
  });

  const roomsQuery = useQuery({
    queryKey: queryKeys.rooms.list(),
    queryFn: () => RoomsService.getAllRooms(),
    enabled: canWrite,
  });

  const invalidateAll = useCallback(
    () => queryClient.invalidateQueries({ queryKey: queryKeys.utilities.all }),
    [queryClient],
  );

  const saveMeterMutation = useMutation({
    mutationFn: (payload: CreateMeterRequest) =>
      editingMeter
        ? UtilitiesService.updateMeter(editingMeter.id, payload)
        : UtilitiesService.createMeter(payload),
    onSuccess: async () => {
      await invalidateAll();
      setMeterDialogOpen(false);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const deleteMeterMutation = useMutation({
    mutationFn: (id: number) => UtilitiesService.deleteMeter(id),
    onSuccess: invalidateAll,
  });

  const recordReadingMutation = useMutation({
    mutationFn: ({ meterId, payload }: { meterId: number; payload: RecordReadingRequest }) =>
      UtilitiesService.recordReading(meterId, payload),
    onSuccess: async () => {
      await invalidateAll();
      setReadingDialogOpen(false);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const ackMutation = useMutation({
    mutationFn: ({ id, notes }: { id: number; notes: string | null }) =>
      UtilitiesService.acknowledgeReading(id, { notes }),
    onSuccess: async () => {
      await invalidateAll();
      setAckTarget(null);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const saveBillMutation = useMutation({
    mutationFn: (payload: CreateBillRequest & { status?: string }) =>
      editingBill
        ? UtilitiesService.updateBill(editingBill.id, {
            ...payload,
            tax_amount: payload.tax_amount ?? undefined,
            currency: payload.currency ?? undefined,
          })
        : UtilitiesService.createBill(payload),
    onSuccess: async () => {
      await invalidateAll();
      setBillDialogOpen(false);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const approveBillMutation = useMutation({
    mutationFn: (id: number) => UtilitiesService.approveBill(id),
    onSuccess: invalidateAll,
  });

  const payBillMutation = useMutation({
    mutationFn: ({ id, payload }: { id: number; payload: PayBillRequest }) =>
      UtilitiesService.payBill(id, payload),
    onSuccess: async () => {
      await invalidateAll();
      setPayTarget(null);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const deleteBillMutation = useMutation({
    mutationFn: (id: number) => UtilitiesService.deleteBill(id),
    onSuccess: invalidateAll,
  });

  const saveTariffMutation = useMutation({
    mutationFn: (payload: CreateTariffRequest) =>
      editingTariff
        ? UtilitiesService.updateTariff(editingTariff.id, {
            ...payload,
            fixed_monthly_charge: payload.fixed_monthly_charge ?? undefined,
            tax_rate: payload.tax_rate ?? undefined,
            currency: payload.currency ?? undefined,
          })
        : UtilitiesService.createTariff(payload),
    onSuccess: async () => {
      await invalidateAll();
      setTariffDialogOpen(false);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const deleteTariffMutation = useMutation({
    mutationFn: (id: number) => UtilitiesService.deleteTariff(id),
    onSuccess: invalidateAll,
  });

  const handleDeleteMeter = useCallback(
    async (meter: UtilityMeter) => {
      const ok = await confirm({
        title: t('common:actions.delete'),
        message: `${meter.meter_number} · ${meter.name}`,
        confirmText: t('common:actions.delete'),
        cancelText: t('common:actions.cancel'),
        severity: 'error',
      });
      if (ok) await deleteMeterMutation.mutateAsync(meter.id);
    },
    [confirm, deleteMeterMutation, t],
  );

  const handleApproveBill = useCallback(
    async (bill: UtilityBill) => {
      const ok = await confirm({
        title: t('bills.confirmApprove'),
        message: t('bills.confirmApproveBody', {
          code: bill.bill_code,
          amount: formatCurrency(toMoneyNumber(bill.total_amount)),
        }),
        confirmText: t('bills.approve'),
        cancelText: t('common:actions.cancel'),
        severity: 'info',
      });
      if (ok) await approveBillMutation.mutateAsync(bill.id);
    },
    [approveBillMutation, confirm, formatCurrency, t],
  );

  const handleDeleteBill = useCallback(
    async (bill: UtilityBill) => {
      const ok = await confirm({
        title: t('common:actions.delete'),
        message: `${bill.bill_code} · ${bill.provider_name}`,
        confirmText: t('common:actions.delete'),
        cancelText: t('common:actions.cancel'),
        severity: 'error',
      });
      if (ok) await deleteBillMutation.mutateAsync(bill.id);
    },
    [confirm, deleteBillMutation, t],
  );

  const handleDeleteTariff = useCallback(
    async (tariff: UtilityTariff) => {
      const ok = await confirm({
        title: t('common:actions.delete'),
        message: `${tariff.code} · ${tariff.name}`,
        confirmText: t('common:actions.delete'),
        cancelText: t('common:actions.cancel'),
        severity: 'error',
      });
      if (ok) await deleteTariffMutation.mutateAsync(tariff.id);
    },
    [confirm, deleteTariffMutation, t],
  );

  const analytics = analyticsQuery.data;
  const latestMonthCost = useMemo(() => {
    const series = analytics?.monthly_series ?? [];
    if (series.length === 0) return 0;
    return toMoneyNumber(series[series.length - 1].total_cost);
  }, [analytics]);

  const kpis = useMemo(
    () => [
      {
        key: 'activeMeters',
        label: t('kpi.activeMeters'),
        value: analytics?.active_meters ?? 0,
        hint: t('kpi.activeMetersHint'),
        color: 'var(--hotel-primary)',
      },
      {
        key: 'anomalies',
        label: t('kpi.unacknowledgedAnomalies'),
        value: analytics?.unacknowledged_anomalies ?? 0,
        hint: t('kpi.unacknowledgedAnomaliesHint'),
        color:
          (analytics?.unacknowledged_anomalies ?? 0) > 0
            ? 'var(--hotel-error)'
            : 'var(--hotel-success)',
      },
      {
        key: 'overdueBills',
        label: t('kpi.overdueBills'),
        value: analytics?.overdue_bills_count ?? 0,
        hint: t('kpi.overdueBillsHint', {
          amount: formatCurrency(toMoneyNumber(analytics?.overdue_bills_total)),
        }),
        color:
          (analytics?.overdue_bills_count ?? 0) > 0
            ? 'var(--hotel-warning)'
            : 'var(--hotel-success)',
      },
      {
        key: 'monthlyCost',
        label: t('kpi.monthlyCost'),
        value: formatCurrency(latestMonthCost),
        hint: t('kpi.monthlyCostHint', {
          amount: formatCurrency(toMoneyNumber(analytics?.total_cost)),
        }),
        color: 'var(--hotel-info)',
      },
      {
        key: 'cpor',
        label: t('kpi.cpor'),
        value: formatCurrency(toMoneyNumber(analytics?.cpor)),
        hint: t('kpi.cporHint', {
          nights: analytics?.total_occupied_nights ?? 0,
        }),
        color: 'var(--hotel-primary)',
      },
    ],
    [analytics, formatCurrency, latestMonthCost, t],
  );

  const tabs: ResponsiveTabItem[] = useMemo(
    () => [
      { value: 'overview', label: t('tabs.overview') },
      { value: 'meters', label: t('tabs.meters'), badge: metersQuery.data?.length },
      {
        value: 'readings',
        label: t('tabs.readings'),
        badge:
          (analytics?.unacknowledged_anomalies ?? 0) > 0
            ? analytics?.unacknowledged_anomalies
            : undefined,
      },
      { value: 'bills', label: t('tabs.bills'), badge: billsQuery.data?.length },
      { value: 'tariffs', label: t('tabs.tariffs'), badge: tariffsQuery.data?.length },
    ],
    [
      analytics?.unacknowledged_anomalies,
      billsQuery.data?.length,
      metersQuery.data?.length,
      t,
      tariffsQuery.data?.length,
    ],
  );

  if (analyticsQuery.isLoading && !analytics) {
    return <LogoLoader variant="page" minHeight="60vh" />;
  }

  return (
    <Container maxWidth="xl" sx={{ py: 3 }}>
      <PageHeader
        kicker={t('kicker')}
        title={t('title')}
        subtitle={t('subtitle')}
        actions={
          <Stack direction="row" spacing={1}>
            <Button
              startIcon={<RefreshIcon />}
              variant="outlined"
              onClick={() => void invalidateAll()}
            >
              {t('common:actions.refresh')}
            </Button>
          </Stack>
        }
      />

      {analyticsQuery.error && (
        <Alert severity="error" sx={{ mb: 2 }}>
          {(analyticsQuery.error as Error).message}
        </Alert>
      )}

      <StatStrip items={kpis} sx={{ mb: 2.5 }} />

      <Paper sx={{ px: 2, mb: 2 }}>
        <ResponsiveTabs
          tabs={tabs.map((item, idx) => ({ ...item, value: String(idx) }))}
          value={String(TAB_VALUES.indexOf(tab))}
          onChange={(next) => setTab(TAB_VALUES[Number(next)] ?? 'overview')}
          idPrefix="utilities"
        />
      </Paper>

      <TabPanel value={TAB_VALUES.indexOf(tab)} index={0} idPrefix="utilities">
        <UtilityOverviewTab
          analytics={analytics}
          months={months}
          onMonthsChange={setMonths}
        />
      </TabPanel>

      <TabPanel value={TAB_VALUES.indexOf(tab)} index={1} idPrefix="utilities">
        <MetersTab
          meters={metersQuery.data ?? []}
          loading={metersQuery.isLoading}
          canWrite={canWrite}
          canManage={canManage}
          search={meterSearch}
          typeFilter={meterTypeFilter}
          scopeFilter={meterScopeFilter}
          onSearchChange={setMeterSearch}
          onTypeFilterChange={setMeterTypeFilter}
          onScopeFilterChange={setMeterScopeFilter}
          onCreate={() => {
            setEditingMeter(null);
            setModalError(null);
            setMeterDialogOpen(true);
          }}
          onEdit={(meter) => {
            setEditingMeter(meter);
            setModalError(null);
            setMeterDialogOpen(true);
          }}
          onDelete={(meter) => void handleDeleteMeter(meter)}
          onQuickRecordReading={(meter) => {
            setReadingInitialMeterId(meter.id);
            setModalError(null);
            setReadingDialogOpen(true);
          }}
        />
      </TabPanel>

      <TabPanel value={TAB_VALUES.indexOf(tab)} index={2} idPrefix="utilities">
        <ReadingsTab
          readings={readingsQuery.data ?? []}
          meters={metersQuery.data ?? []}
          loading={readingsQuery.isLoading}
          canWrite={canWrite}
          meterFilter={readingMeterFilter}
          anomaliesOnly={anomaliesOnly}
          unacknowledgedOnly={unacknowledgedOnly}
          fromDate={readingFrom}
          toDate={readingTo}
          onMeterFilterChange={setReadingMeterFilter}
          onAnomaliesOnlyChange={setAnomaliesOnly}
          onUnacknowledgedOnlyChange={setUnacknowledgedOnly}
          onFromDateChange={setReadingFrom}
          onToDateChange={setReadingTo}
          onRecordReading={() => {
            setReadingInitialMeterId(
              readingMeterFilter !== 'all' ? Number(readingMeterFilter) : null,
            );
            setModalError(null);
            setReadingDialogOpen(true);
          }}
          onAcknowledge={(reading) => {
            setModalError(null);
            setAckTarget(reading);
          }}
        />
      </TabPanel>

      <TabPanel value={TAB_VALUES.indexOf(tab)} index={3} idPrefix="utilities">
        <BillsTab
          bills={billsQuery.data ?? []}
          loading={billsQuery.isLoading}
          canWrite={canWrite}
          canManage={canManage}
          search={billSearch}
          statusFilter={billStatusFilter}
          onSearchChange={setBillSearch}
          onStatusFilterChange={setBillStatusFilter}
          onCreate={() => {
            setEditingBill(null);
            setModalError(null);
            setBillDialogOpen(true);
          }}
          onEdit={(bill) => {
            setEditingBill(bill);
            setModalError(null);
            setBillDialogOpen(true);
          }}
          onDelete={(bill) => void handleDeleteBill(bill)}
          onApprove={(bill) => void handleApproveBill(bill)}
          onPay={(bill) => {
            setModalError(null);
            setPayTarget(bill);
          }}
        />
      </TabPanel>

      <TabPanel value={TAB_VALUES.indexOf(tab)} index={4} idPrefix="utilities">
        <TariffsTab
          tariffs={tariffsQuery.data ?? []}
          loading={tariffsQuery.isLoading}
          canManage={canManage}
          onCreate={() => {
            setEditingTariff(null);
            setModalError(null);
            setTariffDialogOpen(true);
          }}
          onEdit={(tariff) => {
            setEditingTariff(tariff);
            setModalError(null);
            setTariffDialogOpen(true);
          }}
          onDelete={(tariff) => void handleDeleteTariff(tariff)}
        />
      </TabPanel>

      <MeterFormDialog
        open={meterDialogOpen}
        meter={editingMeter}
        rooms={roomsQuery.data ?? []}
        tariffs={tariffsQuery.data ?? []}
        saving={saveMeterMutation.isPending}
        error={modalError}
        onClose={() => setMeterDialogOpen(false)}
        onSubmit={(payload) => saveMeterMutation.mutateAsync(payload).then(() => undefined, () => undefined)}
      />

      <RecordReadingDialog
        open={readingDialogOpen}
        meters={metersQuery.data ?? []}
        initialMeterId={readingInitialMeterId}
        saving={recordReadingMutation.isPending}
        error={modalError}
        onClose={() => setReadingDialogOpen(false)}
        onSubmit={(meterId, payload) =>
          recordReadingMutation.mutateAsync({ meterId, payload }).then(() => undefined, () => undefined)
        }
      />

      <AcknowledgeAnomalyDialog
        reading={ackTarget}
        saving={ackMutation.isPending}
        error={modalError}
        onClose={() => setAckTarget(null)}
        onSubmit={(id, notes) => ackMutation.mutateAsync({ id, notes }).then(() => undefined, () => undefined)}
      />

      <BillFormDialog
        open={billDialogOpen}
        bill={editingBill}
        meters={metersQuery.data ?? []}
        saving={saveBillMutation.isPending}
        error={modalError}
        onClose={() => setBillDialogOpen(false)}
        onSubmit={(payload) => saveBillMutation.mutateAsync(payload).then(() => undefined, () => undefined)}
      />

      <PayBillDialog
        bill={payTarget}
        saving={payBillMutation.isPending}
        error={modalError}
        onClose={() => setPayTarget(null)}
        onSubmit={(id, payload) => payBillMutation.mutateAsync({ id, payload }).then(() => undefined, () => undefined)}
      />

      <TariffFormDialog
        open={tariffDialogOpen}
        tariff={editingTariff}
        saving={saveTariffMutation.isPending}
        error={modalError}
        onClose={() => setTariffDialogOpen(false)}
        onSubmit={(payload) => saveTariffMutation.mutateAsync(payload).then(() => undefined, () => undefined)}
      />
    </Container>
  );
};

export default UtilitiesPage;
