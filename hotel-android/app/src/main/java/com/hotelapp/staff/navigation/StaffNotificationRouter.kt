package com.hotelapp.staff.navigation

import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.data.dto.StaffNotificationItemDto
import java.net.URI
import java.net.URLDecoder
import java.nio.charset.StandardCharsets

sealed interface NotificationRouteResult {
    data class Navigate(
        val destination: Any,
        val isTopTab: Boolean = false,
    ) : NotificationRouteResult

    data class Denied(val message: String) : NotificationRouteResult
    data class Fallback(val message: String) : NotificationRouteResult
}

object StaffNotificationRouter {

    fun resolve(
        item: StaffNotificationItemDto,
        session: StaffSession,
    ): NotificationRouteResult {
        val bookingIdFromUrl = extractPositiveIdFromActionUrl(item.actionUrl, "bookings", "booking_id")
        if (bookingIdFromUrl != null) {
            return if (session.hasPermission("bookings:read")) {
                NotificationRouteResult.Navigate(BookingDetailRoute(bookingIdFromUrl))
            } else {
                NotificationRouteResult.Denied("Your role does not have permission to open bookings.")
            }
        }
        val guestIdFromUrl = extractPositiveIdFromActionUrl(item.actionUrl, "guests", "guest_id")
        if (guestIdFromUrl != null) {
            return if (session.hasPermission("guests:read")) {
                NotificationRouteResult.Navigate(GuestDetailRoute(guestIdFromUrl))
            } else {
                NotificationRouteResult.Denied("Your role does not have permission to open guests.")
            }
        }

        val kind = item.kind.trim().lowercase()
        val category = item.category.trim().lowercase()
        val actionPath = item.actionUrl?.trim()?.lowercase().orEmpty()

        return when {
            category == "payments" || kind in setOf("bank_transfer_pending", "payment_receipt_uploaded") -> {
                if (session.hasPermission("payments:read")) {
                    NotificationRouteResult.Navigate(PendingPaymentsRoute)
                } else {
                    NotificationRouteResult.Denied("Your role does not have permission to open pending payments.")
                }
            }
            category == "ekyc" || kind == "ekyc_pending_review" -> {
                if (session.hasPermission("ekyc:read")) {
                    NotificationRouteResult.Navigate(EkycQueueRoute)
                } else {
                    NotificationRouteResult.Denied("Your role does not have permission to review eKYC applications.")
                }
            }
            category == "support" ||
                kind in setOf(
                    "guest_support_conversation",
                    "guest_support_message",
                    "support_sla_breached",
                    "support_sla_at_risk",
                ) ||
                kind.startsWith("support_") -> {
                if (session.hasPermission("support:read")) {
                    val convId = extractPositiveIdFromActionUrl(item.actionUrl, "support", "conversation_id")
                        ?: extractPositiveIdFromActionUrl(item.actionUrl, "conversations", "id")
                    NotificationRouteResult.Navigate(SupportRoute(convId))
                } else {
                    NotificationRouteResult.Denied("Your role does not have permission to open support conversations.")
                }
            }
            category in setOf("utilities", "utility") ||
                kind in setOf("utility_anomaly", "utility_bill_overdue") ||
                kind.startsWith("utility_") ||
                actionPath.startsWith("/utilities") -> {
                if (session.hasPermission("maintenance:read")) {
                    NotificationRouteResult.Navigate(UtilitiesRoute)
                } else {
                    NotificationRouteResult.Denied("Your role does not have permission to open utilities.")
                }
            }
            category in setOf("events", "event") ||
                kind.startsWith("event_") ||
                actionPath.startsWith("/events") -> {
                if (session.hasPermission("bookings:read")) {
                    NotificationRouteResult.Navigate(EventsRoute)
                } else {
                    NotificationRouteResult.Denied("Your role does not have permission to open events.")
                }
            }
            category == "maintenance" || kind in setOf("maintenance_critical", "maintenance_high") -> {
                if (session.hasPermission("maintenance:read")) {
                    NotificationRouteResult.Navigate(MaintenanceRoute)
                } else {
                    NotificationRouteResult.Denied("Your role does not have permission to open maintenance tickets.")
                }
            }
            category == "housekeeping" -> {
                if (session.hasPermission("housekeeping:read")) {
                    NotificationRouteResult.Navigate(HousekeepingRoute, isTopTab = true)
                } else {
                    NotificationRouteResult.Denied("Your role does not have permission to open housekeeping.")
                }
            }
            category in setOf("night_audit", "night-audit") ||
                kind in setOf("night_audit", "night_audit_completed", "night_audit_failed", "job_runs", "job_failure") ||
                kind.startsWith("night_audit") ||
                kind.startsWith("job_") ||
                actionPath.startsWith("/night-audit") ||
                actionPath.startsWith("/jobs") -> {
                if (session.hasPermission("night_audit:read")) {
                    NotificationRouteResult.Navigate(NightAuditRoute)
                } else {
                    NotificationRouteResult.Denied("Your role does not have permission to open night audit.")
                }
            }
            category == "concierge" ||
                kind in setOf("guest_service_request", "concierge_request", "wakeup_call", "wakeup_call_due") ||
                kind.startsWith("concierge_") ||
                kind.startsWith("wakeup_") ||
                actionPath.startsWith("/concierge") -> {
                if (session.hasAnyPermission("bookings:read", "housekeeping:read")) {
                    NotificationRouteResult.Navigate(ConciergeRoute)
                } else {
                    NotificationRouteResult.Denied("Your role does not have permission to open concierge requests.")
                }
            }
            category in setOf("shift", "shifts") ||
                kind.startsWith("shift_") ||
                kind.contains("handover") ||
                actionPath.startsWith("/shifts") -> {
                if (session.hasPermission("bookings:read")) {
                    NotificationRouteResult.Navigate(ShiftsRoute)
                } else {
                    NotificationRouteResult.Denied("Your role does not have permission to open shift handovers.")
                }
            }
            category in setOf("lost_and_found", "lost-and-found") ||
                kind.startsWith("lost_and_found") ||
                actionPath.startsWith("/lost-and-found") -> {
                if (session.hasAnyPermission("bookings:read", "housekeeping:read")) {
                    NotificationRouteResult.Navigate(LostAndFoundRoute)
                } else {
                    NotificationRouteResult.Denied("Your role does not have permission to open lost & found.")
                }
            }
            category == "bookings" || kind == "online_booking_created" -> {
                if (session.hasPermission("bookings:read")) {
                    NotificationRouteResult.Navigate(BookingsRoute("all"), isTopTab = true)
                } else {
                    NotificationRouteResult.Denied("Your role does not have permission to open bookings.")
                }
            }
            else -> {
                val ref = item.subject?.takeIf { it.isNotBlank() }?.let { " ($it)" }.orEmpty()
                NotificationRouteResult.Fallback("Open the web console to handle: ${item.title}$ref")
            }
        }
    }

