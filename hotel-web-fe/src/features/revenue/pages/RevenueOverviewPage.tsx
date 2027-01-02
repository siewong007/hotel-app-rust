import React, { useMemo, useState } from 'react';
import { Alert, Box, Button, Skeleton, Stack, Typography } from '@mui/material';
import DownloadIcon from '@mui/icons-material/Download';
import PictureAsPdfIcon from '@mui/icons-material/PictureAsPdf';

import { ResponsiveTabs, type ResponsiveTabItem } from '../../../components';
import EmptyState from '../../../components/common/EmptyState';
import PageHeader from '../../../components/common/PageHeader';
import { addLocalDays, formatLocalDate, formatHotelDate } from '../../../utils/date';
import { getHotelSettings } from '../../../utils/hotelSettings';
import { downloadCsvBlob, exportSafeCsvBytes } from '../../../wasm/csvClient';
import { downloadPdfBlob, renderTableReportPdf } from '../../../wasm/pdfClient';
import { useTranslation } from '../../../i18n';
import ChannelMixTable from '../components/ChannelMixTable';
import RevenueFilters from '../components/RevenueFilters';
import RevenueForecastPaceView from '../components/RevenueForecastPaceView';
import RevenueKpiGrid from '../components/RevenueKpiGrid';
import RevenueTrendChart from '../components/RevenueTrendChart';
import { useRevenueOverview } from '../hooks/useRevenueOverview';
import type { RevenueOverviewParams } from '../types';

type RevenueTab = 'overview' | 'forecast';

const defaultRange = () => ({
  from: formatLocalDate(addLocalDays(new Date(), -29)),
  to: formatLocalDate(new Date()),
});

