package com.hotelapp.staff.data.repository

import com.hotelapp.staff.core.network.safeApiCall
import com.hotelapp.staff.data.api.OperationsApi
import com.hotelapp.staff.data.dto.AuditDetailsResponseDto
import com.hotelapp.staff.data.dto.GuestRelationsOverviewDto
import com.hotelapp.staff.data.dto.NightAuditListResponseDto
import com.hotelapp.staff.data.dto.NightAuditPreviewDto
import com.hotelapp.staff.data.dto.NightAuditResponseDto
import com.hotelapp.staff.data.dto.RunNightAuditRequestDto
import java.time.LocalDate

interface OperationsRepository {
    suspend fun nightAuditPreview(date: String = LocalDate.now().toString()): Result<NightAuditPreviewDto>
    suspend fun guestRelationsOverview(): Result<GuestRelationsOverviewDto>
    suspend fun listNightAudits(page: Int = 1, pageSize: Int = 20): Result<NightAuditListResponseDto> =
        Result.success(NightAuditListResponseDto())
    suspend fun nightAuditDetails(id: Long): Result<AuditDetailsResponseDto> =
        Result.failure(UnsupportedOperationException("Night audit details not supported."))
    suspend fun runNightAudit(request: RunNightAuditRequestDto): Result<NightAuditResponseDto> =
        Result.failure(UnsupportedOperationException("Run night audit not supported."))
}

class DefaultOperationsRepository(
    private val api: OperationsApi,
) : OperationsRepository {
    override suspend fun nightAuditPreview(date: String): Result<NightAuditPreviewDto> =
        safeApiCall { api.nightAuditPreview(date) }

    override suspend fun guestRelationsOverview(): Result<GuestRelationsOverviewDto> =
        safeApiCall { api.guestRelationsOverview() }

    override suspend fun listNightAudits(page: Int, pageSize: Int): Result<NightAuditListResponseDto> =
        safeApiCall { api.listNightAudits(page = page, pageSize = pageSize) }

    override suspend fun nightAuditDetails(id: Long): Result<AuditDetailsResponseDto> =
        safeApiCall { api.nightAuditDetails(id) }

    override suspend fun runNightAudit(request: RunNightAuditRequestDto): Result<NightAuditResponseDto> =
        safeApiCall { api.runNightAudit(request) }
}
