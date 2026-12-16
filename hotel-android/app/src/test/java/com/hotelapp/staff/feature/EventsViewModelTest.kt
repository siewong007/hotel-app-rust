package com.hotelapp.staff.feature

import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.storage.HotelLocalStore
import com.hotelapp.staff.core.storage.StoredCacheEntry
import com.hotelapp.staff.core.storage.StoredPendingMutation
import com.hotelapp.staff.core.sync.OfflineOpsCoordinator
import com.hotelapp.staff.data.dto.UserSummaryDto
import com.hotelapp.staff.feature.events.EventsViewModel
import com.hotelapp.staff.testutil.FakeEventsRepository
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
import java.time.Instant

private class EventsMemoryLocalStore : HotelLocalStore {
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
class EventsViewModelTest {

    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    private val fixedNow = Instant.parse("2026-12-16T08:00:00Z")

    @Test
    fun `partitions today and upcoming events, loads run-sheet tasks, and toggles completion`() = runTest {
        val repo = FakeEventsRepository()
        val vm = EventsViewModel(
            session = TestFixtures.adminSession(),
            repository = repo,
            realtimeSocketClient = TestFixtures.idleSocketClient(),
            hotelTimezoneProvider = { "UTC" },
            nowProvider = { fixedNow },
        )
        advanceUntilIdle()

        assertFalse(vm.uiState.value.isLoading)
        assertEquals(listOf(1L), vm.uiState.value.todayEvents.map { it.id })
        assertEquals(listOf(2L), vm.uiState.value.upcomingEvents.map { it.id })

        vm.openEventDetail(repo.todayEvent)
        advanceUntilIdle()
        assertEquals(1, vm.uiState.value.selectedEventTasks.size)
        assertEquals("pending", vm.uiState.value.selectedEventTasks.single().status)

        vm.toggleTaskCompletion(repo.todayEvent.id, vm.uiState.value.selectedEventTasks.single())
        advanceUntilIdle()
        assertEquals("completed", vm.uiState.value.selectedEventTasks.single().status)
        assertEquals("completed", repo.updatedTasks.single().third.status)

        vm.toggleTaskCompletion(repo.todayEvent.id, vm.uiState.value.selectedEventTasks.single())
        advanceUntilIdle()
        assertEquals("pending", vm.uiState.value.selectedEventTasks.single().status)
    }

    @Test
    fun `enforces bookings update permission for task toggles and restores offline cache`() = runTest {
        val store = EventsMemoryLocalStore()
        val offlineOps = OfflineOpsCoordinator(store)
        val repo = FakeEventsRepository()

        val onlineVm = EventsViewModel(
            session = TestFixtures.adminSession(),
            repository = repo,
            offlineOps = offlineOps,
            hotelTimezoneProvider = { "UTC" },
            nowProvider = { fixedNow },
        )
        advanceUntilIdle()
        assertFalse(onlineVm.uiState.value.isShowingCachedData)

        val readOnlySession = StaffSession(
            user = UserSummaryDto(id = 3L, username = "viewer"),
            roles = listOf("viewer"),
            permissions = listOf("bookings:read"),
        )
        repo.eventsResult = Result.failure(IOException("Offline"))
        val offlineVm = EventsViewModel(
            session = readOnlySession,
            repository = repo,
            offlineOps = offlineOps,
            hotelTimezoneProvider = { "UTC" },
            nowProvider = { fixedNow },
        )
        advanceUntilIdle()

        assertTrue(offlineVm.uiState.value.isShowingCachedData)
        assertEquals(1, offlineVm.uiState.value.todayEvents.size)

        offlineVm.openEventDetail(repo.todayEvent)
        advanceUntilIdle()
        offlineVm.toggleTaskCompletion(repo.todayEvent.id, repo.sampleTask)
        advanceUntilIdle()
        assertTrue(repo.updatedTasks.isEmpty())
        assertTrue(offlineVm.uiState.value.sheetError?.contains("permission", ignoreCase = true) == true)
    }
}
