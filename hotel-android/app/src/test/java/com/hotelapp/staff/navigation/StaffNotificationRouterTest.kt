package com.hotelapp.staff.navigation

import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.notifications.StaffNotificationManager
import com.hotelapp.staff.data.dto.StaffNotificationItemDto
import com.hotelapp.staff.data.dto.UserSummaryDto
import com.hotelapp.staff.testutil.TestFixtures
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class StaffNotificationRouterTest {

    private fun sessionWith(vararg perms: String) = StaffSession(
        user = UserSummaryDto(id = 2L, username = "staff"),
        roles = listOf("staff"),
        permissions = perms.toList(),
    )

    private fun notif(
        kind: String,
        category: String = "system",
        actionUrl: String? = null,
        title: String = "Alert",
    ) = StaffNotificationItemDto(
        id = 1L,
        kind = kind,
        title = title,
        createdAt = "2026-12-15T08:00:00Z",
        category = category,
        actionUrl = actionUrl,
    )

    @Test
    fun `routes night_audit and job_runs notifications to NightAuditRoute when permitted`() {
        val admin = TestFixtures.adminSession()
        val nightAuditRes = StaffNotificationRouter.resolve(
            notif(kind = "night_audit_failed", category = "night_audit"),
            admin,
        )
        assertEquals(NotificationRouteResult.Navigate(NightAuditRoute), nightAuditRes)

        val jobRes = StaffNotificationRouter.resolve(
            notif(kind = "job_runs", category = "system", actionUrl = "/jobs"),
            admin,
        )
        assertEquals(NotificationRouteResult.Navigate(NightAuditRoute), jobRes)

        val hkOnly = sessionWith("housekeeping:read")
        val denied = StaffNotificationRouter.resolve(
            notif(kind = "job_failure", category = "system", actionUrl = "/jobs"),
            hkOnly,
        )
        assertTrue(denied is NotificationRouteResult.Denied)
    }

    @Test
    fun `routes concierge and shift notifications cleanly with RBAC`() {
        val hk = sessionWith("housekeeping:read")
        val conciergeRes = StaffNotificationRouter.resolve(
            notif(kind = "guest_service_request", category = "concierge"),
            hk,
        )
        assertEquals(NotificationRouteResult.Navigate(ConciergeRoute), conciergeRes)

        val shiftDenied = StaffNotificationRouter.resolve(
            notif(kind = "shift_handover", category = "shift"),
            hk,
        )
        assertTrue(shiftDenied is NotificationRouteResult.Denied)

        val desk = sessionWith("bookings:read")
        val shiftAllowed = StaffNotificationRouter.resolve(
            notif(kind = "shift_handover_pinned", category = "shifts"),
            desk,
        )
        assertEquals(NotificationRouteResult.Navigate(ShiftsRoute), shiftAllowed)

        val lfAllowed = StaffNotificationRouter.resolve(
            notif(kind = "lost_and_found_logged", category = "lost_and_found"),
            hk,
        )
        assertEquals(NotificationRouteResult.Navigate(LostAndFoundRoute), lfAllowed)
    }

    @Test
    fun `DeepLinkRouter parses and guards Shifts, LostAndFound and Concierge routes`() {
        assertEquals(ShiftsRoute, DeepLinkRouter.parse("hotelstaff://shifts"))
        assertEquals(LostAndFoundRoute, DeepLinkRouter.parse("hotelstaff://lost-and-found"))
        assertEquals(LostAndFoundRoute, DeepLinkRouter.parse("hotelstaff://lost_and_found"))
        assertEquals(ConciergeRoute, DeepLinkRouter.parse("hotelstaff://concierge"))

        val hk = sessionWith("housekeeping:read")
        assertFalse(DeepLinkRouter.canAccess(ShiftsRoute, hk))
        assertTrue(DeepLinkRouter.canAccess(LostAndFoundRoute, hk))
        assertTrue(DeepLinkRouter.canAccess(ConciergeRoute, hk))

        val desk = sessionWith("bookings:read")
        assertTrue(DeepLinkRouter.canAccess(ShiftsRoute, desk))
        assertTrue(DeepLinkRouter.canAccess(LostAndFoundRoute, desk))
        assertTrue(DeepLinkRouter.canAccess(ConciergeRoute, desk))
    }

    @Test
    fun `StaffNotificationManager resolves night-audit and maintenance WS domain events`() {
        val auditor = sessionWith("night_audit:read")
        val nightAuditQuad = StaffNotificationManager.resolveRealtimeEvent("night-audit", auditor)
        assertNotNull(nightAuditQuad)
        assertEquals("hotelstaff://night-audit", nightAuditQuad!!.deepLink)
        assertNull(StaffNotificationManager.resolveRealtimeEvent("maintenance", auditor))

        val tech = sessionWith("maintenance:read")
        val maintQuad = StaffNotificationManager.resolveRealtimeEvent("maintenance", tech)
        assertNotNull(maintQuad)
        assertEquals("hotelstaff://maintenance", maintQuad!!.deepLink)
        assertNull(StaffNotificationManager.resolveRealtimeEvent("night-audit", tech))

        val utilQuad = StaffNotificationManager.resolveRealtimeEvent("utilities", tech)
        assertNotNull(utilQuad)
        assertEquals("hotelstaff://utilities", utilQuad!!.deepLink)

        val desk = sessionWith("bookings:read")
        val eventsQuad = StaffNotificationManager.resolveRealtimeEvent("events", desk)
        assertNotNull(eventsQuad)
        assertEquals("hotelstaff://events", eventsQuad!!.deepLink)
    }

    @Test
    fun `routes utility_anomaly and utility_bill_overdue notifications to UtilitiesRoute gated on maintenance read`() {
        val tech = sessionWith("maintenance:read")
        val hkOnly = sessionWith("housekeeping:read")

        val anomalyRes = StaffNotificationRouter.resolve(
            notif(kind = "utility_anomaly", category = "system", title = "Utility anomaly on EL-MAIN-01"),
            tech,
        )
        assertEquals(NotificationRouteResult.Navigate(UtilitiesRoute), anomalyRes)

        val overdueRes = StaffNotificationRouter.resolve(
            notif(kind = "utility_bill_overdue", category = "system", title = "Utility bill BILL-01 overdue"),
            tech,
        )
        assertEquals(NotificationRouteResult.Navigate(UtilitiesRoute), overdueRes)

        val deniedRes = StaffNotificationRouter.resolve(
            notif(kind = "utility_anomaly", category = "utilities"),
            hkOnly,
        )
        assertTrue(deniedRes is NotificationRouteResult.Denied)
    }

    @Test
    fun `DeepLinkRouter parses and guards Utilities and Events routes`() {
        assertEquals(UtilitiesRoute, DeepLinkRouter.parse("hotelstaff://utilities"))
        assertEquals(EventsRoute, DeepLinkRouter.parse("hotelstaff://events"))

        val maint = sessionWith("maintenance:read")
        assertTrue(DeepLinkRouter.canAccess(UtilitiesRoute, maint))
        assertFalse(DeepLinkRouter.canAccess(EventsRoute, maint))

        val desk = sessionWith("bookings:read")
        assertFalse(DeepLinkRouter.canAccess(UtilitiesRoute, desk))
        assertTrue(DeepLinkRouter.canAccess(EventsRoute, desk))
    }
}
