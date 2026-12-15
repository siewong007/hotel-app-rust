package com.hotelapp.staff.data.dto

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

@Serializable
data class LostAndFoundItemDto(
    val id: Long,
    @SerialName("item_code") val itemCode: String,
    val title: String,
    val category: String,
    val description: String? = null,
    @SerialName("found_location") val foundLocation: String,
    @SerialName("room_id") val roomId: Long? = null,
    @SerialName("room_number") val roomNumber: String? = null,
    @SerialName("booking_id") val bookingId: Long? = null,
    @SerialName("booking_number") val bookingNumber: String? = null,
    @SerialName("guest_id") val guestId: Long? = null,
    @SerialName("guest_name") val guestName: String? = null,
    @SerialName("found_date") val foundDate: String,
    @SerialName("found_by_name") val foundByName: String? = null,
    @SerialName("storage_location") val storageLocation: String? = null,
    val status: String = "stored",
    @SerialName("claimed_by_name") val claimedByName: String? = null,
    @SerialName("claimed_id_number") val claimedIdNumber: String? = null,
    @SerialName("claimed_at") val claimedAt: String? = null,
    @SerialName("shipping_tracking") val shippingTracking: String? = null,
    @SerialName("disposal_notes") val disposalNotes: String? = null,
    @SerialName("disposed_at") val disposedAt: String? = null,
    @SerialName("photo_url") val photoUrl: String? = null,
    val notes: String? = null,
    @SerialName("created_by") val createdBy: Long? = null,
    @SerialName("updated_by") val updatedBy: Long? = null,
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("updated_at") val updatedAt: String = "",
)

@Serializable
data class LostAndFoundListResponseDto(
    val items: List<LostAndFoundItemDto> = emptyList(),
    val total: Long = 0,
    val page: Long = 1,
    @SerialName("page_size") val pageSize: Long = 25,
)

@Serializable
data class LostAndFoundSummaryDto(
    val total: Long = 0,
    val stored: Long = 0,
    val matched: Long = 0,
    val claimed: Long = 0,
    val shipped: Long = 0,
    val disposed: Long = 0,
    @SerialName("active_unclaimed") val activeUnclaimed: Long = 0,
    @SerialName("older_than_30_days") val olderThan30Days: Long = 0,
)

@Serializable
data class CreateLostAndFoundRequestDto(
    val title: String,
    val category: String,
    val description: String? = null,
    @SerialName("found_location") val foundLocation: String,
    @SerialName("room_id") val roomId: Long? = null,
    @SerialName("booking_id") val bookingId: Long? = null,
    @SerialName("guest_id") val guestId: Long? = null,
    @SerialName("found_date") val foundDate: String? = null,
    @SerialName("found_by_name") val foundByName: String? = null,
    @SerialName("storage_location") val storageLocation: String? = null,
    val notes: String? = null,
)

@Serializable
data class ClaimLostAndFoundRequestDto(
    @SerialName("claimed_by_name") val claimedByName: String,
    @SerialName("claimed_id_number") val claimedIdNumber: String? = null,
    val notes: String? = null,
)

@Serializable
data class ShipLostAndFoundRequestDto(
    @SerialName("shipping_tracking") val shippingTracking: String,
    @SerialName("claimed_by_name") val claimedByName: String? = null,
    val notes: String? = null,
)

@Serializable
data class DisposeLostAndFoundRequestDto(
    @SerialName("disposal_notes") val disposalNotes: String? = null,
)