    internal fun extractPositiveIdFromActionUrl(
        actionUrl: String?,
        segmentPrefix: String,
        queryKey: String,
    ): Long? {
        val raw = actionUrl?.trim()?.takeIf { it.isNotEmpty() } ?: return null
        val normalized = if (raw.startsWith("http://") || raw.startsWith("https://")) {
            raw
        } else {
            "https://local.invalid${if (raw.startsWith("/")) raw else "/$raw"}"
        }
        val uri = runCatching { URI.create(normalized) }.getOrNull() ?: return null
        val segments = uri.path?.split('/')?.filter { it.isNotBlank() }.orEmpty()
        val segIdx = segments.indexOfFirst { it.equals(segmentPrefix, ignoreCase = true) }
        if (segIdx >= 0 && segIdx + 1 < segments.size) {
            segments[segIdx + 1].toLongOrNull()?.takeIf { it > 0L }?.let { return it }
        }
        return uri.rawQuery
            ?.split('&')
            ?.firstNotNullOfOrNull { pair ->
                val idx = pair.indexOf('=')
                if (idx <= 0) {
                    null
                } else {
                    val key = runCatching {
                        URLDecoder.decode(pair.substring(0, idx), StandardCharsets.UTF_8.name())
                    }.getOrNull()
                    val value = runCatching {
                        URLDecoder.decode(pair.substring(idx + 1), StandardCharsets.UTF_8.name())
                    }.getOrNull()
                    if (key == queryKey) value?.toLongOrNull()?.takeIf { it > 0L } else null
                }
            }
    }
}
