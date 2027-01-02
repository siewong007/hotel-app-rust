package com.hotelapp.staff.data.dto

import com.hotelapp.staff.core.network.DecimalNumberSerializer
import com.hotelapp.staff.core.network.FlexibleDecimalSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import java.math.BigDecimal

@Serializable
data class PaginatedResponseDto<T>(
    val data: List<T> = emptyList(),
    val total: Long = 0,
    val page: Long = 1,
    @SerialName("page_size") val pageSize: Long = 25,
)

@Serializable
data class BookingBoardSummaryDto(
    val arriving: Long = 0,
    @SerialName("ready_to_check_in") val readyToCheckIn: Long = 0,
    @SerialName("in_house") val inHouse: Long = 0,
    @SerialName("guests_in_house") val guestsInHouse: Long = 0,
    val departing: Long = 0,
    val upcoming: Long = 0,
    @SerialName("normal_due") val normalDue: Long = 0,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("normal_due_amount") val normalDueAmount: BigDecimal = BigDecimal.ZERO,
    @SerialName("company_due") val companyDue: Long = 0,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("company_due_amount") val companyDueAmount: BigDecimal = BigDecimal.ZERO,
    @SerialName("company_outstanding_months") val companyOutstandingMonths: Int = 1,
)

@Serializable
data class NewReservationItemDto(
    val id: Long,
    @SerialName("booking_number") val bookingNumber: String? = null,
    @SerialName("guest_name") val guestName: String,
    @SerialName("room_number") val roomNumber: String,
    @SerialName("check_in_date") val checkInDate: String,
    @SerialName("check_out_date") val checkOutDate: String,
    val status: String,
)

@Serializable
data class NewReservationsResponseDto(
    @SerialName("visible_from") val visibleFrom: String = "07:00",
    val reservations: List<NewReservationItemDto> = emptyList(),
)

@Serializable
data class GuestEkycStatusSummaryDto(
    @SerialName("guest_id") val guestId: Long = 0,
    @SerialName("ekyc_verification_id") val ekycVerificationId: Long? = null,
    val status: String = "not_submitted",
    @SerialName("self_checkin_enabled") val selfCheckinEnabled: Boolean = false,
    @SerialName("verified_at") val verifiedAt: String? = null,
    @SerialName("can_auto_checkin") val canAutoCheckin: Boolean = false,
    @SerialName("auto_checkin_block_reason") val autoCheckinBlockReason: String? = null,
    @SerialName("auto_checkin_block_code") val autoCheckinBlockCode: String? = null,
)

