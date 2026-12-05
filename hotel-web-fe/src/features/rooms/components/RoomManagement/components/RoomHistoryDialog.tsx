import React from 'react';
import {
  Dialog,
  DialogTitle,
  DialogContent,
  DialogActions,
  Box,
  Typography,
  IconButton,
  Alert,
  Paper,
  Grid,
  Divider,
  Button,
  Stack,
  Chip,
} from '@mui/material';
import {
  History as HistoryIcon,
  Cancel as CancelIcon,
  Person as PersonIcon,
  Login as LoginIcon,
  CheckCircle as CheckCircleIcon,
  CleaningServices as CleaningIcon,
  Build as MaintenanceIcon,
  EventAvailable as BookingIcon,
} from '@mui/icons-material';
import { LogoLoader } from '../../../../../components';
import { Room, RoomHistory, BookingWithDetails } from '../../../../../types';
import { useTranslation } from '../../../../../i18n/useTranslation';
import { formatHotelDate, formatHotelDateTime } from '../../../../../utils/date';
import { getLocalizedStatusLabel } from '../../../config';

interface RoomHistoryDialogProps {
  open: boolean;
  onClose: () => void;
  room: Room | null;
  loading: boolean;
  history: RoomHistory[];
  currentBooking?: BookingWithDetails;
  onViewGuestDetails: (guestId: string | number) => void;
}

