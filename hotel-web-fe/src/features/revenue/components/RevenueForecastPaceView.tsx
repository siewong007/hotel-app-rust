import React, { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Card,
  CardContent,
  CardHeader,
  Skeleton,
  Stack,
  ToggleButton,
  ToggleButtonGroup,
  Typography,
} from '@mui/material';

import {
  ChartStateGate,
  HotelBarChart,
  HotelLineChart,
  fmtInt,
  fmtMoney,
  fmtPct,
  fmtShortDate,
  thinTicks,
  useTickBudget,
} from '../../../components/charts';
import EmptyState from '../../../components/common/EmptyState';
import { StatCard } from '../../../components/common/StatCard';
import { DataTable, type ColumnDef } from '../../../components/data-table/DataTable';
import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { formatNumber, useTranslation } from '../../../i18n';
import { formatCurrency } from '../../../utils/currency';
import { formatHotelDate } from '../../../utils/date';
import { formatStatusLabel } from '../../../utils/formatters';
import { useRevenueForecast, useRevenuePace } from '../hooks/useRevenueForecastPace';
import type {
  ForecastHorizonDays,
  RevenuePaceChannel,
  RevenuePaceRoomType,
} from '../types';

const HORIZON_OPTIONS: ForecastHorizonDays[] = [30, 60, 90];

const toNumber = (value: string): number => Number.parseFloat(value) || 0;

