// Slim top-of-page stats strip: Billed / Collected / Outstanding / Overdue.

import React from 'react';
import { Box, Typography, Card } from '@mui/material';
import {
  AttachMoney as MoneyIcon,
  Warning as WarningIcon,
  CheckCircle as CheckCircleIcon,
} from '@mui/icons-material';
import { alpha, type Theme } from '@mui/material/styles';
import type { CustomerLedger } from '../../../../../types';
import type { CustomerLedgerSummary } from '../hooks/useCustomerLedgerWorkspace';
import { asMoney, getLedgerUiStatus } from '../helpers';
import { isPositiveMoney, sumMoney, toMoneyNumber } from '../../../../../utils/money';
import { useTranslation } from '../../../../../i18n';

interface LedgerSummaryStripProps {
  summary: CustomerLedgerSummary | null;
  ledgers: CustomerLedger[];
  companiesCount: number;
  formatCurrency: (value: number) => string;
  currencySymbol: string;
}

const LedgerSummaryStrip: React.FC<LedgerSummaryStripProps> = ({
  summary,
  ledgers,
  companiesCount,
  formatCurrency,
  currencySymbol,
}) => {
  const { t } = useTranslation('finance');
  if (!summary) return null;

  const totalAmount = toMoneyNumber(summary.total_amount);
  const totalPaid = toMoneyNumber(summary.total_paid);
  const totalDue = toMoneyNumber(summary.total_outstanding);
  const overdueAmount = ledgers.reduce(
    (sum, l) => (getLedgerUiStatus(l) === 'overdue' ? sumMoney([sum, asMoney(l.balance_due)]) : sum),
    0,
  );
  const collectionPct = isPositiveMoney(totalAmount) ? Math.round((totalPaid / totalAmount) * 100) : 0;
  const overdueCount = ledgers.filter(l => getLedgerUiStatus(l) === 'overdue').length;
  const openInvoiceCount = ledgers.filter(l => {
    const s = getLedgerUiStatus(l);
    return s === 'invoiced' || s === 'partial' || s === 'overdue';
  }).length;
  const stats = [
    {
      key: 'billed',
      icon: <MoneyIcon fontSize="small" />,
      iconBg: (theme: Theme) => alpha(theme.palette.info.main, 0.12),
      iconColor: 'info.main',
      label: t('ledger.meter.totalBilled'),
      value: formatCurrency(totalAmount).replace(currencySymbol, '').trim(),
      delta: t('ledger.meter.entriesPerCompanies', { count: companiesCount, entries: summary.total_entries, companies: companiesCount }),
      currency: currencySymbol,
    },
    {
      key: 'collected',
      icon: <CheckCircleIcon fontSize="small" />,
      iconBg: (theme: Theme) => alpha(theme.palette.success.main, 0.12),
      iconColor: 'success.main',
      label: t('ledger.meter.collected'),
      value: formatCurrency(totalPaid).replace(currencySymbol, '').trim(),
      delta: t('ledger.meter.percentOfBilled', { percent: collectionPct }),
      currency: currencySymbol,
    },
    {
      key: 'outstanding',
      icon: <WarningIcon fontSize="small" />,
      iconBg: (theme: Theme) => alpha(theme.palette.warning.main, 0.14),
      iconColor: 'warning.main',
      label: t('ledger.meter.outstanding'),
      value: formatCurrency(totalDue).replace(currencySymbol, '').trim(),
      delta: t('ledger.meter.openItems', { count: openInvoiceCount }),
      currency: currencySymbol,
    },
    {
      key: 'overdue',
      icon: <WarningIcon fontSize="small" />,
      iconBg: (theme: Theme) => alpha(theme.palette.error.main, 0.12),
      iconColor: isPositiveMoney(overdueAmount) ? 'error.main' : 'text.secondary',
      label: t('ledger.meter.overdue'),
      value: formatCurrency(overdueAmount).replace(currencySymbol, '').trim(),
      delta: t('ledger.meter.overdueItems', { count: overdueCount }),
      currency: currencySymbol,
    },
  ].filter((stat) => stat.key !== 'overdue' || isPositiveMoney(overdueAmount));

  return (
    <Card
      variant="outlined"
      sx={{
        mb: 2.5,
        display: 'grid',
        gridTemplateColumns: {
          xs: 'repeat(2, minmax(0, 1fr))',
          sm: 'repeat(2, minmax(0, 1fr))',
          md: `repeat(${stats.length}, minmax(0, 1fr))`,
        },
        overflow: 'hidden',
      }}
    >
      {stats.map((s, idx) => (
        <Box
          key={s.key}
          sx={{
            p: { xs: 1.5, sm: 2 },
            display: 'flex',
            alignItems: 'center',
            gap: { xs: 1, sm: 1.5 },
            borderLeft: {
              xs: idx % 2 === 0 ? 'none' : '1px solid',
              md: idx === 0 ? 'none' : '1px solid',
            },
            borderTop: {
              xs: idx < 2 ? 'none' : '1px solid',
              sm: idx < 2 ? 'none' : '1px solid',
              md: 'none',
            },
            borderColor: 'divider',
          }}
        >
          <Box
            sx={{
              width: 36,
              height: 36,
              borderRadius: 1.5,
              display: 'grid',
              placeItems: 'center',
              bgcolor: s.iconBg,
              color: s.iconColor,
              flexShrink: 0,
            }}
          >
            {s.icon}
          </Box>
          <Box sx={{ minWidth: 0 }}>
            <Typography
              variant="caption"
              sx={{
                display: 'block',
                fontWeight: 700,
                color: 'text.secondary',
                letterSpacing: 0.6,
                textTransform: 'uppercase',
                lineHeight: 1.2,
              }}
            >
              {s.label}
            </Typography>
            <Typography
              variant="h6"
              sx={{
                fontWeight: 700,
                letterSpacing: '-0.3px',
                lineHeight: 1.2,
                mt: 0.5,
                fontFamily: '"JetBrains Mono", ui-monospace, monospace',
                fontVariantNumeric: 'tabular-nums',
              }}
            >
              {s.currency && (
                <Box
                  component="span"
                  sx={{
                    fontSize: 11,
                    fontWeight: 600,
                    color: 'text.secondary',
                    mr: 0.5,
                    letterSpacing: 0.4,
                  }}
                >
                  {s.currency}
                </Box>
              )}
              {s.value}
            </Typography>
            <Typography
              variant="caption"
              sx={{ color: 'text.secondary', display: 'block', mt: 0.25 }}
            >
              {s.delta}
            </Typography>
          </Box>
        </Box>
      ))}
    </Card>
  );
};

export default LedgerSummaryStrip;
