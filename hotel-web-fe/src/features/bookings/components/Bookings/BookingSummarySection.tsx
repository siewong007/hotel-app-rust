import React from 'react';
import { Box, Card, CardContent, Chip, Grid, Typography } from '@mui/material';
import {
  EventAvailable as BookIcon,
  ArrowForward as ArrowForwardIcon,
  ArrowBack as ArrowBackIcon,
  Payment as PaymentIcon,
  Receipt as ReceiptIcon,
  Bed as BedIcon,
} from '@mui/icons-material';
import { useCurrency } from '../../../../hooks/useCurrency';
import { useIsPhone } from '../../../../hooks/useIsPhone';
import { useTranslation } from '../../../../i18n';
import { isPositiveMoney } from '../../../../utils/money';
import type { BookingView, SummaryStatCard } from '../../utils/bookingPageUtils';

export interface BookingSummaryStats {
  arrivingCount: number;
  readyToCheckInCount: number;
  todayCheckIns: number;
  totalGuestsInHouse: number;
  inHouseCount: number;
  roomCount: number;
  departingCount: number;
  upcomingCount: number;
  normalOutstandingDue: number;
  normalDueCount: number;
  normalBalanceScope: string;
  companyOutstandingDue: number;
  companyDueCount: number;
  companyBalanceScope: string;
}

interface BookingSummarySectionProps {
  stats: BookingSummaryStats;
  activeView: BookingView;
  onSelectView: (view: BookingView) => void;
  onTakePayment: () => void;
  /** Suppresses the phone chip row when a sibling filter bar renders view chips right below. */
  hidePhoneChips?: boolean;
}

