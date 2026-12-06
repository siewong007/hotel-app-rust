package com.hotelapp.staff.data.dto

import com.hotelapp.staff.core.network.DecimalNumberSerializer
import com.hotelapp.staff.core.network.FlexibleDecimalSerializer
import kotlinx.serialization.EncodeDefault
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import java.math.BigDecimal

@OptIn(ExperimentalSerializationApi::class)
@Serializable
data class CreateBookingRequestDto(
    @SerialName("guest_id") val guestId: Long,
    @SerialName("room_id") val roomId: Long,
    @SerialName("check_in_date") val checkInDate: String,
    @SerialName("check_out_date") val checkOutDate: String,
    @SerialName("payment_method") val paymentMethod: String? = null,
    @SerialName("payment_status") val paymentStatus: String? = null,
    @Serializable(with = DecimalNumberSerializer::class)
    @SerialName("amount_paid") val amountPaid: BigDecimal? = null,
    @EncodeDefault(EncodeDefault.Mode.ALWAYS) val source: String? = "walk_in",
    @SerialName("booking_remarks") val bookingRemarks: String? = null,
    @SerialName("special_requests") val specialRequests: String? = null,
    @Serializable(with = DecimalNumberSerializer::class)
    @SerialName("deposit_amount") val depositAmount: BigDecimal? = null,
    @SerialName("deposit_paid") val depositPaid: Boolean? = null,
)

@Serializable
data class NightAuditRoomSnapshotDto(
    val total: Int = 0,
    val available: Int = 0,
    val occupied: Int = 0,
    val reserved: Int = 0,
    val maintenance: Int = 0,
    val dirty: Int = 0,
)

@Serializable
data class NightAuditPreviewDto(
    @SerialName("audit_date") val auditDate: String = "",
    @SerialName("can_run") val canRun: Boolean = false,
    @SerialName("already_run") val alreadyRun: Boolean = false,
    @SerialName("total_unposted") val totalUnposted: Int = 0,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("estimated_revenue") val estimatedRevenue: BigDecimal = BigDecimal.ZERO,
    @SerialName("room_snapshot") val roomSnapshot: NightAuditRoomSnapshotDto = NightAuditRoomSnapshotDto(),
)

@Serializable
data class OverviewBookingItemDto(
    @SerialName("booking_id") val bookingId: Long,
    @SerialName("guest_id") val guestId: Long,
    @SerialName("guest_name") val guestName: String = "",
    val status: String = "",
    @SerialName("room_label") val roomLabel: String? = null,
    @SerialName("is_vip") val isVip: Boolean = false,
)

@Serializable
data class OverviewBookingSectionDto(
    val count: Long = 0,
    val items: List<OverviewBookingItemDto> = emptyList(),
)

@Serializable
data class OverviewSupportItemDto(
    @SerialName("conversation_id") val conversationId: Long,
    @SerialName("conversation_number") val conversationNumber: String = "",
    @SerialName("guest_id") val guestId: Long? = null,
    @SerialName("guest_name") val guestName: String? = null,
    val status: String = "",
    val priority: String? = null,
    val subject: String = "",
)

@Serializable
data class OverviewSupportSectionDto(
    val open: Long = 0,
    @SerialName("waiting_for_staff") val waitingForStaff: Long = 0,
    val items: List<OverviewSupportItemDto> = emptyList(),
)

@Serializable
data class OverviewReviewItemDto(
    @SerialName("review_id") val reviewId: Long,
    @SerialName("guest_id") val guestId: Long,
    @SerialName("guest_name") val guestName: String = "",
    val rating: Double? = null,
    @SerialName("created_at") val createdAt: String = "",
)

@Serializable
data class OverviewReviewSectionDto(
    val count: Long = 0,
    val items: List<OverviewReviewItemDto> = emptyList(),
)

@Serializable
data class FollowUpQueueItemDto(
    @SerialName("note_id") val noteId: Long,
    @SerialName("guest_id") val guestId: Long,
    @SerialName("guest_name") val guestName: String = "",
    val subject: String? = null,
    @SerialName("interaction_type") val interactionType: String = "",
    @SerialName("follow_up_at") val followUpAt: String = "",
    @SerialName("assigned_to_name") val assignedToName: String? = null,
    val snippet: String? = null,
)

@Serializable
data class OverviewFollowUpSectionDto(
    val count: Long = 0,
    val items: List<FollowUpQueueItemDto> = emptyList(),
)

