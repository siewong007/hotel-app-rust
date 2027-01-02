package com.hotelapp.staff.data.repository

import com.hotelapp.staff.core.network.safeApiCall
import com.hotelapp.staff.data.api.ShiftsApi
import com.hotelapp.staff.data.dto.CreateHandoverRequestDto
import com.hotelapp.staff.data.dto.ShiftHandoverDto
import com.hotelapp.staff.data.dto.ShiftHandoverListResponseDto

interface ShiftsRepository {
    suspend fun listHandovers(
        shiftName: String? = null,
        status: String? = null,
        pinnedOnly: Boolean? = null,
        page: Long = 1,
        pageSize: Long = 25,
    ): Result<ShiftHandoverListResponseDto>

    suspend fun createHandover(request: CreateHandoverRequestDto): Result<ShiftHandoverDto>
    suspend fun acknowledgeHandover(id: Long): Result<ShiftHandoverDto>
    suspend fun resolveHandover(id: Long): Result<ShiftHandoverDto>
}

class DefaultShiftsRepository(
    private val api: ShiftsApi,
) : ShiftsRepository {
    override suspend fun listHandovers(
        shiftName: String?,
        status: String?,
        pinnedOnly: Boolean?,
        page: Long,
        pageSize: Long,
    ): Result<ShiftHandoverListResponseDto> = safeApiCall {
        api.listHandovers(
            shiftName = shiftName?.takeIf { it.isNotBlank() && it != "all" },
            status = status?.takeIf { it.isNotBlank() && it != "all" },
            pinnedOnly = pinnedOnly,
            page = page,
            pageSize = pageSize,
        )
    }

    override suspend fun createHandover(request: CreateHandoverRequestDto): Result<ShiftHandoverDto> = safeApiCall {
        api.createHandover(request)
    }

    override suspend fun acknowledgeHandover(id: Long): Result<ShiftHandoverDto> = safeApiCall {
        api.acknowledgeHandover(id)
    }

    override suspend fun resolveHandover(id: Long): Result<ShiftHandoverDto> = safeApiCall {
        api.resolveHandover(id)
    }
}