@Serializable
data class BookingWithDetailsDto(
    val id: Long,
    @SerialName("booking_number") val bookingNumber: String,
    @SerialName("folio_number") val folioNumber: String? = null,
    @SerialName("guest_id") val guestId: Long,
    @SerialName("guest_name") val guestName: String,
    @SerialName("guest_email") val guestEmail: String? = null,
    @SerialName("guest_type") val guestType: String? = null,
    @SerialName("guest_tourism_type") val guestTourismType: String? = null,
    @SerialName("room_id") val roomId: Long,
    @SerialName("room_number") val roomNumber: String,
    @SerialName("room_type") val roomType: String,
    @SerialName("room_type_code") val roomTypeCode: String? = null,
    @SerialName("check_in_date") val checkInDate: String,
    @SerialName("check_out_date") val checkOutDate: String,
    val adults: Int? = null,
    val children: Int? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("price_per_night") val roomRate: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("discount_amount") val discountAmount: BigDecimal? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_amount") val totalAmount: BigDecimal = BigDecimal.ZERO,
    val status: String,
    @SerialName("payment_status") val paymentStatus: String? = null,
    @SerialName("payment_method") val paymentMethod: String? = null,
    val source: String? = null,
    @SerialName("booking_channel_id") val bookingChannelId: Long? = null,
    @SerialName("booking_channel_name") val bookingChannelName: String? = null,
    @SerialName("booking_channel_type") val bookingChannelType: String? = null,
    @SerialName("booking_channel_settlement_methods") val bookingChannelSettlementMethods: List<String>? = null,
    @SerialName("channel_payout_recorded") val channelPayoutRecorded: Boolean? = null,
    @SerialName("ota_reference") val otaReference: String? = null,
    val remarks: String? = null,
    @SerialName("special_requests") val specialRequests: String? = null,
    @SerialName("is_complimentary") val isComplimentary: Boolean? = null,
    @SerialName("deposit_paid") val depositPaid: Boolean? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("deposit_amount") val depositAmount: BigDecimal? = null,
    @SerialName("deposit_refunded") val depositRefunded: Boolean? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_paid") val totalPaid: BigDecimal? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_refunded") val totalRefunded: BigDecimal? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("balance_due") val balanceDue: BigDecimal? = null,
    @SerialName("company_id") val companyId: Long? = null,
    @SerialName("company_name") val companyName: String? = null,
    @SerialName("payment_note") val paymentNote: String? = null,
    @SerialName("created_at") val createdAt: String? = null,
    @SerialName("is_tourist") val isTourist: Boolean? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("tourism_tax_amount") val tourismTaxAmount: BigDecimal? = null,
    @SerialName("extra_bed_count") val extraBedCount: Int? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("extra_bed_charge") val extraBedCharge: BigDecimal? = null,
    @SerialName("invoice_number") val invoiceNumber: String? = null,
    @SerialName("cleaning_preference") val cleaningPreference: Boolean? = null,
    @SerialName("smoking_preference") val smokingPreference: String? = null,
    @SerialName("room_is_smoking") val roomIsSmoking: Boolean? = null,
    @SerialName("created_by_name") val createdByName: String? = null,
    @SerialName("group_number") val groupNumber: String? = null,
    @SerialName("ekyc_summary") val ekycSummary: GuestEkycStatusSummaryDto? = null,
) {
    fun billableTotal(paymentSummary: PaymentWorkflowSummaryDto? = null): BigDecimal {
        if (paymentSummary != null && paymentSummary.totalAmount > BigDecimal.ZERO) {
            return paymentSummary.totalAmount
        }
        return totalAmount
            .add(tourismTaxAmount ?: BigDecimal.ZERO)
            .add(extraBedCharge ?: BigDecimal.ZERO)
    }

    /**
     * Evaluates backend settlement-lock rules (`settlement_lock.rs`):
     * - Non-room-charge payments (`deposit`, `service`, `damage`) are never channel-locked.
     * - Online/OTA bookings without a configured channel (`MissingChannel`) or empty
     *   settlement method list (`Unconfigured`) block room payments even if payout is recorded.
     * - `allowDeskRemainder` should be `true` ONLY for single-room `/api/payments/record-payment`
     *   (`enforce_room_payment`), and `false` for check-in & group pay (`enforce_payment`).
     */
    fun settlementLockState(
        allowDeskRemainder: Boolean,
        paymentType: String = "booking",
    ): SettlementLockState {
        if (!paymentType.trim().equals("booking", ignoreCase = true)) {
            return SettlementLockState.Open
        }
        val sourceOnline = source?.trim().equals("online", ignoreCase = true)
        val sourceWebsite = source?.trim().equals("website", ignoreCase = true)
        val channelOta = bookingChannelType?.trim().equals("ota", ignoreCase = true)
        val channelWebsite = bookingChannelType?.trim().equals("website", ignoreCase = true)

        if (!sourceOnline && !sourceWebsite && !channelOta && !channelWebsite) {
            return SettlementLockState.Open
        }

        val configured = bookingChannelSettlementMethods
            ?.map { it.trim() }
            ?.filter { it.isNotEmpty() }
            .orEmpty()
        val hasChannel = bookingChannelId != null || !bookingChannelName.isNullOrBlank()

        val restrictedMethods: List<String> = when {
            configured.isNotEmpty() -> configured
            channelWebsite -> listOf("bank_transfer", "paypal")
            hasChannel -> return SettlementLockState.Blocked(
                "Configure settlement payment methods on ${bookingChannelName ?: "this booking channel"} before recording room payment.",
            )
            sourceWebsite -> listOf("bank_transfer", "paypal")
            else -> return SettlementLockState.Blocked(
                "Assign a booking channel before recording room payment for this online reservation.",
            )
        }

        return if (allowDeskRemainder && channelPayoutRecorded == true) {
            SettlementLockState.Open
        } else {
            SettlementLockState.Restricted(restrictedMethods)
        }
    }

    fun effectiveSettlementMethods(allowDeskRemainder: Boolean = true): List<String>? =
        when (val lock = settlementLockState(allowDeskRemainder = allowDeskRemainder)) {
            SettlementLockState.Open -> null
            is SettlementLockState.Restricted -> lock.methods
            is SettlementLockState.Blocked -> emptyList()
        }
}

