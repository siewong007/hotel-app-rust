package com.hotelapp.staff.data.api

import com.hotelapp.staff.data.dto.CreateRoomBlockInputDto
import com.hotelapp.staff.data.dto.HotelOccupancySummaryDto
import com.hotelapp.staff.data.dto.RoomBlockWithDetailsDto
import com.hotelapp.staff.data.dto.RoomDetailedStatusDto
import com.hotelapp.staff.data.dto.RoomDto
import com.hotelapp.staff.data.dto.RoomEventDto
import com.hotelapp.staff.data.dto.RoomEventInputDto
import com.hotelapp.staff.data.dto.RoomHistoryEntryDto
import com.hotelapp.staff.data.dto.RoomStatusUpdateInputDto
import com.hotelapp.staff.data.dto.RoomWithOccupancyDto
import kotlinx.serialization.json.JsonElement
import retrofit2.http.Body
import retrofit2.http.GET
import retrofit2.http.POST
import retrofit2.http.PUT
import retrofit2.http.Path
import retrofit2.http.Query

interface RoomsApi {
    @GET("/api/rooms/with-occupancy")
    suspend fun withOccupancy(): List<RoomWithOccupancyDto>

    @GET("/api/rooms/occupancy/summary")
    suspend fun occupancySummary(): HotelOccupancySummaryDto

    @GET("/api/rooms/{id}/detailed")
    suspend fun detailed(@Path("id") id: Long): RoomDetailedStatusDto

    @PUT("/api/rooms/{id}/status")
    suspend fun updateStatus(
        @Path("id") id: Long,
        @Body input: RoomStatusUpdateInputDto,
    ): RoomDto

    @POST("/api/rooms/{id}/end-cleaning")
    suspend fun endCleaning(@Path("id") id: Long): JsonElement

    @POST("/api/rooms/{id}/end-maintenance")
    suspend fun endMaintenance(@Path("id") id: Long): RoomDto

    @GET("/api/rooms/blocks")
    suspend fun listBlocks(
        @Query("room_id") roomId: Long? = null,
        @Query("status") status: String? = null,
        @Query("block_type") blockType: String? = null,
        @Query("from_date") fromDate: String? = null,
        @Query("to_date") toDate: String? = null,
    ): List<RoomBlockWithDetailsDto>

    @POST("/api/rooms/blocks")
    suspend fun createBlock(@Body input: CreateRoomBlockInputDto): RoomBlockWithDetailsDto

    @POST("/api/rooms/blocks/{id}/release")
    suspend fun releaseBlock(@Path("id") id: Long): RoomBlockWithDetailsDto

    @GET("/api/rooms/{id}/history")
    suspend fun history(@Path("id") id: Long): List<RoomHistoryEntryDto>

    @POST("/api/rooms/{id}/events")
    suspend fun createEvent(
        @Path("id") id: Long,
        @Body input: RoomEventInputDto,
    ): RoomEventDto
}
