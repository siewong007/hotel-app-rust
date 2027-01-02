import CloseIcon from '@mui/icons-material/Close';
import PlayArrowOutlinedIcon from '@mui/icons-material/PlayArrowOutlined';
import {
  Alert,
  Autocomplete,
  Box,
  Button,
  Chip,
  Divider,
  Drawer,
  FormControl,
  IconButton,
  InputLabel,
  MenuItem,
  Paper,
  Select,
  Stack,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  TextField,
  Typography,
} from '@mui/material';
import { useDeferredValue, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { GuestsService } from '../../../api/guests.service';
import { queryStaleTime } from '../../../api/queryConfig';
import { queryKeys } from '../../../api/queryKeys';
import { getQueryErrorMessage } from '../../../api/queryConfig';
import { TableScroll } from '../../../components/data-table/TableScroll';
import { useResetOnChange } from '../../../hooks/useResetOnChange';
import { useTranslation } from '../../../i18n';
import type { Guest } from '../../../types/guest.types';
import { addLocalDays, formatLocalDate } from '../../../utils/date';
import { useAllRoomTypes } from '../../rooms/hooks';
import { useSimulatePromotions, useTargetingOptions } from '../hooks/usePromotionAdmin';
import type { Promotion } from '../types';
import { formatCurrencyAmount, formatPromotionDate, promotionCurrency } from '../utils';

interface PromotionSimulatorDrawerProps {
  open: boolean;
  initialPromotionId?: number | null;
  promotions: Promotion[];
  onClose: () => void;
}

export function PromotionSimulatorDrawer({
  open,
  initialPromotionId = null,
  promotions,
  onClose,
}: PromotionSimulatorDrawerProps) {
  const { t, tOr } = useTranslation('promotions');
  const roomTypesQuery = useAllRoomTypes(open);
  const targetingQuery = useTargetingOptions(open);
  const simulateMutation = useSimulatePromotions();

  const [promotionId, setPromotionId] = useState<string>('');
  const [roomTypeId, setRoomTypeId] = useState<string>('');
  const [checkInDate, setCheckInDate] = useState(() =>
    formatLocalDate(addLocalDays(new Date(), 1)),
  );
  const [checkOutDate, setCheckOutDate] = useState(() =>
    formatLocalDate(addLocalDays(new Date(), 3)),
  );
  const [nightlyRate, setNightlyRate] = useState('250');
  const [ratePlanId, setRatePlanId] = useState('');
  const [channelId, setChannelId] = useState('');
  const [loyaltyTierId, setLoyaltyTierId] = useState('');
  const [guest, setGuest] = useState<Guest | null>(null);
  const [guestSearch, setGuestSearch] = useState('');
  const [localError, setLocalError] = useState<string | null>(null);

  const deferredGuestSearch = useDeferredValue(guestSearch.trim());
  const guestsQuery = useQuery({
    queryKey: queryKeys.guests.page({
      search: deferredGuestSearch || undefined,
      page_size: 10,
    }),
    queryFn: () =>
      GuestsService.getGuestsPage({
        search: deferredGuestSearch || undefined,
        page_size: 10,
      }),
    enabled: open,
    staleTime: queryStaleTime.short,
  });

  useResetOnChange([open, initialPromotionId], () => {
    if (open) {
      setPromotionId(initialPromotionId != null ? String(initialPromotionId) : '');
      setRoomTypeId('');
      setCheckInDate(formatLocalDate(addLocalDays(new Date(), 1)));
      setCheckOutDate(formatLocalDate(addLocalDays(new Date(), 3)));
      setNightlyRate('250');
      setRatePlanId('');
      setChannelId('');
      setLoyaltyTierId('');
      setGuest(null);
      setGuestSearch('');
      setLocalError(null);
      simulateMutation.reset();
    }
  });

  const effectiveRoomTypeId =
    roomTypeId ||
    (roomTypesQuery.data?.[0]?.id != null
      ? String(roomTypesQuery.data[0].id)
      : '');

  const selectedPromo = promotions.find((p) => String(p.id) === promotionId) ?? null;
  const currency = selectedPromo?.currency ?? promotionCurrency(null);
  const money = (amount: number) => formatCurrencyAmount(amount, currency);

  const handleSimulate = () => {
    const parsedRoomType = Number(effectiveRoomTypeId);
    const parsedRate = Number(nightlyRate);
    if (!Number.isInteger(parsedRoomType) || parsedRoomType <= 0) {
      setLocalError(t('simulator.errors.roomTypeRequired'));
      return;
    }
    if (!checkInDate || !checkOutDate || checkOutDate <= checkInDate) {
      setLocalError(t('simulator.errors.datesOrder'));
      return;
    }
    if (!Number.isFinite(parsedRate) || parsedRate <= 0) {
      setLocalError(t('simulator.errors.nightlyRatePositive'));
      return;
    }

    setLocalError(null);
    simulateMutation.mutate({
      promotion_id: promotionId ? Number(promotionId) : null,
      check_in_date: checkInDate,
      check_out_date: checkOutDate,
      room_type_id: parsedRoomType,
      rate_plan_id: ratePlanId ? Number(ratePlanId) : null,
      booking_channel_id: channelId ? Number(channelId) : null,
      loyalty_tier_id: loyaltyTierId ? Number(loyaltyTierId) : null,
      nightly_rate: parsedRate,
      guest_id: guest?.id ?? null,
    });
  };

  const result = simulateMutation.data;

  return (
    <Drawer
      anchor="right"
      open={open}
      onClose={onClose}
      slotProps={{ paper: { sx: { width: { xs: '100%', sm: 480 } } } }}
    >
      <Stack
        direction="row"
        sx={{
          alignItems: 'center',
          justifyContent: 'space-between',
          px: 2.5,
          py: 1.75,
        }}
      >
        <Box sx={{ minWidth: 0 }}>
          <Typography variant="h6" sx={{ fontWeight: 700 }} noWrap>
            {t('simulator.title')}
          </Typography>
          <Typography variant="caption" sx={{ color: 'text.secondary' }} noWrap>
            {t('simulator.subtitle')}
          </Typography>
        </Box>
        <IconButton onClick={onClose} aria-label={t('simulator.close')}>
          <CloseIcon />
        </IconButton>
      </Stack>
      <Divider />
      <Box sx={{ px: 2.5, pt: 2, pb: 'calc(16px + var(--sab, 0px))', overflowY: 'auto' }}>
        <Stack spacing={2}>
          <FormControl fullWidth size="small">
            <InputLabel id="sim-promotion-label">{t('simulator.campaign')}</InputLabel>
            <Select
              labelId="sim-promotion-label"
              label={t('simulator.campaign')}
              value={promotionId}
              onChange={(e) => setPromotionId(e.target.value)}
            >
              <MenuItem value="">{t('simulator.allLiveCampaigns')}</MenuItem>
              {promotions.map((promo) => (
                <MenuItem key={promo.id} value={String(promo.id)}>
                  {promo.name} ({promo.slug})
                </MenuItem>
              ))}
            </Select>
          </FormControl>

          <FormControl fullWidth size="small" required>
            <InputLabel id="sim-room-type-label">{t('simulator.roomType')}</InputLabel>
            <Select
              labelId="sim-room-type-label"
              label={t('simulator.roomType')}
              value={effectiveRoomTypeId}
              onChange={(e) => setRoomTypeId(e.target.value)}
            >
              {(roomTypesQuery.data ?? []).map((roomType) => (
                <MenuItem key={roomType.id} value={String(roomType.id)}>
                  {roomType.name}
                </MenuItem>
              ))}
            </Select>
          </FormControl>

          <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
            <TextField
              size="small"
              type="date"
              label={t('simulator.checkIn')}
              value={checkInDate}
              onChange={(e) => setCheckInDate(e.target.value)}
              slotProps={{ inputLabel: { shrink: true } }}
              fullWidth
            />
            <TextField
              size="small"
              type="date"
              label={t('simulator.checkOut')}
              value={checkOutDate}
              onChange={(e) => setCheckOutDate(e.target.value)}
              slotProps={{ inputLabel: { shrink: true } }}
              fullWidth
            />
          </Stack>

          <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
            <TextField
              size="small"
              type="number"
              label={t('simulator.nightlyRate')}
              value={nightlyRate}
              onChange={(e) => setNightlyRate(e.target.value)}
              slotProps={{ htmlInput: { min: 0, step: 1 } }}
              fullWidth
            />
            <FormControl fullWidth size="small">
              <InputLabel id="sim-rate-plan-label">{t('simulator.ratePlan')}</InputLabel>
              <Select
                labelId="sim-rate-plan-label"
                label={t('simulator.ratePlan')}
                value={ratePlanId}
                onChange={(e) => setRatePlanId(e.target.value)}
              >
                <MenuItem value="">{t('simulator.any')}</MenuItem>
                {(targetingQuery.data?.rate_plans ?? []).map((plan) => (
                  <MenuItem key={plan.id} value={String(plan.id)}>
                    {plan.name} ({plan.code})
                  </MenuItem>
                ))}
              </Select>
            </FormControl>
          </Stack>

          <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
            <FormControl fullWidth size="small">
              <InputLabel id="sim-channel-label">{t('simulator.channel')}</InputLabel>
              <Select
                labelId="sim-channel-label"
                label={t('simulator.channel')}
                value={channelId}
                onChange={(e) => setChannelId(e.target.value)}
              >
                <MenuItem value="">{t('simulator.any')}</MenuItem>
                {(targetingQuery.data?.channels ?? []).map((ch) => (
                  <MenuItem key={ch.id} value={String(ch.id)}>
                    {ch.name}
                  </MenuItem>
                ))}
              </Select>
            </FormControl>
            <FormControl fullWidth size="small">
              <InputLabel id="sim-tier-label">{t('simulator.loyaltyTier')}</InputLabel>
              <Select
                labelId="sim-tier-label"
                label={t('simulator.loyaltyTier')}
                value={loyaltyTierId}
                onChange={(e) => setLoyaltyTierId(e.target.value)}
              >
                <MenuItem value="">{t('simulator.any')}</MenuItem>
                {(targetingQuery.data?.loyalty_tiers ?? []).map((tier) => (
                  <MenuItem key={tier.id} value={String(tier.id)}>
                    {tier.name}
                  </MenuItem>
                ))}
              </Select>
            </FormControl>
          </Stack>

          <Autocomplete
            size="small"
            value={guest}
            options={guestsQuery.data?.data ?? []}
            loading={guestsQuery.isFetching}
            getOptionLabel={(option) => option.nick_name}
            isOptionEqualToValue={(a, b) => a.id === b.id}
            filterOptions={(options) => options}
            onChange={(_e, value) => setGuest(value)}
            onInputChange={(_e, value) => setGuestSearch(value)}
            renderInput={(params) => (
              <TextField {...params} label={t('simulator.guestOptional')} />
            )}
          />

          <Button
            variant="contained"
            startIcon={<PlayArrowOutlinedIcon />}
            onClick={handleSimulate}
            disabled={simulateMutation.isPending}
          >
            {simulateMutation.isPending ? t('simulator.running') : t('simulator.run')}
          </Button>

          {localError ? <Alert severity="error">{localError}</Alert> : null}
          {simulateMutation.error ? (
            <Alert severity="error">
              {getQueryErrorMessage(simulateMutation.error, t('simulator.errorFallback'))}
            </Alert>
          ) : null}

          {result ? (
            <Stack spacing={2}>
              <Divider />
              <Stack direction="row" sx={{ alignItems: 'center', justifyContent: 'space-between' }}>
                <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                  {t('simulator.resultHeading')}
                </Typography>
                <Chip
                  size="small"
                  color={result.eligible ? 'success' : 'warning'}
                  label={result.eligible ? t('simulator.eligible') : t('simulator.ineligible')}
                />
              </Stack>

              {result.ineligible_reasons.length > 0 ? (
                <Alert severity="warning" variant="outlined">
                  <Stack spacing={0.5}>
                    {result.ineligible_reasons.map((reason, index) => (
                      <Typography key={index} variant="caption">
                        {reason}
                      </Typography>
                    ))}
                  </Stack>
                </Alert>
              ) : null}

              <Paper variant="outlined" sx={{ p: 1.5, bgcolor: 'var(--hotel-surface-sunken)' }}>
                <Stack direction="row" spacing={2} sx={{ justifyContent: 'space-between' }}>
                  <Box>
                    <Typography variant="caption" color="text.secondary">
                      {t('simulator.gross')}
                    </Typography>
                    <Typography variant="body1" sx={{ fontWeight: 700 }}>
                      {money(result.gross)}
                    </Typography>
                  </Box>
                  <Box>
                    <Typography variant="caption" color="text.secondary">
                      {t('simulator.discount')}
                    </Typography>
                    <Typography variant="body1" sx={{ fontWeight: 700, color: 'success.main' }}>
                      -{money(result.discount)}
                    </Typography>
                  </Box>
                  <Box>
                    <Typography variant="caption" color="text.secondary">
                      {t('simulator.net')}
                    </Typography>
                    <Typography variant="body1" sx={{ fontWeight: 700 }}>
                      {money(result.net)}
                    </Typography>
                  </Box>
                </Stack>
              </Paper>

              {result.nightly_breakdown.length > 0 ? (
                <Box>
                  <Typography variant="subtitle2" sx={{ fontWeight: 700, mb: 1 }}>
                    {t('simulator.nightlyBreakdown')}
                  </Typography>
                  <TableScroll>
                    <Table size="small">
                      <TableHead>
                        <TableRow>
                          <TableCell>{t('simulator.colDate')}</TableCell>
                          <TableCell align="right">{t('simulator.gross')}</TableCell>
                          <TableCell align="right">{t('simulator.discount')}</TableCell>
                          <TableCell align="right">{t('simulator.net')}</TableCell>
                        </TableRow>
                      </TableHead>
                      <TableBody>
                        {result.nightly_breakdown.map((night) => (
                          <TableRow key={night.stay_date}>
                            <TableCell>
                              {formatPromotionDate(night.stay_date) ?? night.stay_date}
                            </TableCell>
                            <TableCell align="right">{money(night.gross)}</TableCell>
                            <TableCell align="right" sx={{ color: 'success.main' }}>
                              -{money(night.discount)}
                            </TableCell>
                            <TableCell align="right" sx={{ fontWeight: 600 }}>
                              {money(night.net)}
                            </TableCell>
                          </TableRow>
                        ))}
                      </TableBody>
                    </Table>
                  </TableScroll>
                </Box>
              ) : null}

              {result.results.length > 0 ? (
                <Box>
                  <Typography variant="subtitle2" sx={{ fontWeight: 700, mb: 1 }}>
                    {t('simulator.evaluatedCampaigns')}
                  </Typography>
                  <Stack spacing={1}>
                    {result.results.map((item) => (
                      <Paper key={item.promotion_id} variant="outlined" sx={{ p: 1.25 }}>
                        <Stack direction="row" sx={{ justifyContent: 'space-between', alignItems: 'center', gap: 1 }}>
                          <Box sx={{ minWidth: 0 }}>
                            <Typography variant="body2" sx={{ fontWeight: 600 }} noWrap>
                              {item.promotion_name}
                            </Typography>
                            <Typography variant="caption" color="text.secondary">
                              {tOr(`stackingModes.${item.stacking_mode}`, item.stacking_mode)}
                              {item.exclusion_group ? ` · ${item.exclusion_group}` : ''}
                            </Typography>
                          </Box>
                          <Chip
                            size="small"
                            color={item.eligible ? 'success' : 'default'}
                            variant={item.eligible ? 'filled' : 'outlined'}
                            label={
                              item.eligible
                                ? `-${money(item.discount)}`
                                : t('simulator.ineligible')
                            }
                          />
                        </Stack>
                        {!item.eligible && item.ineligible_reasons.length > 0 ? (
                          <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mt: 0.5 }}>
                            {item.ineligible_reasons.join(' · ')}
                          </Typography>
                        ) : null}
                      </Paper>
                    ))}
                  </Stack>
                </Box>
              ) : null}
            </Stack>
          ) : null}
        </Stack>
      </Box>
    </Drawer>
  );
}
