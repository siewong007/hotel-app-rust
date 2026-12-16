import CalendarMonthOutlinedIcon from '@mui/icons-material/CalendarMonthOutlined';
import CheckCircleOutlineIcon from '@mui/icons-material/CheckCircleOutlined';
import ContentCopyIcon from '@mui/icons-material/ContentCopy';
import ConfirmationNumberOutlinedIcon from '@mui/icons-material/ConfirmationNumberOutlined';
import {
  Box,
  Button,
  Card,
  Chip,
  Stack,
  Typography,
} from '@mui/material';
import { useState } from 'react';
import WasmQrCode from '../../../components/common/WasmQrCode';
import { useTranslation } from '../../../i18n';
import { statusLabel } from '../../../i18n';
import type { Voucher } from '../types';
import { formatCurrencyAmount, formatPromotionDate } from '../utils';

interface VoucherCardProps {
  voucher: Voucher;
}

type CopyState = 'idle' | 'copied' | 'failed';

const STATUS_STYLES = {
  available: {
    backgroundColor: 'var(--hotel-success-bg)',
    color: 'var(--hotel-success)',
    accent: 'var(--hotel-success)',
  },
  redeemed: {
    backgroundColor: 'var(--hotel-neutral-bg)',
    color: 'var(--hotel-neutral)',
    accent: 'var(--hotel-neutral)',
  },
  revoked: {
    backgroundColor: 'var(--hotel-danger-bg)',
    color: 'var(--hotel-danger)',
    accent: 'var(--hotel-danger)',
  },
} as const;

const STATUS_KEYS: Record<string, string> = {
  available: 'vouchers.status.available',
  redeemed: 'vouchers.status.redeemed',
  revoked: 'vouchers.status.revoked',
};

function getVoucherOrigin(source: string, t: (key: string) => string): string {
  return source === 'guest_claim' ? t('vouchers.originClaimed') : t('vouchers.originIssued');
}

