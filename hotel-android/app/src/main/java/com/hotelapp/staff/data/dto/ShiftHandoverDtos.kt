package com.hotelapp.staff.data.dto

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

@Serializable
data class ShiftHandoverDto(
    val id: Long,
    @SerialName("shift_date") val shiftDate: String,
    @SerialName("shift_name") val shiftName: String,
    val category: String = "general",
    val priority: String = "normal",
    val title: String,
    val body: String,
    @SerialName("room_id") val roomId: Long? = null,
    @SerialName("room_number") val roomNumber: String? = null,
    @SerialName("booking_id") val bookingId: Long? = null,
    @SerialName("booking_number") val bookingNumber: String? = null,
    @SerialName("is_pinned") val isPinned: Boolean = false,
    val status: String = "open",
    @SerialName("created_by") val createdBy: Long? = null,
    @SerialName("created_by_name") val createdByName: String? = null,
    @SerialName("acknowledged_by") val acknowledgedBy: Long? = null,
    @SerialName("acknowledged_by_name") val acknowledgedByName: String? = null,
    @SerialName("acknowledged_at") val acknowledgedAt: String? = null,
    @SerialName("resolved_by") val resolvedBy: Long? = null,
    @SerialName("resolved_by_name") val resolvedByName: String? = null,
    @SerialName("resolved_at") val resolvedAt: String? = null,
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("updated_at") val updatedAt: String = "",
)

@Serializable
data class ShiftHandoverListResponseDto(
    val items: List<ShiftHandoverDto> = emptyList(),
    val total: Long = 0,
    val page: Long = 1,
    @SerialName("page_size") val pageSize: Long = 25,
)

@Serializable
data class CreateHandoverRequestDto(
    @SerialName("shift_date") val shiftDate: String? = null,
    @SerialName("shift_name") val shiftName: String,
    val category: String? = null,
    val priority: String? = null,
    val title: String,
    val body: String,
    @SerialName("room_id") val roomId: Long? = null,
    @SerialName("booking_id") val bookingId: Long? = null,
    @SerialName("is_pinned") val isPinned: Boolean? = null,
)
