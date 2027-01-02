package com.hotelapp.staff.data.api

import com.hotelapp.staff.data.dto.EventTaskDto
import com.hotelapp.staff.data.dto.EventsSummaryDto
import com.hotelapp.staff.data.dto.HotelEventDto
import com.hotelapp.staff.data.dto.UpdateEventTaskRequestDto
import retrofit2.http.Body
import retrofit2.http.GET
import retrofit2.http.PATCH
import retrofit2.http.Path
import retrofit2.http.Query

interface EventsApi {
    @GET("/api/events")
    suspend fun listEvents(
        @Query("status") status: String? = null,
        @Query("event_type") eventType: String? = null,
        @Query("venue_id") venueId: Long? = null,
        @Query("from") from: String? = null,
        @Query("to") to: String? = null,
        @Query("search") search: String? = null,
    ): List<HotelEventDto>

    @GET("/api/events/summary")
    suspend fun summary(): EventsSummaryDto

    @GET("/api/events/{id}")
    suspend fun getEvent(@Path("id") id: Long): HotelEventDto

    @GET("/api/events/{id}/tasks")
    suspend fun listTasks(@Path("id") eventId: Long): List<EventTaskDto>

    @PATCH("/api/events/{id}/tasks/{taskId}")
    suspend fun updateTask(
        @Path("id") eventId: Long,
        @Path("taskId") taskId: Long,
        @Body body: UpdateEventTaskRequestDto,
    ): EventTaskDto
}
