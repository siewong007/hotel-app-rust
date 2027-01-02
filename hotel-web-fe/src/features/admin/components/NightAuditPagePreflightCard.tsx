import React, { useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Card,
  CardContent,
  CardHeader,
  Chip,
  Collapse,
  Divider,
  Grid,
  Skeleton,
  Stack,
  Typography,
} from '@mui/material';
import {
  CheckCircleOutlined as CheckCircleOutlineIcon,
  KeyboardArrowDown as KeyboardArrowDownIcon,
  KeyboardArrowUp as KeyboardArrowUpIcon,
  WarningAmber as WarningAmberIcon,
} from '@mui/icons-material';

import { useTranslation } from '../../../i18n/useTranslation';
import type { NightAuditPreflight } from '../../../types/nightAudit.types';
import { formatHotelDate, formatHotelDateTime } from '../../../utils/date';

interface NightAuditPagePreflightCardProps {
  preflight?: NightAuditPreflight;
  isLoading: boolean;
  isError: boolean;
  onRetry: () => void;
}

const NightAuditPagePreflightCard: React.FC<NightAuditPagePreflightCardProps> = ({
  preflight,
  isLoading,
  isError,
  onRetry,
}) => {
  const { t } = useTranslation('nightAudit');
  const [detailsOpen, setDetailsOpen] = useState(false);

  const hasBlockers =
    preflight !== undefined &&
    (preflight.overdue_arrivals_count > 0 ||
      preflight.overdue_departures_count > 0 ||
      preflight.open_cashier_shifts_count > 0 ||
      preflight.unposted_balance_count > 0);

  const hasDetailRows =
    preflight !== undefined &&
    (preflight.overdue_arrivals.length > 0 ||
      preflight.overdue_departures.length > 0 ||
      preflight.open_cashier_shifts.length > 0);

  return (
    <Card variant="outlined" sx={{ mb: 3 }}>
      <CardHeader
        title={t('preflight.title')}
        subheader={t('preflight.subtitle')}
        action={
          preflight ? (
            <Chip
              size="small"
              color={hasBlockers ? 'warning' : 'success'}
              variant="outlined"
              icon={hasBlockers ? <WarningAmberIcon /> : <CheckCircleOutlineIcon />}
              label={hasBlockers ? t('preflight.attentionNeeded') : t('preflight.ready')}
            />
          ) : undefined
        }
      />
      <CardContent sx={{ pt: 0 }}>
        {isLoading && <Skeleton variant="rounded" height={88} />}

        {isError && (
          <Alert
            severity="error"
            action={
              <Button color="inherit" size="small" onClick={onRetry}>
                {t('common:state.retry')}
              </Button>
            }
          >
            {t('preflight.loadError')}
          </Alert>
        )}

        {!isLoading && !isError && preflight && (
          <>
            <Grid container spacing={1.5}>
              <Grid size={{ xs: 6, sm: 3 }}>
                <Box
                  sx={{
                    p: 1.5,
                    borderRadius: 2,
                    bgcolor: 'var(--hotel-surface-sunken)',
                    border: '1px solid',
                    borderColor:
                      preflight.overdue_arrivals_count > 0 ? 'warning.main' : 'divider',
                  }}
                >
                  <Typography variant="h5" sx={{ fontWeight: 700, fontVariantNumeric: 'tabular-nums' }}>
                    {preflight.overdue_arrivals_count}
                  </Typography>
                  <Typography variant="body2" color="text.secondary">
                    {t('preflight.overdueArrivals')}
                  </Typography>
                </Box>
              </Grid>
              <Grid size={{ xs: 6, sm: 3 }}>
                <Box
                  sx={{
                    p: 1.5,
                    borderRadius: 2,
                    bgcolor: 'var(--hotel-surface-sunken)',
                    border: '1px solid',
                    borderColor:
                      preflight.overdue_departures_count > 0 ? 'warning.main' : 'divider',
                  }}
                >
                  <Typography variant="h5" sx={{ fontWeight: 700, fontVariantNumeric: 'tabular-nums' }}>
                    {preflight.overdue_departures_count}
                  </Typography>
                  <Typography variant="body2" color="text.secondary">
                    {t('preflight.overdueDepartures')}
                  </Typography>
                </Box>
              </Grid>
              <Grid size={{ xs: 6, sm: 3 }}>
                <Box
                  sx={{
                    p: 1.5,
                    borderRadius: 2,
                    bgcolor: 'var(--hotel-surface-sunken)',
                    border: '1px solid',
                    borderColor:
                      preflight.open_cashier_shifts_count > 0 ? 'warning.main' : 'divider',
                  }}
                >
                  <Typography variant="h5" sx={{ fontWeight: 700, fontVariantNumeric: 'tabular-nums' }}>
                    {preflight.open_cashier_shifts_count}
                  </Typography>
                  <Typography variant="body2" color="text.secondary">
                    {t('preflight.openShifts')}
                  </Typography>
                </Box>
              </Grid>
              <Grid size={{ xs: 6, sm: 3 }}>
                <Box
                  sx={{
                    p: 1.5,
                    borderRadius: 2,
                    bgcolor: 'var(--hotel-surface-sunken)',
                    border: '1px solid',
                    borderColor:
                      preflight.unposted_balance_count > 0 ? 'warning.main' : 'divider',
                  }}
                >
                  <Typography variant="h5" sx={{ fontWeight: 700, fontVariantNumeric: 'tabular-nums' }}>
                    {preflight.unposted_balance_count}
                  </Typography>
                  <Typography variant="body2" color="text.secondary">
                    {t('preflight.unpostedBalances')}
                  </Typography>
                  <Typography variant="caption" color="text.secondary">
                    {t('preflight.unpostedNights', { count: preflight.unposted_nights_count })}
                  </Typography>
                </Box>
              </Grid>
            </Grid>

            {hasDetailRows && (
              <Box sx={{ mt: 1.5 }}>
                <Button
                  size="small"
                  onClick={() => setDetailsOpen((prev) => !prev)}
                  endIcon={detailsOpen ? <KeyboardArrowUpIcon /> : <KeyboardArrowDownIcon />}
                >
                  {detailsOpen ? t('preflight.hideDetails') : t('preflight.showDetails')}
                </Button>
                <Collapse in={detailsOpen}>
                  <Stack spacing={1.5} divider={<Divider />} sx={{ mt: 1.5 }}>
                    {preflight.overdue_arrivals.length > 0 && (
                      <Box>
                        <Typography variant="subtitle2" sx={{ mb: 0.5 }}>
                          {t('preflight.overdueArrivals')}
                        </Typography>
                        {preflight.overdue_arrivals.map((item) => (
                          <Typography key={item.booking_id} variant="body2" color="text.secondary">
                            {t('preflight.bookingLine', {
                              booking: item.booking_number,
                              guest: item.guest_name,
                              room: item.room_number,
                              date: formatHotelDate(item.check_in_date),
                            })}
                          </Typography>
                        ))}
                      </Box>
                    )}
                    {preflight.overdue_departures.length > 0 && (
                      <Box>
                        <Typography variant="subtitle2" sx={{ mb: 0.5 }}>
                          {t('preflight.overdueDepartures')}
                        </Typography>
                        {preflight.overdue_departures.map((item) => (
                          <Typography key={item.booking_id} variant="body2" color="text.secondary">
                            {t('preflight.bookingLine', {
                              booking: item.booking_number,
                              guest: item.guest_name,
                              room: item.room_number,
                              date: formatHotelDate(item.check_out_date),
                            })}
                          </Typography>
                        ))}
                      </Box>
                    )}
                    {preflight.open_cashier_shifts.length > 0 && (
                      <Box>
                        <Typography variant="subtitle2" sx={{ mb: 0.5 }}>
                          {t('preflight.openShifts')}
                        </Typography>
                        {preflight.open_cashier_shifts.map((shift) => (
                          <Typography key={shift.id} variant="body2" color="text.secondary">
                            {t('preflight.shiftLine', {
                              shift: shift.shift_name,
                              drawer: shift.drawer_code,
                              cashier: shift.cashier_name || t('history.system'),
                              openedAt: formatHotelDateTime(shift.opened_at),
                            })}
                          </Typography>
                        ))}
                      </Box>
                    )}
                  </Stack>
                </Collapse>
              </Box>
            )}
          </>
        )}
      </CardContent>
    </Card>
  );
};

export default NightAuditPagePreflightCard;