sealed interface SettlementLockState {
    data object Open : SettlementLockState
    data class Restricted(val methods: List<String>) : SettlementLockState
    data class Blocked(val reason: String) : SettlementLockState
}

@Serializable
data class BookingGroupDto(
    val id: Long,
    @SerialName("group_number") val groupNumber: String,
    val status: String,
    @SerialName("payment_status") val paymentStatus: String,
    @SerialName("payment_method") val paymentMethod: String? = null,
    @SerialName("room_count") val roomCount: Int = 0,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_amount") val totalAmount: BigDecimal = BigDecimal.ZERO,
    val currency: String = "MYR",
)

@Serializable
data class BookingGroupMemberDto(
    @SerialName("booking_id") val bookingId: Long,
    @SerialName("booking_number") val bookingNumber: String,
    @SerialName("room_id") val roomId: Long,
    @SerialName("room_number") val roomNumber: String? = null,
    @SerialName("room_type_name") val roomTypeName: String? = null,
    val status: String,
    @SerialName("payment_status") val paymentStatus: String,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_amount") val totalAmount: BigDecimal = BigDecimal.ZERO,
)

@Serializable
data class BookingGroupDetailDto(
    val group: BookingGroupDto,
    val rooms: List<BookingGroupMemberDto> = emptyList(),
)

@Serializable
data class BookingDto(
    val id: Long,
    @SerialName("booking_number") val bookingNumber: String,
    @SerialName("guest_id") val guestId: Long,
    @SerialName("room_id") val roomId: Long,
    @SerialName("check_in_date") val checkInDate: String,
    @SerialName("check_out_date") val checkOutDate: String,
    val status: String,
    @SerialName("payment_status") val paymentStatus: String? = null,
)

@Serializable
data class BookingTimelineEntryDto(
    val id: String,
    val source: String,
    @SerialName("event_type") val eventType: String,
    val title: String,
    val description: String? = null,
    @SerialName("status_from") val statusFrom: String? = null,
    @SerialName("status_to") val statusTo: String? = null,
    val amount: String? = null,
    @SerialName("actor_username") val actorUsername: String? = null,
    @SerialName("created_at") val createdAt: String,
)

@Serializable
data class CheckInAdvisoryDto(
    @SerialName("needs_attention") val needsAttention: Boolean = false,
    val reason: String? = null,
    val message: String? = null,
    @SerialName("prior_total_bookings") val priorTotalBookings: Long = 0,
    @SerialName("prior_company_bookings") val priorCompanyBookings: Long = 0,
    @SerialName("suggested_company_id") val suggestedCompanyId: Long? = null,
    @SerialName("suggested_company_name") val suggestedCompanyName: String? = null,
    @SerialName("is_blacklisted") val isBlacklisted: Boolean = false,
    @SerialName("blacklist_reason") val blacklistReason: String? = null,
    @SerialName("vip_status") val vipStatus: String? = null,
)

@Serializable
data class CheckInGuestUpdateDto(
    @SerialName("first_name") val firstName: String? = null,
    @SerialName("last_name") val lastName: String? = null,
    val phone: String? = null,
    @SerialName("ic_number") val icNumber: String? = null,
)

@Serializable
data class CheckInPaymentRecordDto(
    @Serializable(with = DecimalNumberSerializer::class)
    val amount: BigDecimal,
    @SerialName("payment_method") val paymentMethod: String,
    @SerialName("payment_type") val paymentType: String? = null,
    val notes: String? = null,
)

@Serializable
data class CheckInRequestDto(
    @SerialName("guest_update") val guestUpdate: CheckInGuestUpdateDto? = null,
    @SerialName("payment_record") val paymentRecord: CheckInPaymentRecordDto? = null,
    @SerialName("dnr_override_reason") val dnrOverrideReason: String? = null,
)

