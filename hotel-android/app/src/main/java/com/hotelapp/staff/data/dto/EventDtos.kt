package com.hotelapp.staff.data.dto

import com.hotelapp.staff.core.network.FlexibleDecimalSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import java.math.BigDecimal

@Serializable
data class HotelEventDto(
    val id: Long,
    @SerialName("event_code") val eventCode: String,
    val title: String,
    @SerialName("event_type") val eventType: String,
    @SerialName("venue_id") val venueId: Long,
    @SerialName("venue_code") val venueCode: String? = null,
    @SerialName("venue_name") val venueName: String? = null,
    @SerialName("venue_location") val venueLocation: String? = null,
    @SerialName("start_at") val startAt: String,
    @SerialName("end_at") val endAt: String,
    @SerialName("setup_minutes") val setupMinutes: Int = 0,
    @SerialName("teardown_minutes") val teardownMinutes: Int = 0,
    @SerialName("expected_attendees") val expectedAttendees: Int = 0,
    @SerialName("guaranteed_attendees") val guaranteedAttendees: Int? = null,
    @SerialName("setup_style") val setupStyle: String = "banquet",
    val status: String,
    @SerialName("organizer_name") val organizerName: String? = null,
    @SerialName("organizer_email") val organizerEmail: String? = null,
    @SerialName("organizer_phone") val organizerPhone: String? = null,
    @SerialName("company_name") val companyName: String? = null,
    @SerialName("guest_name") val guestName: String? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("venue_fee") val venueFee: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("packages_total") val packagesTotal: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("tax_amount") val taxAmount: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_amount") val totalAmount: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("deposit_amount") val depositAmount: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("paid_amount") val paidAmount: BigDecimal = BigDecimal.ZERO,
    val currency: String = "MYR",
    @SerialName("av_notes") val avNotes: String? = null,
    @SerialName("dietary_notes") val dietaryNotes: String? = null,
    @SerialName("internal_notes") val internalNotes: String? = null,
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("updated_at") val updatedAt: String = "",
)

@Serializable
data class EventsSummaryDto(
    @SerialName("total_events") val totalEvents: Long = 0,
    @SerialName("inquiry_events") val inquiryEvents: Long = 0,
    @SerialName("tentative_events") val tentativeEvents: Long = 0,
    @SerialName("confirmed_events") val confirmedEvents: Long = 0,
    @SerialName("in_progress_events") val inProgressEvents: Long = 0,
    @SerialName("completed_events") val completedEvents: Long = 0,
    @SerialName("cancelled_events") val cancelledEvents: Long = 0,
    @SerialName("upcoming_events") val upcomingEvents: Long = 0,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_revenue") val totalRevenue: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_paid") val totalPaid: BigDecimal = BigDecimal.ZERO,
    @SerialName("total_venues") val totalVenues: Long = 0,
    @SerialName("active_venues") val activeVenues: Long = 0,
)

@Serializable
data class EventTaskDto(
    val id: Long,
    @SerialName("event_id") val eventId: Long,
    val title: String,
    val department: String,
    @SerialName("due_at") val dueAt: String? = null,
    @SerialName("assigned_to") val assignedTo: Long? = null,
    @SerialName("assigned_to_name") val assignedToName: String? = null,
    val status: String,
    val notes: String? = null,
    @SerialName("completed_at") val completedAt: String? = null,
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("updated_at") val updatedAt: String = "",
)

@Serializable
data class UpdateEventTaskRequestDto(
    val status: String? = null,
    val notes: String? = null,
)

@Serializable
data class EventsCacheSnapshotDto(
    val events: List<HotelEventDto> = emptyList(),
    val summary: EventsSummaryDto? = null,
)
