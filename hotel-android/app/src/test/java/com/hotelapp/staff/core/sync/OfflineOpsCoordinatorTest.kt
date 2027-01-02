package com.hotelapp.staff.core.sync

import com.hotelapp.staff.core.network.GenericApiException
import com.hotelapp.staff.core.network.RateLimitedException
import com.hotelapp.staff.core.storage.HotelLocalStore
import com.hotelapp.staff.core.storage.LocalDataScope
import com.hotelapp.staff.core.storage.StoredCacheEntry
import com.hotelapp.staff.core.storage.StoredPendingMutation
import com.hotelapp.staff.data.dto.CreateMaintenanceTicketRequestDto
import com.hotelapp.staff.data.dto.HotelOccupancySummaryDto
import com.hotelapp.staff.data.dto.RecordUtilityReadingRequestDto
import com.hotelapp.staff.data.dto.UpdateHousekeepingTaskRequestDto
import com.hotelapp.staff.testutil.FakeHousekeepingRepository
import com.hotelapp.staff.testutil.FakeMaintenanceRepository
import com.hotelapp.staff.testutil.FakeRoomsRepository
import com.hotelapp.staff.testutil.FakeUtilitiesRepository
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException
import java.math.BigDecimal
import kotlin.random.Random

private class MemoryHotelLocalStore : HotelLocalStore {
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

class OfflineOpsCoordinatorTest {

    @Test
    fun `cache round-trip stores and restores serialized payloads`() = runTest {
        val store = MemoryHotelLocalStore()
        val coordinator = OfflineOpsCoordinator(store)
        val summary = HotelOccupancySummaryDto(totalRooms = 24, occupiedRooms = 18, availableRooms = 6)

        coordinator.saveCache("occ", HotelOccupancySummaryDto.serializer(), summary)
        val loaded = coordinator.loadCache("occ", HotelOccupancySummaryDto.serializer())

        assertEquals(summary, loaded)
    }

    @Test
    fun `enqueues non-financial mutations and replays them when online`() = runTest {
        val store = MemoryHotelLocalStore()
        var workerScheduled = 0
        val coordinator = OfflineOpsCoordinator(store, scheduleSyncWorker = { workerScheduled++ })

        coordinator.enqueueHousekeepingTaskUpdate(12L, UpdateHousekeepingTaskRequestDto(status = "completed"))
        coordinator.enqueueRoomStatusUpdate(4L, "available", "Cleaned offline")
        coordinator.enqueueRoomEndCleaning(7L)
        coordinator.enqueueMaintenanceCreate(CreateMaintenanceTicketRequestDto(roomId = 3L, title = "Broken bulb"))

        assertEquals(4, coordinator.pendingCount.value)
        assertEquals(4, workerScheduled)

        val hkRepo = FakeHousekeepingRepository()
        val roomsRepo = FakeRoomsRepository()
        val maintRepo = FakeMaintenanceRepository()

        val result = coordinator.replayPending(hkRepo, roomsRepo, maintRepo)

        assertTrue(result is SyncReplayResult.Completed)
        assertEquals(0, coordinator.pendingCount.value)
        assertEquals(1, hkRepo.updatedTasks.size)
        assertEquals(1, roomsRepo.statusCalls.size)
        assertEquals(listOf(7L), roomsRepo.endCleaningCalls)
        assertEquals("Broken bulb", maintRepo.created.single().title)
        assertFalse(maintRepo.createdIdempotencyKeys.single().isNullOrBlank())
    }

    @Test
    fun `enqueues UTILITY_READING_CREATE with UUID idempotency key and replays idempotently`() = runTest {
        val store = MemoryHotelLocalStore()
        var scheduled = 0
        val coordinator = OfflineOpsCoordinator(store, scheduleSyncWorker = { scheduled++ })
        val req = RecordUtilityReadingRequestDto(
            readingAt = "2026-12-16T07:30:00Z",
            readingValue = BigDecimal("14250.75"),
            notes = "Basement meter offline capture",
        )

        coordinator.enqueueUtilityReadingCreate(
            meterId = 10L,
            request = req,
            idempotencyKey = "uuid-utility-101",
        )

        assertEquals(1, coordinator.pendingCount.value)
        assertEquals(1, scheduled)
        val queued = store.mutations.single()
        assertEquals(PendingMutationKind.UTILITY_READING_CREATE.name, queued.kind)
        assertEquals(10L, queued.targetId)
        assertEquals("uuid-utility-101", queued.id)

        val utilRepo = FakeUtilitiesRepository().apply {
            recordReadingResult = Result.failure(GenericApiException("Gateway unavailable", statusCode = 503))
        }
        val firstAttempt = coordinator.replayPending(
            FakeHousekeepingRepository(),
            FakeRoomsRepository(),
            FakeMaintenanceRepository(),
            utilitiesRepository = utilRepo,
        )
        assertTrue(firstAttempt is SyncReplayResult.RetryNeeded)
        assertEquals(1, coordinator.pendingCount.value)

        utilRepo.recordReadingResult = null
        val secondAttempt = coordinator.replayPending(
            FakeHousekeepingRepository(),
            FakeRoomsRepository(),
            FakeMaintenanceRepository(),
            utilitiesRepository = utilRepo,
        )
        assertTrue(secondAttempt is SyncReplayResult.Completed)
        assertEquals(0, coordinator.pendingCount.value)
        assertEquals(2, utilRepo.recordedReadings.size)
        val replayed = utilRepo.recordedReadings.last()
        assertEquals(10L, replayed.first)
        assertEquals(BigDecimal("14250.75"), replayed.second.readingValue)
        assertEquals("uuid-utility-101", replayed.second.idempotencyKey)
        assertEquals("uuid-utility-101", replayed.third)
    }

