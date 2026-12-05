package com.hotelapp.staff.data.repository

import com.hotelapp.staff.core.network.safeApiCall
import com.hotelapp.staff.data.api.SupportApi
import com.hotelapp.staff.data.dto.SupportActionRequestDto
import com.hotelapp.staff.data.dto.SupportAgentDto
import com.hotelapp.staff.data.dto.SupportConversationDetailDto
import com.hotelapp.staff.data.dto.SupportConversationListResponseDto
import com.hotelapp.staff.data.dto.SupportMessageRequestDto

interface SupportRepository {
    suspend fun list(
        queue: String? = null,
        status: String? = null,
        priority: String? = null,
        search: String? = null,
        page: Long = 1,
        pageSize: Long = 25,
    ): Result<SupportConversationListResponseDto>

    suspend fun detail(id: Long): Result<SupportConversationDetailDto>

    suspend fun agents(): Result<List<SupportAgentDto>> = Result.success(emptyList())

    suspend fun sendMessage(
        id: Long,
        request: SupportMessageRequestDto,
    ): Result<SupportConversationDetailDto>

    suspend fun applyAction(
        id: Long,
        request: SupportActionRequestDto,
    ): Result<SupportConversationDetailDto>
}

class DefaultSupportRepository(
    private val api: SupportApi,
) : SupportRepository {
    override suspend fun list(
        queue: String?,
        status: String?,
        priority: String?,
        search: String?,
        page: Long,
        pageSize: Long,
    ): Result<SupportConversationListResponseDto> = safeApiCall {
        api.list(
            queue = queue?.takeIf { it.isNotBlank() && it != "all" },
            status = status?.takeIf { it.isNotBlank() && it != "all" },
            priority = priority?.takeIf { it.isNotBlank() && it != "all" },
            search = search?.trim()?.takeIf { it.isNotBlank() },
            page = page,
            pageSize = pageSize,
        )
    }

    override suspend fun detail(id: Long): Result<SupportConversationDetailDto> = safeApiCall {
        api.detail(id)
    }

    override suspend fun agents(): Result<List<SupportAgentDto>> = safeApiCall {
        api.agents()
    }

    override suspend fun sendMessage(
        id: Long,
        request: SupportMessageRequestDto,
    ): Result<SupportConversationDetailDto> = safeApiCall {
        api.sendMessage(id, request)
    }

    override suspend fun applyAction(
        id: Long,
        request: SupportActionRequestDto,
    ): Result<SupportConversationDetailDto> = safeApiCall {
        api.applyAction(id, request)
    }
}
