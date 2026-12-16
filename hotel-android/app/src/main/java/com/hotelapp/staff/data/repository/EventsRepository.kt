package com.hotelapp.staff.data.repository

import com.hotelapp.staff.core.network.safeApiCall
import com.hotelapp.staff.data.api.EventsApi
import com.hotelapp.staff.data.dto.EventTaskDto
import com.hotelapp.staff.data.dto.EventsSummaryDto
import com.hotelapp.staff.data.dto.HotelEventDto
import com.hotelapp.staff.data.dto.UpdateEventTaskRequestDto

interface EventsRepository {
    suspend fun listEvents(
        status: String? = null,
        search: String? = null,
    ): Result<List<HotelEventDto>>

    suspend fun summary(): Result<EventsSummaryDto>

    suspend fun getEvent(id: Long): Result<HotelEventDto>

    suspend fun listTasks(eventId: Long): Result<List<EventTaskDto>>

    suspend fun updateTask(
        eventId: Long,
        taskId: Long,
        request: UpdateEventTaskRequestDto,
    ): Result<EventTaskDto>
}

class DefaultEventsRepository(
    private val api: EventsApi,
) : EventsRepository {
    override suspend fun listEvents(
        status: String?,
        search: String?,
    ): Result<List<HotelEventDto>> = safeApiCall {
        api.listEvents(status = status, search = search)
    }

    override suspend fun summary(): Result<EventsSummaryDto> = safeApiCall {
        api.summary()
    }

    override suspend fun getEvent(id: Long): Result<HotelEventDto> = safeApiCall {
        api.getEvent(id)
    }

    override suspend fun listTasks(eventId: Long): Result<List<EventTaskDto>> = safeApiCall {
        api.listTasks(eventId)
    }

    override suspend fun updateTask(
        eventId: Long,
        taskId: Long,
        request: UpdateEventTaskRequestDto,
    ): Result<EventTaskDto> = safeApiCall {
        api.updateTask(eventId = eventId, taskId = taskId, body = request)
    }
}