    @Test
    fun `distinguishes network failures from client 4xx validation rejections`() {
        val coordinator = OfflineOpsCoordinator(MemoryHotelLocalStore())
        assertTrue(coordinator.isQueueableNetworkFailure(IOException("timeout")))
        assertTrue(coordinator.isQueueableNetworkFailure(GenericApiException("Server error", statusCode = 503)))
        assertFalse(coordinator.isQueueableNetworkFailure(GenericApiException("Internal bug", statusCode = 500)))
        assertFalse(coordinator.isQueueableNetworkFailure(GenericApiException("Validation error", statusCode = 400)))
        assertFalse(coordinator.isQueueableNetworkFailure(GenericApiException("Unexpected response format from the server.")))
    }

    @Test
    fun `drops poison-pill mutation after max attempts and discards foreign scope mutations`() = runTest {
        val store = MemoryHotelLocalStore()
        var currentScope = LocalDataScope("https://a.example", 1L)
        val coordinator = OfflineOpsCoordinator(
            localStore = store,
            principalProvider = { currentScope },
            generationProvider = { 1L },
        )

        store.enqueueMutation(
            StoredPendingMutation(
                id = "exhausted",
                kind = PendingMutationKind.ROOM_END_CLEANING.name,
                targetId = 5L,
                payloadJson = "{}",
                createdAtMs = 1L,
                attempts = OfflineOpsCoordinator.MAX_RETRY_ATTEMPTS - 1,
                serverOrigin = "https://a.example",
                userId = 1L,
            ),
        )
        store.enqueueMutation(
            StoredPendingMutation(
                id = "foreign",
                kind = PendingMutationKind.ROOM_END_CLEANING.name,
                targetId = 6L,
                payloadJson = "{}",
                createdAtMs = 2L,
                serverOrigin = "https://b.example",
                userId = 2L,
            ),
        )
        coordinator.enqueueRoomEndCleaning(8L)

        val roomsRepo = FakeRoomsRepository()
        roomsRepo.endCleaningResult = Result.failure(GenericApiException("Gateway down", statusCode = 503))

        // First run tries id="exhausted" (fails at attempt #6 -> evicted + stops before foreign & room 8).
        val first = coordinator.replayPending(FakeHousekeepingRepository(), roomsRepo, FakeMaintenanceRepository())
        assertTrue(first is SyncReplayResult.RetryNeeded || first is SyncReplayResult.Completed)
        // Re-run with healthy backend: foreign was dropped, exhausted was dropped, room 8 replays cleanly.
        roomsRepo.endCleaningResult = Result.success(Unit)
        val second = coordinator.replayPending(FakeHousekeepingRepository(), roomsRepo, FakeMaintenanceRepository())
        assertTrue(second is SyncReplayResult.Completed)
        assertEquals(0, coordinator.pendingCount.value)
        assertFalse(6L in roomsRepo.endCleaningCalls)
        assertTrue(8L in roomsRepo.endCleaningCalls)
    }

    @Test
    fun `retains 429 rate-limited mutations for retry and drops corrupt poison-pill payloads`() = runTest {
        val store = MemoryHotelLocalStore()
        store.enqueueMutation(
            StoredPendingMutation(
                id = "bad-json",
                kind = PendingMutationKind.ROOM_STATUS_UPDATE.name,
                targetId = 1L,
                payloadJson = "{not-valid-json",
                createdAtMs = 1L,
            ),
        )
        val coordinator = OfflineOpsCoordinator(store)
        coordinator.enqueueRoomEndCleaning(7L)

        val roomsRepo = FakeRoomsRepository().apply {
            endCleaningResult = Result.failure(RateLimitedException("Too many requests", 30))
        }
        val result = coordinator.replayPending(FakeHousekeepingRepository(), roomsRepo, FakeMaintenanceRepository())

        assertTrue(result is SyncReplayResult.RetryNeeded)
        assertEquals(1, coordinator.pendingCount.value)
        assertEquals(1, store.mutations.size)
        assertEquals(7L, store.mutations.single().targetId)
    }

