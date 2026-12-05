import React, { useState, useMemo } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { queryStaleTime } from '../../../api/queryConfig';
import { queryKeys } from '../../../api/queryKeys';
import {
  Box,
  Typography,
  Paper,
  Button,
  Alert,
  Tabs,
  Tab,
} from '@mui/material';
import {
  Refresh as RefreshIcon,
  CardGiftcard as GiftIcon,
} from '@mui/icons-material';
import { BookingsService, GuestsService, RoomsService } from '../../../api';
import { BookingWithDetails } from '../../../types';
import { TabPanel } from '../../../components';
import PageHeader from '../../../components/common/PageHeader';
import SummaryCards from './complimentary/SummaryCards';
import ComplimentaryBookingsTable from './complimentary/ComplimentaryBookingsTable';
import GuestCreditsPanel from './complimentary/GuestCreditsPanel';
import {
  EditComplimentaryDialog,
  RemoveComplimentaryDialog,
} from './complimentary/BookingComplimentaryDialogs';
import {
  AddCreditDialog,
  EditCreditDialog,
  DeleteCreditDialog,
} from './complimentary/CreditDialogs';
import type {
  GuestCredit,
  ComplimentarySummary,
  GuestOption,
  RoomTypeOption,
} from './complimentary/types';
import { useTranslation } from '../../../i18n';

