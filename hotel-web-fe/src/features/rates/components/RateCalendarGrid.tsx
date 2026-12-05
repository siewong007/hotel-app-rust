import { useMemo } from 'react';
import { Box, Paper, Stack, Typography, alpha, useTheme } from '@mui/material';
import type { Theme } from '@mui/material/styles';

import { dateFormatter } from '../../../i18n/format';
import { useTranslation } from '../../../i18n/useTranslation';
import { useIsPhone } from '../../../hooks/useIsPhone';
import type { RateCalendarCell, RateCalendarRoomType } from '../types';
import { formatCurrency } from '../../../utils/currency';

const asDate = (date: string) => new Date(`${date}T12:00:00`);

export interface RateCalendarGridProps {
  roomTypes: RateCalendarRoomType[];
  dates: string[];
  cells: Map<string, RateCalendarCell>;
  currency: string;
  today: string;
  onInspectCell(cell: RateCalendarCell, anchor: HTMLElement): void;
}

export const rateCellKey = (roomTypeId: number, date: string) =>
  `${roomTypeId}:${date}`;

const occupancyColor = (pct: number, theme: Theme) => {
  if (pct >= 90) return theme.palette.error.main;
  if (pct >= 70) return theme.palette.warning.main;
  return theme.palette.success.main;
};

/**
 * Staff rate matrix: room type × stay date. Read-mostly — each cell shows the
 * resolved effective rate with an occupancy bar; clicking a cell opens the
 * resolution breakdown popover. Editing happens through the plan editor and
 * the bulk-rates dialog, never directly on cells.
 */