const BookingSummarySection: React.FC<BookingSummarySectionProps> = ({
  stats,
  activeView,
  onSelectView,
  onTakePayment,
  hidePhoneChips = false,
}) => {
  const { format: formatCurrency } = useCurrency();
  const isPhone = useIsPhone();
  const { t } = useTranslation('bookings');

  const summaryStatCards: SummaryStatCard[] = [
    {
      title: t('summary.arrivals'),
      shortTitle: t('summary.arrivalsShort'),
      value: stats.arrivingCount,
      detail: t('summary.arrivalsDetail', { count: stats.readyToCheckInCount }),
      subValue: stats.arrivingCount || stats.todayCheckIns || 1,
      color: 'var(--hotel-primary)',
      icon: <ArrowForwardIcon fontSize="small" />,
      view: 'arriving',
    },
    {
      title: t('summary.inHouse'),
      shortTitle: t('summary.inHouseShort'),
      value: stats.totalGuestsInHouse,
      detail: t('summary.inHouseDetail', { count: stats.inHouseCount }),
      subValue: Math.max(stats.totalGuestsInHouse, stats.roomCount || 1),
      color: 'var(--hotel-info)',
      icon: <BedIcon fontSize="small" />,
      view: 'in_house',
    },
    {
      title: t('summary.departures'),
      shortTitle: t('summary.departuresShort'),
      value: stats.departingCount,
      detail: t('summary.departuresDetail', { count: stats.departingCount }),
      subValue: stats.departingCount || 1,
      color: 'var(--hotel-warning)',
      icon: <ArrowBackIcon fontSize="small" />,
      view: 'departing',
    },
    {
      title: t('summary.upcoming'),
      shortTitle: t('summary.upcomingShort'),
      value: stats.upcomingCount,
      detail: t('summary.upcomingDetail', { count: stats.upcomingCount }),
      subValue: stats.upcomingCount || 1,
      color: 'var(--hotel-chart-4)',
      icon: <BookIcon fontSize="small" />,
      view: 'upcoming',
    },
    ...(isPositiveMoney(stats.normalOutstandingDue)
      ? [{
        title: t('summary.normalOutstanding'),
        shortTitle: t('summary.normalOutstandingShort'),
        value: formatCurrency(stats.normalOutstandingDue),
        detail: t('summary.dueCountScope', { count: stats.normalDueCount, scope: stats.normalBalanceScope }),
        color: 'var(--hotel-danger)',
        icon: <PaymentIcon fontSize="small" />,
        view: 'normal_balance' as BookingView,
        alert: true,
      }]
      : []),
    ...(isPositiveMoney(stats.companyOutstandingDue)
      ? [{
        title: t('summary.companyOutstanding'),
        shortTitle: t('summary.companyOutstandingShort'),
        value: formatCurrency(stats.companyOutstandingDue),
        detail: t('summary.dueCountScope', { count: stats.companyDueCount, scope: stats.companyBalanceScope }),
        color: 'var(--hotel-chart-4)',
        icon: <ReceiptIcon fontSize="small" />,
        view: 'company_balance' as BookingView,
        alert: true,
      }]
      : []),
  ];
  const summaryGridColumns = Math.max(1, Math.min(summaryStatCards.length, 6));

  return (
    <>
      {/* On phones the stats compress into a horizontally scrolling chip row so
          the booking list — the actionable content — is not buried under six
          stacked stat cards. Wider viewports keep the full card grid. */}
      {isPhone ? (
        hidePhoneChips ? null : (
        <Box
          sx={{
            display: 'flex',
            gap: 1,
            overflowX: 'auto',
            scrollbarWidth: 'none',
            '&::-webkit-scrollbar': { display: 'none' },
            mb: 2,
            pb: 0.5,
          }}
        >
          {summaryStatCards.map((stat) => (
            <Chip
              key={stat.title}
              label={`${stat.shortTitle} ${stat.value}`}
              onClick={() => onSelectView(stat.view)}
              aria-pressed={activeView === stat.view}
              variant={activeView === stat.view ? 'filled' : 'outlined'}
              color={activeView === stat.view ? 'primary' : 'default'}
              sx={{
                flexShrink: 0,
                fontWeight: 800,
                ...(stat.alert && { border: `1px solid ${stat.color}` }),
              }}
            />
          ))}
        </Box>
        )
      ) : (
      <Box
        sx={{
          display: 'grid',
          gap: 2,
          mb: 2.5,
          gridTemplateColumns: {
            sm: 'repeat(2, minmax(0, 1fr))',
            md: 'repeat(3, minmax(0, 1fr))',
            lg: `repeat(${summaryGridColumns}, minmax(0, 1fr))`,
          },
        }}
      >
        {summaryStatCards.map((stat) => (
          <Card
            key={stat.title}
            elevation={0}
            onClick={() => onSelectView(stat.view)}
            sx={{
              height: '100%',
              cursor: 'pointer',
              borderLeft: stat.alert ? `4px solid ${stat.color}` : '1px solid',
              borderColor: stat.alert ? stat.color : 'divider',
              bgcolor: activeView === stat.view ? `color-mix(in srgb, ${stat.color} 8%, transparent)` : 'background.paper',
            }}
          >
            <CardContent sx={{ p: 2.25, '&:last-child': { pb: 2.25 } }}>
              <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', mb: 2 }}>
                <Typography variant="body2" sx={{ fontWeight: 800, color: 'text.secondary' }}>{stat.title}</Typography>
                <Box sx={{ width: 34, height: 34, borderRadius: 2, bgcolor: `color-mix(in srgb, ${stat.color} 12%, transparent)`, color: stat.color, display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
                  {stat.icon}
                </Box>
              </Box>
              <Typography variant="h4" sx={{ fontWeight: 900, color: 'text.primary', lineHeight: 1 }}>
                {stat.value}
                {stat.subValue != null && typeof stat.value === 'number' && (
                  <Typography component="span" variant="h6" sx={{
                    color: "text.secondary"
                  }}>/{stat.subValue}</Typography>
                )}
              </Typography>
              <Typography variant="body2" sx={{ color: 'text.secondary', mt: 1 }}>{stat.detail}</Typography>
            </CardContent>
          </Card>
        ))}
      </Box>
      )}
      {isPositiveMoney(stats.normalOutstandingDue) && (
        <Grid container spacing={2} sx={{
          mb: 2.5
        }}>
          <Grid size={{ xs: 12 }}>
            <Card
              elevation={0}
              onClick={onTakePayment}
              sx={{
                cursor: 'pointer',
                color: 'var(--hotel-danger)',
                '&.MuiCard-root': {
                  bgcolor: 'var(--hotel-danger-bg)',
                  borderColor: 'var(--hotel-danger-border)',
                },
              }}
            >
              <CardContent sx={{ p: { xs: 1.25, sm: 2 }, display: 'flex', alignItems: 'center', gap: { xs: 1.25, sm: 2 }, '&:last-child': { pb: { xs: 1.25, sm: 2 } } }}>
                <Box sx={{ width: { xs: 36, sm: 42 }, height: { xs: 36, sm: 42 }, borderRadius: 2, bgcolor: 'var(--hotel-danger)', color: 'var(--hotel-on-primary)', display: 'flex', alignItems: 'center', justifyContent: 'center', flexShrink: 0 }}>
                  <PaymentIcon fontSize={isPhone ? 'small' : 'medium'} />
                </Box>
                <Box sx={{ flex: 1, minWidth: 0 }}>
                  <Typography variant={isPhone ? 'subtitle2' : 'subtitle1'} sx={{ fontWeight: 800, lineHeight: 1.15, color: 'inherit' }}>{t('summary.takePayment')}</Typography>
                  <Typography variant="body2" noWrap={isPhone} sx={{ color: 'var(--hotel-text-secondary)' }}>
                    {t('summary.takePaymentDetail', { amount: formatCurrency(stats.normalOutstandingDue) })}
                  </Typography>
                </Box>
                <ArrowForwardIcon sx={{ color: 'inherit' }} />
              </CardContent>
            </Card>
          </Grid>
        </Grid>
      )}
    </>
  );
};

export default BookingSummarySection;
