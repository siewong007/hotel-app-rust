package com.hotelapp.staff.data.repository

import com.hotelapp.staff.core.network.safeApiCall
import com.hotelapp.staff.data.api.RoomsApi
import com.hotelapp.staff.data.dto.CreateRoomBlockInputDto
import com.hotelapp.staff.data.dto.HotelOccupancySummaryDto
import com.hotelapp.staff.data.dto.RoomBlockWithDetailsDto
import com.hotelapp.staff.data.dto.RoomDetailedStatusDto
import com.hotelapp.staff.data.dto.RoomEventDto
import com.hotelapp.staff.data.dto.RoomEventInputDto
import com.hotelapp.staff.data.dto.RoomHistoryEntryDto
import com.hotelapp.staff.data.dto.RoomStatusUpdateInputDto
import com.hotelapp.staff.data.dto.RoomWithOccupancyDto

interface RoomsRepository {
    suspend fun occupancySummary(): Result<HotelOccupancySummaryDto>
    suspend fun roomsWithOccupancy(): Result<List<RoomWithOccupancyDto>>
    suspend fun roomDetail(id: Long): Result<RoomDetailedStatusDto>
    suspend fun updateStatus(id: Long, status: String, notes: String?): Result<Unit>
    suspend fun endCleaning(id: Long): Result<Unit>
    suspend fun endMaintenance(id: Long): Result<Unit>
    suspend fun listRoomBlocks(
        roomId: Long? = null,
        status: String? = null,
        blockType: String? = null,
        fromDate: String? = null,
        toDate: String? = null,
    ): Result<List<RoomBlockWithDetailsDto>> = Result.success(emptyList())
    suspend fun createRoomBlock(input: CreateRoomBlockInputDto): Result<RoomBlockWithDetailsDto> =
        Result.failure(UnsupportedOperationException("Not implemented"))
    suspend fun releaseRoomBlock(blockId: Long): Result<RoomBlockWithDetailsDto> =
        Result.failure(UnsupportedOperationException("Not implemented"))
    suspend fun roomHistory(roomId: Long): Result<List<RoomHistoryEntryDto>> = Result.success(emptyList())
    suspend fun createRoomEvent(roomId: Long, input: RoomEventInputDto): Result<RoomEventDto> =
        Result.failure(UnsupportedOperationException("Not implemented"))
}

class DefaultRoomsRepository(
    private val api: RoomsApi,
) : RoomsRepository {
    override suspend fun occupancySummary(): Result<HotelOccupancySummaryDto> = safeApiCall { api.occupancySummary() }

    override suspend fun roomsWithOccupancy(): Result<List<RoomWithOccupancyDto>> = safeApiCall { api.withOccupancy() }

    override suspend fun roomDetail(id: Long): Result<RoomDetailedStatusDto> = safeApiCall { api.detailed(id) }

    override suspend fun updateStatus(id: Long, status: String, notes: String?): Result<Unit> = safeApiCall {
        api.updateStatus(
            id,
            RoomStatusUpdateInputDto(
                status = status,
                reason = notes?.trim()?.takeIf { it.isNotEmpty() },
                notes = notes?.trim()?.takeIf { it.isNotEmpty() },
            ),
        )
    }

    override suspend fun endCleaning(id: Long): Result<Unit> = safeApiCall { api.endCleaning(id) }

    override suspend fun endMaintenance(id: Long): Result<Unit> = safeApiCall { api.endMaintenance(id) }

    override suspend fun listRoomBlocks(
        roomId: Long?,
        status: String?,
        blockType: String?,
        fromDate: String?,
        toDate: String?,
    ): Result<List<RoomBlockWithDetailsDto>> = safeApiCall {
        api.listBlocks(
            roomId = roomId,
            status = status,
            blockType = blockType,
            fromDate = fromDate,
            toDate = toDate,
        )
    }

    override suspend fun createRoomBlock(input: CreateRoomBlockInputDto): Result<RoomBlockWithDetailsDto> =
        safeApiCall { api.createBlock(input) }

    override suspend fun releaseRoomBlock(blockId: Long): Result<RoomBlockWithDetailsDto> =
        safeApiCall { api.releaseBlock(blockId) }

    override suspend fun roomHistory(roomId: Long): Result<List<RoomHistoryEntryDto>> =
        safeApiCall { api.history(roomId) }

    override suspend fun createRoomEvent(roomId: Long, input: RoomEventInputDto): Result<RoomEventDto> =
        safeApiCall { api.createEvent(roomId, input) }
}
