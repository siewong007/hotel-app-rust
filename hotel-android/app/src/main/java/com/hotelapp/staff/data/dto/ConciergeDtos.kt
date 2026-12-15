package com.hotelapp.staff.data.dto

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

@Serializable
data class GuestServiceRequestDto(
    val id: Long,
    @SerialName("booking_id") val bookingId: Long,
    @SerialName("booking_number") val bookingNumber: String? = null,
    @SerialName("room_id") val roomId: Long? = null,
    @SerialName("room_number") val roomNumber: String? = null,
    @SerialName("guest_id") val guestId: Long? = null,
    @SerialName("guest_name") val guestName: String? = null,
    @SerialName("request_type") val requestType: String,
    val priority: String = "normal",
    val subject: String,
    val details: String? = null,
    @SerialName("requested_for") val requestedFor: String? = null,
    val status: String = "pending",
    @SerialName("assigned_to") val assignedTo: Long? = null,
    @SerialName("assigned_to_name") val assignedToName: String? = null,
    @SerialName("sla_due_at") val slaDueAt: String? = null,
    @SerialName("completed_at") val completedAt: String? = null,
    @SerialName("staff_notes") val staffNotes: String? = null,
    val source: String = "guest_portal",
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("updated_at") val updatedAt: String = "",
)

@Serializable
data class ServiceRequestListResponseDto(
    val items: List<GuestServiceRequestDto> = emptyList(),
    val total: Long = 0,
    val page: Long = 1,
    @SerialName("page_size") val pageSize: Long = 25,
)

@Serializable
data class UpdateServiceRequestInputDto(
    val priority: String? = null,
    val status: String? = null,
    @SerialName("assigned_to") val assignedTo: Long? = null,
    @SerialName("clear_assignee") val clearAssignee: Boolean? = null,
    @SerialName("staff_notes") val staffNotes: String? = null,
    @SerialName("requested_for") val requestedFor: String? = null,
)

@Serializable
data class WakeupCallDto(
    val id: Long,
    @SerialName("booking_id") val bookingId: Long,
    @SerialName("booking_number") val bookingNumber: String? = null,
    @SerialName("room_id") val roomId: Long? = null,
    @SerialName("room_number") val roomNumber: String? = null,
    @SerialName("guest_id") val guestId: Long? = null,
    @SerialName("guest_name") val guestName: String? = null,
    @SerialName("scheduled_for") val scheduledFor: String,
    val status: String = "scheduled",
    val notes: String? = null,
    @SerialName("created_by") val createdBy: Long? = null,
    @SerialName("completed_by") val completedBy: Long? = null,
    @SerialName("completed_at") val completedAt: String? = null,
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("updated_at") val updatedAt: String = "",
)

@Serializable
data class WakeupCallListResponseDto(
    val items: List<WakeupCallDto> = emptyList(),
    val total: Long = 0,
    val page: Long = 1,
    @SerialName("page_size") val pageSize: Long = 25,
)

@Serializable
data class UpdateWakeupCallInputDto(
    @SerialName("scheduled_for") val scheduledFor: String? = null,
    val status: String? = null,
    val notes: String? = null,
)

@Serializable
data class ConciergeSummaryDto(
    @SerialName("requests_pending") val requestsPending: Long = 0,
    @SerialName("requests_acknowledged") val requestsAcknowledged: Long = 0,
    @SerialName("requests_in_progress") val requestsInProgress: Long = 0,
    @SerialName("requests_completed") val requestsCompleted: Long = 0,
    @SerialName("requests_cancelled") val requestsCancelled: Long = 0,
    @SerialName("requests_open") val requestsOpen: Long = 0,
    @SerialName("requests_overdue") val requestsOverdue: Long = 0,
    @SerialName("wakeup_scheduled") val wakeupScheduled: Long = 0,
    @SerialName("wakeup_triggered") val wakeupTriggered: Long = 0,
    @SerialName("wakeup_snoozed") val wakeupSnoozed: Long = 0,
    @SerialName("wakeup_answered") val wakeupAnswered: Long = 0,
    @SerialName("wakeup_missed") val wakeupMissed: Long = 0,
    @SerialName("wakeup_due_next_hour") val wakeupDueNextHour: Long = 0,
)
