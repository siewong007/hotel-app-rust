package com.hotelapp.staff.data.api

import com.hotelapp.staff.data.dto.AcknowledgeUtilityReadingRequestDto
import com.hotelapp.staff.data.dto.RecordUtilityReadingRequestDto
import com.hotelapp.staff.data.dto.UtilityAnalyticsResponseDto
import com.hotelapp.staff.data.dto.UtilityBillDto
import com.hotelapp.staff.data.dto.UtilityMeterDto
import com.hotelapp.staff.data.dto.UtilityMeterReadingDto
import retrofit2.http.Body
import retrofit2.http.GET
import retrofit2.http.Header
import retrofit2.http.POST
import retrofit2.http.Path
import retrofit2.http.Query

interface UtilitiesApi {
    @GET("/api/utilities/meters")
    suspend fun listMeters(
        @Query("utility_type") utilityType: String? = null,
        @Query("scope") scope: String? = null,
        @Query("room_id") roomId: Long? = null,
        @Query("is_active") isActive: Boolean? = null,
        @Query("search") search: String? = null,
    ): List<UtilityMeterDto>

    @GET("/api/utilities/readings")
    suspend fun listReadings(
        @Query("meter_id") meterId: Long? = null,
        @Query("utility_type") utilityType: String? = null,
        @Query("anomalies_only") anomaliesOnly: Boolean? = null,
        @Query("unacknowledged_only") unacknowledgedOnly: Boolean? = null,
        @Query("from") from: String? = null,
        @Query("to") to: String? = null,
        @Query("limit") limit: Int? = null,
    ): List<UtilityMeterReadingDto>

    @POST("/api/utilities/meters/{id}/readings")
    suspend fun recordReading(
        @Path("id") meterId: Long,
        @Body body: RecordUtilityReadingRequestDto,
        @Header("Idempotency-Key") idempotencyKey: String? = null,
    ): UtilityMeterReadingDto

    @POST("/api/utilities/readings/{id}/acknowledge")
    suspend fun acknowledgeReading(
        @Path("id") readingId: Long,
        @Body body: AcknowledgeUtilityReadingRequestDto = AcknowledgeUtilityReadingRequestDto(),
    ): UtilityMeterReadingDto

    @GET("/api/utilities/bills")
    suspend fun listBills(
        @Query("utility_type") utilityType: String? = null,
        @Query("status") status: String? = null,
        @Query("from") from: String? = null,
        @Query("to") to: String? = null,
        @Query("search") search: String? = null,
    ): List<UtilityBillDto>

    @GET("/api/utilities/analytics")
    suspend fun analytics(
        @Query("months") months: Int? = null,
    ): UtilityAnalyticsResponseDto
}