    @Test
    fun `isolates transient failure per target while preserving same-target fifo order`() = runTest {
        val store = MemoryHotelLocalStore()
        store.enqueueMutation(
            StoredPendingMutation(
                id = "room5-first",
                kind = PendingMutationKind.ROOM_END_CLEANING.name,
                targetId = 5L,
                payloadJson = "{}",
                createdAtMs = 1L,
            ),
        )
        store.enqueueMutation(
            StoredPendingMutation(
                id = "hk12-ok",
                kind = PendingMutationKind.HOUSEKEEPING_TASK_UPDATE.name,
                targetId = 12L,
                payloadJson = """{"status":"completed"}""",
                createdAtMs = 2L,
            ),
        )
        store.enqueueMutation(
            StoredPendingMutation(
                id = "room5-second",
                kind = PendingMutationKind.ROOM_END_CLEANING.name,
                targetId = 5L,
                payloadJson = "{}",
                createdAtMs = 3L,
            ),
        )

        val coordinator = OfflineOpsCoordinator(store)
        val hkRepo = FakeHousekeepingRepository()
        val roomsRepo = FakeRoomsRepository().apply {
            endCleaningResult = Result.failure(GenericApiException("Temporary error", statusCode = 503))
        }
        val maintRepo = FakeMaintenanceRepository()

        val result = coordinator.replayPending(hkRepo, roomsRepo, maintRepo)

        assertTrue(result is SyncReplayResult.RetryNeeded)
        assertEquals(listOf(5L), roomsRepo.endCleaningCalls)
        assertEquals(1, hkRepo.updatedTasks.size)
        assertEquals(12L, hkRepo.updatedTasks.single().first)
        assertEquals(listOf("room5-first", "room5-second"), store.mutations.map { it.id })
        assertEquals(1, store.mutations[0].attempts)
        assertEquals(0, store.mutations[1].attempts)
    }

    @Test
    fun `blocks subsequent cross-kind room mutations and preserves all sync conflict errors`() = runTest {
        val store = MemoryHotelLocalStore()
        val coordinator = OfflineOpsCoordinator(store)
        coordinator.enqueueRoomStatusUpdate(5L, "dirty", "Note")
        coordinator.enqueueRoomEndCleaning(5L)
        coordinator.enqueueHousekeepingTaskUpdate(99L, UpdateHousekeepingTaskRequestDto(status = "completed"))

        val hkRepo = FakeHousekeepingRepository().apply {
            updateResult = Result.failure(GenericApiException("Task conflict", statusCode = 409))
        }
        val roomsRepo = FakeRoomsRepository().apply {
            updateStatusResult = Result.failure(GenericApiException("Room temporarily locked", statusCode = 503))
        }

        val result = coordinator.replayPending(hkRepo, roomsRepo, FakeMaintenanceRepository())

        assertTrue(result is SyncReplayResult.RetryNeeded)
        assertTrue(roomsRepo.endCleaningCalls.isEmpty())
        assertEquals(listOf("ROOM_STATUS_UPDATE", "ROOM_END_CLEANING"), store.mutations.map { it.kind })
        val err = coordinator.lastSyncError.value.orEmpty()
        assertTrue(err.contains("Room temporarily locked"))
        assertTrue(err.contains("Task conflict"))
    }

