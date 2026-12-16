import CloseIcon from "@mui/icons-material/Close";
import {
  Alert,
  Box,
  Chip,
  Divider,
  Drawer,
  IconButton,
  LinearProgress,
  Paper,
  Skeleton,
  Stack,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  ToggleButton,
  ToggleButtonGroup,
  Typography,
} from "@mui/material";
import { useMemo, useState } from "react";
import { HotelLineChart } from "../../../components/charts/HotelLineChart";
import { MobileCardRow } from "../../../components/data-table/MobileCardRow";
import { TableScroll } from "../../../components/data-table/TableScroll";
import { useIsPhone } from "../../../hooks/useIsPhone";
import { useTranslation } from "../../../i18n";
import { getQueryErrorMessage } from "../../../api/queryConfig";
import { useCampaignPerformance } from "../hooks/usePromotionAdmin";
import type { Promotion } from "../types";
import { formatCurrencyAmount, formatPromotionDate } from "../utils";

interface CampaignPerformanceDrawerProps {
  promotion: Promotion | null;
  open: boolean;
  onClose: () => void;
}

function Metric({
  label,
  value,
  hint,
}: {
  label: string;
  value: string;
  hint?: string;
}) {
  return (
    <Box>
      <Typography variant="caption" sx={{ color: "text.secondary" }}>
        {label}
      </Typography>
      <Typography variant="h6" sx={{ fontWeight: 700, lineHeight: 1.2 }}>
        {value}
      </Typography>
      {hint ? (
        <Typography variant="caption" sx={{ color: "text.secondary" }}>
          {hint}
        </Typography>
      ) : null}
    </Box>
  );
}

/** Per-campaign funnel and redemption economics — every figure comes from
 *  voucher and voucher_redemption rows, so a campaign with no activity shows
 *  real zeroes rather than fabricated reach metrics. */
