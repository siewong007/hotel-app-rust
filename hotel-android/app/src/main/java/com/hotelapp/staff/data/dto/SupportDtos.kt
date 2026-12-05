package com.hotelapp.staff.data.dto

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

@Serializable
data class SupportConversationSummaryDto(
    val id: Long,
    @SerialName("conversation_number") val conversationNumber: String = "",
    @SerialName("guest_id") val guestId: Long = 0,
    @SerialName("guest_name") val guestName: String = "",
    @SerialName("guest_email") val guestEmail: String? = null,
    @SerialName("booking_id") val bookingId: Long? = null,
    @SerialName("booking_reference") val bookingReference: String? = null,
    @SerialName("room_number") val roomNumber: String? = null,
    val category: String = "",
    val status: String = "",
    val priority: String = "normal",
    val queue: String = "",
    @SerialName("assigned_to_user_id") val assignedToUserId: Long? = null,
    @SerialName("assigned_to_name") val assignedToName: String? = null,
    @SerialName("escalation_level") val escalationLevel: Int = 0,
    @SerialName("escalated_at") val escalatedAt: String? = null,
    @SerialName("first_response_due_at") val firstResponseDueAt: String? = null,
    @SerialName("resolution_due_at") val resolutionDueAt: String? = null,
    @SerialName("first_response_at") val firstResponseAt: String? = null,
    @SerialName("resolved_at") val resolvedAt: String? = null,
    @SerialName("closed_at") val closedAt: String? = null,
    @SerialName("last_message_preview") val lastMessagePreview: String? = null,
    @SerialName("last_message_at") val lastMessageAt: String? = null,
    @SerialName("last_activity_at") val lastActivityAt: String = "",
    @SerialName("unread_count") val unreadCount: Long = 0,
    @SerialName("is_sla_at_risk") val isSlaAtRisk: Boolean = false,
    @SerialName("is_sla_breached") val isSlaBreached: Boolean = false,
    val version: Long = 0,
)

@Serializable
data class SupportConversationDto(
    val id: Long,
    @SerialName("conversation_number") val conversationNumber: String = "",
    @SerialName("guest_id") val guestId: Long = 0,
    @SerialName("guest_name") val guestName: String = "",
    @SerialName("guest_email") val guestEmail: String? = null,
    @SerialName("booking_id") val bookingId: Long? = null,
    @SerialName("booking_reference") val bookingReference: String? = null,
    @SerialName("room_number") val roomNumber: String? = null,
    val category: String = "",
    val status: String = "",
    val priority: String = "normal",
    val queue: String = "",
    @SerialName("assigned_to_user_id") val assignedToUserId: Long? = null,
    @SerialName("assigned_to_name") val assignedToName: String? = null,
    @SerialName("escalation_level") val escalationLevel: Int = 0,
    @SerialName("escalated_at") val escalatedAt: String? = null,
    @SerialName("first_response_due_at") val firstResponseDueAt: String? = null,
    @SerialName("resolution_due_at") val resolutionDueAt: String? = null,
    @SerialName("first_response_at") val firstResponseAt: String? = null,
    @SerialName("resolved_at") val resolvedAt: String? = null,
    @SerialName("closed_at") val closedAt: String? = null,
    @SerialName("last_message_preview") val lastMessagePreview: String? = null,
    @SerialName("last_message_at") val lastMessageAt: String? = null,
    @SerialName("last_activity_at") val lastActivityAt: String = "",
    @SerialName("unread_count") val unreadCount: Long = 0,
    @SerialName("is_sla_at_risk") val isSlaAtRisk: Boolean = false,
    @SerialName("is_sla_breached") val isSlaBreached: Boolean = false,
    val version: Long = 0,
    val subject: String? = null,
    @SerialName("stay_status") val stayStatus: String? = null,
    @SerialName("check_in_date") val checkInDate: String? = null,
    @SerialName("check_out_date") val checkOutDate: String? = null,
    @SerialName("resolution_code") val resolutionCode: String? = null,
    @SerialName("resolution_summary") val resolutionSummary: String? = null,
    @SerialName("reopen_count") val reopenCount: Int = 0,
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("updated_at") val updatedAt: String = "",
)

@Serializable
data class SupportMessageDto(
    val id: Long,
    @SerialName("conversation_id") val conversationId: Long = 0,
    @SerialName("author_type") val authorType: String = "",
    @SerialName("author_user_id") val authorUserId: Long? = null,
    @SerialName("author_guest_id") val authorGuestId: Long? = null,
    @SerialName("author_name") val authorName: String? = null,
    val body: String = "",
    @SerialName("created_at") val createdAt: String = "",
)

@Serializable
data class SupportEventDto(
    val id: Long,
    @SerialName("conversation_id") val conversationId: Long = 0,
    @SerialName("event_type") val eventType: String = "",
    @SerialName("actor_user_id") val actorUserId: Long? = null,
    @SerialName("actor_name") val actorName: String? = null,
    val body: String? = null,
    @SerialName("created_at") val createdAt: String = "",
)

@Serializable
data class SupportConversationDetailDto(
    val conversation: SupportConversationDto,
    val messages: List<SupportMessageDto> = emptyList(),
    val events: List<SupportEventDto> = emptyList(),
)

@Serializable
data class SupportQueueMetricsDto(
    @SerialName("total_open") val totalOpen: Long = 0,
    val unassigned: Long = 0,
    @SerialName("waiting_for_staff") val waitingForStaff: Long = 0,
    @SerialName("waiting_for_guest") val waitingForGuest: Long = 0,
    @SerialName("at_risk") val atRisk: Long = 0,
    val breached: Long = 0,
)

@Serializable
data class SupportConversationListResponseDto(
    val items: List<SupportConversationSummaryDto> = emptyList(),
    val total: Long = 0,
    val page: Long = 1,
    @SerialName("page_size") val pageSize: Long = 25,
    val metrics: SupportQueueMetricsDto = SupportQueueMetricsDto(),
)

@Serializable
data class SupportAgentDto(
    val id: Long,
    val name: String = "",
    val email: String? = null,
    @SerialName("is_available") val isAvailable: Boolean = true,
)

@Serializable
data class SupportMessageRequestDto(
    val message: String,
    @SerialName("client_message_id") val clientMessageId: String? = null,
    @SerialName("expected_version") val expectedVersion: Long? = null,
)

@Serializable
data class SupportActionRequestDto(
    val action: String,
    @SerialName("expected_version") val expectedVersion: Long? = null,
    @SerialName("assignee_id") val assigneeId: Long? = null,
    val priority: String? = null,
    val reason: String? = null,
    @SerialName("resolution_code") val resolutionCode: String? = null,
    @SerialName("resolution_summary") val resolutionSummary: String? = null,
    @SerialName("client_action_id") val clientActionId: String? = null,
)