export default function ComplimentaryManagementPage() {
  const { t } = useTranslation('admin');
  const queryClient = useQueryClient();

  // UI state
  const [tabValue, setTabValue] = useState(0);

  // Dialog state
  const [editDialogOpen, setEditDialogOpen] = useState(false);
  const [deleteDialogOpen, setDeleteDialogOpen] = useState(false);
  const [selectedBooking, setSelectedBooking] = useState<BookingWithDetails | null>(null);

  // Credit CRUD dialog state
  const [addCreditDialogOpen, setAddCreditDialogOpen] = useState(false);
  const [editCreditDialogOpen, setEditCreditDialogOpen] = useState(false);
  const [deleteCreditDialogOpen, setDeleteCreditDialogOpen] = useState(false);
  const [selectedCredit, setSelectedCredit] = useState<GuestCredit | null>(null);

  const complimentaryQuery = useQuery({
    queryKey: queryKeys.complimentary.list(),
    queryFn: async () => {
      const [bookingsData, creditsData, summaryData, roomTypesData] = await Promise.all([
        BookingsService.getComplimentaryBookings(),
        BookingsService.getGuestsWithCredits(),
        BookingsService.getComplimentarySummary(),
        RoomsService.getRoomTypes(),
      ]);
      return {
        bookings: (bookingsData || []) as BookingWithDetails[],
        guestCredits: (creditsData?.credits || []) as GuestCredit[],
        summary: summaryData as ComplimentarySummary | null,
        roomTypes: (roomTypesData || []) as RoomTypeOption[],
      };
    },
    staleTime: queryStaleTime.short,
  });

  // Load the full guest picker list only when opening AddCreditDialog rather
  // than pulling every guest row on initial page render.
  const guestsQuery = useQuery({
    queryKey: queryKeys.guests.list(),
    queryFn: async () => (await GuestsService.getAllGuests()) as GuestOption[],
    enabled: addCreditDialogOpen,
    staleTime: queryStaleTime.standard,
  });

  const bookings = useMemo(
    () => complimentaryQuery.data?.bookings ?? [],
    [complimentaryQuery.data]
  );
  const guestCredits = complimentaryQuery.data?.guestCredits ?? [];
  const summary = complimentaryQuery.data?.summary ?? null;
  const loading = complimentaryQuery.isLoading;
  const queryError = complimentaryQuery.error as Error | null;
  const [dismissedError, setDismissedError] = useState<string | null>(null);
  const error = queryError && queryError.message !== dismissedError ? queryError.message : null;
  const setError = (value: string | null) => {
    if (value === null && queryError) setDismissedError(queryError.message);
  };
  const loadData = () => {
    queryClient.invalidateQueries({ queryKey: queryKeys.complimentary.all });
    queryClient.invalidateQueries({ queryKey: queryKeys.bookings.all });
    queryClient.invalidateQueries({ queryKey: queryKeys.guests.all });
  };

  const guests = guestsQuery.data ?? [];
  const roomTypes = complimentaryQuery.data?.roomTypes ?? [];

  const handleEditClick = (booking: BookingWithDetails) => {
    setSelectedBooking(booking);
    setEditDialogOpen(true);
  };

  const handleDeleteClick = (booking: BookingWithDetails) => {
    setSelectedBooking(booking);
    setDeleteDialogOpen(true);
  };

  const handleEditCreditClick = (credit: GuestCredit) => {
    setSelectedCredit(credit);
    setEditCreditDialogOpen(true);
  };

  const handleDeleteCreditClick = (credit: GuestCredit) => {
    setSelectedCredit(credit);
    setDeleteCreditDialogOpen(true);
  };

  return (
    <Box sx={{ p: { xs: 0, sm: 3 } }}>
      {/* Header */}
      <PageHeader
        title={
          <>
            <GiftIcon sx={{ mr: 1, fontSize: 28, verticalAlign: 'text-bottom' }} />
            {t('complimentary.title')}
          </>
        }
        sx={{ mb: 3 }}
        actions={
          <Button variant="outlined" startIcon={<RefreshIcon />} onClick={loadData}>
            {t('common:actions.refresh')}
          </Button>
        }
      />
      {/* Error Alert */}
      {error && (
        <Alert severity="error" sx={{ mb: 2 }} onClose={() => setError(null)}>
          {error}
        </Alert>
      )}
      {/* Summary Cards */}
      {summary && <SummaryCards summary={summary} />}
      {/* Tabs */}
      <Paper sx={{ mb: 2 }}>
        {/* Scrollable: both labels carry a count, so the pair exceeds a
            320px viewport. */}
        <Tabs
          value={tabValue}
          onChange={(_, newValue) => setTabValue(newValue)}
          variant="scrollable"
          scrollButtons="auto"
          allowScrollButtonsMobile
        >
          <Tab label={t('complimentary.tabs.bookings', { count: bookings?.length || 0 })} />
          <Tab
            label={t('complimentary.tabs.credits', { count: guestCredits?.length || 0 })}
          />
        </Tabs>
      </Paper>
      {/* Tab Panels */}
      <TabPanel value={tabValue} index={0} contentSx={{ pt: 2 }}>
        <ComplimentaryBookingsTable
          bookings={bookings}
          loading={loading}
          onEdit={handleEditClick}
          onRemove={handleDeleteClick}
        />
      </TabPanel>
      <TabPanel value={tabValue} index={1} contentSx={{ pt: 2 }}>
        <GuestCreditsPanel
          credits={guestCredits}
          loading={loading}
          onAdd={() => setAddCreditDialogOpen(true)}
          onEdit={handleEditCreditClick}
          onDelete={handleDeleteCreditClick}
        />
      </TabPanel>
      {/* Booking complimentary dialogs */}
      <EditComplimentaryDialog
        open={editDialogOpen}
        booking={selectedBooking}
        onClose={() => setEditDialogOpen(false)}
        onCompleted={loadData}
      />
      <RemoveComplimentaryDialog
        open={deleteDialogOpen}
        booking={selectedBooking}
        onClose={() => setDeleteDialogOpen(false)}
        onCompleted={loadData}
      />
      {/* Credit CRUD dialogs */}
      <AddCreditDialog
        open={addCreditDialogOpen}
        guests={guests}
        roomTypes={roomTypes}
        onClose={() => setAddCreditDialogOpen(false)}
        onCompleted={loadData}
      />
      <EditCreditDialog
        open={editCreditDialogOpen}
        credit={selectedCredit}
        onClose={() => setEditCreditDialogOpen(false)}
        onCompleted={loadData}
      />
      <DeleteCreditDialog
        open={deleteCreditDialogOpen}
        credit={selectedCredit}
        onClose={() => setDeleteCreditDialogOpen(false)}
        onCompleted={loadData}
      />
    </Box>
  );
}
