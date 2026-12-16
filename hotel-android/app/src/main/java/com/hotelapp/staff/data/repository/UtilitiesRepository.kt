package com.hotelapp.staff.data.repository

import com.hotelapp.staff.core.network.safeApiCall
import com.hotelapp.staff.data.api.UtilitiesApi
import com.hotelapp.staff.data.dto.AcknowledgeUtilityReadingRequestDto
import com.hotelapp.staff.data.dto.RecordUtilityReadingRequestDto
import com.hotelapp.staff.data.dto.UtilityAnalyticsResponseDto
import com.hotelapp.staff.data.dto.UtilityBillDto
import com.hotelapp.staff.data.dto.UtilityMeterDto
import com.hotelapp.staff.data.dto.UtilityMeterReadingDto

interface UtilitiesRepository {
    suspend fun listMeters(
        utilityType: String? = null,
        scope: String? = null,
        isActive: Boolean? = true,
        search: String? = null,
    ): Result<List<UtilityMeterDto>>

    suspend fun listReadings(
        meterId: Long? = null,
        utilityType: String? = null,
        anomaliesOnly: Boolean? = null,
        unacknowledgedOnly: Boolean? = null,
        limit: Int? = null,
    ): Result<List<UtilityMeterReadingDto>>

    suspend fun recordReading(
        meterId: Long,
        request: RecordUtilityReadingRequestDto,
        idempotencyKey: String? = null,
    ): Result<UtilityMeterReadingDto>

    suspend fun acknowledgeReading(
        readingId: Long,
        notes: String? = null,
    ): Result<UtilityMeterReadingDto>

    suspend fun listBills(
        status: String? = null,
        utilityType: String? = null,
    ): Result<List<UtilityBillDto>>

    suspend fun analytics(months: Int = 3): Result<UtilityAnalyticsResponseDto>
}

class DefaultUtilitiesRepository(
    private val api: UtilitiesApi,
) : UtilitiesRepository {
    override suspend fun listMeters(
        utilityType: String?,
        scope: String?,
        isActive: Boolean?,
        search: String?,
    ): Result<List<UtilityMeterDto>> = safeApiCall {
        api.listMeters(
            utilityType = utilityType,
            scope = scope,
            isActive = isActive,
            search = search,
        )
    }

    override suspend fun listReadings(
        meterId: Long?,
        utilityType: String?,
        anomaliesOnly: Boolean?,
        unacknowledgedOnly: Boolean?,
        limit: Int?,
    ): Result<List<UtilityMeterReadingDto>> = safeApiCall {
        api.listReadings(
            meterId = meterId,
            utilityType = utilityType,
            anomaliesOnly = anomaliesOnly,
            unacknowledgedOnly = unacknowledgedOnly,
            limit = limit,
        )
    }

    override suspend fun recordReading(
        meterId: Long,
        request: RecordUtilityReadingRequestDto,
        idempotencyKey: String?,
    ): Result<UtilityMeterReadingDto> = safeApiCall {
        api.recordReading(meterId = meterId, body = request, idempotencyKey = idempotencyKey)
    }

    override suspend fun acknowledgeReading(
        readingId: Long,
        notes: String?,
    ): Result<UtilityMeterReadingDto> = safeApiCall {
        api.acknowledgeReading(
            readingId = readingId,
            body = AcknowledgeUtilityReadingRequestDto(notes = notes?.trim()?.takeIf { it.isNotEmpty() }),
        )
    }

    override suspend fun listBills(
        status: String?,
        utilityType: String?,
    ): Result<List<UtilityBillDto>> = safeApiCall {
        api.listBills(status = status, utilityType = utilityType)
    }

    override suspend fun analytics(months: Int): Result<UtilityAnalyticsResponseDto> = safeApiCall {
        api.analytics(months = months)
    }
}
