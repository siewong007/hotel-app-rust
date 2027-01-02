package com.hotelapp.staff.data

import com.hotelapp.staff.core.network.HotelJson
import com.hotelapp.staff.data.api.BookingsApi
import com.hotelapp.staff.data.api.ConciergeApi
import com.hotelapp.staff.data.api.GuestsApi
import com.hotelapp.staff.data.api.LostAndFoundApi
import com.hotelapp.staff.data.api.PaymentsApi
import com.hotelapp.staff.data.api.ShiftsApi
import com.hotelapp.staff.data.dto.AddBookingServiceRequestDto
import com.hotelapp.staff.data.dto.BookingServicesResponseDto
import com.hotelapp.staff.data.dto.CheckInAdvisoryDto
import com.hotelapp.staff.data.dto.ClaimLostAndFoundRequestDto
import com.hotelapp.staff.data.dto.ConciergeSummaryDto
import com.hotelapp.staff.data.dto.CreateHandoverRequestDto
import com.hotelapp.staff.data.dto.CreateLostAndFoundRequestDto
import com.hotelapp.staff.data.dto.LostAndFoundListResponseDto
import com.hotelapp.staff.data.dto.LostAndFoundSummaryDto
import com.hotelapp.staff.data.dto.ServiceCatalogItemDto
import com.hotelapp.staff.data.dto.ServiceRequestListResponseDto
import com.hotelapp.staff.data.dto.ShiftHandoverListResponseDto
import com.hotelapp.staff.data.dto.UpdateGuestTrustRequestDto
import com.hotelapp.staff.data.dto.UpdateServiceRequestInputDto
import com.hotelapp.staff.data.dto.UpdateWakeupCallInputDto
import com.hotelapp.staff.data.dto.WakeupCallListResponseDto
import com.hotelapp.staff.data.repository.DefaultBookingsRepository
import com.hotelapp.staff.data.repository.DefaultConciergeRepository
import com.hotelapp.staff.data.repository.DefaultGuestsRepository
import com.hotelapp.staff.data.repository.DefaultLostAndFoundRepository
import com.hotelapp.staff.data.repository.DefaultPaymentsRepository
import com.hotelapp.staff.data.repository.DefaultShiftsRepository
import kotlinx.coroutines.test.runTest
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import retrofit2.Retrofit
import retrofit2.converter.kotlinx.serialization.asConverterFactory
import java.math.BigDecimal

class Wave1DtosAndRepositoriesTest {

    private lateinit var server: MockWebServer
    private lateinit var retrofit: Retrofit

    @Before
    fun setUp() {
        server = MockWebServer()
        server.start()
        retrofit = Retrofit.Builder()
            .baseUrl(server.url("/"))
            .client(OkHttpClient())
            .addConverterFactory(HotelJson.asConverterFactory("application/json".toMediaType()))
            .build()
    }

    @After
    fun tearDown() {
        server.shutdown()
    }

    @Test
    fun `decodes Wave 1 CheckInAdvisory, BookingServicesResponse and ServiceCatalogItem`() {
        val advisoryJson = """
            {
              "needs_attention": true,
              "reason": "guest_blacklisted",
              "message": "Do Not Rent (DNR) alert: unpaid damage",
              "prior_total_bookings": 3,
              "prior_company_bookings": 0,
              "is_blacklisted": true,
              "blacklist_reason": "unpaid damage",
              "vip_status": "gold"
            }
        """.trimIndent()
        val advisory = HotelJson.decodeFromString<CheckInAdvisoryDto>(advisoryJson)
        assertTrue(advisory.isBlacklisted)
        assertEquals("unpaid damage", advisory.blacklistReason)
        assertEquals("gold", advisory.vipStatus)

        val servicesRespJson = """
            {
              "booking_id": 101,
              "items": [
                {
                  "id": "550e8400-e29b-41d4-a716-446655440000",
                  "booking_id": 101,
                  "service_id": 7,
                  "service_code": "SPA-60",
                  "service_name": "Balinese Massage",
                  "service_category": "spa",
                  "department_code": "SPA",
                  "quantity": 2,
                  "unit_price": "120.00",
                  "tax_amount": "19.20",
                  "total_price": "259.20",
                  "folio_window": "guest",
                  "service_date": "2026-12-15T10:00:00Z",
                  "status": "pending",
                  "created_at": "2026-12-15T10:00:00Z"
                }
              ],
              "totals": {
                "guest_subtotal": "240.00",
                "guest_tax": "19.20",
                "company_subtotal": "0.00",
                "company_tax": "0.00",
                "grand_total": "259.20"
              }
            }
        """.trimIndent()
        val bookingServices = HotelJson.decodeFromString<BookingServicesResponseDto>(servicesRespJson)
        assertEquals(101L, bookingServices.bookingId)
        assertEquals(BigDecimal("259.20"), bookingServices.totals.grandTotal)
        assertEquals("Balinese Massage", bookingServices.items.single().serviceName)

        val catalogJson = """
            {
              "id": 7,
              "code": "SPA-60",
              "name": "Balinese Massage",
              "category": "spa",
              "department_code": "SPA",
              "unit_price": "120.00",
              "tax_rate": "8.00",
              "is_taxable": true,
              "is_active": true,
              "is_guest_selectable": true,
              "sort_order": 1,
              "created_at": "2026-12-01T00:00:00Z",
              "updated_at": "2026-12-01T00:00:00Z"
            }
        """.trimIndent()
        val catalog = HotelJson.decodeFromString<ServiceCatalogItemDto>(catalogJson)
        assertEquals(BigDecimal("120.00"), catalog.unitPrice)
        assertEquals(BigDecimal("8.00"), catalog.taxRate)
    }

