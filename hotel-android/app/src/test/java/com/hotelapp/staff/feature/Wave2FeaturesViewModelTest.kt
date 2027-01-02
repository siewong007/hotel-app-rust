package com.hotelapp.staff.feature

import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.design.SeasonalTheme
import com.hotelapp.staff.core.design.shouldAnimateSeasonalOverlay
import com.hotelapp.staff.core.storage.HotelLocalStore
import com.hotelapp.staff.core.storage.StoredCacheEntry
import com.hotelapp.staff.core.storage.StoredPendingMutation
import com.hotelapp.staff.core.sync.OfflineOpsCoordinator
import com.hotelapp.staff.data.dto.UserSummaryDto
import com.hotelapp.staff.feature.bookings.BookingDetailViewModel
import com.hotelapp.staff.feature.concierge.ConciergeViewModel
import com.hotelapp.staff.feature.guests.GuestDetailViewModel
import com.hotelapp.staff.feature.lostfound.LostAndFoundViewModel
import com.hotelapp.staff.feature.shifts.ShiftsViewModel
import com.hotelapp.staff.testutil.FakeBookingsRepository
import com.hotelapp.staff.testutil.FakeConciergeRepository
import com.hotelapp.staff.testutil.FakeGuestsRepository
import com.hotelapp.staff.testutil.FakeLostAndFoundRepository
import com.hotelapp.staff.testutil.FakePaymentsRepository
import com.hotelapp.staff.testutil.FakeShiftsRepository
import com.hotelapp.staff.testutil.MainDispatcherRule
import com.hotelapp.staff.testutil.TestFixtures
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import java.io.IOException

private class Wave2MemoryLocalStore : HotelLocalStore {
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
class Wave2FeaturesViewModelTest {

    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @Test
    fun `BookingDetailViewModel manages folio services, payment void RBAC, and DNR override`() = runTest {
        val bookingsRepo = FakeBookingsRepository()
        val paymentsRepo = FakePaymentsRepository()
        val noDeleteSession = StaffSession(
            user = UserSummaryDto(id = 4L, username = "reception"),
            roles = listOf("receptionist"),
            permissions = listOf("bookings:read", "bookings:update", "payments:read", "payments:create"),
        )

        val restrictedVm = BookingDetailViewModel(
            bookingId = 101L,
            repository = bookingsRepo,
            paymentsRepository = paymentsRepo,
            canReadPayments = true,
            sessionProvider = { noDeleteSession },
        )
        advanceUntilIdle()
        restrictedVm.voidPayment(12L, "Entered twice") {}
        advanceUntilIdle()
        assertTrue(paymentsRepo.voidedPayments.isEmpty())
        assertTrue(restrictedVm.uiState.value.actionError?.contains("permission", ignoreCase = true) == true)

        val adminVm = BookingDetailViewModel(
            bookingId = 101L,
            repository = bookingsRepo,
            paymentsRepository = paymentsRepo,
            canReadPayments = true,
            sessionProvider = { TestFixtures.adminSession() },
        )
        advanceUntilIdle()

        var serviceAdded = false
        adminVm.addBookingService(serviceId = 1L, quantity = 2, folioWindow = "guest", notes = "Morning") {
            serviceAdded = true
        }
        advanceUntilIdle()
        assertTrue(serviceAdded)
        assertEquals(1, bookingsRepo.addedServices.size)

        var paymentVoided = false
        adminVm.voidPayment(12L, "Entered twice") { paymentVoided = true }
        advanceUntilIdle()
        assertTrue(paymentVoided)
        assertEquals(12L to "Entered twice", paymentsRepo.voidedPayments.single())

        var checkedIn = false
        adminVm.checkIn("", "", "", "", "", "cash", dnrOverrideReason = "Manager approved") {
            checkedIn = true
        }
        advanceUntilIdle()
        assertTrue(checkedIn)
        assertEquals("Manager approved", bookingsRepo.lastCheckInRequest?.dnrOverrideReason)
    }

    @Test
    fun `GuestDetailViewModel updates DNR and VIP trust profile`() = runTest {
        val repo = FakeGuestsRepository()
        val vm = GuestDetailViewModel(10L, repo)
        advanceUntilIdle()

        vm.updateTrustStatus(isBlacklisted = true, blacklistReason = "", vipStatus = "gold")
        assertTrue(vm.uiState.value.actionError?.contains("reason", ignoreCase = true) == true)
        assertTrue(repo.updatedTrustCalls.isEmpty())

        var saved = false
        vm.updateTrustStatus(isBlacklisted = true, blacklistReason = "Unpaid damage", vipStatus = "platinum") {
            saved = true
        }
        advanceUntilIdle()
        assertTrue(saved)
        assertEquals(true, repo.updatedTrustCalls.single().second.isBlacklisted)
        assertEquals("platinum", repo.updatedTrustCalls.single().second.vipStatus)
    }

