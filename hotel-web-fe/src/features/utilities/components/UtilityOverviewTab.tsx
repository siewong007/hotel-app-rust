import React, { useMemo } from 'react';
import {
  Box,
  Grid,
  MenuItem,
  Paper,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import BarChartIcon from '@mui/icons-material/BarChart';
import type { UtilityAnalyticsResponse } from '../../../api/utilities.service';
import { EmptyState, StatCard } from '../../../components';
import { HotelBarChart } from '../../../components/charts/HotelBarChart';
import { HotelLineChart } from '../../../components/charts/HotelLineChart';
import { useCurrency } from '../../../hooks/useCurrency';
import { useTranslation } from '../../../i18n';
import { toMoneyNumber } from '../../../utils/money';
import { UTILITY_TYPE_COLORS } from '../constants';

interface UtilityOverviewTabProps {
  analytics: UtilityAnalyticsResponse | undefined;
  months: number;
  onMonthsChange: (months: number) => void;
}

export const UtilityOverviewTab: React.FC<UtilityOverviewTabProps> = ({
  analytics,
  months,
  onMonthsChange,
}) => {
  const { t, tOr } = useTranslation('utilities');
  const { format: formatCurrency } = useCurrency();

  const { barData, barKeys, typeLabels } = useMemo(() => {
    const series = analytics?.monthly_series ?? [];
    const seenTypes = new Set<string>();
    for (const point of series) {
      for (const item of point.by_utility_type) {
        seenTypes.add(item.utility_type);
      }
    }
    const keys = Array.from(seenTypes);
    const labels: Record<string, string> = {};
    for (const key of keys) {
      labels[key] = tOr(`types.${key}`, key);
    }

    const rows = series.map((point) => {
      const datum: Record<string, string | number> = { month: point.month };
      for (const key of keys) {
        datum[key] = 0;
      }
      for (const item of point.by_utility_type) {
        datum[item.utility_type] = toMoneyNumber(item.total_cost);
      }
      return datum;
    });

    return { barData: rows, barKeys: keys, typeLabels: labels };
  }, [analytics, tOr]);

  const cporLineData = useMemo(() => {
    const series = analytics?.monthly_series ?? [];
    if (series.length === 0) return [];
    return [
      {
        id: t('charts.cporLabel'),
        data: series.map((point) => ({
          x: point.month,
          y: toMoneyNumber(point.cpor),
        })),
      },
    ];
  }, [analytics, t]);

  const hasChartData = (analytics?.monthly_series.length ?? 0) > 0 && barKeys.length > 0;

  return (
    <Stack spacing={2.5}>
      <Stack
        direction="row"
        useFlexGap
        sx={{ justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 1.5 }}
      >
        <Grid container spacing={1.5} sx={{ flex: 1 }}>
          <Grid size={{ xs: 12, sm: 4 }}>
            <StatCard
              title={t('charts.totalKwh')}
              value={Number(analytics?.total_kwh ?? 0).toLocaleString()}
              subtitle={t('charts.kwhPerNight', {
                value: Number(analytics?.kwh_per_occupied_night ?? 0).toFixed(2),
              })}
              color="var(--hotel-warning)"
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <StatCard
              title={t('charts.totalM3')}
              value={Number(analytics?.total_m3 ?? 0).toLocaleString()}
              subtitle={t('charts.m3PerNight', {
                value: Number(analytics?.m3_per_occupied_night ?? 0).toFixed(2),
              })}
              color="var(--hotel-info)"
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <StatCard
              title={t('charts.occupiedNights')}
              value={(analytics?.total_occupied_nights ?? 0).toLocaleString()}
              subtitle={t('kpi.cporHint', {
                nights: analytics?.total_occupied_nights ?? 0,
              })}
              color="var(--hotel-primary)"
            />
          </Grid>
        </Grid>

        <TextField
          select
          size="small"
          label={t('monthsWindow.label')}
          value={String(months)}
          onChange={(e) => onMonthsChange(Number(e.target.value))}
          sx={{ minWidth: 165 }}
        >
          <MenuItem value="3">{t('monthsWindow.3')}</MenuItem>
          <MenuItem value="6">{t('monthsWindow.6')}</MenuItem>
          <MenuItem value="12">{t('monthsWindow.12')}</MenuItem>
        </TextField>
      </Stack>

      <Grid container spacing={2}>
        <Grid size={{ xs: 12, lg: 7 }}>
          <Paper sx={{ p: 2.5, height: '100%' }}>
            <Typography variant="subtitle1" component="h2" sx={{ fontWeight: 700, mb: 1.5 }}>
              {t('charts.monthlyCostByType')}
            </Typography>
            {hasChartData ? (
              <HotelBarChart
                height={290}
                data={barData}
                keys={barKeys}
                indexBy="month"
                groupMode="stacked"
                colors={({ id }) => UTILITY_TYPE_COLORS[String(id)] ?? 'var(--hotel-primary)'}
                valueFormat={(value) => formatCurrency(Number(value))}
                margin={{ top: 12, right: 20, bottom: 36, left: 64 }}
                legends={[
                  {
                    dataFrom: 'keys',
                    anchor: 'top-right',
                    direction: 'row',
                    translateY: -12,
                    itemWidth: 88,
                    itemHeight: 16,
                    symbolSize: 10,
                  },
                ]}
                tooltip={({ id, value, indexValue }) => (
                  <Paper sx={{ px: 1.25, py: 0.75, boxShadow: 2 }}>
                    <Typography variant="caption" sx={{ fontWeight: 700, display: 'block' }}>
                      {`${indexValue} · ${typeLabels[String(id)] ?? String(id)}`}
                    </Typography>
                    <Typography variant="caption">
                      {formatCurrency(Number(value))}
                    </Typography>
                  </Paper>
                )}
              />
            ) : (
              <EmptyState icon={<BarChartIcon />} title={t('charts.noData')} />
            )}
          </Paper>
        </Grid>

        <Grid size={{ xs: 12, lg: 5 }}>
          <Paper sx={{ p: 2.5, height: '100%' }}>
            <Typography variant="subtitle1" component="h2" sx={{ fontWeight: 700, mb: 1.5 }}>
              {t('charts.cporTrend')}
            </Typography>
            {cporLineData.length > 0 ? (
              <HotelLineChart
                height={290}
                data={cporLineData}
                enableArea
                areaOpacity={0.14}
                yFormat={(value) => formatCurrency(Number(value))}
                margin={{ top: 12, right: 20, bottom: 36, left: 64 }}
              />
            ) : (
              <EmptyState icon={<BarChartIcon />} title={t('charts.noData')} />
            )}
          </Paper>
        </Grid>
      </Grid>

      {(analytics?.by_utility_type.length ?? 0) > 0 && (
        <Paper sx={{ p: 2.5 }}>
          <Typography variant="subtitle1" component="h2" sx={{ fontWeight: 700, mb: 1.5 }}>
            {t('charts.consumptionSummary')}
          </Typography>
          <Grid container spacing={1.5}>
            {analytics!.by_utility_type.map((row) => (
              <Grid key={row.utility_type} size={{ xs: 12, sm: 6, md: 4 }}>
                <Box
                  sx={{
                    p: 1.5,
                    borderRadius: 1.5,
                    border: '1px solid var(--hotel-border-subtle)',
                    borderLeft: `4px solid ${UTILITY_TYPE_COLORS[row.utility_type] ?? 'var(--hotel-primary)'}`,
                  }}
                >
                  <Typography variant="body2" sx={{ fontWeight: 700 }}>
                    {tOr(`types.${row.utility_type}`, row.utility_type)}
                  </Typography>
                  <Typography variant="h6" component="div" sx={{ fontWeight: 800, mt: 0.25 }}>
                    {formatCurrency(toMoneyNumber(row.total_cost))}
                  </Typography>
                  <Typography variant="caption" color="text.secondary">
                    {`${Number(row.consumption).toLocaleString()} ${row.unit ?? ''}`.trim()}
                  </Typography>
                </Box>
              </Grid>
            ))}
          </Grid>
        </Paper>
      )}
    </Stack>
  );
};
