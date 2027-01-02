import { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Paper,
  Skeleton,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import ChevronLeftIcon from '@mui/icons-material/ChevronLeft';
import ChevronRightIcon from '@mui/icons-material/ChevronRight';
import EditCalendarIcon from '@mui/icons-material/EditCalendar';

import { ResponsiveTabs } from '../../../components';
import type { ResponsiveTabItem } from '../../../components';

import EmptyState from '../../../components/common/EmptyState';
import PageHeader from '../../../components/common/PageHeader';
import { useConfirm } from '../../../components/common/ConfirmProvider';
import { useAuth } from '../../../auth/AuthContext';
import { useTranslation } from '../../../i18n/useTranslation';
import { useCurrency } from '../../../hooks/useCurrency';
import { addLocalDays, formatLocalDate } from '../../../utils/date';
import { getHotelSettings } from '../../../utils/hotelSettings';
import { downloadCsvBlob, exportSafeCsvBytes } from '../../../wasm/csvClient';
import { downloadPdfBlob, renderTableReportPdf } from '../../../wasm/pdfClient';
import { BulkRateDialog } from '../components/BulkRateDialog';
import { RateCalendarGrid } from '../components/RateCalendarGrid';
import { RateCellPopover } from '../components/RateCellPopover';
import { RatePlanDialog } from '../components/RatePlanDialog';
import { RatePlanTable } from '../components/RatePlanTable';
import { RateRestrictionsPanel } from '../components/RateRestrictionsPanel';
import { RoomRatesEditor } from '../components/RoomRatesEditor';
import { useRateCalendar } from '../hooks/useRateCalendar';
import {
  useRatePlanMutations,
  useRatePlanWithRates,
  useRatePlans,
  useRateRoomTypes,
  useRoomRateMutations,
} from '../hooks/useRatePlans';
import type { RateCalendarCell, RatePlan } from '../types';

type RatesTab = 'calendar' | 'plans' | 'restrictions';

const RatesPage = () => {
  const { t } = useTranslation('rates');
  const { hasPermission } = useAuth();
  const confirm = useConfirm();
  const { currency } = useCurrency();
  const canReadPlans = hasPermission('rooms:read') || hasPermission('rooms:manage');
  const canManagePlans =
    hasPermission('rooms:write') || hasPermission('rooms:manage');

  const [tab, setTab] = useState<RatesTab>('calendar');
  const [inspected, setInspected] = useState<{
    cell: RateCalendarCell;
    anchor: HTMLElement;
  } | null>(null);
  const [planDialog, setPlanDialog] = useState<{
    open: boolean;
    plan: RatePlan | null;
  }>({ open: false, plan: null });
  const [bulkOpen, setBulkOpen] = useState(false);
  const [editingPlanId, setEditingPlanId] = useState<number | null>(null);
  const [restrictionsPlanId, setRestrictionsPlanId] = useState<number | null>(null);

  const calendar = useRateCalendar();
  const plans = useRatePlans();
  const roomTypes = useRateRoomTypes();
  const planMutations = useRatePlanMutations();
  const planWithRates = useRatePlanWithRates(editingPlanId);
  const rateMutations = useRoomRateMutations(editingPlanId);

  const today = useMemo(() => formatLocalDate(new Date()), []);
  const dates = useMemo(() => {
    if (!calendar.calendar) return [];
    const days: string[] = [];
    let cursor = new Date(`${calendar.calendar.from}T12:00:00`);
    const end = calendar.calendar.to;
    while (formatLocalDate(cursor) <= end) {
      days.push(formatLocalDate(cursor));
      cursor = addLocalDays(cursor, 1);
    }
    return days;
  }, [calendar.calendar]);

  const pageTabs: ResponsiveTabItem[] = useMemo(
    () => [
      { value: 'calendar', label: t('tabs.calendar') },
      ...(canReadPlans
        ? [
            { value: 'plans', label: t('tabs.plans') },
            { value: 'restrictions', label: t('tabs.restrictions') },
          ]
        : []),
    ],
    [canReadPlans, t],
  );

  const ratePlanList = plans.data ?? [];

  const handleExportCsv = async () => {
    if (ratePlanList.length === 0) return;
    const rows: string[][] = [
      [t('plans.colPlan'), t('plans.colType'), t('plans.colAdjustment'), t('plans.colActive')],
      ...ratePlanList.map((plan) => [
        `${plan.name} (${plan.code})`,
        plan.plan_type,
        `${plan.adjustment_type}${plan.adjustment_value ? `: ${plan.adjustment_value}` : ''}`,
        plan.is_active ? t('plans.active') : t('plans.inactive'),
      ]),
    ];
    const bytes = await exportSafeCsvBytes(rows, { includeBom: true });
    downloadCsvBlob(bytes, `rate-plans-${today}.csv`);
  };

  const handleExportPdf = async () => {
    if (ratePlanList.length === 0) return;
    const hotelName = getHotelSettings().hotel_name || t('title');
    const bytes = await renderTableReportPdf({
      orientation: 'portrait',
      title: t('title'),
      subtitle_lines: [{ text: `${hotelName} · ${today}`, size: 9 }],
      sections: [
        {
          show_head: true,
          head: [t('plans.colPlan'), t('plans.colType'), t('plans.colAdjustment'), t('plans.colActive')],
          body: ratePlanList.map((plan) => [
            `${plan.name} (${plan.code})`,
            plan.plan_type,
            `${plan.adjustment_type}${plan.adjustment_value ? `: ${plan.adjustment_value}` : ''}`,
            plan.is_active ? t('plans.active') : t('plans.inactive'),
          ]),
          columns: [
            { align: 'left' },
            { width_mm: 32, align: 'left' },
            { width_mm: 36, align: 'left' },
            { width_mm: 24, align: 'left' },
          ],
        },
      ],
      footer_template: `${hotelName} · {page} / {total}`,
    });
    downloadPdfBlob(bytes, `rate-plans-${today}.pdf`);
  };

  return (
    <Box>
      <PageHeader
        title={t('title')}
        subtitle={t('subtitle')}
        actions={
          <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
            {ratePlanList.length > 0 && (
              <>
                <Button variant="outlined" size="small" onClick={() => void handleExportCsv()}>
                  {t('common:actions.exportCsv')}
                </Button>
                <Button variant="outlined" size="small" onClick={() => void handleExportPdf()}>
                  {t('common:actions.exportPdf')}
                </Button>
              </>
            )}
            {canManagePlans ? (
              <>
                <Button
                  variant="outlined"
                  startIcon={<EditCalendarIcon />}
                  onClick={() => setBulkOpen(true)}
                >
                  {t('actions.bulkRates')}
                </Button>
                <Button
                  variant="contained"
                  startIcon={<AddIcon />}
                  onClick={() => setPlanDialog({ open: true, plan: null })}
                >
                  {t('actions.newPlan')}
                </Button>
              </>
            ) : null}
          </Box>
        }
        mobilePrimaryAction={
          canManagePlans ? (
            <Button
              size="small"
              variant="contained"
              startIcon={<AddIcon />}
              onClick={() => setPlanDialog({ open: true, plan: null })}
            >
              {t('actions.newPlan')}
            </Button>
          ) : undefined
        }
        overflowActions={
          canManagePlans
            ? [
                {
                  id: 'bulk-rates',
                  label: t('actions.bulkRates'),
                  icon: <EditCalendarIcon fontSize="small" />,
                  onClick: () => setBulkOpen(true),
                },
              ]
            : undefined
        }
      />

      <Box sx={{ mb: 2 }}>
        <ResponsiveTabs
          tabs={pageTabs}
          value={tab}
          onChange={(value) => setTab(value as RatesTab)}
          ariaLabel={t('title')}
        />
      </Box>

      {tab === 'calendar' && (
        <>
          <Box sx={{ display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: 1, mb: 2 }}>
            <Button
              size="small"
              startIcon={<ChevronLeftIcon />}
              onClick={() => calendar.shiftWindow(-14)}
            >
              {t('calendar.prev')}
            </Button>
            <Typography variant="body2" color="text.secondary">
              {calendar.window.from} → {calendar.window.to}
            </Typography>
            <Button
              size="small"
              endIcon={<ChevronRightIcon />}
              onClick={() => calendar.shiftWindow(14)}
            >
              {t('calendar.next')}
            </Button>
          </Box>
          {calendar.isLoading && <Skeleton variant="rounded" height={360} />}
          {calendar.error && (
            <Alert
              severity="error"
              action={
                <Button
                  color="inherit"
                  size="small"
                  onClick={() => calendar.refetch()}
                >
                  {t('common:state.retry')}
                </Button>
              }
            >
              {t('calendar.loadError')}
            </Alert>
          )}
          {calendar.calendar && calendar.calendar.room_types.length === 0 && (
            <EmptyState
              title={t('calendar.emptyTitle')}
              description={t('calendar.emptyBody')}
            />
          )}
          {calendar.calendar && calendar.calendar.room_types.length > 0 && (
            <RateCalendarGrid
              roomTypes={calendar.calendar.room_types}
              dates={dates}
              cells={calendar.cells}
              currency={currency}
              today={today}
              onInspectCell={(cell, anchor) => setInspected({ cell, anchor })}
            />
          )}
        </>
      )}

      {tab === 'plans' && canReadPlans && (
        <Paper variant="outlined" sx={{ borderRadius: 3, p: 2 }}>
          {plans.isLoading && <Skeleton variant="rounded" height={240} />}
          {plans.error && (
            <Alert severity="error">{t('plans.loadError')}</Alert>
          )}
          {plans.data && plans.data.length === 0 && (
            <EmptyState
              title={t('plans.emptyTitle')}
              description={t('plans.emptyBody')}
            />
          )}
          {plans.data && plans.data.length > 0 && (
            <RatePlanTable
              plans={plans.data}
              canManage={canManagePlans}
              onEdit={(plan) => {
                setEditingPlanId(plan.id);
                setPlanDialog({ open: true, plan });
              }}
              onManageRestrictions={(plan) => {
                setRestrictionsPlanId(plan.id);
                setTab('restrictions');
              }}
              onToggleActive={(plan, active) =>
                planMutations.updatePlan.mutate({
                  id: plan.id,
                  input: { is_active: active },
                })
              }
              onDelete={async (plan) => {
                if (
                  !(await confirm({
                    title: t('plans.deleteTitle'),
                    message: t('plans.deleteMessage', { name: plan.name }),
                    confirmText: t('common:actions.delete'),
                    severity: 'warning',
                  }))
                ) {
                  return;
                }
                planMutations.deletePlan.mutate(plan.id);
              }}
            />
          )}
        </Paper>
      )}

      {tab === 'restrictions' && canReadPlans && (
        <RateRestrictionsPanel
          plans={ratePlanList}
          selectedPlanId={restrictionsPlanId}
          onSelectPlan={setRestrictionsPlanId}
          canManage={canManagePlans}
        />
      )}

      <RateCellPopover
        cell={inspected?.cell ?? null}
        anchor={inspected?.anchor ?? null}
        roomTypeName={
          calendar.calendar?.room_types.find(
            (room) => room.room_type_id === inspected?.cell.room_type_id,
          )?.name ?? ''
        }
        currency={currency}
        onClose={() => setInspected(null)}
        onBulkUpdate={canManagePlans ? () => setBulkOpen(true) : undefined}
      />

      <RatePlanDialog
        open={planDialog.open}
        plan={planDialog.plan}
        saving={planMutations.createPlan.isPending || planMutations.updatePlan.isPending}
        onClose={() => setPlanDialog({ open: false, plan: null })}
        onSubmit={(input) => {
          const done = () => setPlanDialog({ open: false, plan: null });
          if (planDialog.plan) {
            planMutations.updatePlan.mutate(
              { id: planDialog.plan.id, input },
              { onSuccess: done },
            );
          } else {
            planMutations.createPlan.mutate(input, { onSuccess: done });
          }
        }}
      >
        {planDialog.plan && planWithRates.data && (
          <RoomRatesEditor
            rates={planWithRates.data.rates}
            roomTypes={roomTypes.data ?? []}
            onAdd={(input) =>
              rateMutations.createRate.mutate({
                rate_plan_id: planDialog.plan!.id,
                ...input,
              })
            }
            onUpdate={(id, input) =>
              rateMutations.updateRate.mutate({ id, input })
            }
            onDelete={(id) => rateMutations.deleteRate.mutate(id)}
          />
        )}
      </RatePlanDialog>

      <BulkRateDialog
        open={bulkOpen}
        plans={plans.data ?? []}
        roomTypes={roomTypes.data ?? []}
        saving={rateMutations.bulkUpsert.isPending}
        onClose={() => setBulkOpen(false)}
        onSubmit={(input) =>
          rateMutations.bulkUpsert.mutate(input, {
            onSuccess: () => setBulkOpen(false),
          })
        }
      />
    </Box>
  );
};

export default RatesPage;
