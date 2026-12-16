package com.hotelapp.staff.feature

import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.storage.HotelLocalStore
import com.hotelapp.staff.core.storage.StoredCacheEntry
import com.hotelapp.staff.core.storage.StoredPendingMutation
import com.hotelapp.staff.core.sync.OfflineOpsCoordinator
import com.hotelapp.staff.core.sync.PendingMutationKind
import com.hotelapp.staff.data.dto.UserSummaryDto
import com.hotelapp.staff.feature.utilities.UtilitiesViewModel
import com.hotelapp.staff.testutil.FakeHousekeepingRepository
import com.hotelapp.staff.testutil.FakeMaintenanceRepository
import com.hotelapp.staff.testutil.FakeRoomsRepository
import com.hotelapp.staff.testutil.FakeUtilitiesRepository
import com.hotelapp.staff.testutil.MainDispatcherRule
import com.hotelapp.staff.testutil.TestFixtures
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import java.io.IOException
import java.math.BigDecimal

private class UtilitiesMemoryLocalStore : HotelLocalStore {
    val cache = mutableMapOf<String, StoredCacheEntry>()
    val mutations = mutableListOf<StoredPendingMutation>()

    override suspend fun putCache(key: String, payloadJson: String, nowMs: Long) {
        cache[key] = StoredCacheEntry(key, payloadJson, nowMs)
    }

    override suspend fun getCache(key: String): StoredCacheEntry? = cache[key]

    override suspend fun enqueueMutation(mutation: StoredPendingMutation) {
        mutations.add(mutation)
    }

    override suspend fun listPendingMutations(): List<StoredPendingMutation> = mutations.toList()

    override suspend fun deleteMutation(id: String) {
        mutations.removeAll { it.id == id }
    }

    override suspend fun recordMutationFailure(id: String, error: String) {
        val idx = mutations.indexOfFirst { it.id == id }
        if (idx >= 0) {
            val cur = mutations[idx]
            mutations[idx] = cur.copy(attempts = cur.attempts + 1, lastError = error)
        }
    }

    override suspend fun clearAll() {
        cache.clear()
        mutations.clear()
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
class UtilitiesViewModelTest {

    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @Test
    fun `loads meters, anomalies, overdue bills, analytics and acknowledges anomalies`() = runTest {
        val repo = FakeUtilitiesRepository()
        val vm = UtilitiesViewModel(
            session = TestFixtures.adminSession(),
            repository = repo,
            realtimeSocketClient = TestFixtures.idleSocketClient(),
        )
        advanceUntilIdle()

        val state = vm.uiState.value
        assertFalse(state.isLoading)
        assertEquals(1, state.meters.size)
        assertEquals(1, state.anomalies.size)
        assertEquals(setOf(10L), state.anomalyMeterIds)
        assertEquals(1, state.overdueBills.size)
        assertNotNull(state.analytics)
        assertEquals(BigDecimal("21.00"), state.analytics?.cpor)

        vm.acknowledgeAnomaly(200L, "Verified chiller startup")
        advanceUntilIdle()
        assertEquals(200L to "Verified chiller startup", repo.acknowledgedIds.single())
        assertTrue(vm.uiState.value.anomalies.isEmpty())
    }

    @Test
    fun `records reading online, queues UTILITY_READING_CREATE when offline, and replays with idempotency key`() = runTest {
        val store = UtilitiesMemoryLocalStore()
        val offlineOps = OfflineOpsCoordinator(store)
        val repo = FakeUtilitiesRepository()

        val vm = UtilitiesViewModel(
            session = TestFixtures.adminSession(),
            repository = repo,
            realtimeSocketClient = TestFixtures.idleSocketClient(),
            offlineOps = offlineOps,
        )
        advanceUntilIdle()

        var onlineSaved = false
        vm.recordMeterReading(
            meterId = 10L,
            rawValue = "14300.25",
            notes = "Morning check",
            idempotencyKey = "online-key-1",
        ) { onlineSaved = true }
        advanceUntilIdle()
        assertTrue(onlineSaved)
        assertEquals(1, repo.recordedReadings.size)
        assertEquals("online-key-1", repo.recordedReadings.single().third)

        // Now go offline: reading capture queues UTILITY_READING_CREATE and caches meters.
        repo.recordReadingResult = Result.failure(IOException("No connection"))
        var offlineQueued = false
        vm.recordMeterReading(
            meterId = 10L,
            rawValue = "14380.00",
            notes = "Evening offline check",
            idempotencyKey = "offline-uuid-999",
        ) { offlineQueued = true }
        advanceUntilIdle()

        assertTrue(offlineQueued)
        assertEquals(1, offlineOps.pendingCount.value)
        assertEquals(PendingMutationKind.UTILITY_READING_CREATE.name, store.mutations.single().kind)
        assertEquals("offline-uuid-999", store.mutations.single().id)
        assertEquals(BigDecimal("14380.00"), vm.uiState.value.meters.single().latestReadingValue)

        // Restore network and replay queued reading.
        repo.recordReadingResult = null
        offlineOps.replayPending(
            housekeepingRepository = FakeHousekeepingRepository(),
            roomsRepository = FakeRoomsRepository(),
            maintenanceRepository = FakeMaintenanceRepository(),
            utilitiesRepository = repo,
        )
        assertEquals(0, offlineOps.pendingCount.value)
        assertEquals(3, repo.recordedReadings.size)
        assertEquals("offline-uuid-999", repo.recordedReadings.last().third)
    }

    @Test
    fun `restores cached utility snapshot when offline and enforces write RBAC`() = runTest {
        val store = UtilitiesMemoryLocalStore()
        val offlineOps = OfflineOpsCoordinator(store)
        val repo = FakeUtilitiesRepository()

        val onlineVm = UtilitiesViewModel(TestFixtures.adminSession(), repo, offlineOps = offlineOps)
        advanceUntilIdle()
        assertFalse(onlineVm.uiState.value.isShowingCachedData)

        repo.metersResult = Result.failure(IOException("Offline"))
        repo.readingsResult = Result.failure(IOException("Offline"))
        repo.billsResult = Result.failure(IOException("Offline"))
        repo.analyticsResult = Result.failure(IOException("Offline"))

        val readOnlySession = StaffSession(
            user = UserSummaryDto(id = 8L, username = "viewer"),
            roles = listOf("viewer"),
            permissions = listOf("maintenance:read"),
        )
        val offlineVm = UtilitiesViewModel(readOnlySession, repo, offlineOps = offlineOps)
        advanceUntilIdle()

        assertTrue(offlineVm.uiState.value.isShowingCachedData)
        assertEquals(1, offlineVm.uiState.value.meters.size)

        offlineVm.recordMeterReading(10L, "14400", null)
        advanceUntilIdle()
        assertTrue(offlineVm.uiState.value.sheetError?.contains("permission", ignoreCase = true) == true)
    }
}
