import { useEffect, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Chip,
  IconButton,
  MenuItem,
  Stack,
  Switch,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import EventAvailableOutlinedIcon from '@mui/icons-material/EventAvailableOutlined';
import DeleteOutlineIcon from '@mui/icons-material/DeleteOutlined';
import AutoFixHighOutlinedIcon from '@mui/icons-material/AutoFixHighOutlined';
import AddOutlinedIcon from '@mui/icons-material/AddOutlined';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { AdminService, type SeasonalThemeSchedule } from '../../../../api/admin.service';
import { queryKeys } from '../../../../api/queryKeys';
import { useTranslation } from '../../../../i18n';
import {
  normalizeSeasonalTheme,
  SEASONAL_THEME_REGISTRY,
  SEASONAL_THEMES,
  type SeasonalTheme,
} from '../../../../theme';

function toLocalDateTimeInput(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '';
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function defaultWindowInputs(): { start: string; end: string } {
  const now = new Date();
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 0, 0);
  const end = new Date(start.getTime() + 7 * 86400_000);
  return {
    start: toLocalDateTimeInput(start.toISOString()),
    end: toLocalDateTimeInput(end.toISOString()),
  };
}

export function SeasonalSchedulePanel({ canManage }: { canManage: boolean }) {
  const { t } = useTranslation('admin');
  const queryClient = useQueryClient();
  const defaults = defaultWindowInputs();

  const [season, setSeason] = useState<SeasonalTheme>('hari_raya');
  const [label, setLabel] = useState('');
  const [startsAt, setStartsAt] = useState(defaults.start);
  const [endsAt, setEndsAt] = useState(defaults.end);
  const [priority, setPriority] = useState(10);
  const [feedback, setFeedback] = useState<{ kind: 'success' | 'error'; text: string } | null>(null);

  const schedulesQuery = useQuery({
    queryKey: ['settings', 'seasonal-schedules'] as const,
    queryFn: () => AdminService.getSeasonalSchedules(),
    enabled: canManage,
  });
  const [nowMs, setNowMs] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNowMs(Date.now()), 60_000);
    return () => window.clearInterval(timer);
  }, []);

  const invalidateSchedulesAndSettings = () => {
    void queryClient.invalidateQueries({ queryKey: ['settings', 'seasonal-schedules'] });
    void queryClient.invalidateQueries({ queryKey: queryKeys.settings.all });
  };

  const createMutation = useMutation({
    mutationFn: () =>
      AdminService.createSeasonalSchedule({
        season,
        label: label.trim() || undefined,
        starts_at: new Date(startsAt).toISOString(),
        ends_at: new Date(endsAt).toISOString(),
        priority,
        auto_revert_to: 'normal',
        enabled: true,
      }),
    onSuccess: () => {
      setLabel('');
      setFeedback({ kind: 'success', text: t('settings.seasonalSchedules.saved') });
      invalidateSchedulesAndSettings();
    },
    onError: (err) => {
      setFeedback({
        kind: 'error',
        text: err instanceof Error ? err.message : t('settings.seasonalSchedules.error'),
      });
    },
  });

  const toggleMutation = useMutation({
    mutationFn: (row: SeasonalThemeSchedule) =>
      AdminService.updateSeasonalSchedule(row.id, { enabled: !row.enabled }),
    onSuccess: invalidateSchedulesAndSettings,
  });

  const deleteMutation = useMutation({
    mutationFn: (id: number) => AdminService.deleteSeasonalSchedule(id),
    onSuccess: invalidateSchedulesAndSettings,
  });

  const presetsMutation = useMutation({
    mutationFn: () => AdminService.applySeasonalPresets(new Date().getFullYear()),
    onSuccess: (res) => {
      setFeedback({
        kind: 'success',
        text: t('settings.seasonalSchedules.presetsApplied', {
          created: res.created.length,
          skipped: res.skipped,
        }),
      });
      invalidateSchedulesAndSettings();
    },
    onError: (err) => {
      setFeedback({
        kind: 'error',
        text: err instanceof Error ? err.message : t('settings.seasonalSchedules.error'),
      });
    },
  });

  if (!canManage) return null;

  const schedules = schedulesQuery.data ?? [];
  const canSubmit =
    Boolean(startsAt && endsAt) &&
    new Date(endsAt).getTime() > new Date(startsAt).getTime() &&
    !createMutation.isPending;

  return (
    <Box sx={{ mt: 3 }}>
      <Box
        sx={{
          display: 'flex',
          flexWrap: 'wrap',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 1.5,
          mb: 1.5,
        }}
      >
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
          <EventAvailableOutlinedIcon fontSize="small" color="primary" />
          <Typography variant="subtitle1" component="h3" sx={{ fontWeight: 600 }}>
            {t('settings.seasonalSchedules.title')}
          </Typography>
        </Box>
        <Button
          size="small"
          variant="outlined"
          disabled={presetsMutation.isPending}
          startIcon={<AutoFixHighOutlinedIcon fontSize="small" />}
          onClick={() => presetsMutation.mutate()}
        >
          {t('settings.seasonalSchedules.applyPresets', { year: new Date().getFullYear() })}
        </Button>
      </Box>

      <Typography variant="body2" sx={{ color: 'text.secondary', mb: 2 }}>
        {t('settings.seasonalSchedules.hint')}
      </Typography>

      {feedback && (
        <Alert severity={feedback.kind} onClose={() => setFeedback(null)} sx={{ mb: 2 }}>
          {feedback.text}
        </Alert>
      )}

      <Box
        sx={{
          display: 'grid',
          gridTemplateColumns: { xs: '1fr', md: '1.1fr 1.2fr 1.2fr 1.2fr 0.7fr auto' },
          gap: 1.25,
          alignItems: 'center',
          p: 1.5,
          borderRadius: 2,
          border: '1px solid',
          borderColor: 'divider',
          bgcolor: 'var(--hotel-surface-sunken)',
          mb: 2,
        }}
      >
        <TextField
          select
          size="small"
          label={t('settings.seasonalSchedules.seasonField')}
          value={season}
          onChange={(e) => setSeason(normalizeSeasonalTheme(e.target.value))}
        >
          {SEASONAL_THEMES.filter((id) => id !== 'normal').map((id) => (
            <MenuItem key={id} value={id}>
              {t(SEASONAL_THEME_REGISTRY[id].labelKey)}
            </MenuItem>
          ))}
        </TextField>

        <TextField
          size="small"
          label={t('settings.seasonalSchedules.labelField')}
          value={label}
          onChange={(e) => setLabel(e.target.value)}
          slotProps={{ htmlInput: { maxLength: 120 } }}
        />

        <TextField
          size="small"
          type="datetime-local"
          label={t('settings.seasonalSchedules.startsAtField')}
          value={startsAt}
          onChange={(e) => setStartsAt(e.target.value)}
          slotProps={{ inputLabel: { shrink: true } }}
        />

        <TextField
          size="small"
          type="datetime-local"
          label={t('settings.seasonalSchedules.endsAtField')}
          value={endsAt}
          onChange={(e) => setEndsAt(e.target.value)}
          slotProps={{ inputLabel: { shrink: true } }}
        />

        <TextField
          size="small"
          type="number"
          label={t('settings.seasonalSchedules.priorityField')}
          value={priority}
          onChange={(e) => setPriority(Number(e.target.value) || 0)}
        />

        <Button
          variant="contained"
          size="small"
          disabled={!canSubmit}
          startIcon={<AddOutlinedIcon />}
          onClick={() => createMutation.mutate()}
        >
          {t('settings.seasonalSchedules.addButton')}
        </Button>
      </Box>

      {schedules.length === 0 ? (
        <Typography variant="body2" sx={{ color: 'text.secondary', fontStyle: 'italic' }}>
          {t('settings.seasonalSchedules.empty')}
        </Typography>
      ) : (
        <Stack spacing={1}>
          {schedules.map((item) => {
            const seasonId = normalizeSeasonalTheme(item.season);
            const def = SEASONAL_THEME_REGISTRY[seasonId];
            const startMs = new Date(item.starts_at).getTime();
            const endMs = new Date(item.ends_at).getTime();
            const isActiveNow = item.enabled && startMs <= nowMs && endMs > nowMs;

            return (
              <Box
                key={item.id}
                sx={{
                  display: 'flex',
                  flexWrap: 'wrap',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 1.5,
                  px: 1.5,
                  py: 1,
                  borderRadius: 1.5,
                  border: '1px solid',
                  borderColor: isActiveNow ? 'primary.main' : 'divider',
                  bgcolor: isActiveNow
                    ? 'var(--hotel-primary-subtle)'
                    : 'var(--hotel-surface-raised)',
                }}
              >
                <Box sx={{ minWidth: 0, flex: '1 1 240px' }}>
                  <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, flexWrap: 'wrap' }}>
                    <Typography variant="body2" sx={{ fontWeight: 700 }}>
                      {item.label || t(def.labelKey)}
                    </Typography>
                    <Chip size="small" label={t(def.labelKey)} variant="outlined" />
                    {isActiveNow && (
                      <Chip
                        size="small"
                        color="primary"
                        label={t('settings.seasonalSchedules.activeNow')}
                      />
                    )}
                  </Box>
                  <Typography variant="caption" sx={{ color: 'text.secondary' }}>
                    {new Date(item.starts_at).toLocaleString()} — {new Date(item.ends_at).toLocaleString()}
                  </Typography>
                </Box>

                <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.75 }}>
                  <Switch
                    size="small"
                    checked={item.enabled}
                    disabled={toggleMutation.isPending}
                    onChange={() => toggleMutation.mutate(item)}
                    slotProps={{ input: { 'aria-label': item.label || t(def.labelKey) } }}
                  />
                  <Tooltip title={t('settings.seasonalSchedules.deleteAction')}>
                    <IconButton
                      size="small"
                      disabled={deleteMutation.isPending}
                      aria-label={t('settings.seasonalSchedules.deleteAction')}
                      onClick={() => deleteMutation.mutate(item.id)}
                    >
                      <DeleteOutlineIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                </Box>
              </Box>
            );
          })}
        </Stack>
      )}
    </Box>
  );
}