@Serializable
data class GuestRelationsOverviewDto(
    val arrivals: OverviewBookingSectionDto = OverviewBookingSectionDto(),
    @SerialName("in_house") val inHouse: OverviewBookingSectionDto = OverviewBookingSectionDto(),
    val departures: OverviewBookingSectionDto = OverviewBookingSectionDto(),
    @SerialName("vip_arrivals") val vipArrivals: OverviewBookingSectionDto = OverviewBookingSectionDto(),
    val support: OverviewSupportSectionDto? = null,
    val reviews: OverviewReviewSectionDto? = null,
    @SerialName("follow_ups") val followUps: OverviewFollowUpSectionDto = OverviewFollowUpSectionDto(),
)

@Serializable
data class RevenueBreakdownItemDto(
    val category: String = "",
    val count: Int = 0,
    @Serializable(with = FlexibleDecimalSerializer::class)
    val amount: BigDecimal = BigDecimal.ZERO,
)

@Serializable
data class NightAuditRunWithUserDto(
    val id: Long,
    @SerialName("audit_date") val auditDate: String = "",
    @SerialName("run_at") val runAt: String = "",
    @SerialName("run_by_username") val runByUsername: String? = null,
    val status: String = "",
    @SerialName("total_bookings_posted") val totalBookingsPosted: Int = 0,
    @SerialName("total_checkins") val totalCheckins: Int = 0,
    @SerialName("total_checkouts") val totalCheckouts: Int = 0,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_revenue") val totalRevenue: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("occupancy_rate") val occupancyRate: BigDecimal = BigDecimal.ZERO,
    @SerialName("rooms_available") val roomsAvailable: Int = 0,
    @SerialName("rooms_occupied") val roomsOccupied: Int = 0,
    @SerialName("rooms_reserved") val roomsReserved: Int = 0,
    @SerialName("rooms_maintenance") val roomsMaintenance: Int = 0,
    @SerialName("rooms_dirty") val roomsDirty: Int = 0,
    val notes: String? = null,
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("payment_method_breakdown") val paymentMethodBreakdown: List<RevenueBreakdownItemDto> = emptyList(),
    @SerialName("booking_channel_breakdown") val bookingChannelBreakdown: List<RevenueBreakdownItemDto> = emptyList(),
)

@Serializable
data class NightAuditListResponseDto(
    val data: List<NightAuditRunWithUserDto> = emptyList(),
    val total: Long = 0,
    val page: Long = 1,
    @SerialName("page_size") val pageSize: Long = 20,
)

@Serializable
data class RunNightAuditRequestDto(
    @SerialName("audit_date") val auditDate: String,
    val notes: String? = null,
    val force: Boolean = false,
)

@Serializable
data class NightAuditResponseDto(
    val success: Boolean = true,
    @SerialName("audit_run") val auditRun: NightAuditRunWithUserDto,
    val message: String = "",
)

@Serializable
data class PostedBookingDetailDto(
    @SerialName("booking_id") val bookingId: Long,
    @SerialName("booking_number") val bookingNumber: String = "",
    @SerialName("guest_name") val guestName: String = "",
    @SerialName("room_number") val roomNumber: String = "",
    @SerialName("room_type") val roomType: String = "",
    @SerialName("check_in_date") val checkInDate: String = "",
    @SerialName("check_out_date") val checkOutDate: String = "",
    val nights: Int = 0,
    val status: String = "",
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_amount") val totalAmount: BigDecimal = BigDecimal.ZERO,
    @SerialName("payment_status") val paymentStatus: String? = null,
)

@Serializable
data class JournalEntryDto(
    @SerialName("booking_number") val bookingNumber: String = "",
    @SerialName("room_number") val roomNumber: String = "",
    @SerialName("entry_type") val entryType: String = "",
    @Serializable(with = FlexibleDecimalSerializer::class)
    val debit: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    val credit: BigDecimal = BigDecimal.ZERO,
    val description: String? = null,
)

@Serializable
data class JournalSectionDto(
    @SerialName("entry_type") val entryType: String = "",
    @SerialName("display_name") val displayName: String = "",
    val entries: List<JournalEntryDto> = emptyList(),
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_debit") val totalDebit: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_credit") val totalCredit: BigDecimal = BigDecimal.ZERO,
)

@Serializable
data class AuditDetailsResponseDto(
    @SerialName("audit_run") val auditRun: NightAuditRunWithUserDto,
    @SerialName("posted_bookings") val postedBookings: List<PostedBookingDetailDto> = emptyList(),
    @SerialName("journal_sections") val journalSections: List<JournalSectionDto> = emptyList(),
)
