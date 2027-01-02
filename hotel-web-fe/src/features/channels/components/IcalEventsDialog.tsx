import {
  Alert,
  Box,
  Button,
  Chip,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Stack,
  Typography,
} from '@mui/material';

import {
  BottomSheet,
  DataTable,
  EmptyState,
  LogoLoader,
  MobileCardRow,
  StatusChip,
  type ColumnDef,
} from '../../../components';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n/useTranslation';
import { formatHotelDateTime } from '../../../utils/date';
import { formatDateRange, formatStatusLabel } from '../../../utils/formatters';
import { useIcalFeedEvents } from '../hooks/useIcalFeeds';
import type { IcalExternalEvent, IcalFeed } from '../types';

interface Props {
  feed: IcalFeed | null;
  onClose: () => void;
}

export const IcalEventsDialog = ({ feed, onClose }: Props) => {
  const { t } = useTranslation('channels');
  const isPhone = useIsPhone();
  const eventsQuery = useIcalFeedEvents(feed?.id ?? null);
  const events = eventsQuery.data ?? [];

  const title = t('ical.events.title', { name: feed?.name ?? '' });

  const body = (
    <Box>
      {eventsQuery.isLoading ? (
        <LogoLoader variant="inline" />
      ) : eventsQuery.isError ? (
        <Alert severity="error">{t('ical.events.loadError')}</Alert>
      ) : events.length === 0 ? (
        <EmptyState
          title={t('ical.events.emptyTitle')}
          description={t('ical.events.emptyBody')}
        />
      ) : (
        <DataTable
          data={events}
          getRowId={(event) => String(event.id)}
          isMobile={isPhone}
          mobileCardFlush
          tableProps={{ size: 'small', 'aria-label': title }}
          containerProps={{ sx: { overflowX: 'auto' } }}
          getRowProps={() => ({ hover: true })}
          columns={[
            {
              id: 'summary',
              header: t('ical.events.colSummary'),
              accessorFn: (ev) => ev.summary || ev.external_uid,
              cell: ({ row }) => (
                <Box>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {row.original.summary || row.original.external_uid}
                  </Typography>
                  {row.original.summary ? (
                    <Typography variant="caption" color="text.secondary">
                      {row.original.external_uid}
                    </Typography>
                  ) : null}
                </Box>
              ),
            },
            {
              id: 'dates',
              header: t('ical.events.colDates'),
              accessorFn: (ev) => formatDateRange(ev.start_date, ev.end_date),
            },
            {
              id: 'status',
              header: t('ical.events.colStatus'),
              accessorFn: (ev) => formatStatusLabel(ev.raw_status),
            },
            {
              id: 'conflict',
              header: t('ical.events.colConflict'),
              cell: ({ row }) =>
                row.original.has_conflict ? (
                  <StatusChip
                    status="conflict"
                    label={
                      row.original.conflict_booking_id
                        ? t('ical.events.conflictBooking', {
                            id: row.original.conflict_booking_id,
                          })
                        : t('ical.events.conflictLabel')
                    }
                    tone="error"
                  />
                ) : (
                  <StatusChip
                    status="ok"
                    label={t('ical.events.noConflict')}
                    tone="success"
                  />
                ),
            },
            {
              id: 'synced_at',
              header: t('ical.events.colSyncedAt'),
              accessorFn: (ev) => formatHotelDateTime(ev.synced_at),
            },
          ] as ColumnDef<IcalExternalEvent>[]}
          renderMobileCard={(ev) => (
            <MobileCardRow
              title={ev.summary || ev.external_uid}
              subtitle={formatDateRange(ev.start_date, ev.end_date)}
              meta={formatHotelDateTime(ev.synced_at)}
              status={
                ev.has_conflict ? (
                  <Chip
                    size="small"
                    color="error"
                    label={
                      ev.conflict_booking_id
                        ? t('ical.events.conflictBooking', { id: ev.conflict_booking_id })
                        : t('ical.events.conflictLabel')
                    }
                  />
                ) : (
                  <Chip size="small" color="success" variant="outlined" label={t('ical.events.noConflict')} />
                )
              }
            />
          )}
        />
      )}
    </Box>
  );

  if (isPhone) {
    return (
      <BottomSheet
        open={feed !== null}
        onClose={onClose}
        title={title}
        footer={
          <Button fullWidth variant="outlined" onClick={onClose}>
            {t('common:actions.close')}
          </Button>
        }
      >
        {body}
      </BottomSheet>
    );
  }

  return (
    <Dialog open={feed !== null} onClose={onClose} fullWidth maxWidth="md">
      <DialogTitle>{title}</DialogTitle>
      <DialogContent dividers>
        <Stack spacing={1.5}>{body}</Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>{t('common:actions.close')}</Button>
      </DialogActions>
    </Dialog>
  );
};