@Serializable
data class BookingStatusUpdateDto(
    val status: String,
)

@Serializable
data class BookingCancellationRequestDto(
    @SerialName("booking_id") val bookingId: Long,
    val reason: String? = null,
)

@Serializable
data class ReleaseBookingRequestDto(
    val reason: String,
)

@Serializable
data class GroupPayRequestDto(
    @SerialName("payment_method") val paymentMethod: String,
    @SerialName("transaction_reference") val transactionReference: String? = null,
    val notes: String? = null,
)

@Serializable
data class CreateGroupBookingRequestDto(
    val bookings: List<CreateBookingRequestDto>,
)

@Serializable
data class GroupBookingResponseDto(
    val group: BookingGroupDto,
    val bookings: List<BookingDto> = emptyList(),
)

@Serializable
data class GroupActionRequestDto(
    val reason: String? = null,
)

@Serializable
data class SkippedRoomDto(
    @SerialName("booking_id") val bookingId: Long,
    val status: String,
)

@Serializable
data class GroupActionResultDto(
    @SerialName("booking_group_id") val bookingGroupId: Long,
    val action: String,
    val processed: List<Long> = emptyList(),
    val skipped: List<SkippedRoomDto> = emptyList(),
)

@Serializable
data class ServiceCatalogItemDto(
    val id: Long,
    val code: String? = null,
    val name: String,
    val category: String,
    @SerialName("department_code") val departmentCode: String = "",
    val description: String? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("unit_price") val unitPrice: BigDecimal = BigDecimal.ZERO,
    @SerialName("unit_type") val unitType: String? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("tax_rate") val taxRate: BigDecimal = BigDecimal.ZERO,
    @SerialName("is_taxable") val isTaxable: Boolean = false,
    @SerialName("is_active") val isActive: Boolean = true,
    @SerialName("is_guest_selectable") val isGuestSelectable: Boolean = false,
    @SerialName("sort_order") val sortOrder: Int = 0,
    @SerialName("image_url") val imageUrl: String? = null,
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("updated_at") val updatedAt: String = "",
)

@Serializable
data class BookingServiceItemDto(
    val id: String,
    @SerialName("booking_id") val bookingId: Long,
    @SerialName("service_id") val serviceId: Long,
    @SerialName("service_code") val serviceCode: String? = null,
    @SerialName("service_name") val serviceName: String,
    @SerialName("service_category") val serviceCategory: String = "",
    @SerialName("department_code") val departmentCode: String = "",
    val quantity: Int = 1,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("unit_price") val unitPrice: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("tax_amount") val taxAmount: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_price") val totalPrice: BigDecimal = BigDecimal.ZERO,
    @SerialName("folio_window") val folioWindow: String = "guest",
    @SerialName("service_date") val serviceDate: String = "",
    val status: String = "pending",
    val notes: String? = null,
    @SerialName("delivered_by") val deliveredBy: Long? = null,
    @SerialName("created_by") val createdBy: Long? = null,
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("voided_at") val voidedAt: String? = null,
    @SerialName("voided_by") val voidedBy: Long? = null,
    @SerialName("void_reason") val voidReason: String? = null,
)

@Serializable
data class BookingServicesTotalsDto(
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("guest_subtotal") val guestSubtotal: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("guest_tax") val guestTax: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("company_subtotal") val companySubtotal: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("company_tax") val companyTax: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("grand_total") val grandTotal: BigDecimal = BigDecimal.ZERO,
)

@Serializable
data class BookingServicesResponseDto(
    @SerialName("booking_id") val bookingId: Long,
    val items: List<BookingServiceItemDto> = emptyList(),
    val totals: BookingServicesTotalsDto = BookingServicesTotalsDto(),
)

@Serializable
data class AddBookingServiceRequestDto(
    @SerialName("service_id") val serviceId: Long,
    val quantity: Int? = 1,
    @SerialName("folio_window") val folioWindow: String? = "guest",
    val notes: String? = null,
)

@Serializable
data class VoidBookingServiceRequestDto(
    @SerialName("void_reason") val voidReason: String,
)
