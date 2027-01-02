package com.hotelapp.staff.core.format

import com.hotelapp.staff.core.design.HotelExtendedColors
import com.hotelapp.staff.core.design.StatusTone
import java.util.Locale

object StatusFormatter {

    private val ACRONYM_WORDS = mapOf(
        "vip" to "VIP",
        "ekyc" to "eKYC",
        "ota" to "OTA",
        "id" to "ID",
        "qr" to "QR",
        "2fa" to "2FA",
    )

    fun humanize(raw: String?): String {
        val trimmed = raw?.trim().orEmpty()
        if (trimmed.isEmpty()) return "Unknown"
        return when (trimmed.lowercase(Locale.US)) {
            "auto_checked_in" -> "Auto Checked In"
            "checked_in" -> "Checked In"
            "checked_out" -> "Checked Out"
            "late_checkout" -> "Late Check-Out"
            "pending_payment" -> "Pending Payment"
            "pending_confirmation" -> "Pending Confirmation"
            "no_show" -> "No Show"
            "reserved_dirty" -> "Reserved (Dirty)"
            "out_of_order" -> "Out of Order"
            "out_of_service" -> "Out of Service"
            "av_equipment" -> "AV Equipment"
            "av" -> "AV"
            "cpor" -> "CPOR"
            "checkout_clean" -> "Checkout Clean"
            "maintenance_followup" -> "Maintenance Follow-up"
            "pending_manual_review" -> "Pending Review"
            "automated_review" -> "Auto Review"
            "in_review" -> "In Review"
            "additional_information_required" -> "Resubmission Req."
            "in_progress" -> "In Progress"
            "on_hold" -> "On Hold"
            "unpaid_deposit" -> "Deposit Unpaid"
            "hvac" -> "HVAC"
            "paypal" -> "PayPal"
            "duitnow" -> "DuitNow"
            "bank_transfer", "bank transfer" -> "Bank Transfer"
            "online_banking", "online banking" -> "Online Banking"
            "online_payment", "online payment" -> "Online Payment"
            else -> trimmed.split(Regex("[_\\-\\s]+"))
                .filter { it.isNotBlank() }
                .joinToString(" ") { part ->
                    val lower = part.lowercase(Locale.US)
                    ACRONYM_WORDS[lower] ?: lower.replaceFirstChar { ch ->
                        if (ch.isLowerCase()) ch.titlecase(Locale.US) else ch.toString()
                    }
                }
        }
    }

    fun bookingTone(status: String?, colors: HotelExtendedColors): StatusTone =
        when (status?.trim()?.lowercase(Locale.US)) {
            "checked_in", "auto_checked_in" -> colors.success
            "late_checkout" -> colors.orange
            "confirmed", "partial_complimentary", "fully_complimentary" -> colors.info
            "pending", "pending_payment", "pending_confirmation" -> colors.warning
            "checked_out", "completed" -> colors.neutral
            "cancelled", "voided", "no_show", "comp_void" -> colors.danger
            else -> colors.neutral
        }

    fun roomTone(status: String?, colors: HotelExtendedColors): StatusTone =
        when (status?.trim()?.lowercase(Locale.US)) {
            "available" -> colors.success
            "occupied" -> colors.info
            "reserved" -> colors.violet
            "cleaning" -> colors.warning
            "dirty", "reserved_dirty" -> colors.orange
            "maintenance", "out_of_order" -> colors.danger
            else -> colors.neutral
        }

    fun taskTone(status: String?, colors: HotelExtendedColors): StatusTone =
        when (status?.trim()?.lowercase(Locale.US)) {
            "pending", "open" -> colors.warning
            "in_progress" -> colors.info
            "on_hold" -> colors.orange
            "completed", "resolved" -> colors.success
            "closed", "void" -> colors.neutral
            else -> colors.neutral
        }

    fun priorityTone(priority: String?, colors: HotelExtendedColors): StatusTone =
        when (priority?.trim()?.lowercase(Locale.US)) {
            "urgent", "critical" -> colors.danger
            "high" -> colors.orange
            "medium", "normal" -> colors.info
            "low" -> colors.neutral
            else -> colors.neutral
        }

    fun paymentTone(paymentStatus: String?, colors: HotelExtendedColors): StatusTone =
        when (paymentStatus?.trim()?.lowercase(Locale.US)) {
            "paid", "completed" -> colors.success
            "partial", "unpaid_deposit", "pending", "processing" -> colors.warning
            "unpaid", "failed" -> colors.danger
            "refunded", "voided", "void" -> colors.neutral
            else -> colors.neutral
        }

    fun ekycTone(status: String?, colors: HotelExtendedColors): StatusTone =
        when (status?.trim()?.lowercase(Locale.US)) {
            "approved", "verified" -> colors.success
            "in_review", "under_review" -> colors.info
            "submitted", "pending", "automated_review", "pending_manual_review", "additional_information_required" -> colors.warning
            "on_hold" -> colors.orange
            "escalated", "rejected", "expired", "void" -> colors.danger
            else -> colors.neutral
        }
}