    @Test
    fun `PaymentsRepository voids payment via DELETE with reason body`() = runTest {
        server.enqueue(MockResponse().setResponseCode(200).setBody("""{"status":"voided"}"""))
        val repo = DefaultPaymentsRepository(retrofit.create(PaymentsApi::class.java))

        val res = repo.voidPayment(55L, "Duplicate card swipe")
        assertTrue(res.isSuccess)

        val req = server.takeRequest()
        assertEquals("DELETE", req.method)
        assertEquals("/api/payments/55", req.path)
        assertTrue(req.body.readUtf8().contains("Duplicate card swipe"))
    }

    @Test
    fun `BookingsRepository posts and voids booking services`() = runTest {
        server.enqueue(
            MockResponse().setResponseCode(201).setBody(
                """{"id":"uuid-1","booking_id":101,"service_id":7,"service_name":"Breakfast","quantity":2,"unit_price":"25.00","tax_amount":"4.00","total_price":"54.00","folio_window":"guest","status":"pending","created_at":"2026-12-15T09:00:00Z"}""",
            ),
        )
        server.enqueue(
            MockResponse().setResponseCode(200).setBody(
                """{"id":"uuid-1","booking_id":101,"service_id":7,"service_name":"Breakfast","quantity":2,"unit_price":"25.00","tax_amount":"4.00","total_price":"54.00","folio_window":"guest","status":"voided","void_reason":"Entered wrong room","created_at":"2026-12-15T09:00:00Z"}""",
            ),
        )
        val repo = DefaultBookingsRepository(retrofit.create(BookingsApi::class.java))

        val added = repo.addBookingService(101L, AddBookingServiceRequestDto(serviceId = 7L, quantity = 2))
        assertTrue(added.isSuccess)
        val postReq = server.takeRequest()
        assertEquals("POST", postReq.method)
        assertEquals("/api/bookings/101/services", postReq.path)

        val voided = repo.voidBookingService(101L, "uuid-1", "Entered wrong room")
        assertTrue(voided.isSuccess)
        val voidReq = server.takeRequest()
        assertEquals("POST", voidReq.method)
        assertEquals("/api/bookings/101/services/uuid-1/void", voidReq.path)
        assertTrue(voidReq.body.readUtf8().contains("Entered wrong room"))
    }

    @Test
    fun `GuestsRepository updates DNR and VIP trust profile via PATCH`() = runTest {
        server.enqueue(
            MockResponse().setResponseCode(200).setBody(
                """{"id":10,"nick_name":"Amina","vip_status":"gold","is_blacklisted":true,"blacklist_reason":"Smoking fee unpaid"}""",
            ),
        )
        val repo = DefaultGuestsRepository(retrofit.create(GuestsApi::class.java))
        val res = repo.updateGuestTrust(
            10L,
            UpdateGuestTrustRequestDto(vipStatus = "gold", isBlacklisted = true, blacklistReason = "Smoking fee unpaid"),
        )
        assertTrue(res.isSuccess)
        assertEquals(true, res.getOrThrow().isBlacklisted)
        val req = server.takeRequest()
        assertEquals("PATCH", req.method)
        assertEquals("/api/guests/10", req.path)
    }

