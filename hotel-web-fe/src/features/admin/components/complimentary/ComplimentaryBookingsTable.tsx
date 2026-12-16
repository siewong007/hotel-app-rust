import React, { useMemo, useState } from 'react';
import {
  Box,
  Chip,
  IconButton,
  InputAdornment,
  Paper,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  Edit as EditIcon,
  Delete as DeleteIcon,
  Search as SearchIcon,
} from '@mui/icons-material';
import type { BookingWithDetails } from '../../../../types';
import { filterAndSortBookings, getStatusColor } from './utils';
import { formatDateRange } from '../../../../utils/formatters';
import { formatHotelDate } from '../../../../utils/date';
import { statusLabel, useTranslation } from '../../../../i18n';
import { DataTable, type ColumnDef } from '../../../../components/data-table/DataTable';
import { MobileCardRow } from '../../../../components/data-table/MobileCardRow';

interface ComplimentaryBookingsTableProps {
  bookings: BookingWithDetails[];
  loading?: boolean;
  onEdit: (booking: BookingWithDetails) => void;
  onRemove: (booking: BookingWithDetails) => void;
}

const ComplimentaryBookingsTable: React.FC<ComplimentaryBookingsTableProps> = ({
  bookings,
  loading = false,
  onEdit,
  onRemove,
}) => {
  const { t } = useTranslation('bookings');
  const [searchQuery, setSearchQuery] = useState('');

  const filteredBookings = useMemo(
    () => filterAndSortBookings(bookings, searchQuery, 'created_at', 'desc'),
    [bookings, searchQuery],
  );

  const columns = useMemo<ColumnDef<BookingWithDetails>[]>(
    () => [
      {
        accessorKey: 'booking_number',
        header: t('comp.colBooking'),
        meta: { sortKind: 'alphanumeric' },
      },
      {
        accessorKey: 'guest_name',
        header: t('comp.colGuest'),
        meta: { sortKind: 'text' },
        cell: ({ row }) => {
          const booking = row.original;
          return (
            <>
              <Typography variant="body2">{booking.guest_name}</Typography>
              <Typography variant="caption" sx={{ color: 'text.secondary' }}>
                {booking.guest_email}
              </Typography>
            </>
          );
        },
      },
      {
        accessorKey: 'room_number',
        header: t('comp.colRoom'),
        meta: { sortKind: 'alphanumeric' },
        cell: ({ row }) => {
          const booking = row.original;
          return (
            <>
              <Typography variant="body2">{booking.room_number}</Typography>
              <Typography variant="caption" sx={{ color: 'text.secondary' }}>
                {booking.room_type}
              </Typography>
            </>
          );
        },
      },
      {
        id: 'dates',
        accessorKey: 'check_in_date',
        header: t('comp.colDates'),
        meta: { sortKind: 'date' },
        cell: ({ row }) => {
          const booking = row.original;
          return (
            <>
              <Typography variant="body2">
                {formatHotelDate(booking.check_in_date)} -{' '}
                {formatHotelDate(booking.check_out_date)}
              </Typography>
              {booking.complimentary_start_date && booking.complimentary_end_date && (
                <Typography variant="caption" sx={{ color: 'success.main' }}>
                  {t('comp.compPrefix', {
                    range: formatDateRange(
                      booking.complimentary_start_date,
                      booking.complimentary_end_date,
                    ),
                  })}
                </Typography>
              )}
            </>
          );
        },
      },
      {
        accessorKey: 'complimentary_nights',
        header: t('comp.colCompNights'),
        cell: ({ row }) => (
          <Chip
            label={t('comp.nights', { count: row.original.complimentary_nights || 0 })}
            size="small"
            color="success"
          />
        ),
      },
      {
        id: 'reason',
        header: t('comp.colReason'),
        enableSorting: false,
        cell: ({ row }) => {
          const booking = row.original;
          return (
            <Tooltip title={booking.complimentary_reason || t('comp.noReason')}>
              <Typography
                variant="body2"
                sx={{
                  maxWidth: 150,
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap',
                }}
              >
                {booking.complimentary_reason || '-'}
              </Typography>
            </Tooltip>
          );
        },
      },
      {
        accessorKey: 'status',
        header: t('comp.colStatus'),
        cell: ({ row }) => (
          <Chip
            label={statusLabel(t, 'booking', row.original.status as string)}
            size="small"
            color={getStatusColor(row.original.status as string)}
          />
        ),
      },
      {
        id: 'actions',
        header: t('comp.colActions'),
        enableSorting: false,
        meta: { stopRowClick: true },
        cell: ({ row }) => {
          const booking = row.original;
          return (
            <Box sx={{ display: 'flex', gap: 0.5 }}>
              <Tooltip title={t('comp.editAria')}>
                <IconButton
                  size="small"
                  color="primary"
                  aria-label={t('comp.editAria')}
                  onClick={() => onEdit(booking)}
                >
                  <EditIcon fontSize="small" />
                </IconButton>
              </Tooltip>
              <Tooltip title={t('comp.removeAria')}>
                <IconButton
                  size="small"
                  color="error"
                  aria-label={t('comp.removeAria')}
                  onClick={() => onRemove(booking)}
                >
                  <DeleteIcon fontSize="small" />
                </IconButton>
              </Tooltip>
            </Box>
          );
        },
      },
    ],
    [onEdit, onRemove, t],
  );

  return (
    <>
      <TextField
        fullWidth
        variant="outlined"
        placeholder={t('comp.searchPlaceholder')}
        value={searchQuery}
        onChange={(e) => setSearchQuery(e.target.value)}
        sx={{ mb: 2 }}
        slotProps={{
          input: {
            startAdornment: (
              <InputAdornment position="start">
                <SearchIcon />
              </InputAdornment>
            ),
          },
        }}
      />

      <DataTable
        data={filteredBookings}
        columns={columns}
        loading={loading}
        loadingRowCount={5}
        getRowId={(b) => String(b.id)}
        emptyMessage={t('comp.empty')}
        containerProps={{ component: Paper, sx: { overflowX: 'auto' } }}
        getRowProps={() => ({ hover: true })}
        mobileCardFlush
        renderMobileCard={(booking) => (
          <MobileCardRow
            title={`${booking.guest_name} · ${booking.booking_number}`}
            subtitle={`${t('list.roomNumber', { number: booking.room_number })} ${booking.room_type ?? ''} · ${formatHotelDate(booking.check_in_date)} – ${formatHotelDate(booking.check_out_date)}`}
            wrapSubtitle
            meta={
              booking.complimentary_start_date && booking.complimentary_end_date
                ? `${t('comp.compNights', { count: booking.complimentary_nights || 0 })} · ${formatDateRange(booking.complimentary_start_date, booking.complimentary_end_date)}`
                : t('comp.compNights', { count: booking.complimentary_nights || 0 })
            }
            wrapMeta
            onClick={() => onEdit(booking)}
            status={
              <Chip
                label={statusLabel(t, 'booking', booking.status as string)}
                size="small"
                color={getStatusColor(booking.status as string)}
              />
            }
            footer={
              <>
                <Tooltip title={t('comp.editAria')}>
                  <IconButton
                    size="small"
                    color="primary"
                    aria-label={t('comp.editAria')}
                    onClick={() => onEdit(booking)}
                  >
                    <EditIcon fontSize="small" />
                  </IconButton>
                </Tooltip>
                <Tooltip title={t('comp.removeAria')}>
                  <IconButton
                    size="small"
                    color="error"
                    aria-label={t('comp.removeAria')}
                    onClick={() => onRemove(booking)}
                  >
                    <DeleteIcon fontSize="small" />
                  </IconButton>
                </Tooltip>
              </>
            }
          />
        )}
      />
    </>
  );
};

export default ComplimentaryBookingsTable;