const RevenueForecastPaceView: React.FC = () => {
  const { t, tOr } = useTranslation('revenue');
  const isPhone = useIsPhone();
  const [days, setDays] = useState<ForecastHorizonDays>(30);

  const forecastQuery = useRevenueForecast(days);
  const paceQuery = useRevenuePace(days);

  const forecast = forecastQuery.data;
  const pace = paceQuery.data;
  const isLoading = forecastQuery.isLoading || paceQuery.isLoading;
  const isError = forecastQuery.isError || paceQuery.isError;
  const currency = forecast?.currency ?? pace?.currency ?? 'MYR';

  const otbRevenueKey = t('forecast.chartOtbRevenue');

  const revenueChartData = useMemo(
    () =>
      (forecast?.daily ?? []).map((day) => ({
        date: day.date,
        [otbRevenueKey]: toNumber(day.otb_revenue),
        roomsSold: day.rooms_sold,
        sellableRooms: day.sellable_rooms,
        blockedRooms: day.blocked_rooms,
        adr: toNumber(day.adr),
        revpar: toNumber(day.revpar),
      })),
    [forecast, otbRevenueKey],
  );

  const occupancySeries = useMemo(
    () => [
      {
        id: t('forecast.chartOccupancy'),
        data: (forecast?.daily ?? []).map((day) => ({
          x: day.date,
          y: toNumber(day.occupancy_pct),
        })),
      },
    ],
    [forecast, t],
  );

  const tickBudget = useTickBudget();
  const dayTicks = useMemo(
    () => thinTicks((forecast?.daily ?? []).map((day) => day.date), tickBudget),
    [forecast, tickBudget],
  );

  const roomTypeColumns = useMemo<ColumnDef<RevenuePaceRoomType>[]>(
    () => [
      {
        accessorKey: 'room_type_name',
        header: t('forecast.colRoomType'),
      },
      {
        id: 'otb',
        header: t('forecast.colOtb'),
        accessorFn: (row) => toNumber(row.otb_revenue),
        meta: { align: 'right' },
        cell: ({ row }) => (
          <Box sx={{ textAlign: 'right' }}>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {formatCurrency(toNumber(row.original.otb_revenue), currency)}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {t('forecast.paceCellMeta', {
                bookings: row.original.otb_bookings,
                nights: row.original.otb_room_nights,
              })}
            </Typography>
          </Box>
        ),
      },
      {
        id: 'pickup_7d',
        header: t('forecast.colPickup7d'),
        accessorFn: (row) => toNumber(row.pickup_7d_revenue),
        meta: { align: 'right' },
        cell: ({ row }) => (
          <Box sx={{ textAlign: 'right' }}>
            <Typography variant="body2">
              {formatCurrency(toNumber(row.original.pickup_7d_revenue), currency)}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {t('forecast.paceCellMeta', {
                bookings: row.original.pickup_7d_bookings,
                nights: row.original.pickup_7d_room_nights,
              })}
            </Typography>
          </Box>
        ),
      },
      {
        id: 'pickup_30d',
        header: t('forecast.colPickup30d'),
        accessorFn: (row) => toNumber(row.pickup_30d_revenue),
        meta: { align: 'right' },
        cell: ({ row }) => (
          <Box sx={{ textAlign: 'right' }}>
            <Typography variant="body2">
              {formatCurrency(toNumber(row.original.pickup_30d_revenue), currency)}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {t('forecast.paceCellMeta', {
                bookings: row.original.pickup_30d_bookings,
                nights: row.original.pickup_30d_room_nights,
              })}
            </Typography>
          </Box>
        ),
      },
    ],
    [currency, t],
  );

  const channelColumns = useMemo<ColumnDef<RevenuePaceChannel>[]>(
    () => [
      {
        id: 'channel',
        header: t('channels.colChannel'),
        accessorFn: (row) => row.channel_name,
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {row.original.channel_name}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {tOr(
                `channelTypes.${row.original.channel_type}`,
                formatStatusLabel(row.original.channel_type),
              )}
            </Typography>
          </Box>
        ),
      },
      {
        id: 'otb',
        header: t('forecast.colOtb'),
        accessorFn: (row) => toNumber(row.otb_revenue),
        meta: { align: 'right' },
        cell: ({ row }) => (
          <Box sx={{ textAlign: 'right' }}>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {formatCurrency(toNumber(row.original.otb_revenue), currency)}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {t('forecast.paceCellMeta', {
                bookings: row.original.otb_bookings,
                nights: row.original.otb_room_nights,
              })}
            </Typography>
          </Box>
        ),
      },
      {
        id: 'pickup_7d',
        header: t('forecast.colPickup7d'),
        accessorFn: (row) => toNumber(row.pickup_7d_revenue),
        meta: { align: 'right' },
        cell: ({ row }) => (
          <Box sx={{ textAlign: 'right' }}>
            <Typography variant="body2">
              {formatCurrency(toNumber(row.original.pickup_7d_revenue), currency)}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {t('forecast.paceCellMeta', {
                bookings: row.original.pickup_7d_bookings,
                nights: row.original.pickup_7d_room_nights,
              })}
            </Typography>
          </Box>
        ),
      },
      {
        id: 'pickup_30d',
        header: t('forecast.colPickup30d'),
        accessorFn: (row) => toNumber(row.pickup_30d_revenue),
        meta: { align: 'right' },
        cell: ({ row }) => (
          <Box sx={{ textAlign: 'right' }}>
            <Typography variant="body2">
              {formatCurrency(toNumber(row.original.pickup_30d_revenue), currency)}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {t('forecast.paceCellMeta', {
                bookings: row.original.pickup_30d_bookings,
                nights: row.original.pickup_30d_room_nights,
              })}
            </Typography>
          </Box>
        ),
      },
    ],
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [currency, t],
  );

  return (
    <Box sx={{ display: 'grid', gap: 2.5 }}>
      <Stack
        direction={{ xs: 'column', sm: 'row' }}
        spacing={1.5}
        sx={{ justifyContent: 'space-between', alignItems: { xs: 'flex-start', sm: 'center' } }}
      >
        <Box>
          <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
            {t('forecast.title')}
          </Typography>
          <Typography variant="body2" color="text.secondary">
            {forecast
              ? t('forecast.windowSubtitle', {
                  from: formatHotelDate(forecast.from),
                  to: formatHotelDate(forecast.to),
                  days: forecast.days,
                })
              : t('forecast.subtitle')}
          </Typography>
        </Box>
        <ToggleButtonGroup
          value={days}
          exclusive
          size="small"
          onChange={(_, next: ForecastHorizonDays | null) => {
            if (next !== null) setDays(next);
          }}
          aria-label={t('forecast.horizonAria')}
        >
          {HORIZON_OPTIONS.map((option) => (
            <ToggleButton key={option} value={option} sx={{ minWidth: 56 }}>
              {t('forecast.daysOption', { days: option })}
            </ToggleButton>
          ))}
        </ToggleButtonGroup>
      </Stack>

      {isLoading && (
        <Box sx={{ display: 'grid', gap: 2 }}>
          <Skeleton variant="rounded" height={120} />
          <Skeleton variant="rounded" height={320} />
        </Box>
      )}

      {isError && (
        <Alert
          severity="error"
          action={
            <Button
              color="inherit"
              size="small"
              onClick={() => {
                void forecastQuery.refetch();
                void paceQuery.refetch();
              }}
            >
              {t('common:state.retry')}
            </Button>
          }
        >
          {t('forecast.loadError')}
        </Alert>
      )}

      {!isLoading && !isError && forecast && pace && forecast.daily.length === 0 && (
        <EmptyState
          title={t('forecast.emptyTitle')}
          description={t('forecast.emptyDescription')}
        />
      )}

      {!isLoading && !isError && forecast && pace && forecast.daily.length > 0 && (
        <>
          <Box
            sx={{
              display: 'grid',
              gridTemplateColumns: {
                xs: 'repeat(2, minmax(0, 1fr))',
                sm: 'repeat(3, minmax(0, 1fr))',
                lg: 'repeat(6, minmax(0, 1fr))',
              },
              gap: { xs: 1.5, sm: 2 },
            }}
          >
            <StatCard
              title={t('forecast.kpiOccupancy')}
              value={`${formatNumber(toNumber(forecast.avg_occupancy_pct), {
                minimumFractionDigits: 1,
                maximumFractionDigits: 1,
              })}%`}
              subtitle={t('forecast.kpiOccupancySubtitle', {
                sold: forecast.total_room_nights,
                sellable: forecast.total_sellable_room_nights,
              })}
            />
            <StatCard
              title={t('forecast.kpiOtbRevenue')}
              value={formatCurrency(toNumber(forecast.total_otb_revenue), currency)}
              subtitle={t('forecast.kpiOtbBookings', { count: pace.otb.bookings })}
            />
            <StatCard
              title={t('kpi.adr')}
              value={formatCurrency(toNumber(forecast.avg_adr), currency)}
              subtitle={t('kpi.adrSubtitle')}
            />
            <StatCard
              title={t('kpi.revpar')}
              value={formatCurrency(toNumber(forecast.avg_revpar), currency)}
              subtitle={t('kpi.revparSubtitle')}
            />
            <StatCard
              title={t('forecast.kpiPickup7d')}
              value={formatCurrency(toNumber(pace.pickup_7d.revenue), currency)}
              subtitle={t('forecast.pickupSubtitle', {
                bookings: pace.pickup_7d.bookings,
                nights: pace.pickup_7d.room_nights,
              })}
            />
            <StatCard
              title={t('forecast.kpiPickup30d')}
              value={formatCurrency(toNumber(pace.pickup_30d.revenue), currency)}
              subtitle={t('forecast.pickupSubtitle', {
                bookings: pace.pickup_30d.bookings,
                nights: pace.pickup_30d.room_nights,
              })}
            />
          </Box>

          <Box
            sx={{
              display: 'grid',
              gridTemplateColumns: { xs: '1fr', lg: '1fr 1fr' },
              gap: 2,
            }}
          >
            <Card>
              <CardHeader
                title={t('forecast.revenueChartTitle')}
                subheader={t('forecast.revenueChartSubtitle')}
              />
              <CardContent>
                <ChartStateGate isEmpty={revenueChartData.length === 0} emptyMessage={t('forecast.emptyTitle')}>
                  <HotelBarChart
                    height={isPhone ? 220 : 250}
                    data={revenueChartData}
                    keys={[otbRevenueKey]}
                    indexBy="date"
                    ariaLabel={t('forecast.revenueChartAria')}
                    axisBottom={{ format: fmtShortDate, tickValues: dayTicks }}
                    axisLeft={{ format: fmtMoney }}
                    enableLabel={false}
                    tooltip={({ indexValue, data: d }) => (
                      <div>
                        <strong>{formatHotelDate(String(indexValue), String(indexValue))}</strong>
                        <div>{t('forecast.tooltipRevenue', { value: formatCurrency(Number(d[otbRevenueKey]), currency) })}</div>
                        <div>
                          {t('forecast.tooltipSold', {
                            sold: fmtInt(Number(d.roomsSold)),
                            sellable: fmtInt(Number(d.sellableRooms)),
                          })}
                        </div>
                        <div>{t('forecast.tooltipAdr', { value: formatCurrency(Number(d.adr), currency) })}</div>
                      </div>
                    )}
                    margin={{ top: 8, right: 16, bottom: 28, left: 60 }}
                  />
                </ChartStateGate>
              </CardContent>
            </Card>

            <Card>
              <CardHeader
                title={t('forecast.occupancyChartTitle')}
                subheader={t('forecast.occupancyChartSubtitle')}
              />
              <CardContent>
                <ChartStateGate isEmpty={forecast.daily.length === 0} emptyMessage={t('forecast.emptyTitle')}>
                  <HotelLineChart
                    height={isPhone ? 220 : 250}
                    data={occupancySeries}
                    ariaLabel={t('forecast.occupancyChartAria')}
                    yScale={{ type: 'linear', min: 0, max: 100, stacked: false }}
                    axisBottom={{ format: fmtShortDate, tickValues: dayTicks }}
                    axisLeft={{ format: (v) => fmtPct(Number(v), 0) }}
                    enableArea
                    areaOpacity={0.16}
                    sliceTooltip={({ slice }) => (
                      <div>
                        <strong>
                          {formatHotelDate(
                            String(slice.points[0]?.data.x),
                            String(slice.points[0]?.data.x),
                          )}
                        </strong>
                        <div>
                          {t('chart.tooltipOccupancy', {
                            value: fmtPct(Number(slice.points[0]?.data.y)),
                          })}
                        </div>
                      </div>
                    )}
                    margin={{ top: 8, right: 16, bottom: 28, left: 48 }}
                  />
                </ChartStateGate>
              </CardContent>
            </Card>
          </Box>

          <Box
            sx={{
              display: 'grid',
              gridTemplateColumns: { xs: '1fr', lg: '1fr 1fr' },
              gap: 2,
            }}
          >
            <Card>
              <CardHeader
                title={t('forecast.roomTypePaceTitle')}
                subheader={t('forecast.paceTableSubtitle')}
              />
              <CardContent sx={{ px: { xs: 0, sm: 2 }, '&:last-child': { pb: { xs: 1, sm: 2 } } }}>
                <DataTable
                  data={pace.by_room_type}
                  columns={roomTypeColumns}
                  getRowId={(row) => String(row.room_type_id)}
                  tableProps={{ size: 'small' }}
                  containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
                  emptyMessage={
                    <Typography color="text.secondary" sx={{ px: 2 }}>
                      {t('forecast.paceEmpty')}
                    </Typography>
                  }
                  mobileCardFlush
                  renderMobileCard={(row) => (
                    <MobileCardRow
                      title={row.room_type_name}
                      subtitle={t('forecast.mobileOtbLine', {
                        revenue: formatCurrency(toNumber(row.otb_revenue), currency),
                        nights: row.otb_room_nights,
                      })}
                      meta={t('forecast.mobilePickupLine', {
                        p7: formatCurrency(toNumber(row.pickup_7d_revenue), currency),
                        p30: formatCurrency(toNumber(row.pickup_30d_revenue), currency),
                      })}
                    />
                  )}
                />
              </CardContent>
            </Card>

            <Card>
              <CardHeader
                title={t('forecast.channelPaceTitle')}
                subheader={t('forecast.paceTableSubtitle')}
              />
              <CardContent sx={{ px: { xs: 0, sm: 2 }, '&:last-child': { pb: { xs: 1, sm: 2 } } }}>
                <DataTable
                  data={pace.by_channel}
                  columns={channelColumns}
                  getRowId={(row) => String(row.channel_id ?? `direct-${row.channel_name}`)}
                  tableProps={{ size: 'small' }}
                  containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
                  emptyMessage={
                    <Typography color="text.secondary" sx={{ px: 2 }}>
                      {t('forecast.paceEmpty')}
                    </Typography>
                  }
                  mobileCardFlush
                  renderMobileCard={(row) => (
                    <MobileCardRow
                      title={row.channel_name}
                      subtitle={tOr(
                        `channelTypes.${row.channel_type}`,
                        formatStatusLabel(row.channel_type),
                      )}
                      meta={t('forecast.mobilePickupLine', {
                        p7: formatCurrency(toNumber(row.pickup_7d_revenue), currency),
                        p30: formatCurrency(toNumber(row.pickup_30d_revenue), currency),
                      })}
                      status={
                        <Typography variant="body2" sx={{ fontWeight: 700 }}>
                          {formatCurrency(toNumber(row.otb_revenue), currency)}
                        </Typography>
                      }
                    />
                  )}
                />
              </CardContent>
            </Card>
          </Box>
        </>
      )}
    </Box>
  );
};

export default RevenueForecastPaceView;
