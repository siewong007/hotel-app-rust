import React, { useMemo } from 'react';
import { Box, Chip, Paper, Stack, Typography } from '@mui/material';
import CalendarMonthIcon from '@mui/icons-material/CalendarMonth';
import type { HotelEvent } from '../../../api/events.service';
import { EmptyState, StatusChip } from '../../../components';
import { useCurrency } from '../../../hooks/useCurrency';
import { useTranslation } from '../../../i18n';
import { formatHotelDate, formatHotelDateTime, toHotelDateString } from '../../../utils/date';
import { toMoneyNumber } from '../../../utils/money';
import { EVENT_STATUS_TONE } from '../constants';

interface EventScheduleViewProps {
  events: HotelEvent[];
  onSelectEvent: (event: HotelEvent) => void;
}

export const EventScheduleView: React.FC<EventScheduleViewProps> = ({
  events,
  onSelectEvent,
}) => {
  const { t, tOr } = useTranslation('events');
  const { format: formatCurrency } = useCurrency();

  const groupedByDate = useMemo(() => {
    const map = new Map<string, HotelEvent[]>();
    const sorted = [...events].sort((a, b) => a.start_at.localeCompare(b.start_at));
    for (const ev of sorted) {
      const dateKey = toHotelDateString(ev.start_at) || '—';
      const bucket = map.get(dateKey) ?? [];
      bucket.push(ev);
      map.set(dateKey, bucket);
    }
    return Array.from(map.entries());
  }, [events]);

  if (groupedByDate.length === 0) {
    return <EmptyState icon={<CalendarMonthIcon />} title={t('events.scheduleEmpty')} />;
  }

  return (
    <Stack spacing={2}>
      {groupedByDate.map(([dateKey, dayEvents]) => (
        <Paper key={dateKey} sx={{ p: 2 }}>
          <Typography variant="subtitle1" component="h2" sx={{ fontWeight: 800, mb: 1.5 }}>
            {formatHotelDate(dateKey, dateKey)}
          </Typography>
          <Stack spacing={1.25}>
            {dayEvents.map((ev) => (
              <Box
                key={ev.id}
                onClick={() => onSelectEvent(ev)}
                sx={{
                  p: 1.5,
                  borderRadius: 1.5,
                  border: '1px solid var(--hotel-border-subtle)',
                  cursor: 'pointer',
                  '&:hover': { bgcolor: 'action.hover' },
                }}
              >
                <Stack
                  direction={{ xs: 'column', sm: 'row' }}
                  spacing={1}
                  sx={{ justifyContent: 'space-between', alignItems: { sm: 'center' } }}
                >
                  <Box>
                    <Stack direction="row" spacing={1} useFlexGap sx={{ alignItems: 'center', flexWrap: 'wrap' }}>
                      <Typography variant="body2" sx={{ fontWeight: 700 }}>
                        {ev.title}
                      </Typography>
                      <Typography
                        variant="caption"
                        sx={{ fontFamily: 'monospace' }}
                        color="text.secondary"
                      >
                        {ev.event_code}
                      </Typography>
                      {ev.is_public_guest_event && (
                        <Chip size="small" color="info" label={t('events.publicEventBadge')} />
                      )}
                    </Stack>
                    <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mt: 0.25 }}>
                      {`${ev.venue_name ?? `#${ev.venue_id}`} · ${formatHotelDateTime(ev.start_at)} → ${formatHotelDateTime(ev.end_at)}`}
                    </Typography>
                    <Typography variant="caption" color="text.secondary">
                      {`${t('events.setupTeardown', { setup: ev.setup_minutes, teardown: ev.teardown_minutes })} · ${t('events.attendeesLabel', { expected: ev.expected_attendees })}`}
                    </Typography>
                  </Box>
                  <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
                    <Typography variant="body2" sx={{ fontWeight: 700 }}>
                      {formatCurrency(toMoneyNumber(ev.total_amount))}
                    </Typography>
                    <StatusChip
                      status={ev.status}
                      label={tOr(`statuses.${ev.status}`, ev.status)}
                      tone={EVENT_STATUS_TONE[ev.status] ?? 'neutral'}
                    />
                  </Stack>
                </Stack>
              </Box>
            ))}
          </Stack>
        </Paper>
      ))}
    </Stack>
  );
};
