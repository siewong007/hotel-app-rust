import React from 'react';
import { Box, Typography, IconButton } from '@mui/material';
import { Hotel as HotelIcon, Close as CloseIcon } from '@mui/icons-material';
import { Room } from '../../../../../types';
import { BookingTokens } from '../bookingTokens';
import { useTranslation } from '../../../../../i18n/useTranslation';

interface BookingModalHeaderProps {
  D: BookingTokens;
  room: Room | null;
  roomCount: number;
  selectedRoomNumbers: string;
  roomIsAvailable: boolean | null;
  processing: boolean;
  onClose: () => void;
}

const BookingModalHeader: React.FC<BookingModalHeaderProps> = ({
  D,
  room,
  roomCount,
  selectedRoomNumbers,
  roomIsAvailable,
  processing,
  onClose,
}) => {
  const { t } = useTranslation('rooms');

  return (
  <Box sx={{ display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: { xs: 1.25, sm: 1.75 }, px: { xs: 2, sm: 2.75 }, py: { xs: 1.5, sm: 2 }, borderBottom: `1px solid ${D.border}`, bgcolor: D.surface }}>
    <Box sx={{
      width: 40,
      height: 40,
      borderRadius: 1.25,
      background: 'var(--hotel-primary-subtle)',
      border: '1px solid var(--hotel-primary-border)',
      display: 'grid',
      placeItems: 'center',
      color: 'var(--hotel-primary-text)',
    }}>
      <HotelIcon sx={{ fontSize: 22 }} />
    </Box>
    <Box>
      <Typography sx={{ m: 0, fontSize: 17, fontWeight: 700, color: D.ink, lineHeight: 1.2 }}>
        {t('unified.titleNew')}
      </Typography>
      <Typography sx={{ m: 0, mt: '2px', fontSize: 12, color: D.ink3 }}>
        {t('unified.subtitle')}
      </Typography>
    </Box>
    <Box sx={{ flex: 1 }} />
    {room && (
      <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.25, bgcolor: D.surface2, border: `1px solid ${D.border}`, borderRadius: 1.25, px: 1.5, py: 0.75 }}>
        <Typography sx={{ fontSize: 18, fontWeight: 800, letterSpacing: '-0.5px', color: D.ink, lineHeight: 1 }}>
          {roomCount > 1 ? t('common:count.rooms', { count: roomCount }) : room.room_number}
        </Typography>
        <Box>
          <Typography sx={{ fontSize: 10, fontWeight: 700, color: D.ink3, letterSpacing: 0.6, textTransform: 'uppercase' }}>
            {roomCount > 1 ? selectedRoomNumbers : room.room_type}
          </Typography>
          <Typography sx={{ fontSize: 11, fontWeight: 700, color: D.green, mt: '1px' }}>
            ● {roomIsAvailable === false ? t('config.roomStatus.unavailable') : t('config.roomStatus.available')}
          </Typography>
        </Box>
      </Box>
    )}
    <IconButton
      onClick={onClose}
      disabled={processing}
      aria-label={t('common:actions.close')}
      sx={{
        // 44px touch floor on phones; the dense 32px square stays from sm up.
        width: { xs: 44, sm: 32 },
        height: { xs: 44, sm: 32 },
        borderRadius: 1,
        color: D.ink3,
        border: '1px solid transparent',
        '&:hover': { borderColor: D.border, bgcolor: D.surface2, color: D.ink },
      }}
    >
      <CloseIcon sx={{ fontSize: 18 }} />
    </IconButton>
  </Box>
  );
};

export default BookingModalHeader;
