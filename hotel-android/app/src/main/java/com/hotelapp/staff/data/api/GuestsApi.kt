package com.hotelapp.staff.data.api

import com.hotelapp.staff.data.dto.GuestDto
import com.hotelapp.staff.data.dto.GuestPaginatedResponseDto
import com.hotelapp.staff.data.dto.GuestProfileDto
import com.hotelapp.staff.data.dto.UpdateGuestTrustRequestDto
import retrofit2.http.Body
import retrofit2.http.GET
import retrofit2.http.PATCH
import retrofit2.http.Path
import retrofit2.http.Query

interface GuestsApi {
    @GET("/api/guests")
    suspend fun list(
        @Query("search") search: String? = null,
        @Query("page") page: Long = 1,
        @Query("page_size") pageSize: Long = 25,
    ): GuestPaginatedResponseDto

    @GET("/api/guests/{id}/profile")
    suspend fun profile(@Path("id") id: Long): GuestProfileDto

    @PATCH("/api/guests/{id}")
    suspend fun updateGuest(
        @Path("id") id: Long,
        @Body body: UpdateGuestTrustRequestDto,
    ): GuestDto
}
