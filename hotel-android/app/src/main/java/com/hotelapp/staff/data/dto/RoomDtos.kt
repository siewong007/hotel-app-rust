package com.hotelapp.staff.data.dto

import com.hotelapp.staff.core.network.FlexibleDecimalSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import java.math.BigDecimal

@Serializable
data class HotelOccupancySummaryDto(
    @SerialName("total_rooms") val totalRooms: Long = 0,
    @SerialName("occupied_rooms") val occupiedRooms: Long = 0,
    @SerialName("available_rooms") val availableRooms: Long = 0,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("occupancy_rate") val occupancyRate: BigDecimal? = null,
    @SerialName("total_adults") val totalAdults: Long = 0,
    @SerialName("total_children") val totalChildren: Long = 0,
    @SerialName("total_infants") val totalInfants: Long = 0,
    @SerialName("total_guests") val totalGuests: Long = 0,
    @SerialName("total_capacity") val totalCapacity: Long = 0,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("guest_occupancy_rate") val guestOccupancyRate: BigDecimal? = null,
)

@Serializable
data class RoomDto(
    val id: Long,
    @SerialName("room_number") val roomNumber: String,
    @SerialName("room_type") val roomType: String,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("price_per_night") val pricePerNight: BigDecimal = BigDecimal.ZERO,
    val available: Boolean = true,
    val status: String? = null,
    val description: String? = null,
    @SerialName("max_occupancy") val maxOccupancy: Int = 2,
    val notes: String? = null,
    @SerialName("is_smoking") val isSmoking: Boolean? = null,
    val floor: Int? = null,
    val building: String? = null,
    val wing: String? = null,
    @SerialName("bed_override") val bedOverride: String? = null,
    @SerialName("is_accessible") val isAccessible: Boolean? = null,
    @SerialName("has_view") val hasView: Boolean? = null,
    @SerialName("view_type") val viewType: String? = null,
    @SerialName("connecting_room_id") val connectingRoomId: Long? = null,
    @SerialName("status_notes") val statusNotes: String? = null,
)

@Serializable
data class RoomWithOccupancyDto(
    val id: Long,
    @SerialName("room_number") val roomNumber: String,
    @SerialName("room_type") val roomType: String,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("price_per_night") val pricePerNight: BigDecimal = BigDecimal.ZERO,
    val available: Boolean = true,
    val status: String? = null,
    val description: String? = null,
    @SerialName("max_occupancy") val maxOccupancy: Int = 2,
    val notes: String? = null,
    @SerialName("is_smoking") val isSmoking: Boolean? = null,
    val floor: Int? = null,
    val building: String? = null,
    val wing: String? = null,
    @SerialName("bed_override") val bedOverride: String? = null,
    @SerialName("is_accessible") val isAccessible: Boolean? = null,
    @SerialName("has_view") val hasView: Boolean? = null,
    @SerialName("view_type") val viewType: String? = null,
    @SerialName("connecting_room_id") val connectingRoomId: Long? = null,
    @SerialName("status_notes") val statusNotes: String? = null,
    @SerialName("current_adults") val currentAdults: Int = 0,
    @SerialName("current_children") val currentChildren: Int = 0,
    @SerialName("current_infants") val currentInfants: Int = 0,
    @SerialName("current_total_guests") val currentTotalGuests: Int = 0,
    @SerialName("is_occupied") val isOccupied: Boolean = false,
    @SerialName("current_booking_id") val currentBookingId: Long? = null,
    @SerialName("current_guest_id") val currentGuestId: Long? = null,
)

@Serializable
data class RoomEventDto(
    val id: Long,
    @SerialName("room_id") val roomId: Long,
    @SerialName("event_type") val eventType: String,
    val status: String? = null,
    val priority: String? = null,
    val notes: String? = null,
    @SerialName("scheduled_date") val scheduledDate: String? = null,
    @SerialName("created_at") val createdAt: String,
)

@Serializable
data class RoomEventInputDto(
    @SerialName("event_type") val eventType: String,
    val status: String,
    val notes: String? = null,
    @SerialName("scheduled_date") val scheduledDate: String? = null,
    val priority: String? = null,
)

@Serializable
data class RoomDetailedStatusDto(
    val id: Long,
    @SerialName("room_number") val roomNumber: String,
    @SerialName("room_type") val roomType: String,
    val status: String,
    val available: Boolean,
    @SerialName("current_booking") val currentBooking: BookingWithDetailsDto? = null,
    @SerialName("next_booking") val nextBooking: BookingWithDetailsDto? = null,
    @SerialName("recent_events") val recentEvents: List<RoomEventDto> = emptyList(),
    @SerialName("maintenance_notes") val maintenanceNotes: String? = null,
    @SerialName("status_notes") val statusNotes: String? = null,
    val floor: Int? = null,
    val building: String? = null,
    val wing: String? = null,
    @SerialName("bed_override") val bedOverride: String? = null,
    @SerialName("is_accessible") val isAccessible: Boolean? = null,
    @SerialName("has_view") val hasView: Boolean? = null,
    @SerialName("view_type") val viewType: String? = null,
    @SerialName("connecting_room_id") val connectingRoomId: Long? = null,
    @SerialName("is_smoking") val isSmoking: Boolean? = null,
)

@Serializable
data class RoomStatusUpdateInputDto(
    val status: String,
    val reason: String? = null,
    val notes: String? = null,
)

@Serializable
data class RoomBlockWithDetailsDto(
    val id: Long,
    @SerialName("room_id") val roomId: Long,
    @SerialName("room_number") val roomNumber: String,
    @SerialName("room_type") val roomType: String,
    @SerialName("block_type") val blockType: String,
    @SerialName("start_date") val startDate: String,
    @SerialName("end_date") val endDate: String,
    val reason: String,
    @SerialName("maintenance_ticket_id") val maintenanceTicketId: Long? = null,
    val status: String,
    @SerialName("created_by") val createdBy: Long? = null,
    @SerialName("created_by_name") val createdByName: String? = null,
    @SerialName("released_by") val releasedBy: Long? = null,
    @SerialName("released_by_name") val releasedByName: String? = null,
    @SerialName("released_at") val releasedAt: String? = null,
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("updated_at") val updatedAt: String = "",
)

@Serializable
data class CreateRoomBlockInputDto(
    @SerialName("room_id") val roomId: Long,
    @SerialName("block_type") val blockType: String,
    @SerialName("start_date") val startDate: String,
    @SerialName("end_date") val endDate: String,
    val reason: String,
    @SerialName("maintenance_ticket_id") val maintenanceTicketId: Long? = null,
)

@Serializable
data class RoomHistoryEntryDto(
    val id: String,
    @SerialName("room_id") val roomId: String,
    @SerialName("from_status") val fromStatus: String? = null,
    @SerialName("to_status") val toStatus: String? = null,
    @SerialName("start_date") val startDate: String? = null,
    @SerialName("end_date") val endDate: String? = null,
    @SerialName("changed_by") val changedBy: String? = null,
    @SerialName("changed_by_username") val changedByUsername: String? = null,
    @SerialName("changed_by_name") val changedByName: String? = null,
    @SerialName("changed_at") val changedAt: String? = null,
    @SerialName("created_at") val createdAt: String? = null,
    val notes: String? = null,
    @SerialName("is_auto_generated") val isAutoGenerated: Boolean? = null,
    @SerialName("booking_id") val bookingId: Long? = null,
    @SerialName("guest_name") val guestName: String? = null,
)