export function CampaignPerformanceDrawer({
  promotion,
  open,
  onClose,
}: CampaignPerformanceDrawerProps) {
  const { t } = useTranslation('promotions');
  const isPhone = useIsPhone();
  const [seriesMode, setSeriesMode] = useState<'both' | 'discounts' | 'redemptions'>('both');
  const query = useCampaignPerformance(promotion?.id ?? null, open);
  const performance = query.data;
  const currency = performance?.currency ?? promotion?.currency ?? "USD";
  const money = (amount: number) => formatCurrencyAmount(amount, currency);

  const budgetCap = performance?.budget_cap ?? promotion?.budget_cap ?? null;
  const budgetSpent = performance?.budget_spent ?? promotion?.budget_spent ?? 0;
  const budgetPct =
    performance?.budget_utilization_pct ??
    (budgetCap != null && budgetCap > 0
      ? Math.round((budgetSpent / budgetCap) * 1000) / 10
      : null);

  const dailySeries = useMemo(() => {
    const rows = performance?.daily_series ?? [];
    if (rows.length === 0) return [];
    const labels = rows.map((row) => formatPromotionDate(row.date) ?? row.date);
    const discountSeries = {
      id: t('perf.seriesDiscounts'),
      data: rows.map((row, idx) => ({ x: labels[idx], y: row.discount_total })),
    };
    const redemptionSeries = {
      id: t('perf.seriesRedemptions'),
      data: rows.map((row, idx) => ({ x: labels[idx], y: row.redemptions })),
    };
    if (seriesMode === 'discounts') return [discountSeries];
    if (seriesMode === 'redemptions') return [redemptionSeries];
    return [discountSeries, redemptionSeries];
  }, [performance?.daily_series, seriesMode, t]);

  return (
    <Drawer
      anchor="right"
      open={open}
      onClose={onClose}
      slotProps={{ paper: { sx: { width: { xs: "100%", sm: 420 } } } }}
    >
      <Stack
        direction="row"
        sx={{
          alignItems: "center",
          justifyContent: "space-between",
          px: 2,
          py: 1.5,
        }}
      >
        <Box sx={{ minWidth: 0 }}>
          <Typography variant="h6" sx={{ fontWeight: 700 }} noWrap>
            {t('perf.title')}
          </Typography>
          <Typography variant="caption" sx={{ color: "text.secondary" }} noWrap>
            {promotion?.name}
          </Typography>
        </Box>
        <IconButton onClick={onClose} aria-label={t('perf.close')}>
          <CloseIcon />
        </IconButton>
      </Stack>
      <Divider />
      <Box sx={{ px: 2, pt: 2, pb: 'calc(16px + var(--sab, 0px))', overflowY: "auto" }}>
        {query.isLoading ? (
          <Stack spacing={1.5}>
            <Skeleton variant="rounded" height={88} />
            <Skeleton variant="rounded" height={120} />
            <Skeleton variant="rounded" height={120} />
          </Stack>
        ) : query.error ? (
          <Alert severity="error">
            {getQueryErrorMessage(
              query.error,
              t('perf.loadError'),
            )}
          </Alert>
        ) : performance ? (
          <Stack spacing={2.5}>
            <Paper variant="outlined" sx={{ p: 1.5, bgcolor: 'var(--hotel-surface-sunken)' }}>
              <Stack direction="row" sx={{ justifyContent: 'space-between', alignItems: 'center', mb: 0.75 }}>
                <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                  {t('perf.budgetBurn')}
                </Typography>
                {budgetPct != null ? (
                  <Chip
                    size="small"
                    color={budgetPct >= 100 ? 'error' : budgetPct >= 80 ? 'warning' : 'success'}
                    label={t('perf.budgetUtilization', { pct: Math.round(budgetPct) })}
                  />
                ) : (
                  <Chip size="small" variant="outlined" label={t('perf.noBudgetCap')} />
                )}
              </Stack>
              <Typography variant="body2" sx={{ fontWeight: 600 }}>
                {budgetCap != null
                  ? t('perf.budgetSpentOfCap', {
                      spent: money(budgetSpent),
                      cap: money(budgetCap),
                    })
                  : t('perf.budgetSpentOnly', { spent: money(budgetSpent) })}
              </Typography>
              {budgetPct != null ? (
                <LinearProgress
                  variant="determinate"
                  value={Math.min(100, Math.max(0, budgetPct))}
                  color={budgetPct >= 100 ? 'error' : budgetPct >= 80 ? 'warning' : 'primary'}
                  aria-label={t('perf.budgetUtilization', { pct: Math.round(budgetPct) })}
                  sx={{ mt: 1, height: 7, borderRadius: 99 }}
                />
              ) : null}
            </Paper>

            <Box>
              <Stack
                direction="row"
                sx={{ justifyContent: 'space-between', alignItems: 'center', mb: 1, gap: 1, flexWrap: 'wrap' }}
              >
                <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                  {t('perf.dailyTrend')}
                </Typography>
                <ToggleButtonGroup
                  size="small"
                  exclusive
                  value={seriesMode}
                  onChange={(_, next) => {
                    if (next) setSeriesMode(next);
                  }}
                  aria-label={t('perf.dailyTrend')}
                >
                  <ToggleButton value="both">{t('perf.modeBoth')}</ToggleButton>
                  <ToggleButton value="discounts">{t('perf.modeDiscounts')}</ToggleButton>
                  <ToggleButton value="redemptions">{t('perf.modeRedemptions')}</ToggleButton>
                </ToggleButtonGroup>
              </Stack>
              {dailySeries.length === 0 ? (
                <Typography variant="body2" sx={{ color: 'text.secondary' }}>
                  {t('perf.noDailySeries')}
                </Typography>
              ) : (
                <HotelLineChart
                  height={210}
                  data={dailySeries}
                  margin={{ top: 14, right: 16, bottom: 32, left: 52 }}
                  axisBottom={{ tickRotation: -25 }}
                  legends={[
                    {
                      anchor: 'top-left',
                      direction: 'row',
                      translateY: -12,
                      itemWidth: 105,
                      itemHeight: 16,
                      symbolSize: 10,
                    },
                  ]}
                />
              )}
            </Box>

            <Box>
              <Typography
                variant="subtitle2"
                sx={{ fontWeight: 700, mb: 1 }}
              >
                {t('perf.funnel')}
              </Typography>
              <Stack
                direction="row"
                spacing={1}
                useFlexGap
                sx={{ flexWrap: "wrap" }}
              >
                <Chip size="small" label={t('perf.funnelIssued', { count: performance.vouchers.total })} />
                <Chip
                  size="small"
                  variant="outlined"
                  label={t('perf.funnelGuestClaims', { count: performance.vouchers.guest_claims })}
                />
                <Chip
                  size="small"
                  variant="outlined"
                  label={t('perf.funnelAdminIssued', { count: performance.vouchers.admin_issues })}
                />
                <Chip
                  size="small"
                  variant="outlined"
                  label={t('perf.funnelAvailable', { count: performance.vouchers.available })}
                />
                <Chip
                  size="small"
                  variant="outlined"
                  label={t('perf.funnelRedeemed', { count: performance.vouchers.redeemed })}
                />
                {performance.vouchers.revoked > 0 ? (
                  <Chip
                    size="small"
                    variant="outlined"
                    color="error"
                    label={t('perf.funnelRevoked', { count: performance.vouchers.revoked })}
                  />
                ) : null}
                {performance.vouchers.expired > 0 ? (
                  <Chip
                    size="small"
                    variant="outlined"
                    label={t('perf.funnelExpired', { count: performance.vouchers.expired })}
                  />
                ) : null}
              </Stack>
            </Box>

            <Box>
              <Typography
                variant="subtitle2"
                sx={{ fontWeight: 700, mb: 1 }}
              >
                {t('perf.redemptions')}
              </Typography>
              <Box
                sx={{
                  display: "grid",
                  gridTemplateColumns: "1fr 1fr",
                  gap: 1.5,
                }}
              >
                <Metric
                  label={t('perf.applied')}
                  value={String(performance.redemptions.applied)}
                  hint={
                    performance.redemptions.reversed > 0
                      ? t('perf.reversedHint', { count: performance.redemptions.reversed })
                      : undefined
                  }
                />
                <Metric
                  label={t('perf.conversion')}
                  value={
                    performance.redemptions.conversion_rate != null
                      ? `${Math.round(performance.redemptions.conversion_rate * 100)}%`
                      : "—"
                  }
                  hint={t('perf.conversionHint')}
                />
                <Metric
                  label={t('perf.grossBooked')}
                  value={money(performance.redemptions.gross_subtotal)}
                />
                <Metric
                  label={t('perf.discountGiven')}
                  value={money(performance.redemptions.discount_amount)}
                />
                <Metric
                  label={t('perf.netRevenue')}
                  value={money(performance.redemptions.net_total)}
                />
                <Metric
                  label={t('perf.bookingsGuests')}
                  value={t('perf.bookingsGuestsValue', {
                    bookings: performance.redemptions.bookings,
                    guests: performance.redemptions.guests,
                  })}
                />
              </Box>
            </Box>

            <Box>
              <Typography
                variant="subtitle2"
                sx={{ fontWeight: 700, mb: 1 }}
              >
                {t('perf.stayNights')}
              </Typography>
              <Typography variant="body2">
                {t('perf.stayNightsLine', {
                  count: performance.per_night.nights,
                  discount: money(performance.per_night.discount_amount),
                  gross: money(performance.per_night.gross_amount),
                })}
              </Typography>
            </Box>

            <Box>
              <Typography
                variant="subtitle2"
                sx={{ fontWeight: 700, mb: 1 }}
              >
                {t('perf.channelMix')}
              </Typography>
              {performance.channel_mix.length === 0 ? (
                <Typography
                  variant="body2"
                  sx={{ color: "text.secondary" }}
                >
                  {t('perf.noRedemptions')}
                </Typography>
              ) : isPhone ? (
                <Box>
                  {performance.channel_mix.map((row, index) => (
                    <Box
                      key={row.channel_id ?? index}
                      sx={{ borderBottom: '1px solid', borderColor: 'divider', '&:last-child': { borderBottom: 0 } }}
                    >
                      <MobileCardRow
                        title={row.name}
                        subtitle={row.channel_type ?? undefined}
                        wrapSubtitle
                        meta={t('perf.redemptions') + `: ${row.redemptions}`}
                        status={
                          <Typography variant="body2" sx={{ fontWeight: 700 }}>
                            {money(row.net_total)}
                          </Typography>
                        }
                      />
                    </Box>
                  ))}
                </Box>
              ) : (
                <TableScroll>
                  <Table size="small">
                    <TableHead>
                      <TableRow>
                        <TableCell>{t('perf.colChannel')}</TableCell>
                        <TableCell align="right">{t('perf.redemptions')}</TableCell>
                        <TableCell align="right">{t('perf.netRevenue')}</TableCell>
                      </TableRow>
                    </TableHead>
                    <TableBody>
                      {performance.channel_mix.map((row, index) => (
                        <TableRow key={row.channel_id ?? index}>
                          <TableCell>
                            <Typography variant="body2" sx={{ fontWeight: 600 }}>
                              {row.name}
                            </Typography>
                            {row.channel_type ? (
                              <Typography
                                variant="caption"
                                sx={{ color: "text.secondary" }}
                              >
                                {row.channel_type}
                              </Typography>
                            ) : null}
                          </TableCell>
                          <TableCell align="right">{row.redemptions}</TableCell>
                          <TableCell align="right">
                            {money(row.net_total)}
                          </TableCell>
                        </TableRow>
                      ))}
                    </TableBody>
                  </Table>
                </TableScroll>
              )}
            </Box>
          </Stack>
        ) : null}
      </Box>
    </Drawer>
  );
}
