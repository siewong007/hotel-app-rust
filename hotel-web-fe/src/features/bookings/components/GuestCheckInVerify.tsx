import React, { useEffect, useState } from 'react';
import { useNavigate, useSearchParams } from '../../../router';
import {
  Container,
  Paper,
  Stack,
  Typography,
  Button,
  Box,
  Alert,
  Grid,
  Divider,
} from '@mui/material';
import { GuestPortalService } from '../../../api';
import { LogoLoader } from '../../../components';
import { Booking, Guest } from '../../../types';
import { guestErrorMessage } from '../../guest-portal/utils/feedback';
import { captureBookingAccessToken } from '../../guest-portal/api/bookingAccessTokenStore';
import { dateFormatter, useTranslation } from '../../../i18n';

export const GuestCheckInVerify: React.FC = () => {
  const { t } = useTranslation('guestPortal');
  const navigate = useNavigate();
  const [searchParams, setSearchParams] = useSearchParams();
  const token = captureBookingAccessToken(searchParams);

  const [booking, setBooking] = useState<Booking | null>(null);
  const [guest, setGuest] = useState<Guest | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (searchParams.has('token')) {
      const next = new URLSearchParams(searchParams);
      next.delete('token');
      setSearchParams(next, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  // No token: show the error straight away (adjusted during render).
  const [tokenCheck, setTokenCheck] = useState<{ token: typeof token; t: typeof t } | null>(null);
  if (!tokenCheck || tokenCheck.token !== token || tokenCheck.t !== t) {
    setTokenCheck({ token, t });
    if (!token) {
      setError(t('checkin.verify.errors.missingToken'));
      setLoading(false);
    }
  }

  useEffect(() => {
    if (!token) return;
    let active = true;
    void GuestPortalService.getBooking(token)
      .then((response) => {
        if (!active) return;
        setBooking(response.booking);
        setGuest(response.guest);
      })
      .catch((err) => {
        if (!active) return;
        setError(guestErrorMessage(err, t('checkin.verify.errors.loadFailed')));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [token, t]);

  const handleContinue = () => {
    navigate('/guest-checkin/form');
  };

  if (loading) {
    return (
      <Container maxWidth="sm" sx={{ mt: 8 }}>
        <LogoLoader variant="page" label={t('checkin.verify.loading')} />
      </Container>
    );
  }

  if (error || !booking || !guest) {
    return (
      <Container maxWidth="sm" sx={{ mt: { xs: 2, sm: 8 }, mb: 4 }}>
        <Paper elevation={3} sx={{ p: { xs: 2.5, sm: 4 } }}>
          <Alert severity="error" role="alert">
            {error || t('checkin.verify.errors.notFound')}
          </Alert>
          <Button
            variant="outlined"
            fullWidth
            sx={{ mt: 3 }}
            onClick={() => navigate('/guest-checkin')}
          >
            {t('checkin.backToStart')}
          </Button>
        </Paper>
      </Container>
    );
  }

  // Rendered in the active interface language, not a hardcoded English
  // locale: a guest reading the portal in Bahasa Melayu or 简体中文 sees the
  // weekday and month in that language. `dateFormatter` is the app's cached
  // Intl wrapper (src/i18n/format.ts), the same one formatHotelDate uses.
  const formatDate = (dateStr: string) => {
    const parsed = new Date(dateStr);
    if (Number.isNaN(parsed.getTime())) return dateStr;
    return dateFormatter({
      weekday: 'long',
      year: 'numeric',
      month: 'long',
      day: 'numeric',
    }).format(parsed);
  };

  const calculateNights = () => {
    const checkIn = new Date(booking.check_in_date);
    const checkOut = new Date(booking.check_out_date);
    const diffTime = Math.abs(checkOut.getTime() - checkIn.getTime());
    return Math.ceil(diffTime / (1000 * 60 * 60 * 24));
  };

  return (
    <Container maxWidth="md" sx={{ mt: { xs: 2, sm: 8 }, mb: 4 }}>
      <Paper elevation={3} sx={{ p: { xs: 2.5, sm: 4 } }}>
        <Box sx={{ textAlign: 'center', mb: 4 }}>
          <Typography variant="h4" component="h1" gutterBottom>
            {t('checkin.verify.title')}
          </Typography>
          <Typography variant="body2" sx={{
            color: "text.secondary"
          }}>
            {t('checkin.verify.subtitle')}
          </Typography>
        </Box>

        <Box sx={{ mb: 4 }}>
          <Typography variant="h6" component="h2" color="primary" gutterBottom>
            {t('checkin.verify.guestInfo')}
          </Typography>
          <Divider sx={{ mb: 2 }} />
          <Grid container spacing={{ xs: 0.75, sm: 2 }}>
            <Grid size={{ xs: 12, sm: 5 }}>
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {t('checkin.verify.fields.name')}
              </Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 7 }}>
              <Typography variant="body2" sx={{
                fontWeight: "bold"
              }}>
                {guest.nick_name}
              </Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 5 }}>
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {t('checkin.verify.fields.email')}
              </Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 7 }}>
              <Typography variant="body2" sx={{ overflowWrap: 'anywhere' }}>{guest.email}</Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 5 }}>
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {t('checkin.verify.fields.phone')}
              </Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 7 }}>
              <Typography variant="body2">{guest.phone || t('checkin.verify.notProvided')}</Typography>
            </Grid>
          </Grid>
        </Box>

        <Box sx={{ mb: 4 }}>
          <Typography variant="h6" component="h2" color="primary" gutterBottom>
            {t('checkin.verify.stayInfo')}
          </Typography>
          <Divider sx={{ mb: 2 }} />
          <Grid container spacing={{ xs: 0.75, sm: 2 }}>
            <Grid size={{ xs: 12, sm: 5 }}>
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {t('checkin.verify.fields.bookingNumber')}
              </Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 7 }}>
              <Typography variant="body2" sx={{
                fontWeight: "bold"
              }}>
                {booking.folio_number || booking.id}
              </Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 5 }}>
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {t('checkin.verify.fields.checkIn')}
              </Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 7 }}>
              <Typography variant="body2">{formatDate(booking.check_in_date)}</Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 5 }}>
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {t('checkin.verify.fields.checkOut')}
              </Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 7 }}>
              <Typography variant="body2">{formatDate(booking.check_out_date)}</Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 5 }}>
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {t('checkin.verify.fields.nights')}
              </Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 7 }}>
              <Typography variant="body2">{calculateNights()}</Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 5 }}>
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {t('checkin.verify.fields.roomType')}
              </Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 7 }}>
              <Typography variant="body2">{booking.room_type || t('checkin.verify.standardRoom')}</Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 5 }}>
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {t('checkin.verify.fields.guests')}
              </Typography>
            </Grid>
            <Grid size={{ xs: 12, sm: 7 }}>
              <Typography variant="body2">
                {t('checkin.verify.adults', { count: booking.number_of_guests || 1 })}
              </Typography>
            </Grid>
          </Grid>
        </Box>

        {booking.pre_checkin_completed && (
          <Alert severity="success" role="alert" sx={{ mb: 3 }}>
            {t('checkin.verify.alreadyCompleted')}
          </Alert>
        )}

        <Stack direction={{ xs: 'column-reverse', sm: 'row' }} spacing={1.5}>
          <Button
            variant="outlined"
            onClick={() => navigate('/guest-checkin')}
            sx={{ flex: 1, minHeight: 44 }}
          >
            {t('common:actions.cancel')}
          </Button>
          <Button
            variant="contained"
            onClick={handleContinue}
            sx={{ flex: 1, minHeight: 44 }}
            size="large"
          >
            {t('checkin.verify.continue')}
          </Button>
        </Stack>
      </Paper>
    </Container>
  );
};

export default GuestCheckInVerify;
