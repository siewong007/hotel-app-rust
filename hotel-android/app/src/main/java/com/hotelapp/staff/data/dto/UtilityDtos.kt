package com.hotelapp.staff.data.dto

import com.hotelapp.staff.core.network.FlexibleDecimalSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import java.math.BigDecimal

@Serializable
data class UtilityMeterDto(
    val id: Long,
    @SerialName("meter_number") val meterNumber: String,
    val name: String,
    @SerialName("utility_type") val utilityType: String,
    val unit: String,
    val scope: String,
    @SerialName("room_id") val roomId: Long? = null,
    @SerialName("room_number") val roomNumber: String? = null,
    val floor: Int? = null,
    val location: String? = null,
    @SerialName("provider_name") val providerName: String? = null,
    @SerialName("provider_account") val providerAccount: String? = null,
    @SerialName("tariff_id") val tariffId: Long? = null,
    @SerialName("tariff_name") val tariffName: String? = null,
    @SerialName("tariff_code") val tariffCode: String? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("max_daily_usage") val maxDailyUsage: BigDecimal? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("vacant_threshold") val vacantThreshold: BigDecimal? = null,
    @SerialName("is_active") val isActive: Boolean = true,
    val notes: String? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("latest_reading_value") val latestReadingValue: BigDecimal? = null,
    @SerialName("latest_reading_at") val latestReadingAt: String? = null,
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("updated_at") val updatedAt: String = "",
)

@Serializable
data class UtilityMeterReadingDto(
    val id: Long,
    @SerialName("meter_id") val meterId: Long,
    @SerialName("meter_number") val meterNumber: String,
    @SerialName("meter_name") val meterName: String,
    @SerialName("utility_type") val utilityType: String,
    val unit: String,
    val scope: String,
    @SerialName("room_id") val roomId: Long? = null,
    @SerialName("room_number") val roomNumber: String? = null,
    @SerialName("reading_at") val readingAt: String,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("reading_value") val readingValue: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("previous_reading") val previousReading: BigDecimal? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    val consumption: BigDecimal? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("estimated_cost") val estimatedCost: BigDecimal? = null,
    @SerialName("is_anomaly") val isAnomaly: Boolean = false,
    @SerialName("anomaly_reason") val anomalyReason: String? = null,
    @SerialName("anomaly_acknowledged_by") val anomalyAcknowledgedBy: Long? = null,
    @SerialName("anomaly_acknowledged_at") val anomalyAcknowledgedAt: String? = null,
    @SerialName("photo_url") val photoUrl: String? = null,
    val notes: String? = null,
    @SerialName("recorded_by") val recordedBy: Long? = null,
    @SerialName("idempotency_key") val idempotencyKey: String? = null,
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("updated_at") val updatedAt: String = "",
)

@Serializable
data class RecordUtilityReadingRequestDto(
    @SerialName("reading_at") val readingAt: String? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("reading_value") val readingValue: BigDecimal,
    @SerialName("photo_url") val photoUrl: String? = null,
    val notes: String? = null,
    @SerialName("idempotency_key") val idempotencyKey: String? = null,
)

@Serializable
data class AcknowledgeUtilityReadingRequestDto(
    val notes: String? = null,
)

@Serializable
data class UtilityBillDto(
    val id: Long,
    @SerialName("bill_code") val billCode: String,
    @SerialName("utility_type") val utilityType: String,
    @SerialName("provider_name") val providerName: String,
    @SerialName("invoice_number") val invoiceNumber: String? = null,
    @SerialName("period_start") val periodStart: String,
    @SerialName("period_end") val periodEnd: String,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("billed_consumption") val billedConsumption: BigDecimal? = null,
    val unit: String? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("subtotal_amount") val subtotalAmount: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("tax_amount") val taxAmount: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_amount") val totalAmount: BigDecimal = BigDecimal.ZERO,
    val currency: String = "MYR",
    @SerialName("due_date") val dueDate: String,
    val status: String,
    @SerialName("paid_at") val paidAt: String? = null,
    @SerialName("payment_reference") val paymentReference: String? = null,
    val notes: String? = null,
    @SerialName("meter_ids") val meterIds: List<Long> = emptyList(),
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("updated_at") val updatedAt: String = "",
)

@Serializable
data class UtilityTypeTotalsDto(
    @SerialName("utility_type") val utilityType: String,
    val unit: String? = null,
    @Serializable(with = FlexibleDecimalSerializer::class)
    val consumption: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("billed_cost") val billedCost: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("estimated_cost") val estimatedCost: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_cost") val totalCost: BigDecimal = BigDecimal.ZERO,
)

@Serializable
data class UtilityAnalyticsResponseDto(
    val months: Int = 3,
    @SerialName("active_meters") val activeMeters: Long = 0,
    @SerialName("unacknowledged_anomalies") val unacknowledgedAnomalies: Long = 0,
    @SerialName("overdue_bills_count") val overdueBillsCount: Long = 0,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("overdue_bills_total") val overdueBillsTotal: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_cost") val totalCost: BigDecimal = BigDecimal.ZERO,
    @SerialName("total_occupied_nights") val totalOccupiedNights: Long = 0,
    @Serializable(with = FlexibleDecimalSerializer::class)
    val cpor: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_kwh") val totalKwh: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("total_m3") val totalM3: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("kwh_per_occupied_night") val kwhPerOccupiedNight: BigDecimal = BigDecimal.ZERO,
    @Serializable(with = FlexibleDecimalSerializer::class)
    @SerialName("m3_per_occupied_night") val m3PerOccupiedNight: BigDecimal = BigDecimal.ZERO,
    @SerialName("by_utility_type") val byUtilityType: List<UtilityTypeTotalsDto> = emptyList(),
)

@Serializable
data class UtilitiesCacheSnapshotDto(
    val meters: List<UtilityMeterDto> = emptyList(),
    val anomalies: List<UtilityMeterReadingDto> = emptyList(),
    val overdueBills: List<UtilityBillDto> = emptyList(),
    val analytics: UtilityAnalyticsResponseDto? = null,
)
