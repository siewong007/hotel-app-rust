package com.hotelapp.staff.data.api

import com.hotelapp.staff.data.dto.CreateHandoverRequestDto
import com.hotelapp.staff.data.dto.ShiftHandoverDto
import com.hotelapp.staff.data.dto.ShiftHandoverListResponseDto
import retrofit2.http.Body
import retrofit2.http.GET
import retrofit2.http.POST
import retrofit2.http.Path
import retrofit2.http.Query

interface ShiftsApi {
    @GET("/api/shifts/handovers")
    suspend fun listHandovers(
        @Query("shift_date") shiftDate: String? = null,
        @Query("shift_name") shiftName: String? = null,
        @Query("status") status: String? = null,
        @Query("category") category: String? = null,
        @Query("pinned_only") pinnedOnly: Boolean? = null,
        @Query("page") page: Long = 1,
        @Query("page_size") pageSize: Long = 25,
    ): ShiftHandoverListResponseDto

    @POST("/api/shifts/handovers")
    suspend fun createHandover(@Body body: CreateHandoverRequestDto): ShiftHandoverDto

    @POST("/api/shifts/handovers/{id}/acknowledge")
    suspend fun acknowledgeHandover(@Path("id") id: Long): ShiftHandoverDto

    @POST("/api/shifts/handovers/{id}/resolve")
    suspend fun resolveHandover(@Path("id") id: Long): ShiftHandoverDto
}
