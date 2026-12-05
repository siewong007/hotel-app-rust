import React, { useMemo, useState } from 'react';
import { Card, CardContent, CardHeader, ToggleButton, ToggleButtonGroup } from '@mui/material';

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
import { useIsPhone } from '../../../hooks/useIsPhone';
import { formatHotelDate } from '../../../utils/date';
import { useTranslation } from '../../../i18n';
import type { RevenueDailyPoint } from '../types';

interface RevenueTrendChartProps {
  daily: RevenueDailyPoint[];
}

/** Two stacked charts sharing the stay-date axis — room nights sold (bars)
 *  on top, occupancy % (area line) below. Separating the units avoids the
 *  old dual-axis comparison that implied the series share a scale. */
const RevenueTrendChart: React.FC<RevenueTrendChartProps> = ({ daily }) => {
  const { t } = useTranslation('revenue');
  const isPhone = useIsPhone();
  const [phoneSeries, setPhoneSeries] = useState<'nights' | 'occupancy'>('nights');
  const isEmpty = daily.length === 0;
  const roomNightsKey = t('chart.roomNights');

  const nightsData = useMemo(
    () =>
      daily.map((p) => ({
        date: p.date,
        [roomNightsKey]: p.room_nights_sold,
        revenue: Number.parseFloat(p.room_revenue) || 0,
        adr: Number.parseFloat(p.adr) || 0,
      })),
    [daily, roomNightsKey],
  );

  const occupancySeries = useMemo(
    () => [
      {
        id: t('chart.occupancy'),
        data: daily.map((p) => ({
          x: p.date,
          y: Number.parseFloat(p.occupancy_rate) || 0,
        })),
      },
    ],
    [daily, t],
  );

  const tickBudget = useTickBudget();
  const dayTicks = useMemo(
    () => thinTicks(daily.map((p) => p.date), tickBudget),
    [daily, tickBudget],
  );

  return (
    <Card>
      <CardHeader title={t('chart.title')} subheader={t('chart.subtitle')} />
      <CardContent sx={{ display: 'grid', gap: 1.5 }}>
        <ChartStateGate isEmpty={isEmpty} emptyMessage={t('chart.empty')}>
          {isPhone && (
            <ToggleButtonGroup
              value={phoneSeries}
              exclusive
              fullWidth
              size="small"
              onChange={(_, next) => {
                if (next) setPhoneSeries(next);
              }}
              aria-label={t('chart.title')}
            >
              <ToggleButton value="nights" sx={{ minHeight: 40 }}>
                {t('chart.roomNights')}
              </ToggleButton>
              <ToggleButton value="occupancy" sx={{ minHeight: 40 }}>
                {t('chart.occupancy')}
              </ToggleButton>
            </ToggleButtonGroup>
          )}
          {(!isPhone || phoneSeries === 'nights') && (
            <HotelBarChart
              height={isPhone ? 210 : 170}
              data={nightsData}
              keys={[roomNightsKey]}
              indexBy="date"
              ariaLabel={t('chart.roomNightsAria')}
              axisBottom={{ format: fmtShortDate, tickValues: dayTicks }}
              axisLeft={{ format: fmtInt }}
              enableLabel={false}
              tooltip={({ indexValue, data: d }) => (
                <div>
                  <strong>{formatHotelDate(String(indexValue), String(indexValue))}</strong>
                  <div>{t('chart.tooltipRoomNights', { value: fmtInt(Number(d[roomNightsKey])) })}</div>
                  <div>{t('chart.tooltipRoomRevenue', { value: fmtMoney(Number(d.revenue)) })}</div>
                  <div>ADR: {fmtMoney(Number(d.adr))}</div>
                </div>
              )}
              margin={{ top: 8, right: 16, bottom: 28, left: 48 }}
            />
          )}
          {(!isPhone || phoneSeries === 'occupancy') && (
            <HotelLineChart
              height={isPhone ? 210 : 180}
              data={occupancySeries}
              ariaLabel={t('chart.occupancyAria')}
              yScale={{ type: 'linear', min: 0, max: 100, stacked: false }}
              axisBottom={{ format: fmtShortDate, tickValues: dayTicks }}
              axisLeft={{ format: (v) => fmtPct(Number(v), 0) }}
              enableArea
              areaOpacity={0.16}
              sliceTooltip={({ slice }) => (
                <div>
                  <strong>{formatHotelDate(String(slice.points[0]?.data.x), String(slice.points[0]?.data.x))}</strong>
                  <div>{t('chart.tooltipOccupancy', { value: fmtPct(Number(slice.points[0]?.data.y)) })}</div>
                </div>
              )}
              margin={{ top: 8, right: 16, bottom: 28, left: 48 }}
            />
          )}
        </ChartStateGate>
      </CardContent>
    </Card>
  );
};

export default RevenueTrendChart;