    @Test
    fun `ShiftsViewModel supports handover creation, acknowledge, resolve and offline cache`() = runTest {
        val store = Wave2MemoryLocalStore()
        val offlineOps = OfflineOpsCoordinator(store)
        val repo = FakeShiftsRepository()

        val vm = ShiftsViewModel(TestFixtures.adminSession(), repo, offlineOps = offlineOps)
        advanceUntilIdle()
        assertEquals(1, vm.uiState.value.items.size)

        var created = false
        vm.createHandover("afternoon", "vip", "high", "VIP Check-in", "Escort to 305", true) {
            created = true
        }
        advanceUntilIdle()
        assertTrue(created)
        assertEquals(1, repo.createdHandovers.size)

        vm.acknowledge(1L)
        advanceUntilIdle()
        assertEquals(listOf(1L), repo.acknowledgedIds)

        vm.resolve(1L)
        advanceUntilIdle()
        assertEquals(listOf(1L), repo.resolvedIds)

        repo.listResult = Result.failure(IOException("Offline"))
        val offlineVm = ShiftsViewModel(TestFixtures.adminSession(), repo, offlineOps = offlineOps)
        advanceUntilIdle()
        assertTrue(offlineVm.uiState.value.isShowingCachedData)
        assertEquals(1, offlineVm.uiState.value.items.size)
    }

    @Test
    fun `LostAndFoundViewModel enforces dispose permission and supports offline cache`() = runTest {
        val store = Wave2MemoryLocalStore()
        val offlineOps = OfflineOpsCoordinator(store)
        val repo = FakeLostAndFoundRepository()
        val hkSession = StaffSession(
            user = UserSummaryDto(id = 5L, username = "hk"),
            roles = listOf("housekeeping"),
            permissions = listOf("housekeeping:read", "housekeeping:update"),
        )

        val hkVm = LostAndFoundViewModel(hkSession, repo, offlineOps = offlineOps)
        advanceUntilIdle()
        hkVm.disposeItem(1L, "Old") {}
        advanceUntilIdle()
        assertTrue(repo.disposedCalls.isEmpty())
        assertTrue(hkVm.uiState.value.sheetError?.contains("bookings:manage") == true)

        val adminVm = LostAndFoundViewModel(TestFixtures.adminSession(), repo, offlineOps = offlineOps)
        advanceUntilIdle()
        adminVm.claimItem(1L, "Amina", "900101-14-5555", null) {}
        advanceUntilIdle()
        adminVm.disposeItem(1L, "Unclaimed 60 days") {}
        advanceUntilIdle()
        assertEquals(1, repo.claimedCalls.size)
        assertEquals(1, repo.disposedCalls.size)

        repo.listResult = Result.failure(IOException("Offline"))
        val offlineVm = LostAndFoundViewModel(TestFixtures.adminSession(), repo, offlineOps = offlineOps)
        advanceUntilIdle()
        assertTrue(offlineVm.uiState.value.isShowingCachedData)
        assertEquals("LF-20261215-0001", offlineVm.uiState.value.items.single().itemCode)
    }

    @Test
    fun `ConciergeViewModel updates service requests and wakeup calls and uses offline cache`() = runTest {
        val store = Wave2MemoryLocalStore()
        val offlineOps = OfflineOpsCoordinator(store)
        val repo = FakeConciergeRepository()

        val vm = ConciergeViewModel(TestFixtures.adminSession(), repo, offlineOps = offlineOps)
        advanceUntilIdle()
        assertEquals(1, vm.uiState.value.requests.size)
        assertEquals(1, vm.uiState.value.wakeupCalls.size)

        vm.updateRequestStatus(11L, "completed")
        advanceUntilIdle()
        vm.updateWakeupStatus(22L, "answered")
        advanceUntilIdle()
        assertEquals("completed", repo.updatedRequests.single().second.status)
        assertEquals("answered", repo.updatedWakeups.single().second.status)

        repo.requestsResult = Result.failure(IOException("Offline"))
        repo.wakeupResult = Result.failure(IOException("Offline"))
        val offlineVm = ConciergeViewModel(TestFixtures.adminSession(), repo, offlineOps = offlineOps)
        advanceUntilIdle()
        assertTrue(offlineVm.uiState.value.isShowingCachedData)
        assertEquals(1, offlineVm.uiState.value.requests.size)
        assertEquals(1, offlineVm.uiState.value.wakeupCalls.size)
    }

    @Test
    fun `SeasonalAmbientOverlay gating pauses animation for NORMAL, PowerSave, and ReducedMotion`() {
        assertFalse(shouldAnimateSeasonalOverlay(SeasonalTheme.NORMAL, isPowerSaveMode = false, isReducedMotion = false))
        assertFalse(shouldAnimateSeasonalOverlay(SeasonalTheme.CHRISTMAS, isPowerSaveMode = true, isReducedMotion = false))
        assertFalse(shouldAnimateSeasonalOverlay(SeasonalTheme.HARI_RAYA, isPowerSaveMode = false, isReducedMotion = true))
        assertTrue(shouldAnimateSeasonalOverlay(SeasonalTheme.MERDEKA, isPowerSaveMode = false, isReducedMotion = false))
    }
}
