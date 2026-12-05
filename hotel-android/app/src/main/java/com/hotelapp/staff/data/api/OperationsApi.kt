package com.hotelapp.staff.data.api

import com.hotelapp.staff.data.dto.AuditDetailsResponseDto
import com.hotelapp.staff.data.dto.GuestRelationsOverviewDto
import com.hotelapp.staff.data.dto.NightAuditListResponseDto
import com.hotelapp.staff.data.dto.NightAuditPreviewDto
import com.hotelapp.staff.data.dto.NightAuditResponseDto
import com.hotelapp.staff.data.dto.RunNightAuditRequestDto
import retrofit2.http.Body
import retrofit2.http.GET
import retrofit2.http.POST
import retrofit2.http.Path
import retrofit2.http.Query

interface OperationsApi {
    @GET("/api/night-audit/preview")
    suspend fun nightAuditPreview(@Query("date") date: String): NightAuditPreviewDto

    @GET("/api/night-audit")
    suspend fun listNightAudits(
        @Query("page") page: Int = 1,
        @Query("page_size") pageSize: Int = 20,
    ): NightAuditListResponseDto

    @GET("/api/night-audit/{id}/details")
    suspend fun nightAuditDetails(@Path("id") id: Long): AuditDetailsResponseDto

    @POST("/api/night-audit/run")
    suspend fun runNightAudit(@Body body: RunNightAuditRequestDto): NightAuditResponseDto

    @GET("/api/guest-relations/overview")
    suspend fun guestRelationsOverview(): GuestRelationsOverviewDto
}
