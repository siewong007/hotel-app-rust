package com.hotelapp.staff.data.dto

import com.hotelapp.staff.core.network.HotelJson
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.math.BigDecimal

class NewDtosSerializationTest {

    @Test
    fun `parses payment workflow summary with rust_decimal strings`() {
        val json = """
            {
              "booking_id": 42,
              "booking_status": "confirmed",
              "payment_status": "partial",
              "total_amount": "500.00",
              "total_paid": "200.00",
              "total_refunded": "0.00",
              "balance_due": "300.00",
              "deposit_collected": "100.00",
              "deposit_refunded": "0",
              "deposit_forfeited": "0",
              "has_failed_payment": false,
              "next_action": "collect_balance",
              "warnings": ["Deposit held"]
            }
        """.trimIndent()
        val decoded = HotelJson.decodeFromString<PaymentWorkflowSummaryDto>(json)
        assertEquals(42L, decoded.bookingId)
        assertEquals(BigDecimal("300.00"), decoded.balanceDue)
        assertEquals(listOf("Deposit held"), decoded.warnings)
    }

    @Test
    fun `parses global search response groups`() {
        val json = """
            {
              "query": "101",
              "groups": [
                {
                  "type": "rooms",
                  "label": "Rooms",
                  "results": [
                    { "id": 1, "title": "Room 101", "subtitle": "Deluxe", "route": "/rooms" }
                  ]
                }
              ]
            }
        """.trimIndent()
        val decoded = HotelJson.decodeFromString<GlobalSearchResponseDto>(json)
        assertEquals("101", decoded.query)
        assertEquals(1, decoded.groups.single().results.size)
    }

    @Test
    fun `parses night audit preview and guest relations overview`() {
        val auditJson = """
            {
              "audit_date": "2026-11-25",
              "can_run": true,
              "already_run": false,
              "total_unposted": 4,
              "estimated_revenue": "1840.50",
              "room_snapshot": { "total": 20, "available": 6, "occupied": 12, "reserved": 1, "maintenance": 0, "dirty": 1 }
            }
        """.trimIndent()
        val audit = HotelJson.decodeFromString<NightAuditPreviewDto>(auditJson)
        assertTrue(audit.canRun)
        assertEquals(BigDecimal("1840.50"), audit.estimatedRevenue)
        assertEquals(20, audit.roomSnapshot.total)

        val grJson = """
            {
              "arrivals": { "count": 5, "items": [] },
              "in_house": { "count": 10, "items": [] },
              "departures": { "count": 2, "items": [] },
              "vip_arrivals": { "count": 1, "items": [] },
              "support": { "open": 3, "waiting_for_staff": 2, "items": [] },
              "follow_ups": { "count": 4, "items": [] }
            }
        """.trimIndent()
        val gr = HotelJson.decodeFromString<GuestRelationsOverviewDto>(grJson)
        assertEquals(1L, gr.vipArrivals.count)
        assertEquals(2L, gr.support?.waitingForStaff)
        assertEquals(4L, gr.followUps.count)
    }

    @Test
    fun `parses invoice preview and passkey login start`() {
        val invJson = """
            {
              "invoice": {
                "id": 7,
                "uuid": "550e8400-e29b-41d4-a716-446655440000",
                "invoice_number": "INV-2026-0007",
                "booking_id": 42,
                "billing_name": "Amina Rahman",
                "issue_date": "2026-11-25",
                "subtotal": "450.00",
                "tax_amount": "50.00",
                "discount_amount": "0.00",
                "total_amount": "500.00",
                "paid_amount": "500.00",
                "balance_due": "0.00",
                "currency": "MYR",
                "status": "paid",
                "created_at": "2026-11-25T10:00:00Z",
                "updated_at": "2026-11-25T10:00:00Z"
              }
            }
        """.trimIndent()
        val inv = HotelJson.decodeFromString<InvoicePreviewDto>(invJson)
        assertEquals("INV-2026-0007", inv.invoice.invoiceNumber)
        assertEquals(BigDecimal("500.00"), inv.invoice.totalAmount)

        val pkJson = """
            {
              "challenge": "AQIDBA==",
              "allowCredentials": [{ "id": "AQID", "type": "public-key" }]
            }
        """.trimIndent()
        val pk = HotelJson.decodeFromString<PasskeyLoginStartResponseDto>(pkJson)
        assertEquals("AQIDBA==", pk.challenge)
        assertEquals("AQID", pk.allowCredentials.single().id)
    }

    @Test
    fun `parses Wave C room parity, utility, and event DTOs`() {
        val roomJson = """
            {
              "id": 15,
              "room_number": "502",
              "room_type": "Executive Suite",
              "price_per_night": "450.00",
              "available": true,
              "status": "available",
              "floor": 5,
              "building": "North",
              "wing": "West",
              "bed_override": "King",
              "is_accessible": true,
              "has_view": true,
              "view_type": "ocean",
              "connecting_room_id": 16,
              "status_notes": "VIP ready"
            }
        """.trimIndent()
        val room = HotelJson.decodeFromString<RoomWithOccupancyDto>(roomJson)
        assertEquals(5, room.floor)
        assertEquals("North", room.building)
        assertEquals(true, room.isAccessible)
        assertEquals("ocean", room.viewType)
        assertEquals(16L, room.connectingRoomId)

        val readingJson = """
            {
              "id": 99,
              "meter_id": 10,
              "meter_number": "EL-01",
              "meter_name": "Main Panel",
              "utility_type": "electricity",
              "unit": "kWh",
              "scope": "property",
              "reading_at": "2026-12-16T08:00:00Z",
              "reading_value": "1234.50",
              "previous_reading": "1000.00",
              "consumption": "234.50",
              "estimated_cost": "117.25",
              "is_anomaly": true,
              "anomaly_reason": "spike_vs_avg"
            }
        """.trimIndent()
        val reading = HotelJson.decodeFromString<UtilityMeterReadingDto>(readingJson)
        assertEquals(BigDecimal("1234.50"), reading.readingValue)
        assertTrue(reading.isAnomaly)
        assertEquals("spike_vs_avg", reading.anomalyReason)

        val eventJson = """
            {
              "id": 5,
              "event_code": "EVT-20261216-01",
              "title": "Year-End Gala",
              "event_type": "banquet",
              "venue_id": 2,
              "venue_name": "Ballroom",
              "start_at": "2026-12-16T18:00:00Z",
              "end_at": "2026-12-16T22:00:00Z",
              "setup_minutes": 90,
              "teardown_minutes": 60,
              "expected_attendees": 220,
              "guaranteed_attendees": 200,
              "setup_style": "banquet",
              "status": "confirmed"
            }
        """.trimIndent()
        val event = HotelJson.decodeFromString<HotelEventDto>(eventJson)
        assertEquals("EVT-20261216-01", event.eventCode)
        assertEquals(90, event.setupMinutes)
        assertEquals(200, event.guaranteedAttendees)
    }
}