export function VoucherCard({ voucher }: VoucherCardProps) {
  const { t } = useTranslation('guestPortal');
  const [copyState, setCopyState] = useState<CopyState>('idle');
  const [now] = useState(() => Date.now());
  const displayCode = voucher.code ?? voucher.code_masked ?? t('vouchers.codeUnavailable');
  const expiresAt = formatPromotionDate(voucher.expires_at);
  const claimedAt = formatPromotionDate(voucher.claimed_at ?? voucher.created_at);
  const isExpired = Boolean(
    voucher.status === 'available' &&
      voucher.expires_at &&
      new Date(voucher.expires_at).getTime() < now
  );
  const statusKey = isExpired ? 'vouchers.status.expired' : STATUS_KEYS[voucher.status];
  const displayStatus = statusKey
    ? t(statusKey)
    : statusLabel(t, 'voucher', voucher.status);
  const statusStyle = isExpired
    ? { backgroundColor: 'var(--hotel-warning-bg)', color: 'var(--hotel-warning)', accent: 'var(--hotel-warning)' }
    : STATUS_STYLES[voucher.status];

  const copyCode = async () => {
    if (!voucher.code || !navigator.clipboard) return;

    try {
      await navigator.clipboard.writeText(voucher.code);
      setCopyState('copied');
      window.setTimeout(() => setCopyState('idle'), 1800);
    } catch {
      setCopyState('failed');
    }
  };

  return (
    <Card
      component="article"
      variant="outlined"
      sx={{
        overflow: 'hidden',
        borderColor: 'var(--hotel-border)',
        borderRadius: 3,
        boxShadow: 'var(--hotel-shadow-sm)',
        transition: 'border-color 180ms ease, box-shadow 180ms ease, transform 180ms ease',
        '@media (prefers-reduced-motion: reduce)': { transition: 'none' },
        '&:hover': {
          borderColor: 'var(--hotel-border-strong)',
          boxShadow: 'var(--hotel-shadow-md)',
          transform: 'translateY(-2px)',
        },
      }}
    >
      <Box
        sx={{
          display: 'grid',
          gridTemplateColumns: { xs: '1fr', md: 'minmax(0, 1fr) minmax(320px, 0.72fr)' },
        }}
      >
        <Box sx={{ p: { xs: 2.5, sm: 3.25 }, position: 'relative' }}>
          <Box
            aria-hidden="true"
            sx={{
              position: 'absolute',
              inset: '0 auto 0 0',
              width: 5,
              backgroundColor: statusStyle.accent,
            }}
          />

          <Stack
            direction="row"
            sx={{
              alignItems: "center",
              justifyContent: "space-between",
              gap: 2
            }}>
            <Stack direction="row" spacing={1} sx={{
              alignItems: "center"
            }}>
              <ConfirmationNumberOutlinedIcon sx={{ color: 'var(--hotel-primary-text)', fontSize: 20 }} />
              <Typography
                variant="overline"
                sx={{ color: 'var(--hotel-primary-text)', fontWeight: 800, letterSpacing: '0.13em' }}
              >
                {t('vouchers.stayVoucher')}
              </Typography>
            </Stack>
            <Chip
              icon={voucher.status === 'available' && !isExpired ? <CheckCircleOutlineIcon /> : undefined}
              label={displayStatus}
              size="small"
              sx={{
                flexShrink: 0,
                backgroundColor: statusStyle.backgroundColor,
                color: statusStyle.color,
                fontWeight: 750,
                '& .MuiChip-icon': { color: 'inherit' },
              }}
            />
          </Stack>

          <Typography
            variant="h5"
            sx={{ mt: 2, color: 'var(--hotel-text)', fontWeight: 750, lineHeight: 1.2 }}
          >
            {voucher.promotion_name}
          </Typography>
          <Typography variant="body2" sx={{ mt: 0.75, color: 'text.secondary' }}>
            {t('vouchers.hint')}
          </Typography>

          {(voucher.remaining_balance != null || voucher.initial_value != null) ? (
            <Typography variant="body2" sx={{ mt: 1.25, color: 'var(--hotel-primary-text)', fontWeight: 700 }}>
              {t('vouchers.balanceLabel', {
                remaining: formatCurrencyAmount(
                  voucher.remaining_balance ?? 0,
                  voucher.currency || 'USD',
                ),
              })}
            </Typography>
          ) : null}

          <Stack
            direction={{ xs: 'column', sm: 'row' }}
            spacing={{ xs: 1, sm: 2.5 }}
            sx={{ mt: 3, color: 'text.secondary' }}
          >
            <Stack direction="row" spacing={0.75} sx={{
              alignItems: "center"
            }}>
              <CalendarMonthOutlinedIcon sx={{ fontSize: 18 }} />
              <Typography variant="body2">
                {expiresAt ? t('vouchers.validUntil', { date: expiresAt }) : t('vouchers.noExpiry')}
              </Typography>
            </Stack>
            <Typography variant="body2">
              {getVoucherOrigin(voucher.source, t)}{claimedAt ? ` · ${claimedAt}` : ''}
            </Typography>
          </Stack>
        </Box>

        <Box
          sx={{
            p: { xs: 2.5, sm: 3.25 },
            backgroundColor: 'var(--hotel-surface-sunken)',
            borderTop: { xs: '1px dashed var(--hotel-border-strong)', md: 0 },
            borderLeft: { xs: 0, md: '1px dashed var(--hotel-border-strong)' },
            display: 'flex',
            flexDirection: 'column',
            justifyContent: 'center',
            minWidth: 0,
          }}
        >
          <Typography
            variant="caption"
            sx={{ color: 'var(--hotel-primary-text)', fontWeight: 800, letterSpacing: '0.1em', textTransform: 'uppercase' }}
          >
            {t('vouchers.codeLabel')}
          </Typography>
          <Typography
            sx={{
              mt: 0.75,
              color: 'var(--hotel-text)',
              fontFamily: 'ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace',
              fontSize: 'clamp(1rem, 2vw, 1.35rem)',
              fontWeight: 800,
              letterSpacing: '0.06em',
              lineHeight: 1.35,
              overflowWrap: 'anywhere',
            }}
          >
            {displayCode}
          </Typography>

          {voucher.code ? (
            <Stack
              direction={{ xs: 'column', sm: 'row' }}
              spacing={2}
              sx={{ mt: 2, alignItems: { xs: 'flex-start', sm: 'center' } }}
            >
              <Box
                sx={{
                  p: 0.75,
                  bgcolor: '#ffffff',
                  borderRadius: 1.5,
                  border: '1px solid var(--hotel-border)',
                  display: 'inline-flex',
                  flexShrink: 0,
                }}
              >
                <WasmQrCode
                  value={voucher.code}
                  size={88}
                  marginSize={2}
                  title={t('vouchers.qrTitle', { code: voucher.code })}
                />
              </Box>
              <Button
                variant="contained"
                startIcon={copyState === 'copied' ? <CheckCircleOutlineIcon /> : <ContentCopyIcon />}
                onClick={() => void copyCode()}
                sx={{
                  alignSelf: { xs: 'stretch', sm: 'center' },
                  minHeight: 44,
                  px: 2.25,
                  backgroundColor: 'var(--hotel-primary)',
                  boxShadow: 'none',
                  '&:hover': { backgroundColor: 'var(--hotel-primary-hover)', boxShadow: 'none' },
                }}
              >
                {copyState === 'copied' ? t('vouchers.copied') : t('vouchers.copyCode')}
              </Button>
            </Stack>
          ) : null}
          <Box role="status" aria-live="polite" aria-atomic="true" sx={{ minHeight: 20, mt: 1 }}>
            {copyState === 'copied' ? (
              <Typography variant="caption" sx={{ color: 'var(--hotel-success)', fontWeight: 700 }}>
                {t('vouchers.copySuccess')}
              </Typography>
            ) : null}
            {copyState === 'failed' ? (
              <Typography variant="caption" sx={{ color: 'var(--hotel-danger)', fontWeight: 700 }}>
                {t('vouchers.copyFailed')}
              </Typography>
            ) : null}
          </Box>
        </Box>
      </Box>
    </Card>
  );
}
