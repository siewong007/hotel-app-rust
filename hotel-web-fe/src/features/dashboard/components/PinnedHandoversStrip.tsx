import React, { useEffect, useState } from 'react';
import { Alert, Box, Button, Card, CardContent, Chip, Stack, Typography } from '@mui/material';
import PushPinIcon from '@mui/icons-material/PushPin';
import { Link } from '../../../router';
import { ShiftsService, type ShiftHandover } from '../../../api/shifts.service';
import { useTranslation } from '../../../i18n';
import { formatHotelDate } from '../../../utils/date';

/**
 * Compact strip on the front-desk dashboard surfacing pinned shift handover
 * notes and linking directly to the full Shifts & Cashier logbook (`/shifts`).
 */
export const PinnedHandoversStrip: React.FC<{ refreshKey?: number }> = ({ refreshKey = 0 }) => {
  const { t } = useTranslation('operations');
  const [notes, setNotes] = useState<ShiftHandover[]>([]);
  const [error, setError] = useState('');

  useEffect(() => {
    let cancelled = false;
    ShiftsService.listHandovers({ pinned_only: true, page_size: 5 })
      .then((res) => {
        if (cancelled) return;
        setNotes(res.items.filter((item) => item.status !== 'resolved'));
        setError('');
      })
      .catch(() => {
        if (!cancelled) setError(t('dashboardPinned.loadFailed'));
      });
    return () => {
      cancelled = true;
    };
  }, [refreshKey, t]);

  return (
    <Card sx={{ mb: 2, boxShadow: 1 }} data-testid="pinned-handovers-strip">
      <CardContent sx={{ p: 2, '&:last-child': { pb: 2 } }}>
        <Stack
          direction="row"
          spacing={1}
          sx={{ justifyContent: 'space-between', alignItems: 'center', mb: 1 }}
        >
          <Stack direction="row" spacing={0.75} sx={{ alignItems: 'center' }}>
            <PushPinIcon fontSize="small" color="warning" />
            <Typography variant="subtitle2" component="h2" sx={{ fontWeight: 600 }}>
              {t('dashboardPinned.title')}
            </Typography>
          </Stack>
          <Button component={Link} to="/shifts" size="small">
            {t('dashboardPinned.viewAll')}
          </Button>
        </Stack>

        {error ? (
          <Alert severity="warning">{error}</Alert>
        ) : notes.length === 0 ? (
          <Typography variant="body2" sx={{ color: 'text.secondary' }}>
            {t('dashboardPinned.empty')}
          </Typography>
        ) : (
          <Box>
            {notes.map((note) => (
              <Box
                key={note.id}
                component={Link}
                to="/shifts"
                sx={{
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  gap: 1.5,
                  py: 1,
                  textDecoration: 'none',
                  color: 'inherit',
                  borderBottom: '1px solid var(--hotel-border-subtle)',
                  '&:last-child': { borderBottom: 'none' },
                }}
              >
                <Box sx={{ minWidth: 0 }}>
                  <Typography variant="body2" sx={{ fontWeight: 600 }} noWrap>
                    {note.title}
                  </Typography>
                  <Typography variant="caption" sx={{ color: 'text.secondary', display: 'block' }} noWrap>
                    {note.body}
                  </Typography>
                </Box>
                <Stack direction="row" spacing={0.5} sx={{ alignItems: 'center', flexShrink: 0 }}>
                  {note.room_number && (
                    <Chip
                      size="small"
                      label={t('dashboardPinned.roomTag', { number: note.room_number })}
                    />
                  )}
                  <Chip
                    size="small"
                    color={note.priority === 'urgent' || note.priority === 'high' ? 'warning' : 'default'}
                    label={`${formatHotelDate(note.shift_date)} · ${t(`shifts.shiftNames.${note.shift_name}`)}`}
                  />
                </Stack>
              </Box>
            ))}
          </Box>
        )}
      </CardContent>
    </Card>
  );
};

export default PinnedHandoversStrip;
