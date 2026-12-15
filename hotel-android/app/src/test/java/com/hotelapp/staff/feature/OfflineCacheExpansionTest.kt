package com.hotelapp.staff.feature

import com.hotelapp.staff.core.storage.HotelLocalStore
import com.hotelapp.staff.core.storage.StoredCacheEntry
import com.hotelapp.staff.core.storage.StoredPendingMutation
import com.hotelapp.staff.core.sync.OfflineOpsCoordinator
import com.hotelapp.staff.data.dto.BookingBoardSummaryDto
import com.hotelapp.staff.data.dto.BookingWithDetailsDto
import com.hotelapp.staff.data.dto.EkycAdminListResponseDto
import com.hotelapp.staff.data.dto.EkycApplicationSummaryDto
import com.hotelapp.staff.data.dto.EkycDashboardMetricsDto
import com.hotelapp.staff.data.dto.GuestDto
import com.hotelapp.staff.data.dto.GuestPaginatedResponseDto
import com.hotelapp.staff.data.dto.HotelOccupancySummaryDto
import com.hotelapp.staff.data.dto.NewReservationsResponseDto
import com.hotelapp.staff.data.dto.NightAuditListResponseDto
import com.hotelapp.staff.data.dto.NightAuditPreviewDto
import com.hotelapp.staff.data.dto.PaginatedResponseDto
import com.hotelapp.staff.data.dto.PendingPaymentEntryDto
import com.hotelapp.staff.data.dto.PendingPaymentPageDto
import com.hotelapp.staff.data.repository.BookingsRepository
import com.hotelapp.staff.data.repository.RoomsRepository
import com.hotelapp.staff.feature.bookings.BookingsViewModel
import com.hotelapp.staff.feature.dashboard.DashboardViewModel
import com.hotelapp.staff.feature.ekyc.EkycViewModel
import com.hotelapp.staff.feature.guests.GuestsViewModel
import com.hotelapp.staff.feature.nightaudit.NightAuditViewModel
import com.hotelapp.staff.feature.payments.PendingPaymentsViewModel
import com.hotelapp.staff.testutil.FakeBookingsRepository
import com.hotelapp.staff.testutil.FakeEkycRepository
import com.hotelapp.staff.testutil.FakeGuestsRepository
import com.hotelapp.staff.testutil.FakeOperationsRepository
import com.hotelapp.staff.testutil.FakePaymentsRepository
import com.hotelapp.staff.testutil.FakeRoomsRepository
import com.hotelapp.staff.testutil.MainDispatcherRule
import com.hotelapp.staff.testutil.TestFixtures
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import java.io.IOException

private class TestMemoryLocalStore : HotelLocalStore {
    private val cache = mutableMapOf<String, StoredCacheEntry>()
    override suspend fun putCache(key: String, payloadJson: String, nowMs: Long) {
        cache[key] = StoredCacheEntry(key, payloadJson, nowMs)
    }
    override suspend fun getCache(key: String): StoredCacheEntry? = cache[key]
    override suspend fun enqueueMutation(mutation: StoredPendingMutation) = Unit
    override suspend fun listPendingMutations(): List<StoredPendingMutation> = emptyList()
    override suspend fun deleteMutation(id: String) = Unit
    override suspend fun recordMutationFailure(id: String, error: String) = Unit
    override suspend fun clearAll() { cache.clear() }
}

@OptIn(ExperimentalCoroutinesApi::class)
class OfflineCacheExpansionTest {

    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @Test
    fun `BookingsViewModel caches page 1 and restores with banner when offline`() = runTest {
        val store = TestMemoryLocalStore()
        val offlineOps = OfflineOpsCoordinator(store)
        val repo = FakeBookingsRepository()

        val onlineVm = BookingsViewModel("all", repo, TestFixtures.idleSocketClient(), offlineOps)
        advanceUntilIdle()
        assertFalse(onlineVm.uiState.value.isShowingCachedData)
        assertEquals(1, onlineVm.uiState.value.items.size)

        val offlineRepo = FakeBookingsRepository().apply {
            listHandler = { _, _, _ -> Result.failure(IOException("Offline")) }
        }
        val offlineVm = BookingsViewModel("all", offlineRepo, TestFixtures.idleSocketClient(), offlineOps)
        advanceUntilIdle()

        assertTrue(offlineVm.uiState.value.isShowingCachedData)
        assertNull(offlineVm.uiState.value.error)
        assertEquals(1, offlineVm.uiState.value.items.size)
    }