const RevenueOverviewPage: React.FC = () => {
  const { t } = useTranslation('revenue');
  const [tab, setTab] = useState<RevenueTab>('overview');
  const [filters, setFilters] = useState<RevenueOverviewParams>(defaultRange);
  const overview = useRevenueOverview(filters, tab === 'overview');
  const data = overview.data;
  const isEmpty = useMemo(
    () => data !== undefined && data.daily.length === 0 && data.channels.length === 0,
    [data],
  );
  const tabs: ResponsiveTabItem[] = useMemo(
    () => [
      { value: 'overview', label: t('tabs.overview') },
      { value: 'forecast', label: t('tabs.forecastPace') },
    ],
    [t],
  );

  const handleExportRevenueCsv = async () => {
    if (!data) return;
    const rows: string[][] = [
      ['Section', 'Date / Channel', 'Metric 1', 'Metric 2', `Amount (${data.currency})`],
      ['KPI', t('kpi.roomRevenue'), `${data.kpis.room_nights_sold} nights`, '', data.kpis.room_revenue],
      ['KPI', t('kpi.occupancy'), '', '', `${data.kpis.occupancy_rate}%`],
      ['KPI', t('kpi.adr'), '', '', data.kpis.adr],
      ['KPI', t('kpi.revpar'), '', '', data.kpis.revpar],
      ['KPI', t('kpi.directShare'), '', '', `${data.kpis.direct_share}%`],
      ...data.daily.map((d) => [
        'Daily',
        d.date,
        `Occ ${d.occupancy_rate}%`,
        `Nights ${d.room_nights_sold}`,
        d.room_revenue,
      ]),
      ...data.channels.map((c) => [
        'Channel',
        c.channel_name,
        `Bookings ${c.bookings}`,
        `Share ${c.share_pct}%`,
        c.net_revenue,
      ]),
    ];
    const bytes = await exportSafeCsvBytes(rows, { includeBom: true });
    downloadCsvBlob(bytes, `revenue-overview-${data.range.from}-${data.range.to}.csv`);
  };

  const handleExportRevenuePdf = async () => {
    if (!data) return;
    const hotel = getHotelSettings();
    const spec = {
      orientation: 'portrait' as const,
      title: `${hotel.hotel_name} - ${t('overview.title')}`,
      subtitle_lines: [
        {
          text: `${formatHotelDate(data.range.from)} - ${formatHotelDate(data.range.to)}`,
          size: 9.5,
        },
      ],
      sections: [
        {
          heading: t('overview.title'),
          show_head: true,
          head: [t('common:field.name'), t('common:field.amount')],
          body: [
            [t('kpi.roomRevenue'), `${data.currency} ${data.kpis.room_revenue}`],
            [t('kpi.occupancy'), `${data.kpis.occupancy_rate}%`],
            [t('kpi.adr'), `${data.currency} ${data.kpis.adr}`],
            [t('kpi.revpar'), `${data.currency} ${data.kpis.revpar}`],
            [t('kpi.directShare'), `${data.kpis.direct_share}%`],
          ],
          columns: [{ align: 'left' as const }, { width_mm: 40, align: 'right' as const, bold: true }],
        },
        ...(data.daily.length > 0
          ? [
              {
                heading: t('chart.title'),
                show_head: true,
                head: [
                  t('common:field.date'),
                  t('channels.colNetRevenue'),
                  t('kpi.occupancy'),
                  t('kpi.adr'),
                ],
                body: data.daily.map((d) => [
                  formatHotelDate(d.date),
                  `${data.currency} ${d.room_revenue}`,
                  `${d.occupancy_rate}%`,
                  `${d.room_nights_sold}`,
                ]),
                columns: [
                  { align: 'left' as const },
                  { width_mm: 36, align: 'right' as const, bold: true },
                  { width_mm: 24, align: 'right' as const },
                  { width_mm: 24, align: 'right' as const },
                ],
              },
            ]
          : []),
        ...(data.channels.length > 0
          ? [
              {
                heading: t('channels.title'),
                show_head: true,
                head: [
                  t('channels.colChannel'),
                  t('channels.colBookings'),
                  t('channels.colShare'),
                  t('channels.colNetRevenue'),
                ],
                body: data.channels.map((c) => [
                  c.channel_name,
                  String(c.bookings),
                  `${c.share_pct}%`,
                  `${data.currency} ${c.net_revenue}`,
                ]),
                columns: [
                  { align: 'left' as const },
                  { width_mm: 24, align: 'right' as const },
                  { width_mm: 24, align: 'right' as const },
                  { width_mm: 36, align: 'right' as const, bold: true },
                ],
              },
            ]
          : []),
      ],
      footer_template: `${hotel.hotel_name} · {page} / {total}`,
    };
    const bytes = await renderTableReportPdf(spec);
    downloadPdfBlob(bytes, `revenue-overview-${data.range.from}-${data.range.to}.pdf`);
  };

  return (
    <Box>
      <PageHeader
        title={t('overview.title')}
        subtitle={
          tab === 'overview' && data
            ? t('overview.rangeSubtitle', {
                from: formatHotelDate(data.range.from),
                to: formatHotelDate(data.range.to),
                prevFrom: formatHotelDate(data.previous_period.from),
                prevTo: formatHotelDate(data.previous_period.to),
              })
            : t('overview.subtitle')
        }
        actions={
          tab === 'overview' ? (
            <Stack direction="row" spacing={1}>
              <Button
                size="small"
                variant="outlined"
                startIcon={<DownloadIcon />}
                disabled={!data || isEmpty}
                onClick={() => void handleExportRevenueCsv()}
              >
                {t('common:actions.exportCsv')}
              </Button>
              <Button
                size="small"
                variant="outlined"
                startIcon={<PictureAsPdfIcon />}
                disabled={!data || isEmpty}
                onClick={() => void handleExportRevenuePdf()}
              >
                {t('common:actions.exportPdf')}
              </Button>
            </Stack>
          ) : undefined
        }
      />

      <Box sx={{ mb: 2 }}>
        <ResponsiveTabs
          tabs={tabs}
          value={tab}
          onChange={(next) => setTab(next as RevenueTab)}
          ariaLabel={t('tabs.aria')}
        />
      </Box>

      {tab === 'forecast' ? (
        <RevenueForecastPaceView />
      ) : (
        <>
          <RevenueFilters value={filters} onChange={setFilters} />

          {overview.isLoading && (
            <Box sx={{ display: 'grid', gap: 2 }}>
              <Skeleton variant="rounded" height={120} />
              <Skeleton variant="rounded" height={300} />
            </Box>
          )}

          {overview.isError && (
            <Alert
              severity="error"
              action={
                <Button color="inherit" size="small" onClick={() => overview.refetch()}>
                  {t('common:state.retry')}
                </Button>
              }
            >
              {t('overview.loadError')}
            </Alert>
          )}

          {data && isEmpty && (
            <EmptyState
              title={t('overview.emptyTitle')}
              description={t('overview.emptyDescription')}
            />
          )}

          {data && !isEmpty && (
            <>
              <RevenueKpiGrid
                kpis={data.kpis}
                deltas={data.deltas_pct}
                currency={data.currency}
              />
              <Box
                sx={{
                  display: 'grid',
                  gridTemplateColumns: { xs: '1fr', lg: '3fr 2fr' },
                  gap: 2,
                }}
              >
                <RevenueTrendChart daily={data.daily} />
                <ChannelMixTable channels={data.channels} />
              </Box>
              <Typography variant="caption" color="text.secondary" sx={{ mt: 2, display: 'block' }}>
                {t('overview.methodology')}
              </Typography>
            </>
          )}
        </>
      )}
    </Box>
  );
};

export default RevenueOverviewPage;
