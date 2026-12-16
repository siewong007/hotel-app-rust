import CelebrationOutlinedIcon from '@mui/icons-material/CelebrationOutlined';
import LocationOnOutlinedIcon from '@mui/icons-material/LocationOnOutlined';
import ScheduleOutlinedIcon from '@mui/icons-material/ScheduleOutlined';
import {
  Box,
  Card,
  CardContent,
  Chip,
  Divider,
  Stack,
  Typography,
} from '@mui/material';
import { useEffect, useState } from 'react';
import {
  GuestPortalService,
  type PublicGuestEvent,
} from '../../../../api/guestPortal.service';
import { dateFormatter, useTranslation } from '../../../../i18n';
import { formatStatusLabel } from '../../../../utils/formatters';

function formatEventWindow(startAt: string, endAt: string): string {
  const start = new Date(startAt);
  const end = new Date(endAt);
  if (Number.isNaN(start.getTime())) return startAt;
  const datePart = dateFormatter({
    month: 'short',
    day: 'numeric',
    year: 'numeric',
  }).format(start);
  const startTime = dateFormatter({
    hour: 'numeric',
    minute: '2-digit',
  }).format(start);
  if (Number.isNaN(end.getTime())) return `${datePart} · ${startTime}`;
  const endTime = dateFormatter({
    hour: 'numeric',
    minute: '2-digit',
  }).format(end);
  return `${datePart} · ${startTime} – ${endTime}`;
}

export function UpcomingEventsCard() {
  const { t, tOr } = useTranslation('guestPortal');
  const [events, setEvents] = useState<PublicGuestEvent[]>([]);
  const [loaded, setLoaded] = useState(false);

  useEffect(() => {
    let cancelled = false;
    void GuestPortalService.getPublicEvents()
      .then((items) => {
        if (!cancelled && Array.isArray(items)) {
          setEvents(items);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setEvents([]);
        }
      })
      .finally(() => {
        if (!cancelled) {
          setLoaded(true);
        }
      });
    return () => {
      cancelled = true;
    };
  }, []);

  if (!loaded || events.length === 0) {
    return null;
  }

  return (
    <Card
      variant="outlined"
      sx={{
        borderColor: 'var(--hotel-border)',
        bgcolor: 'var(--hotel-surface-raised)',
      }}
    >
      <CardContent sx={{ p: { xs: 2.5, sm: 3 }, '&:last-child': { pb: { xs: 2.5, sm: 3 } } }}>
        <Stack
          direction="row"
          spacing={1.5}
          sx={{ alignItems: 'center', justifyContent: 'space-between', mb: 2 }}
        >
          <Box>
            <Typography
              variant="overline"
              sx={{ color: 'var(--hotel-primary-text)', fontWeight: 700, letterSpacing: '0.1em' }}
            >
              {t('dashboard.events.eyebrow')}
            </Typography>
            <Typography variant="h6" sx={{ color: 'var(--hotel-text)', fontWeight: 700 }}>
              {t('dashboard.events.title')}
            </Typography>
          </Box>
          <CelebrationOutlinedIcon sx={{ color: 'var(--hotel-primary)', fontSize: 28 }} />
        </Stack>

        <Stack spacing={2} divider={<Divider flexItem />}>
          {events.map((event) => {
            const eventTypeLabel = tOr(
              `dashboard.events.types.${event.event_type}`,
              formatStatusLabel(event.event_type),
            );
            const venueLabel = event.venue_location
              ? `${event.venue_name} (${event.venue_location})`
              : event.venue_name;

            return (
              <Box key={event.event_code}>
                <Stack
                  direction={{ xs: 'column', sm: 'row' }}
                  spacing={1}
                  sx={{ alignItems: { sm: 'center' }, justifyContent: 'space-between' }}
                >
                  <Typography variant="subtitle1" sx={{ fontWeight: 700, color: 'var(--hotel-text)' }}>
                    {event.title}
                  </Typography>
                  <Stack direction="row" spacing={0.75} useFlexGap sx={{ flexWrap: 'wrap' }}>
                    <Chip size="small" variant="outlined" label={eventTypeLabel} />
                    {event.dress_code ? (
                      <Chip
                        size="small"
                        variant="outlined"
                        label={t('dashboard.events.dressCode', { value: event.dress_code })}
                      />
                    ) : null}
                  </Stack>
                </Stack>

                <Stack
                  direction={{ xs: 'column', sm: 'row' }}
                  spacing={{ xs: 0.5, sm: 2 }}
                  sx={{ mt: 0.75, color: 'text.secondary' }}
                >
                  <Stack direction="row" spacing={0.5} sx={{ alignItems: 'center' }}>
                    <ScheduleOutlinedIcon sx={{ fontSize: 16 }} />
                    <Typography variant="caption">
                      {formatEventWindow(event.start_at, event.end_at)}
                    </Typography>
                  </Stack>
                  <Stack direction="row" spacing={0.5} sx={{ alignItems: 'center' }}>
                    <LocationOnOutlinedIcon sx={{ fontSize: 16 }} />
                    <Typography variant="caption">{venueLabel}</Typography>
                  </Stack>
                </Stack>

                {event.public_description ? (
                  <Typography variant="body2" sx={{ color: 'text.secondary', mt: 1 }}>
                    {event.public_description}
                  </Typography>
                ) : null}
              </Box>
            );
          })}
        </Stack>
      </CardContent>
    </Card>
  );
}
