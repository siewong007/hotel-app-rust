package com.hotelapp.staff.data.api

import com.hotelapp.staff.data.dto.ClaimLostAndFoundRequestDto
import com.hotelapp.staff.data.dto.CreateLostAndFoundRequestDto
import com.hotelapp.staff.data.dto.DisposeLostAndFoundRequestDto
import com.hotelapp.staff.data.dto.LostAndFoundItemDto
import com.hotelapp.staff.data.dto.LostAndFoundListResponseDto
import com.hotelapp.staff.data.dto.LostAndFoundSummaryDto
import com.hotelapp.staff.data.dto.ShipLostAndFoundRequestDto
import retrofit2.http.Body
import retrofit2.http.GET
import retrofit2.http.POST
import retrofit2.http.Path
import retrofit2.http.Query

interface LostAndFoundApi {
    @GET("/api/lost-and-found")
    suspend fun list(
        @Query("status") status: String? = null,
        @Query("category") category: String? = null,
        @Query("search") search: String? = null,
        @Query("page") page: Long = 1,
        @Query("page_size") pageSize: Long = 25,
    ): LostAndFoundListResponseDto

    @GET("/api/lost-and-found/summary")
    suspend fun summary(): LostAndFoundSummaryDto

    @POST("/api/lost-and-found")
    suspend fun create(@Body body: CreateLostAndFoundRequestDto): LostAndFoundItemDto

    @POST("/api/lost-and-found/{id}/claim")
    suspend fun claim(
        @Path("id") id: Long,
        @Body body: ClaimLostAndFoundRequestDto,
    ): LostAndFoundItemDto

    @POST("/api/lost-and-found/{id}/ship")
    suspend fun ship(
        @Path("id") id: Long,
        @Body body: ShipLostAndFoundRequestDto,
    ): LostAndFoundItemDto

    @POST("/api/lost-and-found/{id}/dispose")
    suspend fun dispose(
        @Path("id") id: Long,
        @Body body: DisposeLostAndFoundRequestDto,
    ): LostAndFoundItemDto
}
