package com.hotelapp.staff.data.repository

import com.hotelapp.staff.core.network.safeApiCall
import com.hotelapp.staff.data.api.LostAndFoundApi
import com.hotelapp.staff.data.dto.ClaimLostAndFoundRequestDto
import com.hotelapp.staff.data.dto.CreateLostAndFoundRequestDto
import com.hotelapp.staff.data.dto.DisposeLostAndFoundRequestDto
import com.hotelapp.staff.data.dto.LostAndFoundItemDto
import com.hotelapp.staff.data.dto.LostAndFoundListResponseDto
import com.hotelapp.staff.data.dto.LostAndFoundSummaryDto
import com.hotelapp.staff.data.dto.ShipLostAndFoundRequestDto

interface LostAndFoundRepository {
    suspend fun list(
        status: String? = null,
        search: String? = null,
        page: Long = 1,
        pageSize: Long = 25,
    ): Result<LostAndFoundListResponseDto>

    suspend fun summary(): Result<LostAndFoundSummaryDto>
    suspend fun create(request: CreateLostAndFoundRequestDto): Result<LostAndFoundItemDto>
    suspend fun claim(id: Long, request: ClaimLostAndFoundRequestDto): Result<LostAndFoundItemDto>
    suspend fun ship(id: Long, request: ShipLostAndFoundRequestDto): Result<LostAndFoundItemDto>
    suspend fun dispose(id: Long, disposalNotes: String?): Result<LostAndFoundItemDto>
}

class DefaultLostAndFoundRepository(
    private val api: LostAndFoundApi,
) : LostAndFoundRepository {
    override suspend fun list(
        status: String?,
        search: String?,
        page: Long,
        pageSize: Long,
    ): Result<LostAndFoundListResponseDto> = safeApiCall {
        api.list(
            status = status?.takeIf { it.isNotBlank() && it != "all" },
            search = search?.trim()?.takeIf { it.isNotEmpty() },
            page = page,
            pageSize = pageSize,
        )
    }

    override suspend fun summary(): Result<LostAndFoundSummaryDto> = safeApiCall { api.summary() }

    override suspend fun create(request: CreateLostAndFoundRequestDto): Result<LostAndFoundItemDto> = safeApiCall {
        api.create(request)
    }

    override suspend fun claim(id: Long, request: ClaimLostAndFoundRequestDto): Result<LostAndFoundItemDto> = safeApiCall {
        api.claim(id, request)
    }

    override suspend fun ship(id: Long, request: ShipLostAndFoundRequestDto): Result<LostAndFoundItemDto> = safeApiCall {
        api.ship(id, request)
    }

    override suspend fun dispose(id: Long, disposalNotes: String?): Result<LostAndFoundItemDto> = safeApiCall {
        api.dispose(
            id,
            DisposeLostAndFoundRequestDto(disposalNotes = disposalNotes?.trim()?.takeIf { it.isNotEmpty() }),
        )
    }
}
