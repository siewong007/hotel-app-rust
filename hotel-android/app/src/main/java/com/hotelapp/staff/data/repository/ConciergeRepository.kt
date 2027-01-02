package com.hotelapp.staff.data.repository

import com.hotelapp.staff.core.network.safeApiCall
import com.hotelapp.staff.data.api.ConciergeApi
import com.hotelapp.staff.data.dto.ConciergeSummaryDto
import com.hotelapp.staff.data.dto.GuestServiceRequestDto
import com.hotelapp.staff.data.dto.ServiceRequestListResponseDto
import com.hotelapp.staff.data.dto.UpdateServiceRequestInputDto
import com.hotelapp.staff.data.dto.UpdateWakeupCallInputDto
import com.hotelapp.staff.data.dto.WakeupCallDto
import com.hotelapp.staff.data.dto.WakeupCallListResponseDto

interface ConciergeRepository {
    suspend fun listRequests(
        status: String? = null,
        overdueOnly: Boolean? = null,
        page: Long = 1,
        pageSize: Long = 25,
    ): Result<ServiceRequestListResponseDto>

    suspend fun updateRequest(id: Long, request: UpdateServiceRequestInputDto): Result<GuestServiceRequestDto>
    suspend fun summary(): Result<ConciergeSummaryDto>
    suspend fun listWakeupCalls(
        status: String? = null,
        page: Long = 1,
        pageSize: Long = 25,
    ): Result<WakeupCallListResponseDto>

    suspend fun updateWakeupCall(id: Long, request: UpdateWakeupCallInputDto): Result<WakeupCallDto>
}

class DefaultConciergeRepository(
    private val api: ConciergeApi,
) : ConciergeRepository {
    override suspend fun listRequests(
        status: String?,
        overdueOnly: Boolean?,
        page: Long,
        pageSize: Long,
    ): Result<ServiceRequestListResponseDto> = safeApiCall {
        api.listRequests(
            status = status?.takeIf { it.isNotBlank() && it != "all" && it != "overdue" },
            overdueOnly = overdueOnly,
            page = page,
            pageSize = pageSize,
        )
    }

    override suspend fun updateRequest(id: Long, request: UpdateServiceRequestInputDto): Result<GuestServiceRequestDto> =
        safeApiCall { api.updateRequest(id, request) }

    override suspend fun summary(): Result<ConciergeSummaryDto> = safeApiCall { api.summary() }

    override suspend fun listWakeupCalls(
        status: String?,
        page: Long,
        pageSize: Long,
    ): Result<WakeupCallListResponseDto> = safeApiCall {
        api.listWakeupCalls(
            status = status?.takeIf { it.isNotBlank() && it != "all" },
            page = page,
            pageSize = pageSize,
        )
    }

    override suspend fun updateWakeupCall(id: Long, request: UpdateWakeupCallInputDto): Result<WakeupCallDto> =
        safeApiCall { api.updateWakeupCall(id, request) }
}
