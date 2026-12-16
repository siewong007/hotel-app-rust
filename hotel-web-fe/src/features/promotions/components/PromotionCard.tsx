import { useState } from 'react';
import ExpandLessIcon from '@mui/icons-material/ExpandLess';
import ExpandMoreIcon from '@mui/icons-material/ExpandMore';
import {
  Box,
  Button,
  Card,
  CardActions,
  CardContent,
  Chip,
  Collapse,
  Divider,
  Stack,
  Typography,
} from '@mui/material';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n';
import type { Promotion } from '../types';
import { formatCurrencyAmount, formatPromotionDate, formatPromotionDiscount } from '../utils';

interface PromotionCardProps {
  promotion: Promotion;
  roomTypeNamesById?: ReadonlyMap<number, string>;
  isPortal?: boolean;
  canClaim?: boolean;
  hasVoucher?: boolean;
  claimUnavailableReason?: string | null;
  isClaiming?: boolean;
  onClaim?: () => void;
  onSignIn?: () => void;
  onBookWithOffer?: () => void;
}

export function PromotionCard({
  promotion,
  roomTypeNamesById,
  isPortal = false,
  canClaim = false,
  hasVoucher = false,
  claimUnavailableReason,
  isClaiming = false,
  onClaim,
  onSignIn,
  onBookWithOffer,
}: PromotionCardProps) {
  const { t } = useTranslation('guestPortal');
  const isPhone = useIsPhone();
  const [termsOpen, setTermsOpen] = useState(false);
  const claimEnd = formatPromotionDate(promotion.claim_ends_at);
  const stayStart = formatPromotionDate(promotion.stay_starts_on);
  const stayEnd = formatPromotionDate(promotion.stay_ends_on);

  const remainingClaims =
    promotion.claim_limit != null
      ? Math.max(0, promotion.claim_limit - promotion.claimed_count)
      : null;
  const remainingBudget =
    promotion.budget_cap != null
      ? Math.max(0, promotion.budget_cap - (promotion.budget_spent ?? 0))
      : null;
  const roomTypeBadge =
    promotion.room_type_ids.length === 0
      ? null
      : promotion.room_type_ids
          .map((id) => roomTypeNamesById?.get(id))
          .filter(Boolean)
          .join(', ') ||
        t('offers.badges.roomTypesCount', { count: promotion.room_type_ids.length });

  return (
    <Card
      variant="outlined"
      sx={{ height: '100%', display: 'flex', flexDirection: 'column' }}
    >
      <CardContent sx={{ flex: 1 }}>
        <Stack direction="row" spacing={1} sx={{ mb: 2, flexWrap: 'wrap', gap: 0.5 }}>
          <Chip
            label={promotion.promotion_kind === 'voucher' ? t('offers.kind.voucher') : t('offers.kind.deal')}
            color={promotion.promotion_kind === 'voucher' ? 'secondary' : 'primary'}
            size="small"
          />
          {hasVoucher ? <Chip label={t('offers.claimed')} color="success" size="small" /> : null}
          {promotion.is_cancellable === false ? (
            <Chip label={t('offers.badges.nonCancellable')} color="warning" variant="outlined" size="small" />
          ) : null}
        </Stack>

        <Typography variant="h6" component="h2" gutterBottom>
          {promotion.name}
        </Typography>
        <Typography
          variant="h4"
          sx={{
            color: "primary.main",
            mb: 1
          }}>
          {formatPromotionDiscount(promotion, t)}
        </Typography>
        {promotion.description ? (
          <Typography
            variant="body2"
            sx={{
              color: "text.secondary",
              mb: 1.5
            }}>
            {promotion.description}
          </Typography>
        ) : null}

        <Stack direction="row" spacing={0.5} useFlexGap sx={{ flexWrap: 'wrap', mb: 1.5 }}>
          {promotion.min_nights && promotion.min_nights > 1 ? (
            <Chip
              size="small"
              variant="outlined"
              label={t('offers.minNights', { count: promotion.min_nights })}
            />
          ) : null}
          {promotion.min_subtotal && promotion.min_subtotal > 0 ? (
            <Chip
              size="small"
              variant="outlined"
              label={t('offers.badges.minSpend', {
                amount: formatCurrencyAmount(promotion.min_subtotal, promotion.currency),
              })}
            />
          ) : null}
          {promotion.advance_booking_min_days != null ? (
            <Chip
              size="small"
              variant="outlined"
              label={t('offers.badges.advanceMin', {
                days: promotion.advance_booking_min_days,
              })}
            />
          ) : null}
          {promotion.advance_booking_max_days != null ? (
            <Chip
              size="small"
              variant="outlined"
              label={t('offers.badges.advanceMax', {
                days: promotion.advance_booking_max_days,
              })}
            />
          ) : null}
          {roomTypeBadge ? (
            <Chip size="small" variant="outlined" label={roomTypeBadge} />
          ) : null}
          {(promotion.booking_channel_ids?.length ?? 0) > 0 ? (
            <Chip
              size="small"
              variant="outlined"
              label={t('offers.badges.channelRestricted')}
            />
          ) : null}
          {(promotion.loyalty_tier_ids?.length ?? 0) > 0 ? (
            <Chip
              size="small"
              variant="outlined"
              label={t('offers.badges.tierRestricted')}
            />
          ) : null}
          {remainingClaims !== null ? (
            <Chip
              size="small"
              variant="outlined"
              color={remainingClaims <= 5 ? 'warning' : 'default'}
              label={t('offers.badges.claimsRemaining', { count: remainingClaims })}
            />
          ) : null}
          {remainingBudget !== null ? (
            <Chip
              size="small"
              variant="outlined"
              label={t('offers.badges.budgetRemaining', {
                amount: formatCurrencyAmount(remainingBudget, promotion.currency),
              })}
            />
          ) : null}
        </Stack>

        <Divider sx={{ my: 1.5 }} />
        <Stack spacing={0.5}>
          {claimEnd ? (
            <Typography variant="caption" sx={{
              color: "text.secondary"
            }}>
              {t('offers.claimBy', { date: claimEnd })}
            </Typography>
          ) : null}
          {stayStart || stayEnd ? (
            <Typography variant="caption" sx={{
              color: "text.secondary"
            }}>
              {t('offers.stayDates', {
                start: stayStart ?? t('offers.anyTime'),
                end: stayEnd ?? t('offers.noEndDate'),
              })}
            </Typography>
          ) : null}
          {promotion.min_nights ? (
            <Typography variant="caption" sx={{
              color: "text.secondary"
            }}>
              {t('offers.minNights', { count: promotion.min_nights })}
            </Typography>
          ) : null}
          {promotion.terms ? (
            <Box sx={{ mt: 1 }}>
              {isPhone ? (
                <>
                  <Button
                    size="small"
                    variant="text"
                    onClick={() => setTermsOpen((prev) => !prev)}
                    endIcon={termsOpen ? <ExpandLessIcon /> : <ExpandMoreIcon />}
                    aria-expanded={termsOpen}
                    sx={{ px: 0.5, minHeight: 44 }}
                  >
                    {t('offers.terms')}
                  </Button>
                  <Collapse in={termsOpen} unmountOnExit>
                    <Typography
                      variant="caption"
                      sx={{
                        color: "text.secondary",
                        display: "block",
                        mt: 0.5,
                      }}>
                      {promotion.terms}
                    </Typography>
                  </Collapse>
                </>
              ) : (
                <>
                  <Typography variant="caption" sx={{
                    fontWeight: 600
                  }}>
                    {t('offers.terms')}
                  </Typography>
                  <Typography
                    variant="caption"
                    sx={{
                      color: "text.secondary",
                      display: "block"
                    }}>
                    {promotion.terms}
                  </Typography>
                </>
              )}
            </Box>
          ) : null}
        </Stack>
      </CardContent>
      <CardActions sx={{ px: 2, pb: 2 }}>
        <Stack spacing={1} sx={{ width: '100%' }}>
          {isPortal ? (
            <Stack spacing={0.5} sx={{ width: '100%' }}>
              <Button
                variant="contained"
                fullWidth
                disabled={!canClaim || hasVoucher || isClaiming}
                onClick={onClaim}
              >
                {isClaiming
                  ? t('offers.redeeming')
                  : hasVoucher
                    ? t('offers.alreadyClaimed')
                    : promotion.slug === 'july-deluxe-20-loyalty'
                      ? t('offers.redeemPoints')
                      : t('offers.claimDeal')}
              </Button>
              {!canClaim && !hasVoucher && claimUnavailableReason ? (
                <Typography
                  variant="caption"
                  sx={{
                    color: "text.secondary",
                    textAlign: "center"
                  }}>
                  {claimUnavailableReason}
                </Typography>
              ) : null}
            </Stack>
          ) : (
            <Button variant="contained" fullWidth onClick={onSignIn}>
              {t('offers.signInToClaim')}
            </Button>
          )}
          {onBookWithOffer ? (
            <Button variant="outlined" fullWidth onClick={onBookWithOffer}>
              {t('offers.bookWithOffer')}
            </Button>
          ) : null}
        </Stack>
      </CardActions>
    </Card>
  );
}
