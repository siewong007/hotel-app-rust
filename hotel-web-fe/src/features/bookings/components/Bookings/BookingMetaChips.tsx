import { Chip, Tooltip } from '@mui/material';
import PublicIcon from '@mui/icons-material/Public';

import type { BookingChannelInfo } from '../../utils/bookingChannel';
import { useTranslation } from '../../../../i18n';

/** Booking metadata chips shared by the list row (desktop) and the detail
 * panel. Per-chip exports let each call site keep its own ordering. */
export const BookingChannelChip = ({ channel }: { channel: BookingChannelInfo }) => {
  const { t } = useTranslation('bookings');
  return (
    <Tooltip title={t('list.onlineBookingTooltip', { channel: channel.name })} arrow>
      <Chip
        size="small"
        icon={<PublicIcon />}
        label={channel.abbreviation}
        sx={{
          height: 22,
          minWidth: 60,
          maxWidth: 'none',
          flexShrink: 0,
          fontWeight: 900,
          bgcolor: channel.background,
          color: channel.color,
          border: `1px solid color-mix(in srgb, ${channel.color} 20%, transparent)`,
          '& .MuiChip-icon': {
            color: channel.color,
            fontSize: 14,
            ml: 0.65,
            mr: -0.35,
          },
          '& .MuiChip-label': {
            px: 0.8,
            overflow: 'visible',
          },
        }}
      />
    </Tooltip>
  );
};

export const BillingChip = ({ label }: { label: string }) => (
  <Chip size="small" label={label} sx={{ height: 22, fontWeight: 800 }} />
);

export const NightAuditChip = () => {
  const { t } = useTranslation('bookings');
  return (
    <Chip size="small" label={t('list.nightAudit')} variant="outlined" sx={{ height: 22, fontWeight: 900 }} />
  );
};

/** Marks a room that belongs to a multi-room booking (group number). */
export const GroupChip = ({ groupNumber }: { groupNumber: string }) => {
  const { t } = useTranslation('bookings');
  return (
    <Tooltip title={t('list.groupTooltip', { number: groupNumber })} arrow>
      <Chip
        size="small"
        variant="outlined"
        color="primary"
        label={t('list.groupChip', { number: groupNumber })}
        data-testid="booking-group-chip"
        sx={{ height: 22, fontWeight: 800 }}
      />
    </Tooltip>
  );
};