    @Test
    fun `Shifts, LostAndFound and Concierge repositories talk to exact Wave 1 endpoints`() = runTest {
        val shiftsRepo = DefaultShiftsRepository(retrofit.create(ShiftsApi::class.java))
        server.enqueue(
            MockResponse().setBody(
                HotelJson.encodeToString(ShiftHandoverListResponseDto.serializer(), ShiftHandoverListResponseDto(total = 0)),
            ),
        )
        assertTrue(shiftsRepo.listHandovers(shiftName = "morning", status = "open", pinnedOnly = true).isSuccess)
        val shiftListReq = server.takeRequest()
        assertTrue(shiftListReq.path!!.startsWith("/api/shifts/handovers?"))
        assertTrue(shiftListReq.path!!.contains("shift_name=morning"))
        assertTrue(shiftListReq.path!!.contains("pinned_only=true"))

        server.enqueue(
            MockResponse().setBody(
                """{"id":1,"shift_date":"2026-12-15","shift_name":"morning","category":"vip","priority":"high","title":"VIP","body":"Check","status":"open","is_pinned":true}""",
            ),
        )
        assertTrue(shiftsRepo.createHandover(CreateHandoverRequestDto(shiftName = "morning", title = "VIP", body = "Check")).isSuccess)
        assertEquals("/api/shifts/handovers", server.takeRequest().path)

        val lfRepo = DefaultLostAndFoundRepository(retrofit.create(LostAndFoundApi::class.java))
        server.enqueue(
            MockResponse().setBody(
                HotelJson.encodeToString(LostAndFoundListResponseDto.serializer(), LostAndFoundListResponseDto(total = 0)),
            ),
        )
        assertTrue(lfRepo.list(status = "stored", search = "earbuds").isSuccess)
        val lfReq = server.takeRequest()
        assertTrue(lfReq.path!!.startsWith("/api/lost-and-found?"))

        server.enqueue(
            MockResponse().setBody(
                HotelJson.encodeToString(LostAndFoundSummaryDto.serializer(), LostAndFoundSummaryDto(total = 3, stored = 2)),
            ),
        )
        assertEquals(3L, lfRepo.summary().getOrThrow().total)
        assertEquals("/api/lost-and-found/summary", server.takeRequest().path)

        server.enqueue(
            MockResponse().setBody(
                """{"id":9,"item_code":"LF-20261215-0009","title":"Watch","category":"valuables","found_location":"Lobby","found_date":"2026-12-15","status":"claimed","claimed_by_name":"Lee"}""",
            ),
        )
        assertTrue(lfRepo.claim(9L, ClaimLostAndFoundRequestDto(claimedByName = "Lee")).isSuccess)
        assertEquals("/api/lost-and-found/9/claim", server.takeRequest().path)

        val conciergeRepo = DefaultConciergeRepository(retrofit.create(ConciergeApi::class.java))
        server.enqueue(
            MockResponse().setBody(
                HotelJson.encodeToString(ServiceRequestListResponseDto.serializer(), ServiceRequestListResponseDto(total = 0)),
            ),
        )
        assertTrue(conciergeRepo.listRequests(status = "overdue", overdueOnly = true).isSuccess)
        val reqList = server.takeRequest()
        assertTrue(reqList.path!!.startsWith("/api/concierge/requests?"))
        assertTrue(reqList.path!!.contains("overdue_only=true"))

        server.enqueue(
            MockResponse().setBody(
                HotelJson.encodeToString(WakeupCallListResponseDto.serializer(), WakeupCallListResponseDto(total = 0)),
            ),
        )
        assertTrue(conciergeRepo.listWakeupCalls(status = "scheduled").isSuccess)
        assertTrue(server.takeRequest().path!!.startsWith("/api/concierge/wakeup-calls?"))

        server.enqueue(
            MockResponse().setBody(
                HotelJson.encodeToString(ConciergeSummaryDto.serializer(), ConciergeSummaryDto(requestsOpen = 4, wakeupDueNextHour = 2)),
            ),
        )
        assertEquals(4L, conciergeRepo.summary().getOrThrow().requestsOpen)
        assertEquals("/api/concierge/summary", server.takeRequest().path)

        server.enqueue(
            MockResponse().setBody(
                """{"id":1,"booking_id":101,"request_type":"other","priority":"normal","subject":"Pillows","status":"completed","source":"guest_portal"}""",
            ),
        )
        assertTrue(conciergeRepo.updateRequest(1L, UpdateServiceRequestInputDto(status = "completed")).isSuccess)
        val patchReq = server.takeRequest()
        assertEquals("PATCH", patchReq.method)
        assertEquals("/api/concierge/requests/1", patchReq.path)

        server.enqueue(
            MockResponse().setBody(
                """{"id":5,"booking_id":101,"scheduled_for":"2026-12-16T06:00:00Z","status":"answered"}""",
            ),
        )
        assertTrue(conciergeRepo.updateWakeupCall(5L, UpdateWakeupCallInputDto(status = "answered")).isSuccess)
        val patchWake = server.takeRequest()
        assertEquals("PATCH", patchWake.method)
        assertEquals("/api/concierge/wakeup-calls/5", patchWake.path)
    }
}