export const RateCalendarGrid = ({
  roomTypes,
  dates,
  cells,
  currency,
  today,
  onInspectCell,
}: RateCalendarGridProps) => {
  const { t } = useTranslation('rates');
  const isPhone = useIsPhone();
  const theme = useTheme();
  const weekdayShort = dateFormatter({ weekday: 'short' });
  const dayNum = dateFormatter({ day: 'numeric' });
  const grid = useMemo(
    () =>
      roomTypes.map((room) => ({
        room,
        row: dates.map((date) => cells.get(rateCellKey(room.room_type_id, date))),
      })),
    [roomTypes, dates, cells],
  );

  if (isPhone) {
    return (
      <Stack spacing={1.5}>
        {grid.map(({ room, row }) => (
          <Paper key={room.room_type_id} variant="outlined" sx={{ borderRadius: 2, overflow: 'hidden' }}>
            <Box
              sx={{
                px: 1.5,
                py: 1,
                borderBottom: 1,
                borderColor: 'divider',
                bgcolor: 'background.default',
                display: 'flex',
                alignItems: 'baseline',
                justifyContent: 'space-between',
                gap: 1,
              }}
            >
              <Typography variant="subtitle2" sx={{ fontWeight: 800 }}>
                {room.name}
              </Typography>
              <Typography variant="caption" color="text.secondary">
                {room.code}
              </Typography>
            </Box>
            <Box
              sx={{
                display: 'flex',
                overflowX: 'auto',
                scrollSnapType: 'x proximity',
                WebkitOverflowScrolling: 'touch',
              }}
            >
              {row.map((cell, index) => {
                const date = dates[index];
                const isToday = date === today;
                if (!cell) {
                  return (
                    <Box
                      key={date}
                      sx={{
                        flex: '0 0 82px',
                        minHeight: 74,
                        borderRight: 1,
                        borderColor: 'divider',
                        p: 1,
                        '&:last-of-type': { borderRight: 0 },
                      }}
                    >
                      <Typography variant="caption" color="text.secondary" sx={{ fontWeight: 700, display: 'block', textAlign: 'center' }}>
                        {isToday ? t('calendar.today') : weekdayShort.format(asDate(date))} {dayNum.format(asDate(date))}
                      </Typography>
                    </Box>
                  );
                }
                const occupancy = Number.parseFloat(cell.occupancy_pct);
                return (
                  <Box
                    key={cell.stay_date}
                    component="button"
                    type="button"
                    aria-label={t('calendar.cellAria', {
                      name: room.name,
                      date: cell.stay_date,
                      rate: cell.effective_rate,
                    })}
                    onClick={(event) => onInspectCell(cell, event.currentTarget as HTMLElement)}
                    sx={{
                      flex: '0 0 84px',
                      scrollSnapAlign: 'start',
                      p: 1,
                      border: 0,
                      borderRight: 1,
                      borderColor: 'divider',
                      bgcolor: isToday ? alpha(theme.palette.primary.main, 0.06) : 'background.paper',
                      color: 'text.primary',
                      font: 'inherit',
                      textAlign: 'left',
                      cursor: 'pointer',
                      '&:last-of-type': { borderRight: 0 },
                      '&:hover': { bgcolor: 'action.hover' },
                    }}
                  >
                    <Typography variant="caption" color="text.secondary" sx={{ fontWeight: 700, display: 'block' }} noWrap>
                      {isToday ? t('calendar.today') : weekdayShort.format(asDate(date))} {dayNum.format(asDate(date))}
                    </Typography>
                    <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.5, mt: 0.25 }}>
                      <Typography
                        variant="body2"
                        sx={{
                          fontWeight: 800,
                          fontVariantNumeric: 'tabular-nums',
                          color: cell.is_base_rate ? 'text.secondary' : 'text.primary',
                        }}
                        noWrap
                      >
                        {formatCurrency(cell.effective_rate, currency)}
                      </Typography>
                      {cell.custom_price !== null && (
                        <Box
                          component="span"
                          aria-label={t('calendar.onlineOverrideAria')}
                          sx={{ width: 6, height: 6, borderRadius: '50%', bgcolor: 'secondary.main', flexShrink: 0 }}
                        />
                      )}
                    </Box>
                    <Box sx={{ mt: 0.5, height: 3, borderRadius: 2, bgcolor: 'action.disabledBackground', overflow: 'hidden' }}>
                      <Box sx={{ width: `${Math.min(occupancy, 100)}%`, height: '100%', bgcolor: occupancyColor(occupancy, theme) }} />
                    </Box>
                    <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mt: 0.25 }} noWrap>
                      {t('calendar.soldLine', { sold: cell.sold_rooms, physical: cell.physical_rooms })}
                    </Typography>
                  </Box>
                );
              })}
            </Box>
          </Paper>
        ))}
      </Stack>
    );
  }

  return (
    <Paper
      variant="outlined"
      sx={{ borderRadius: 3, overflow: 'auto', maxHeight: 'min(72vh, 720px)' }}
    >
      <Box
        component="table"
        role="grid"
        aria-label={t('calendar.gridAria')}
        sx={{
          borderCollapse: 'separate',
          borderSpacing: 0,
          width: '100%',
          minWidth: 180 + dates.length * 92,
        }}
      >
        <Box component="thead">
          <Box component="tr" role="row">
            <Box
              component="th"
              role="columnheader"
              sx={{
                position: 'sticky',
                top: 0,
                left: 0,
                zIndex: 4,
                minWidth: 180,
                p: 1.5,
                bgcolor: 'background.paper',
                borderRight: 1,
                borderBottom: 1,
                borderColor: 'divider',
                textAlign: 'left',
                color: 'text.secondary',
                fontSize: '0.75rem',
                fontWeight: 700,
                letterSpacing: 0.4,
              }}
            >
              {t('calendar.colHeader')}
            </Box>
            {dates.map((date) => (
              <Box
                component="th"
                role="columnheader"
                key={date}
                sx={{
                  position: 'sticky',
                  top: 0,
                  zIndex: 3,
                  minWidth: 92,
                  py: 0.5,
                  px: 0.5,
                  bgcolor:
                    date === today
                      ? alpha(theme.palette.primary.main, 0.08)
                      : 'background.paper',
                  borderRight: 1,
                  borderBottom: 1,
                  borderColor: 'divider',
                  textAlign: 'center',
                }}
              >
                <Typography
                  variant="caption"
                  component="div"
                  sx={{ color: 'text.secondary', fontWeight: 700 }}
                >
                  {date === today ? t('calendar.today') : weekdayShort.format(asDate(date))}
                </Typography>
                <Typography component="div" sx={{ fontWeight: 800, lineHeight: 1.1 }}>
                  {dayNum.format(asDate(date))}
                </Typography>
              </Box>
            ))}
          </Box>
        </Box>
        <Box component="tbody">
          {grid.map(({ room, row }) => (
            <Box component="tr" role="row" key={room.room_type_id}>
              <Box
                component="th"
                role="rowheader"
                sx={{
                  position: 'sticky',
                  left: 0,
                  zIndex: 2,
                  bgcolor: 'background.paper',
                  borderRight: 1,
                  borderBottom: 1,
                  borderColor: 'divider',
                  px: 1.5,
                  py: 0.5,
                  minWidth: 180,
                  textAlign: 'left',
                }}
              >
                <Typography sx={{ fontWeight: 800, lineHeight: 1.2 }} noWrap>
                  {room.name}
                </Typography>
                <Typography variant="caption" color="text.secondary">
                  {room.code}
                </Typography>
              </Box>
              {row.map((cell, index) => {
                if (!cell) {
                  return (
                    <Box
                      component="td"
                      role="gridcell"
                      key={dates[index]}
                      sx={{ borderRight: 1, borderBottom: 1, borderColor: 'divider' }}
                    />
                  );
                }
                const occupancy = Number.parseFloat(cell.occupancy_pct);
                return (
                  <Box
                    component="td"
                    role="gridcell"
                    key={cell.stay_date}
                    sx={{
                      p: 0,
                      borderRight: 1,
                      borderBottom: 1,
                      borderColor: 'divider',
                      bgcolor:
                        cell.stay_date === today
                          ? alpha(theme.palette.primary.main, 0.05)
                          : 'transparent',
                    }}
                  >
                    <Box
                      component="button"
                      type="button"
                      aria-label={t('calendar.cellAria', {
                        name: room.name,
                        date: cell.stay_date,
                        rate: cell.effective_rate,
                      })}
                      onClick={(event) =>
                        onInspectCell(cell, event.currentTarget as HTMLElement)
                      }
                      sx={{
                        display: 'block',
                        width: '100%',
                        minHeight: 56,
                        px: 0.75,
                        py: 0.5,
                        border: 0,
                        bgcolor: 'transparent',
                        cursor: 'pointer',
                        textAlign: 'left',
                        font: 'inherit',
                        '&:hover': { bgcolor: 'action.hover' },
                        '&:focus-visible': {
                          outline: `3px solid ${theme.palette.primary.dark}`,
                          outlineOffset: -3,
                        },
                      }}
                    >
                      <Box sx={{ display: 'flex', alignItems: 'baseline', gap: 0.5 }}>
                        <Typography
                          sx={{
                            fontWeight: 800,
                            lineHeight: 1.1,
                            color: cell.is_base_rate
                              ? 'text.secondary'
                              : 'text.primary',
                          }}
                        >
                          {formatCurrency(cell.effective_rate, currency)}
                        </Typography>
                        {cell.custom_price !== null && (
                          <Box
                            component="span"
                            title={t('calendar.onlineOverride')}
                            aria-label={t('calendar.onlineOverrideAria')}
                            sx={{
                              width: 7,
                              height: 7,
                              borderRadius: '50%',
                              bgcolor: 'secondary.main',
                              flexShrink: 0,
                            }}
                          />
                        )}
                        {!cell.online_booking_enabled && (
                          <Typography
                            variant="caption"
                            color="warning.main"
                            sx={{ fontWeight: 700 }}
                          >
                            {t('calendar.off')}
                          </Typography>
                        )}
                      </Box>
                      <Box
                        sx={{
                          mt: 0.5,
                          height: 3,
                          borderRadius: 2,
                          bgcolor: 'action.disabledBackground',
                          overflow: 'hidden',
                        }}
                      >
                        <Box
                          sx={{
                            width: `${Math.min(occupancy, 100)}%`,
                            height: '100%',
                            bgcolor: occupancyColor(occupancy, theme),
                          }}
                        />
                      </Box>
                      <Typography variant="caption" color="text.secondary">
                        {t('calendar.soldLine', { sold: cell.sold_rooms, physical: cell.physical_rooms })}
                      </Typography>
                    </Box>
                  </Box>
                );
              })}
            </Box>
          ))}
        </Box>
      </Box>
    </Paper>
  );
};
