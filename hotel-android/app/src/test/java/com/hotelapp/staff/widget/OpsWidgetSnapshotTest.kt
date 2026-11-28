package com.hotelapp.staff.widget

import com.hotelapp.staff.core.network.HotelJson
import com.hotelapp.staff.shouldLockAppOnResume
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class OpsWidgetSnapshotTest {

    @Test
    fun `serializes and deserializes widget snapshot accurately`() {
        val snapshot = OpsWidgetSnapshot(
            hotelName = "Salim Inn",
            occupancyPercent = "82%",
            occupiedRooms = 41,
            totalRooms = 50,
            arrivingToday = 9,
            dirtyRooms = 4,
            openMaintenance = 2,
            updatedAtMs = 1_764_000_000_000L,
            isAuthenticated = true,
        )
        val encoded = HotelJson.encodeToString(OpsWidgetSnapshot.serializer(), snapshot)
        val decoded = HotelJson.decodeFromString(OpsWidgetSnapshot.serializer(), encoded)

        assertEquals(snapshot, decoded)
        assertTrue(decoded.isAuthenticated)
    }

    @Test
    fun `redacts cached widget snapshot when biometric lock is enabled`() {
        val sensitive = OpsWidgetSnapshot(
            hotelName = "Salim Inn",
            occupancyPercent = "90%",
            occupiedRooms = 45,
            totalRooms = 50,
            arrivingToday = 12,
            dirtyRooms = 3,
            openMaintenance = 1,
            updatedAtMs = 1_764_000_000_000L,
            isAuthenticated = true,
        )

        val lockedSnapshot = redactWidgetSnapshotForLock(
            snapshot = sensitive,
            biometricLockEnabled = true,
            fallbackHotelName = "Salim Inn",
        )
        assertFalse(lockedSnapshot.isAuthenticated)
        assertEquals(0L, lockedSnapshot.occupiedRooms)
        assertEquals("—", lockedSnapshot.occupancyPercent)

        val unlockedSnapshot = redactWidgetSnapshotForLock(
            snapshot = sensitive,
            biometricLockEnabled = false,
        )
        assertEquals(sensitive, unlockedSnapshot)
    }

    @Test
    fun `locks app before compose when returning past idle threshold`() {
        assertTrue(
            shouldLockAppOnResume(
                isConfigLoaded = true,
                isAuthenticated = true,
                biometricLockEnabled = true,
                hasUnlockedInProcess = true,
                lastBackgroundedElapsedMs = 1_000L,
                nowElapsedMs = 31_000L,
            ),
        )
        assertFalse(
            shouldLockAppOnResume(
                isConfigLoaded = true,
                isAuthenticated = true,
                biometricLockEnabled = true,
                hasUnlockedInProcess = true,
                lastBackgroundedElapsedMs = 1_000L,
                nowElapsedMs = 30_999L,
            ),
        )
        assertFalse(
            shouldLockAppOnResume(
                isConfigLoaded = true,
                isAuthenticated = true,
                biometricLockEnabled = false,
                hasUnlockedInProcess = true,
                lastBackgroundedElapsedMs = 1_000L,
                nowElapsedMs = 100_000L,
            ),
        )
    }
}
