import { Box, Button, Divider, Popover, Stack, Typography } from '@mui/material';

import { BottomSheet } from '../../../components';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n/useTranslation';
import type { RateCalendarCell } from '../types';
import { formatCurrency } from '../../../utils/currency';
import { formatHotelDate } from '../../../utils/date';

export interface RateCellPopoverProps {
  cell: RateCalendarCell | null;
  roomTypeName: string;
  anchor: HTMLElement | null;
  currency: string;
  onClose(): void;
  onBulkUpdate?: () => void;
}

const Row = ({ label, value }: { label: string; value: string }) => (
  <Box sx={{ display: 'flex', justifyContent: 'space-between', gap: 3 }}>
    <Typography variant="body2" color="text.secondary">
      {label}
    </Typography>
    <Typography variant="body2" sx={{ fontWeight: 600 }}>
      {value}
    </Typography>
  </Box>
);

/** Read-only resolution breakdown for one calendar cell. */
export const RateCellPopover = ({
  cell,
  roomTypeName,
  anchor,
  currency,
  onClose,
  onBulkUpdate,
}: RateCellPopoverProps) => {
  const { t } = useTranslation('rates');
  const isPhone = useIsPhone();
  const open = Boolean(anchor && cell);

  const breakdown = cell ? (
    <>
      <Typography variant="caption" color="text.secondary">
        {cell.rate_plan_code === 'BASE'
          ? t('popover.baseFallback')
          : t('popover.ratePlan', { code: cell.rate_plan_code })}
      </Typography>
      <Divider sx={{ my: 1.5 }} />
      <Box sx={{ display: 'grid', gap: 0.75 }}>
        <Row label={t('popover.planRate')} value={formatCurrency(cell.plan_rate, currency)} />
        <Row
          label={t('popover.onlineOverride')}
          value={
            cell.custom_price !== null
              ? formatCurrency(cell.custom_price, currency)
              : '—'
          }
        />
        <Row
          label={t('popover.effectiveRate')}
          value={formatCurrency(cell.effective_rate, currency)}
        />
        <Divider sx={{ my: 0.5 }} />
        <Row
          label={t('popover.occupancy')}
          value={`${cell.sold_rooms}/${cell.physical_rooms} (${cell.occupancy_pct}%)`}
        />
        <Row label={t('popover.available')} value={String(cell.available_rooms)} />
        <Row
          label={t('popover.walkInReserved')}
          value={String(cell.walk_in_reserved_rooms)}
        />
        <Row
          label={t('popover.onlineBooking')}
          value={cell.online_booking_enabled ? t('popover.open') : t('popover.stopped')}
        />
      </Box>
    </>
  ) : null;

  if (isPhone) {
    return (
      <BottomSheet
        open={open}
        onClose={onClose}
        title={cell ? `${roomTypeName} · ${formatHotelDate(cell.stay_date)}` : undefined}
        footer={
          onBulkUpdate ? (
            <Stack direction="row" spacing={1} sx={{ width: '100%' }}>
              <Button variant="outlined" fullWidth onClick={onClose}>
                {t('common:actions.close')}
              </Button>
              <Button
                variant="contained"
                fullWidth
                onClick={() => {
                  onClose();
                  onBulkUpdate();
                }}
              >
                {t('actions.bulkRates')}
              </Button>
            </Stack>
          ) : undefined
        }
      >
        {breakdown}
      </BottomSheet>
    );
  }

  return (
  <Popover
    open={open}
    anchorEl={anchor}
    onClose={onClose}
    anchorOrigin={{ vertical: 'bottom', horizontal: 'left' }}
  >
    {cell && (
      <Box sx={{ p: 2, minWidth: 280 }}>
        <Typography sx={{ fontWeight: 800 }}>
          {roomTypeName} · {formatHotelDate(cell.stay_date)}
        </Typography>
        {breakdown}
      </Box>
    )}
  </Popover>
  );
};