    @Test
    fun `GuestsViewModel caches list and restores with banner when offline`() = runTest {
        val store = TestMemoryLocalStore()
        val offlineOps = OfflineOpsCoordinator(store)
        val repo = FakeGuestsRepository()

        val onlineVm = GuestsViewModel(repo, TestFixtures.idleSocketClient(), offlineOps)
        advanceUntilIdle()
        assertFalse(onlineVm.uiState.value.isShowingCachedData)
        assertEquals(1, onlineVm.uiState.value.items.size)

        repo.listResult = Result.failure(IOException("Network unavailable"))
        val offlineVm = GuestsViewModel(repo, TestFixtures.idleSocketClient(), offlineOps)
        advanceUntilIdle()

        assertTrue(offlineVm.uiState.value.isShowingCachedData)
        assertNull(offlineVm.uiState.value.error)
        assertEquals("Amina Rahman", offlineVm.uiState.value.items.single().displayName())
    }

    @Test
    fun `EkycViewModel caches queue and restores with banner when offline`() = runTest {
        val store = TestMemoryLocalStore()
        val offlineOps = OfflineOpsCoordinator(store)
        val repo = FakeEkycRepository().apply {
            listResult = Result.success(
                EkycAdminListResponseDto(
                    data = listOf(EkycApplicationSummaryDto(id = 44L, applicationId = "EKYC-44", status = "submitted")),
                    metrics = EkycDashboardMetricsDto(totalSubmitted = 1, pendingReview = 1),
                    total = 1L,
                ),
            )
        }

        val onlineVm = EkycViewModel(TestFixtures.adminSession(), repo, offlineOps = offlineOps)
        advanceUntilIdle()
        assertFalse(onlineVm.uiState.value.isShowingCachedData)

        repo.listResult = Result.failure(IOException("Offline"))
        val offlineVm = EkycViewModel(TestFixtures.adminSession(), repo, offlineOps = offlineOps)
        advanceUntilIdle()

        assertTrue(offlineVm.uiState.value.isShowingCachedData)
        assertNull(offlineVm.uiState.value.error)
        assertEquals(44L, offlineVm.uiState.value.items.single().id)
    }

    @Test
    fun `PendingPaymentsViewModel caches page and restores with banner when offline`() = runTest {
        val store = TestMemoryLocalStore()
        val offlineOps = OfflineOpsCoordinator(store)
        val repo = FakePaymentsRepository().apply {
            pendingResult = Result.success(
                PendingPaymentPageDto(
                    items = listOf(
                        PendingPaymentEntryDto(
                            id = 91L,
                            bookingId = 101L,
                            guestName = "Farah",
                            createdAt = "2026-12-15T08:00:00Z",
                        ),
                    ),
                    total = 1L,
                ),
            )
        }

        val onlineVm = PendingPaymentsViewModel(repo, TestFixtures.idleSocketClient(), offlineOps)
        advanceUntilIdle()
        assertFalse(onlineVm.uiState.value.isShowingCachedData)

        repo.pendingResult = Result.failure(IOException("Offline"))
        val offlineVm = PendingPaymentsViewModel(repo, TestFixtures.idleSocketClient(), offlineOps)
        advanceUntilIdle()

        assertTrue(offlineVm.uiState.value.isShowingCachedData)
        assertNull(offlineVm.uiState.value.error)
        assertEquals(91L, offlineVm.uiState.value.items.single().id)
    }

    @Test
    fun `NightAuditViewModel caches snapshot and restores with banner when offline`() = runTest {
        val store = TestMemoryLocalStore()
        val offlineOps = OfflineOpsCoordinator(store)
        val repo = FakeOperationsRepository()

        val onlineVm = NightAuditViewModel(TestFixtures.adminSession(), repo, offlineOps = offlineOps)
        advanceUntilIdle()
        assertFalse(onlineVm.uiState.value.isShowingCachedData)
        assertEquals(true, onlineVm.uiState.value.preview?.canRun)

        repo.previewResult = Result.failure(IOException("Offline"))
        repo.listResult = Result.failure(IOException("Offline"))
        val offlineVm = NightAuditViewModel(TestFixtures.adminSession(), repo, offlineOps = offlineOps)
        advanceUntilIdle()

        assertTrue(offlineVm.uiState.value.isShowingCachedData)
        assertNull(offlineVm.uiState.value.error)
        assertEquals(1, offlineVm.uiState.value.history.size)
    }