const RoomHistoryDialog: React.FC<RoomHistoryDialogProps> = ({
  open,
  onClose,
  room,
  loading,
  history,
  currentBooking,
  onViewGuestDetails,
}) => {
  const { t } = useTranslation('rooms');
  return (
    <Dialog open={open} onClose={onClose} maxWidth="md" fullWidth>
      <DialogTitle sx={{ bgcolor: 'primary.main', color: 'var(--hotel-on-primary)', py: 2, px: 3 }}>
        <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
          <Box sx={{ display: 'flex', alignItems: 'flex-start', gap: 1.5, flexDirection: 'column' }}>
            <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.5 }}>
              <HistoryIcon sx={{ fontSize: 28 }} />
              <Typography variant="h6" component="span" sx={{ fontWeight: 600 }}>
                {t('history.title', { room: room?.room_number })}
              </Typography>
            </Box>
            <Typography variant="caption" sx={{ opacity: 0.9, ml: 5 }}>
              {room?.room_type} • {t('history.currentStatus')}: {room?.status ? getLocalizedStatusLabel(t, room.status) : t('history.unknown')}
            </Typography>
          </Box>
          <IconButton
            onClick={onClose}
            sx={{ color: 'var(--hotel-on-primary)' }}
            aria-label={t('history.closeAria')}
          >
            <CancelIcon />
          </IconButton>
        </Box>
      </DialogTitle>
      <DialogContent sx={{ p: 0 }}>
        {loading ? (
          <LogoLoader variant="page" minHeight={120} />
        ) : history.length === 0 ? (
          <Alert severity="info" sx={{ m: 2 }}>
            {t('history.empty')}
          </Alert>
        ) : (
          <Box sx={{ p: 2 }}>
            {/* Current Status Section */}
            {room && (
              <Paper sx={{ p: 2, mb: 2, bgcolor: 'primary.50', borderLeft: 4, borderColor: 'primary.main' }}>
                <Typography variant="subtitle2" gutterBottom sx={{
                  fontWeight: 600
                }}>
                  {t('history.currentStatus')}
                </Typography>
                <Grid container spacing={2}>
                  <Grid size={{ xs: 12, sm: 6 }}>
                    <Typography variant="caption" sx={{
                      color: "text.secondary"
                    }}>{t('fields.status')}</Typography>
                    <Typography variant="body2" sx={{
                      fontWeight: 600
                    }}>
                      {room.status ? getLocalizedStatusLabel(t, room.status).toUpperCase() : t('history.unknown').toUpperCase()}
                    </Typography>
                  </Grid>
                  <Grid size={{ xs: 12, sm: 6 }}>
                    <Typography variant="caption" sx={{
                      color: "text.secondary"
                    }}>{t('history.availableFlag')}</Typography>
                    <Typography variant="body2" sx={{
                      fontWeight: 600
                    }}>
                      {room.available ? t('common:actions.yes') : t('common:actions.no')}
                    </Typography>
                  </Grid>
                  {room.status_notes && (
                    <Grid size={12}>
                      <Typography variant="caption" sx={{
                        color: "text.secondary"
                      }}>{t('fields.notes')}</Typography>
                      <Typography variant="body2">{room.status_notes}</Typography>
                    </Grid>
                  )}
                  {currentBooking && (
                    <>
                      <Grid size={12}>
                        <Divider sx={{ my: 1 }} />
                      </Grid>
                      <Grid size={{ xs: 12, sm: 6 }}>
                        <Typography variant="caption" sx={{
                          color: "text.secondary"
                        }}>{t('fields.guest')}</Typography>
                        <Typography variant="body2" sx={{
                          fontWeight: 600
                        }}>
                          {currentBooking.guest_name}
                        </Typography>
                      </Grid>
                      <Grid size={{ xs: 12, sm: 6 }}>
                        <Typography variant="caption" sx={{
                          color: "text.secondary"
                        }}>{t('history.bookingPeriod')}</Typography>
                        <Typography variant="body2">
                          {formatHotelDate(currentBooking.check_in_date)} - {formatHotelDate(currentBooking.check_out_date)}
                        </Typography>
                      </Grid>
                      <Grid size={12}>
                        <Button
                          size="small"
                          variant="outlined"
                          startIcon={<PersonIcon />}
                          onClick={() => onViewGuestDetails(currentBooking.guest_id)}
                        >
                          {t('history.viewGuestDetails')}
                        </Button>
                      </Grid>
                    </>
                  )}
                </Grid>
              </Paper>
            )}

            {/* History Timeline */}
            <Typography
              variant="subtitle2"
              gutterBottom
              sx={{
                fontWeight: 600,
                mt: 2,
                mb: 1
              }}>
              {t('history.timeline')}
            </Typography>
            <Stack spacing={1}>
              {history.map((entry) => {
                const statusIcon = entry.to_status === 'occupied' ? <LoginIcon /> :
                                 entry.to_status === 'available' ? <CheckCircleIcon /> :
                                 entry.to_status === 'cleaning' || entry.to_status === 'reserved_dirty' ? <CleaningIcon /> :
                                 entry.to_status === 'maintenance' ? <MaintenanceIcon /> :
                                 entry.to_status === 'reserved' ? <BookingIcon /> :
                                 <HistoryIcon />;

                const statusColor = entry.to_status === 'occupied' ? 'var(--hotel-warning)' :
                                  entry.to_status === 'available' ? 'var(--hotel-success)' :
                                  entry.to_status === 'cleaning' || entry.to_status === 'reserved_dirty' ? 'var(--hotel-warning)' :
                                  entry.to_status === 'maintenance' ? 'var(--hotel-danger)' :
                                  entry.to_status === 'reserved' ? 'var(--hotel-info)' :
                                  'var(--hotel-neutral)';

                return (
                  <Paper
                    key={entry.id}
                    sx={{
                      p: 2,
                      borderLeft: 4,
                      borderColor: statusColor,
                      cursor: entry.guest_id ? 'pointer' : 'default',
                      '&:hover': entry.guest_id ? {
                        bgcolor: 'var(--hotel-surface-raised)',
                        boxShadow: 2,
                      } : {},
                    }}
                    onClick={() => entry.guest_id && onViewGuestDetails(entry.guest_id)}
                  >
                    <Grid container spacing={1} sx={{
                      alignItems: "center"
                    }}>
                      <Grid>
                        <Box
                          sx={{
                            width: 40,
                            height: 40,
                            borderRadius: '50%',
                            bgcolor: `color-mix(in srgb, ${statusColor} 15%, transparent)`,
                            display: 'flex',
                            alignItems: 'center',
                            justifyContent: 'center',
                            color: statusColor,
                          }}
                        >
                          {statusIcon}
                        </Box>
                      </Grid>
                      <Grid size="grow">
                        <Typography variant="body2" sx={{
                          fontWeight: 600
                        }}>
                          {entry.from_status ? `${getLocalizedStatusLabel(t, entry.from_status).toUpperCase()} → ${getLocalizedStatusLabel(t, entry.to_status).toUpperCase()}` : getLocalizedStatusLabel(t, entry.to_status).toUpperCase()}
                        </Typography>
                        <Typography variant="caption" sx={{
                          color: "text.secondary"
                        }}>
                          {formatHotelDateTime(entry.created_at)}
                          {entry.changed_by_name && ` • ${t('history.by', { name: entry.changed_by_name })}`}
                        </Typography>
                        {entry.guest_name && (
                          <Typography
                            variant="caption"
                            sx={{
                              display: "block",
                              mt: 0.5
                            }}>
                            {t('fields.guest')}: {entry.guest_name}
                            {entry.start_date && entry.end_date && (
                              <> • {formatHotelDate(entry.start_date)} - {formatHotelDate(entry.end_date)}</>
                            )}
                          </Typography>
                        )}
                        {entry.notes && (
                          <Typography
                            variant="caption"
                            sx={{
                              display: "block",
                              color: "text.secondary",
                              mt: 0.5
                            }}>
                            {entry.notes}
                          </Typography>
                        )}
                        {entry.guest_id && (
                          <Chip
                            label={t('history.viewGuestChip')}
                            size="small"
                            sx={{ mt: 1 }}
                            icon={<PersonIcon />}
                          />
                        )}
                      </Grid>
                    </Grid>
                  </Paper>
                );
              })}
            </Stack>
          </Box>
        )}
      </DialogContent>
      <DialogActions sx={{ px: { xs: 2, sm: 3 }, pt: 2, pb: { xs: 'calc(14px + var(--sab, 0px))', sm: 2 }, bgcolor: 'var(--hotel-surface-raised)', borderTop: 1, borderColor: 'divider' }}>
        <Button onClick={onClose} variant="outlined">{t('common:actions.close')}</Button>
      </DialogActions>
    </Dialog>
  );
};

export default RoomHistoryDialog;
