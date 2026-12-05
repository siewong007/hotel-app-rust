// Billed / Collected / Outstanding / Overdue / Collection meter row shown
// under the company header in the ledger detail pane.

import React from 'react';
import { Box, Typography, LinearProgress } from '@mui/material';
import type { CompanyLedgerAggregate } from '../hooks/useCustomerLedgerWorkspace';
import { isPositiveMoney } from '../../../../../utils/money';
import { useTranslation } from '../../../../../i18n';

interface CompanyBalanceMeterProps {
  agg: CompanyLedgerAggregate;
  currencySymbol: string;
  formatCurrency: (value: number) => string;
}

interface BalanceCell {
  key: string;
  label: string;
  value: number;
  color?: 'success.main' | 'error.main';
  barWidth: number;
  barColor: string;
  sub?: string;
}

const CompanyBalanceMeter: React.FC<CompanyBalanceMeterProps> = ({
  agg,
  currencySymbol,
  formatCurrency,
}) => {
  const { t } = useTranslation('finance');
  const pct = isPositiveMoney(agg.total) ? (agg.paid / agg.total) * 100 : 0;
  const allCells: BalanceCell[] = [
    {
      key: 'billed',
      label: t('ledger.meter.totalBilled'),
      value: agg.total,
      barWidth: 100,
      barColor: 'success.main',
    },
    {
      key: 'collected',
      label: t('ledger.meter.collected'),
      value: agg.paid,
      color: 'success.main',
      barWidth: pct,
      barColor: 'success.main',
    },
    {
      key: 'outstanding',
      label: t('ledger.meter.outstanding'),
      value: agg.due,
      color: 'error.main',
      barWidth: Math.min(100, isPositiveMoney(agg.total) ? (agg.due / agg.total) * 100 : 0),
      barColor: 'error.main',
      sub: t('ledger.meter.openItems', { count: agg.pending }),
    },
    {
      key: 'overdue',
      label: t('ledger.meter.overdue'),
      value: agg.overdue,
      color: isPositiveMoney(agg.overdue) ? 'error.main' : 'success.main',
      barWidth: Math.min(100, isPositiveMoney(agg.total) ? (agg.overdue / agg.total) * 100 : 0),
      barColor: 'error.main',
      sub: isPositiveMoney(agg.overdue) ? t('ledger.meter.needsFollowUp') : t('ledger.meter.noneOverdue'),
    },
    {
      key: 'collection',
      label: t('ledger.meter.collection'),
      value: pct,
      color: 'success.main',
      barWidth: pct,
      barColor: 'success.main',
      sub: t('ledger.meter.percentCollected', { percent: Math.round(pct) }),
    },
  ];
  const cells = allCells.filter((cell) => cell.key !== 'overdue' || isPositiveMoney(agg.overdue));

  return (
    <Box
      sx={{
        display: 'grid',
        gridTemplateColumns: {
          xs: 'repeat(2, minmax(0, 1fr))',
          sm: 'repeat(2, minmax(0, 1fr))',
          lg: `repeat(${cells.length}, minmax(0, 1fr))`,
        },
        bgcolor: 'action.hover',
        borderBottom: '1px solid',
        borderColor: 'divider',
      }}
    >
      {cells.map((c, idx) => (
        <Box
          key={c.key}
          sx={{
            px: { xs: 1.5, sm: 2.5 },
            py: 1.5,
            borderRight: {
              xs: idx % 2 === 0 && idx < cells.length - 1 ? '1px solid' : 'none',
              lg: idx < cells.length - 1 ? '1px solid' : 'none',
            },
            borderBottom: {
              xs: idx < cells.length - 2 || (cells.length % 2 === 1 && idx === cells.length - 2) ? '1px solid' : 'none',
              lg: 'none',
            },
            borderColor: 'divider',
          }}
        >
          <Typography
            variant="caption"
            sx={{
              fontWeight: 700,
              color: 'text.secondary',
              letterSpacing: 0.6,
              textTransform: 'uppercase',
              display: 'block',
            }}
          >
            {c.label}
          </Typography>
          <Typography
            sx={{
              fontSize: 18,
              fontWeight: 700,
              letterSpacing: '-0.3px',
              mt: 0.5,
              color: c.color || 'text.primary',
              fontFamily: '"JetBrains Mono", ui-monospace, monospace',
              fontVariantNumeric: 'tabular-nums',
            }}
          >
            {c.key === 'collection' ? (
              `${Math.round(c.value)}%`
            ) : (
              <>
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
                  {currencySymbol}
                </Box>
                {formatCurrency(c.value).replace(currencySymbol, '').trim()}
              </>
            )}
          </Typography>
          <LinearProgress
            variant="determinate"
            value={Math.max(0, Math.min(100, c.barWidth))}
            sx={{
              height: 5,
              borderRadius: 999,
              bgcolor: 'action.selected',
              mt: 1,
              '& .MuiLinearProgress-bar': { bgcolor: c.barColor },
            }}
          />
          <Typography variant="caption" sx={{ color: 'text.secondary', mt: 0.5, display: 'block' }}>
            {c.sub}
          </Typography>
        </Box>
      ))}
    </Box>
  );
};

export default CompanyBalanceMeter;