    @Test
    fun `DashboardViewModel caches snapshot and restores with banner when all feeds fail`() = runTest {
        val store = TestMemoryLocalStore()
        val offlineOps = OfflineOpsCoordinator(store)

        val okBookings = object : BookingsRepository {
            override suspend fun summary() = Result.success(BookingBoardSummaryDto(arriving = 5, inHouse = 12))
            override suspend fun newReservations() = Result.success(NewReservationsResponseDto())
            override suspend fun list(page: Long, pageSize: Long, search: String?, view: String?) =
                Result.success(PaginatedResponseDto<BookingWithDetailsDto>())
            override suspend fun createBooking(request: com.hotelapp.staff.data.dto.CreateBookingRequestDto) =
                Result.failure<com.hotelapp.staff.data.dto.BookingDto>(UnsupportedOperationException())
            override suspend fun detail(id: Long) = Result.failure<BookingWithDetailsDto>(UnsupportedOperationException())
            override suspend fun timeline(id: Long) = Result.success(emptyList<com.hotelapp.staff.data.dto.BookingTimelineEntryDto>())
            override suspend fun checkinAdvisory(id: Long) = Result.success(com.hotelapp.staff.data.dto.CheckInAdvisoryDto())
            override suspend fun checkIn(id: Long, request: com.hotelapp.staff.data.dto.CheckInRequestDto) = Result.success(Unit)
            override suspend fun checkOut(id: Long) = Result.success(Unit)
            override suspend fun voidBooking(id: Long, reason: String?) = Result.success(Unit)
            override suspend fun releaseHold(id: Long, reason: String) = Result.success(Unit)
        }
        val okRooms = object : RoomsRepository {
            override suspend fun occupancySummary() = Result.success(HotelOccupancySummaryDto(totalRooms = 20, occupiedRooms = 14))
            override suspend fun roomsWithOccupancy() = Result.success(emptyList<com.hotelapp.staff.data.dto.RoomWithOccupancyDto>())
            override suspend fun roomDetail(id: Long) = Result.failure<com.hotelapp.staff.data.dto.RoomDetailedStatusDto>(UnsupportedOperationException())
            override suspend fun updateStatus(id: Long, status: String, notes: String?) = Result.success(Unit)
            override suspend fun endCleaning(id: Long) = Result.success(Unit)
            override suspend fun endMaintenance(id: Long) = Result.success(Unit)
        }

        val onlineVm = DashboardViewModel(
            session = TestFixtures.adminSession(),
            bookingsRepository = okBookings,
            roomsRepository = okRooms,
            realtimeSocketClient = TestFixtures.idleSocketClient(),
            offlineOps = offlineOps,
        )
        advanceUntilIdle()
        assertFalse(onlineVm.uiState.value.isShowingCachedData)
        assertEquals(5L, onlineVm.uiState.value.bookingSummary?.arriving)

        val failBookings = object : BookingsRepository by okBookings {
            override suspend fun summary() = Result.failure<BookingBoardSummaryDto>(IOException("Offline"))
            override suspend fun newReservations() = Result.failure<NewReservationsResponseDto>(IOException("Offline"))
        }
        val failRooms = object : RoomsRepository by okRooms {
            override suspend fun occupancySummary() = Result.failure<HotelOccupancySummaryDto>(IOException("Offline"))
        }

        val offlineVm = DashboardViewModel(
            session = TestFixtures.adminSession(),
            bookingsRepository = failBookings,
            roomsRepository = failRooms,
            realtimeSocketClient = TestFixtures.idleSocketClient(),
            offlineOps = offlineOps,
        )
        advanceUntilIdle()

        assertTrue(offlineVm.uiState.value.isShowingCachedData)
        assertNull(offlineVm.uiState.value.error)
        assertEquals(5L, offlineVm.uiState.value.bookingSummary?.arriving)
        assertEquals(14L, offlineVm.uiState.value.occupancySummary?.occupiedRooms)
    }
}
