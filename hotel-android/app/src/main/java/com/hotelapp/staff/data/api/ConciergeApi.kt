package com.hotelapp.staff.data.api

import com.hotelapp.staff.data.dto.ConciergeSummaryDto
import com.hotelapp.staff.data.dto.GuestServiceRequestDto
import com.hotelapp.staff.data.dto.ServiceRequestListResponseDto
import com.hotelapp.staff.data.dto.UpdateServiceRequestInputDto
import com.hotelapp.staff.data.dto.UpdateWakeupCallInputDto
import com.hotelapp.staff.data.dto.WakeupCallDto
import com.hotelapp.staff.data.dto.WakeupCallListResponseDto
import retrofit2.http.Body
import retrofit2.http.GET
import retrofit2.http.PATCH
import retrofit2.http.Path
import retrofit2.http.Query

interface ConciergeApi {
    @GET("/api/concierge/requests")
    suspend fun listRequests(
        @Query("status") status: String? = null,
        @Query("priority") priority: String? = null,
        @Query("overdue_only") overdueOnly: Boolean? = null,
        @Query("page") page: Long = 1,
        @Query("page_size") pageSize: Long = 25,
    ): ServiceRequestListResponseDto

    @PATCH("/api/concierge/requests/{id}")
    suspend fun updateRequest(
        @Path("id") id: Long,
        @Body body: UpdateServiceRequestInputDto,
    ): GuestServiceRequestDto

    @GET("/api/concierge/summary")
    suspend fun summary(): ConciergeSummaryDto

    @GET("/api/concierge/wakeup-calls")
    suspend fun listWakeupCalls(
        @Query("status") status: String? = null,
        @Query("date") date: String? = null,
        @Query("page") page: Long = 1,
        @Query("page_size") pageSize: Long = 25,
    ): WakeupCallListResponseDto

    @PATCH("/api/concierge/wakeup-calls/{id}")
    suspend fun updateWakeupCall(
        @Path("id") id: Long,
        @Body body: UpdateWakeupCallInputDto,
    ): WakeupCallDto
}