    @Test
    fun `seeded property test preserves cross-principal isolation, same-target FIFO, and permanent 4xx removal`() = runTest {
        val rng = Random(20261206L)
        val transientCodes = listOf(401, 408, 429, 500, 503)
        val permanentCodes = listOf(400, 409, 422)

        repeat(100) { trial ->
            val store = MemoryHotelLocalStore()
            val activeOrigin = "https://hotel-a.example.com"
            val activeUserId = 10L
            val coordinator = OfflineOpsCoordinator(
                localStore = store,
                principalProvider = { LocalDataScope(activeOrigin, activeUserId) },
                generationProvider = { 1L },
            )

            val count = rng.nextInt(6, 21)
            val kinds = PendingMutationKind.entries
            for (idx in 0 until count) {
                val kind = kinds[rng.nextInt(kinds.size)]
                val targetId = rng.nextLong(1L, 4L)
                val samePrincipal = rng.nextInt(5) != 0
                val origin = if (samePrincipal) activeOrigin else "https://hotel-b.example.com"
                val uid = if (samePrincipal) activeUserId else 99L
                val id = "t${trial}_m$idx"
                val payload = when (kind) {
                    PendingMutationKind.HOUSEKEEPING_TASK_UPDATE -> """{"status":"completed"}"""
                    PendingMutationKind.ROOM_STATUS_UPDATE -> """{"status":"dirty","notes":"sync"}"""
                    PendingMutationKind.ROOM_END_CLEANING -> "{}"
                    PendingMutationKind.ROOM_END_MAINTENANCE -> "{}"
                    PendingMutationKind.MAINTENANCE_CREATE -> """{"room_id":$targetId,"title":"Leak $idx"}"""
                    PendingMutationKind.UTILITY_READING_CREATE -> """{"reading_value":"123.45","idempotency_key":"$id"}"""
                }
                store.enqueueMutation(
                    StoredPendingMutation(
                        id = id,
                        kind = kind.name,
                        targetId = targetId,
                        payloadJson = payload,
                        createdAtMs = idx.toLong() + 1L,
                        attempts = rng.nextInt(0, 6),
                        serverOrigin = origin,
                        userId = uid,
                        sessionGeneration = 1L,
                    ),
                )
            }

            val snapshot = store.listPendingMutations()
            val transientCode = transientCodes[rng.nextInt(transientCodes.size)]
            val permanentCode = permanentCodes[rng.nextInt(permanentCodes.size)]
            val failRoomsTransient = rng.nextBoolean()
            val failHkPermanent = rng.nextBoolean()
            val failMaintTransient = rng.nextBoolean()

            val hkRepo = FakeHousekeepingRepository().apply {
                if (failHkPermanent) {
                    updateResult = Result.failure(GenericApiException("Permanent $permanentCode", statusCode = permanentCode))
                }
            }
            val roomsRepo = FakeRoomsRepository().apply {
                if (failRoomsTransient) {
                    val err = Result.failure<Unit>(GenericApiException("Transient $transientCode", statusCode = transientCode))
                    updateStatusResult = err
                    endCleaningResult = err
                    endMaintenanceResult = err
                }
            }
            val maintRepo = FakeMaintenanceRepository().apply {
                if (failMaintTransient) {
                    createResult = Result.failure(GenericApiException("Transient $transientCode", statusCode = transientCode))
                }
            }
            val utilRepo = FakeUtilitiesRepository()

            coordinator.replayPending(hkRepo, roomsRepo, maintRepo, utilRepo)

            // No cross-principal mutation may execute or survive
            assertFalse(store.mutations.any { it.userId == 99L || it.serverOrigin == "https://hotel-b.example.com" })
            assertEquals(store.mutations.size, coordinator.pendingCount.value)

            // Permanent 400/409/422 deletes HOUSEKEEPING_TASK_UPDATE mutations instead of looping forever
            if (failHkPermanent) {
                assertFalse(store.mutations.any { it.kind == PendingMutationKind.HOUSEKEEPING_TASK_UPDATE.name })
            }

            // Transient failure on a room target blocks ALL later ROOM_* mutations for that room
            if (failRoomsTransient) {
                val activeRoomOps = snapshot.filter {
                    it.userId == activeUserId &&
                        it.serverOrigin == activeOrigin &&
                        (it.kind == PendingMutationKind.ROOM_STATUS_UPDATE.name ||
                            it.kind == PendingMutationKind.ROOM_END_CLEANING.name ||
                            it.kind == PendingMutationKind.ROOM_END_MAINTENANCE.name)
                }
                val totalRoomInvocationsById = (
                    roomsRepo.statusCalls.map { it.first } +
                        roomsRepo.endCleaningCalls +
                        roomsRepo.endMaintenanceCalls
                    ).groupingBy { it }.eachCount()

                activeRoomOps.groupBy { it.targetId }.forEach { (roomId, ops) ->
                    var expectedInvocations = 0
                    var blocked = false
                    for (op in ops) {
                        if (!blocked) {
                            expectedInvocations++
                            if (op.attempts + 1 >= OfflineOpsCoordinator.MAX_RETRY_ATTEMPTS) {
                                assertFalse(store.mutations.any { it.id == op.id })
                            } else {
                                assertTrue(store.mutations.any { it.id == op.id && it.attempts == op.attempts + 1 })
                                blocked = true
                            }
                        } else {
                            assertTrue(store.mutations.any { it.id == op.id && it.attempts == op.attempts })
                        }
                    }
                    assertEquals(expectedInvocations, totalRoomInvocationsById[roomId] ?: 0)
                }
            }
        }
    }
}
