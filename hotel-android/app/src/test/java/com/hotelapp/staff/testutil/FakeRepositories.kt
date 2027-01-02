package com.hotelapp.staff.testutil

import com.hotelapp.staff.core.auth.SessionManager
import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.network.GenericApiException
import com.hotelapp.staff.core.network.RealtimeSocketClient
import com.hotelapp.staff.data.dto.AddBookingServiceRequestDto
import com.hotelapp.staff.data.dto.AssignableStaffMemberDto
import com.hotelapp.staff.data.dto.AuditDetailsResponseDto
import com.hotelapp.staff.data.dto.BookingBoardSummaryDto
import com.hotelapp.staff.data.dto.BookingDto
import com.hotelapp.staff.data.dto.BookingGroupDetailDto
import com.hotelapp.staff.data.dto.BookingGroupDto
import com.hotelapp.staff.data.dto.BookingServiceItemDto
import com.hotelapp.staff.data.dto.BookingServicesResponseDto
import com.hotelapp.staff.data.dto.BookingServicesTotalsDto
import com.hotelapp.staff.data.dto.BookingTimelineEntryDto
import com.hotelapp.staff.data.dto.BookingWithDetailsDto
import com.hotelapp.staff.data.dto.CheckInAdvisoryDto
import com.hotelapp.staff.data.dto.CheckInRequestDto
import com.hotelapp.staff.data.dto.ClaimLostAndFoundRequestDto
import com.hotelapp.staff.data.dto.ConciergeSummaryDto
import com.hotelapp.staff.data.dto.CreateBookingRequestDto
import com.hotelapp.staff.data.dto.CreateGroupBookingRequestDto
import com.hotelapp.staff.data.dto.CreateHandoverRequestDto
import com.hotelapp.staff.data.dto.CreateHousekeepingTaskRequestDto
import com.hotelapp.staff.data.dto.CreateLostAndFoundRequestDto
import com.hotelapp.staff.data.dto.CreateMaintenanceTicketRequestDto
import com.hotelapp.staff.data.dto.CreateRoomBlockInputDto
import com.hotelapp.staff.data.dto.EkycAdminListResponseDto
import com.hotelapp.staff.data.dto.EkycApplicationDetailDto
import com.hotelapp.staff.data.dto.EkycDashboardMetricsDto
import com.hotelapp.staff.data.dto.EkycReasonCodeDto
import com.hotelapp.staff.data.dto.EkycReviewActionRequestDto
import com.hotelapp.staff.data.dto.EkycSensitiveRevealResponseDto
import com.hotelapp.staff.data.dto.EventTaskDto
import com.hotelapp.staff.data.dto.EventsSummaryDto
import com.hotelapp.staff.data.dto.ForfeitDepositRequestDto
import com.hotelapp.staff.data.dto.GlobalSearchResponseDto
import com.hotelapp.staff.data.dto.GroupActionResultDto
import com.hotelapp.staff.data.dto.GroupBookingResponseDto
import com.hotelapp.staff.data.dto.GroupPayRequestDto
import com.hotelapp.staff.data.dto.GuestDto
import com.hotelapp.staff.data.dto.GuestEkycStatusSummaryDto
import com.hotelapp.staff.data.dto.GuestPaginatedResponseDto
import com.hotelapp.staff.data.dto.GuestProfileDto
import com.hotelapp.staff.data.dto.GuestRelationsOverviewDto
import com.hotelapp.staff.data.dto.GuestServiceRequestDto
import com.hotelapp.staff.data.dto.GuestSummaryDto
import com.hotelapp.staff.data.dto.HotelEventDto
import com.hotelapp.staff.data.dto.HousekeepingBoardResponseDto
import com.hotelapp.staff.data.dto.HousekeepingTaskDto
import com.hotelapp.staff.data.dto.HousekeepingTaskListResponseDto
import com.hotelapp.staff.data.dto.LostAndFoundItemDto
import com.hotelapp.staff.data.dto.LostAndFoundListResponseDto
import com.hotelapp.staff.data.dto.LostAndFoundSummaryDto
import com.hotelapp.staff.data.dto.MaintenanceTicketDto
import com.hotelapp.staff.data.dto.MaintenanceTicketListResponseDto
import com.hotelapp.staff.data.dto.NewReservationsResponseDto
import com.hotelapp.staff.data.dto.NightAuditListResponseDto
import com.hotelapp.staff.data.dto.NightAuditPreviewDto
import com.hotelapp.staff.data.dto.NightAuditResponseDto
import com.hotelapp.staff.data.dto.NightAuditRunWithUserDto
import com.hotelapp.staff.data.dto.PaginatedResponseDto
import com.hotelapp.staff.data.dto.PasskeyAllowCredentialDto
import com.hotelapp.staff.data.dto.PasskeyLoginFinishRequestDto
import com.hotelapp.staff.data.dto.PasskeyLoginStartResponseDto
import com.hotelapp.staff.data.dto.PasskeySecondFactorFinishRequestDto
import com.hotelapp.staff.data.dto.PaymentActionResponseDto
import com.hotelapp.staff.data.dto.PaymentReceiptFile
import com.hotelapp.staff.data.dto.PendingPaymentPageDto
import com.hotelapp.staff.data.dto.RecordPaymentRequestDto
import com.hotelapp.staff.data.dto.RecordUtilityReadingRequestDto
import com.hotelapp.staff.data.dto.RefundDepositRequestDto
import com.hotelapp.staff.data.dto.RoomBlockWithDetailsDto
import com.hotelapp.staff.data.dto.RoomDetailedStatusDto
import com.hotelapp.staff.data.dto.RoomEventDto
import com.hotelapp.staff.data.dto.RoomEventInputDto
import com.hotelapp.staff.data.dto.RoomHistoryEntryDto
import com.hotelapp.staff.data.dto.RoomWithOccupancyDto
import com.hotelapp.staff.data.dto.RunNightAuditRequestDto
import com.hotelapp.staff.data.dto.ServiceCatalogItemDto
import com.hotelapp.staff.data.dto.ServiceRequestListResponseDto
import com.hotelapp.staff.data.dto.ShiftHandoverDto
import com.hotelapp.staff.data.dto.ShiftHandoverListResponseDto
import com.hotelapp.staff.data.dto.ShipLostAndFoundRequestDto
import com.hotelapp.staff.data.dto.SkippedRoomDto
import com.hotelapp.staff.data.dto.StaffNotificationsResponseDto
import com.hotelapp.staff.data.dto.SupportActionRequestDto
import com.hotelapp.staff.data.dto.SupportAgentDto
import com.hotelapp.staff.data.dto.SupportConversationDetailDto
import com.hotelapp.staff.data.dto.SupportConversationDto
import com.hotelapp.staff.data.dto.SupportConversationListResponseDto
import com.hotelapp.staff.data.dto.SupportConversationSummaryDto
import com.hotelapp.staff.data.dto.SupportMessageDto
import com.hotelapp.staff.data.dto.SupportMessageRequestDto
import com.hotelapp.staff.data.dto.SupportQueueMetricsDto
import com.hotelapp.staff.data.dto.UpdateEventTaskRequestDto
import com.hotelapp.staff.data.dto.UpdateGuestTrustRequestDto
import com.hotelapp.staff.data.dto.UpdateHousekeepingTaskRequestDto
import com.hotelapp.staff.data.dto.UpdateMaintenanceTicketRequestDto
import com.hotelapp.staff.data.dto.UpdateServiceRequestInputDto
import com.hotelapp.staff.data.dto.UpdateWakeupCallInputDto
import com.hotelapp.staff.data.dto.UserSessionInfoDto
import com.hotelapp.staff.data.dto.UserSummaryDto
import com.hotelapp.staff.data.dto.UtilityAnalyticsResponseDto
import com.hotelapp.staff.data.dto.UtilityBillDto
import com.hotelapp.staff.data.dto.UtilityMeterDto
import com.hotelapp.staff.data.dto.UtilityMeterReadingDto
import com.hotelapp.staff.data.dto.WakeupCallDto
import com.hotelapp.staff.data.dto.WakeupCallListResponseDto
import com.hotelapp.staff.data.repository.AuthRepository
import com.hotelapp.staff.data.repository.BookingsRepository
import com.hotelapp.staff.data.repository.ConciergeRepository
import com.hotelapp.staff.data.repository.EkycRepository
import com.hotelapp.staff.data.repository.EventsRepository
import com.hotelapp.staff.data.repository.GuestsRepository
import com.hotelapp.staff.data.repository.HousekeepingRepository
import com.hotelapp.staff.data.repository.LostAndFoundRepository
import com.hotelapp.staff.data.repository.MaintenanceRepository
import com.hotelapp.staff.data.repository.NotificationsRepository
import com.hotelapp.staff.data.repository.OperationsRepository
import com.hotelapp.staff.data.repository.PaymentsRepository
import com.hotelapp.staff.data.repository.RoomsRepository
import com.hotelapp.staff.data.repository.SearchRepository
import com.hotelapp.staff.data.repository.ShiftsRepository
import com.hotelapp.staff.data.repository.SupportRepository
import com.hotelapp.staff.data.repository.UtilitiesRepository
import okhttp3.OkHttpClient
import java.math.BigDecimal

object TestFixtures {
    fun idleSocketClient(): RealtimeSocketClient = RealtimeSocketClient(
        client = OkHttpClient(),
        baseUrlProvider = { "http://127.0.0.1:3030" },
        sessionManager = SessionManager(),
    )

    fun adminSession(): StaffSession = StaffSession(
        user = UserSummaryDto(
            id = 1L,
            username = "admin",
            fullName = "Admin Staff",
            isSuperAdmin = true,
        ),
        roles = listOf("admin"),
        permissions = listOf(
            "bookings:read", "bookings:create", "bookings:update", "bookings:manage",
            "rooms:read", "rooms:update",
            "housekeeping:read", "housekeeping:create", "housekeeping:update",
            "maintenance:read", "maintenance:write",
            "guests:read", "guests:update",
            "payments:read", "payments:create", "payments:approve", "payments:delete",
            "ekyc:read", "ekyc:review", "ekyc:approve", "ekyc:reject", "ekyc:request_resubmission", "ekyc:escalate",
            "support:read", "support:write", "support:assign", "support:escalate", "support:manage",
            "night_audit:read", "night_audit:execute",
        ),
    )

    fun sampleBooking(
        id: Long = 101L,
        status: String = "confirmed",
        guestName: String = "Amina Rahman",
        roomNumber: String = "204",
    ) = BookingWithDetailsDto(
        id = id,
        bookingNumber = "BK-$id",
        guestId = 10L,
        guestName = guestName,
        guestEmail = "amina@example.com",
        roomId = 20L,
        roomNumber = roomNumber,
        roomType = "Deluxe King",
        checkInDate = "2026-11-25",
        checkOutDate = "2026-11-27",
        totalAmount = BigDecimal("480.00"),
        balanceDue = BigDecimal("180.00"),
        totalPaid = BigDecimal("300.00"),
        status = status,
        paymentStatus = "partial",
    )
}

class FakeAuthRepository : AuthRepository {
    var nextLoginResult: Result<StaffSession> = Result.success(TestFixtures.adminSession())
    var nextPasskey2faStartResult: Result<PasskeyLoginStartResponseDto> = Result.success(
        PasskeyLoginStartResponseDto(
            challenge = "chal",
            allowCredentials = listOf(PasskeyAllowCredentialDto(id = "c1")),
        ),
    )
    var nextPasskey2faFinishResult: Result<StaffSession> =
        Result.failure(UnsupportedOperationException("Not configured in test"))
    var lastLoginArgs: Triple<String, String, String?>? = null
    override suspend fun restoreSession(): Boolean = false
    override suspend fun login(username: String, password: String, totpCode: String?): Result<StaffSession> {
        lastLoginArgs = Triple(username, password, totpCode)
        return nextLoginResult
    }
    override suspend fun passkeyLoginStart(username: String): Result<PasskeyLoginStartResponseDto> =
        Result.failure(UnsupportedOperationException("Not configured in test"))
    override suspend fun passkeyLoginFinish(request: PasskeyLoginFinishRequestDto): Result<StaffSession> =
        Result.failure(UnsupportedOperationException("Not configured in test"))
    override suspend fun passkeySecondFactorStart(mfaToken: String): Result<PasskeyLoginStartResponseDto> =
        nextPasskey2faStartResult
    override suspend fun passkeySecondFactorFinish(request: PasskeySecondFactorFinishRequestDto): Result<StaffSession> =
        nextPasskey2faFinishResult
    override suspend fun logout(): Result<Unit> = Result.success(Unit)
    override suspend fun listSessions(): Result<List<UserSessionInfoDto>> = Result.success(emptyList())
    override suspend fun revokeSession(sessionId: String): Result<Unit> = Result.success(Unit)
}

class FakeBookingsRepository : BookingsRepository {
    var listHandler: (Long, String?, String?) -> Result<PaginatedResponseDto<BookingWithDetailsDto>> = { page, _, _ ->
        Result.success(PaginatedResponseDto(data = listOf(TestFixtures.sampleBooking(id = page)), total = 2, page = page, pageSize = 25))
    }
    var detailResult: Result<BookingWithDetailsDto> = Result.success(TestFixtures.sampleBooking())
    var timelineResult: Result<List<BookingTimelineEntryDto>> = Result.success(emptyList())
    var advisoryResult: Result<CheckInAdvisoryDto> = Result.success(CheckInAdvisoryDto())
    var groupDetailResult: Result<BookingGroupDetailDto?> = Result.success(null)
    var checkInResult: Result<Unit> = Result.success(Unit)
    var checkOutResult: Result<Unit> = Result.success(Unit)
    var voidResult: Result<Unit> = Result.success(Unit)
    var releaseResult: Result<Unit> = Result.success(Unit)
    var reactivateResult: Result<Unit> = Result.success(Unit)
    var groupReactivateResult: Result<Unit> = Result.success(Unit)
    var lastCheckInRequest: CheckInRequestDto? = null
    var lastVoidReason: String? = null
    val reactivateCalls = mutableListOf<Long>()
    val groupReactivateCalls = mutableListOf<Long>()
    var groupCheckInResult: Result<GroupActionResultDto> = Result.success(
        GroupActionResultDto(
            bookingGroupId = 10L,
            action = "checkin",
            processed = listOf(101L, 102L),
            skipped = listOf(SkippedRoomDto(103L, "checked_in")),
        ),
    )
    var groupCheckOutResult: Result<GroupActionResultDto> = Result.success(
        GroupActionResultDto(
            bookingGroupId = 10L,
            action = "checkout",
            processed = listOf(101L, 102L),
            skipped = emptyList(),
        ),
    )
    var groupCancelResult: Result<GroupActionResultDto> = Result.success(
        GroupActionResultDto(
            bookingGroupId = 10L,
            action = "cancel",
            processed = listOf(101L, 102L),
            skipped = emptyList(),
        ),
    )
    val groupCheckInCalls = mutableListOf<Long>()
    val groupCheckOutCalls = mutableListOf<Long>()
    val groupCancelCalls = mutableListOf<Pair<Long, String?>>()
    val createGroupCalls = mutableListOf<CreateGroupBookingRequestDto>()
    var serviceCatalogResult: Result<List<ServiceCatalogItemDto>> = Result.success(
        listOf(
            ServiceCatalogItemDto(
                id = 1L,
                code = "BF-01",
                name = "Breakfast Buffet",
                category = "dining",
                departmentCode = "FB",
                unitPrice = BigDecimal("35.00"),
                taxRate = BigDecimal("8.00"),
                isTaxable = true,
            ),
        ),
    )
    var bookingServicesResult: Result<BookingServicesResponseDto> = Result.success(
        BookingServicesResponseDto(
            bookingId = 101L,
            items = emptyList(),
            totals = BookingServicesTotalsDto(),
        ),
    )
    val addedServices = mutableListOf<Pair<Long, AddBookingServiceRequestDto>>()
    val voidedServices = mutableListOf<Triple<Long, String, String>>()

    override suspend fun summary(): Result<BookingBoardSummaryDto> = Result.success(BookingBoardSummaryDto())
    override suspend fun newReservations(): Result<NewReservationsResponseDto> = Result.success(NewReservationsResponseDto())
    override suspend fun list(page: Long, pageSize: Long, search: String?, view: String?): Result<PaginatedResponseDto<BookingWithDetailsDto>> =
        listHandler(page, search, view)
    override suspend fun createBooking(request: CreateBookingRequestDto): Result<BookingDto> = Result.success(
        BookingDto(999L, "BK-999", request.guestId, request.roomId, request.checkInDate, request.checkOutDate, "confirmed"),
    )
    override suspend fun detail(id: Long): Result<BookingWithDetailsDto> = detailResult
    override suspend fun timeline(id: Long): Result<List<BookingTimelineEntryDto>> = timelineResult
    override suspend fun checkinAdvisory(id: Long): Result<CheckInAdvisoryDto> = advisoryResult
    override suspend fun checkIn(id: Long, request: CheckInRequestDto): Result<Unit> {
        lastCheckInRequest = request
        return checkInResult
    }
    override suspend fun checkOut(id: Long): Result<Unit> = checkOutResult
    override suspend fun voidBooking(id: Long, reason: String?): Result<Unit> {
        lastVoidReason = reason
        return voidResult
    }
    override suspend fun releaseHold(id: Long, reason: String): Result<Unit> = releaseResult
    override suspend fun groupPay(id: Long, request: GroupPayRequestDto): Result<Unit> = Result.success(Unit)
    override suspend fun bookingGroup(id: Long): Result<BookingGroupDetailDto?> = groupDetailResult
    override suspend fun reactivate(id: Long): Result<Unit> {
        reactivateCalls.add(id)
        return reactivateResult
    }
    override suspend fun groupReactivate(id: Long): Result<Unit> {
        groupReactivateCalls.add(id)
        return groupReactivateResult
    }
    override suspend fun createGroupBooking(request: CreateGroupBookingRequestDto): Result<GroupBookingResponseDto> {
        createGroupCalls.add(request)
        return Result.success(
            GroupBookingResponseDto(
                group = BookingGroupDto(
                    id = 10L,
                    groupNumber = "GRP-10",
                    status = "confirmed",
                    paymentStatus = "unpaid",
                    roomCount = request.bookings.size,
                    totalAmount = BigDecimal("400.00"),
                ),
                bookings = request.bookings.mapIndexed { idx, item ->
                    BookingDto(
                        id = 500L + idx,
                        bookingNumber = "BK-${500 + idx}",
                        guestId = item.guestId,
                        roomId = item.roomId,
                        checkInDate = item.checkInDate,
                        checkOutDate = item.checkOutDate,
                        status = "confirmed",
                    )
                },
            ),
        )
    }
    override suspend fun groupCheckIn(id: Long): Result<GroupActionResultDto> {
        groupCheckInCalls.add(id)
        return groupCheckInResult
    }
    override suspend fun groupCheckOut(id: Long): Result<GroupActionResultDto> {
        groupCheckOutCalls.add(id)
        return groupCheckOutResult
    }
    override suspend fun groupCancel(id: Long, reason: String?): Result<GroupActionResultDto> {
        groupCancelCalls.add(id to reason)
        return groupCancelResult
    }
    override suspend fun listServices(activeOnly: Boolean): Result<List<ServiceCatalogItemDto>> = serviceCatalogResult
    override suspend fun bookingServices(bookingId: Long): Result<BookingServicesResponseDto> = bookingServicesResult
    override suspend fun addBookingService(bookingId: Long, request: AddBookingServiceRequestDto): Result<BookingServiceItemDto> {
        addedServices.add(bookingId to request)
        return Result.success(
            BookingServiceItemDto(
                id = "svc-uuid-1",
                bookingId = bookingId,
                serviceId = request.serviceId,
                serviceName = "Breakfast Buffet",
                quantity = request.quantity ?: 1,
                unitPrice = BigDecimal("35.00"),
                taxAmount = BigDecimal("2.80"),
                totalPrice = BigDecimal("37.80"),
                folioWindow = request.folioWindow ?: "guest",
            ),
        )
    }
    override suspend fun voidBookingService(bookingId: Long, itemId: String, reason: String): Result<BookingServiceItemDto> {
        voidedServices.add(Triple(bookingId, itemId, reason))
        return Result.success(
            BookingServiceItemDto(
                id = itemId,
                bookingId = bookingId,
                serviceId = 1L,
                serviceName = "Breakfast Buffet",
                status = "voided",
                voidReason = reason,
            ),
        )
    }
}

class FakeRoomsRepository : RoomsRepository {
    var roomsResult: Result<List<RoomWithOccupancyDto>> = Result.success(
        listOf(
            RoomWithOccupancyDto(id = 1L, roomNumber = "101", roomType = "Standard", status = "dirty"),
            RoomWithOccupancyDto(id = 2L, roomNumber = "102", roomType = "Deluxe", status = "cleaning"),
        ),
    )
    var detailResult: Result<RoomDetailedStatusDto> = Result.success(
        RoomDetailedStatusDto(id = 1L, roomNumber = "101", roomType = "Standard", status = "dirty", available = false),
    )
    var statusCalls = mutableListOf<Triple<Long, String, String?>>()
    var updateStatusResult: Result<Unit> = Result.success(Unit)
    var endCleaningCalls = mutableListOf<Long>()
    var endCleaningResult: Result<Unit> = Result.success(Unit)
    var endMaintenanceCalls = mutableListOf<Long>()
    var endMaintenanceResult: Result<Unit> = Result.success(Unit)
    var blocksResult: Result<List<RoomBlockWithDetailsDto>> = Result.success(emptyList())
    var historyResult: Result<List<RoomHistoryEntryDto>> = Result.success(emptyList())
    val createdBlocks = mutableListOf<CreateRoomBlockInputDto>()
    val releasedBlockIds = mutableListOf<Long>()
    val createdEvents = mutableListOf<Pair<Long, RoomEventInputDto>>()

    override suspend fun occupancySummary() = throw UnsupportedOperationException()
    override suspend fun roomsWithOccupancy(): Result<List<RoomWithOccupancyDto>> = roomsResult
    override suspend fun roomDetail(id: Long): Result<RoomDetailedStatusDto> = detailResult
    override suspend fun updateStatus(id: Long, status: String, notes: String?): Result<Unit> {
        statusCalls.add(Triple(id, status, notes))
        return updateStatusResult
    }
    override suspend fun endCleaning(id: Long): Result<Unit> {
        endCleaningCalls.add(id)
        return endCleaningResult
    }
    override suspend fun endMaintenance(id: Long): Result<Unit> {
        endMaintenanceCalls.add(id)
        return endMaintenanceResult
    }
    override suspend fun listRoomBlocks(
        roomId: Long?,
        status: String?,
        blockType: String?,
        fromDate: String?,
        toDate: String?,
    ): Result<List<RoomBlockWithDetailsDto>> = blocksResult

    override suspend fun createRoomBlock(input: CreateRoomBlockInputDto): Result<RoomBlockWithDetailsDto> {
        createdBlocks.add(input)
        return Result.success(
            RoomBlockWithDetailsDto(
                id = 50L,
                roomId = input.roomId,
                roomNumber = "101",
                roomType = "Standard",
                blockType = input.blockType,
                startDate = input.startDate,
                endDate = input.endDate,
                reason = input.reason,
                status = "active",
            ),
        )
    }

    override suspend fun releaseRoomBlock(blockId: Long): Result<RoomBlockWithDetailsDto> {
        releasedBlockIds.add(blockId)
        return Result.success(
            RoomBlockWithDetailsDto(
                id = blockId,
                roomId = 1L,
                roomNumber = "101",
                roomType = "Standard",
                blockType = "out_of_order",
                startDate = "2026-12-16",
                endDate = "2026-12-18",
                reason = "Released",
                status = "released",
            ),
        )
    }

    override suspend fun roomHistory(roomId: Long): Result<List<RoomHistoryEntryDto>> = historyResult

    override suspend fun createRoomEvent(roomId: Long, input: RoomEventInputDto): Result<RoomEventDto> {
        createdEvents.add(roomId to input)
        return Result.success(
            RoomEventDto(
                id = 91L,
                roomId = roomId,
                eventType = input.eventType,
                status = input.status,
                priority = input.priority,
                notes = input.notes,
                scheduledDate = input.scheduledDate,
                createdAt = "2026-12-16T08:00:00Z",
            ),
        )
    }
}

class FakeHousekeepingRepository : HousekeepingRepository {
    var boardResult: Result<HousekeepingBoardResponseDto> = Result.success(HousekeepingBoardResponseDto())
    var tasksResult: Result<HousekeepingTaskListResponseDto> = Result.success(HousekeepingTaskListResponseDto())
    var staffResult: Result<List<AssignableStaffMemberDto>> = Result.success(emptyList())
    val updatedTasks = mutableListOf<Pair<Long, UpdateHousekeepingTaskRequestDto>>()
    val createdTasks = mutableListOf<CreateHousekeepingTaskRequestDto>()
    var updateResult: Result<HousekeepingTaskDto>? = null

    private fun sampleTask(id: Long, status: String = "in_progress") = HousekeepingTaskDto(
        id = id,
        roomId = 1L,
        roomNumber = "101",
        roomType = "Standard",
        taskType = "cleaning",
        priority = "normal",
        status = status,
        taskDate = "2026-11-25",
        createdAt = "2026-11-25T09:00:00Z",
        updatedAt = "2026-11-25T09:00:00Z",
    )

    override suspend fun board(): Result<HousekeepingBoardResponseDto> = boardResult
    override suspend fun tasks(status: String?, unassigned: Boolean?, page: Long): Result<HousekeepingTaskListResponseDto> = tasksResult
    override suspend fun createTask(request: CreateHousekeepingTaskRequestDto): Result<HousekeepingTaskDto> {
        createdTasks.add(request)
        return Result.success(sampleTask(50L, "pending"))
    }
    override suspend fun updateTask(id: Long, request: UpdateHousekeepingTaskRequestDto): Result<HousekeepingTaskDto> {
        updatedTasks.add(id to request)
        return updateResult ?: Result.success(sampleTask(id, request.status ?: "in_progress"))
    }
    override suspend fun assignableStaff(scope: String): Result<List<AssignableStaffMemberDto>> = staffResult
}

class FakeMaintenanceRepository : MaintenanceRepository {
    var listResult: Result<MaintenanceTicketListResponseDto> = Result.success(MaintenanceTicketListResponseDto())
    val created = mutableListOf<CreateMaintenanceTicketRequestDto>()
    val createdIdempotencyKeys = mutableListOf<String?>()
    var createResult: Result<MaintenanceTicketDto>? = null
    val updated = mutableListOf<Pair<Long, UpdateMaintenanceTicketRequestDto>>()

    private fun sampleTicket(id: Long, status: String = "open") = MaintenanceTicketDto(
        id = id,
        roomId = 1L,
        roomNumber = "101",
        ticketNumber = "MT-$id",
        title = "AC leak",
        category = "hvac",
        priority = "high",
        status = status,
        createdAt = "2026-11-25T08:00:00Z",
        updatedAt = "2026-11-25T08:00:00Z",
    )

    override suspend fun list(status: String?, priority: String?, page: Long): Result<MaintenanceTicketListResponseDto> = listResult
    override suspend fun create(
        request: CreateMaintenanceTicketRequestDto,
        idempotencyKey: String?,
    ): Result<MaintenanceTicketDto> {
        created.add(request)
        createdIdempotencyKeys.add(idempotencyKey)
        return createResult ?: Result.success(sampleTicket(77L))
    }
    override suspend fun update(id: Long, request: UpdateMaintenanceTicketRequestDto): Result<MaintenanceTicketDto> {
        updated.add(id to request)
        return Result.success(sampleTicket(id, request.status ?: "in_progress"))
    }
}

class FakeSearchRepository : SearchRepository {
    var handler: (String, String?) -> Result<GlobalSearchResponseDto> = { q, _ ->
        Result.success(GlobalSearchResponseDto(query = q, groups = emptyList()))
    }
    override suspend fun search(query: String, types: String?, limit: Int): Result<GlobalSearchResponseDto> =
        handler(query, types)
}

class FakePaymentsRepository : PaymentsRepository {
    var pendingResult: Result<PendingPaymentPageDto> = Result.success(PendingPaymentPageDto())
    var approveResult: Result<PaymentActionResponseDto> = Result.success(PaymentActionResponseDto(1L, "completed", "confirmed"))
    var rejectResult: Result<PaymentActionResponseDto> = Result.success(PaymentActionResponseDto(1L, "rejected", "cancelled"))
    var downloadReceiptResult: Result<PaymentReceiptFile> = Result.failure(UnsupportedOperationException("Not configured"))
    var downloadInvoicePdfResult: Result<ByteArray> = Result.failure(UnsupportedOperationException("Not configured"))
    var requestReceiptResult: Result<Unit> = Result.success(Unit)
    val approvedIds = mutableListOf<Long>()
    val rejectedCalls = mutableListOf<Pair<Long, String>>()
    val requestedReceiptCalls = mutableListOf<Pair<Long, String?>>()
    val voidedPayments = mutableListOf<Pair<Long, String>>()
    var voidPaymentResult: Result<Unit> = Result.success(Unit)

    override suspend fun bookingPayments(bookingId: Long) = Result.success(emptyList<com.hotelapp.staff.data.dto.BookingPaymentRecordDto>())
    override suspend fun workflowSummary(bookingId: Long) = Result.failure<com.hotelapp.staff.data.dto.PaymentWorkflowSummaryDto>(UnsupportedOperationException())
    override suspend fun recordPayment(request: RecordPaymentRequestDto) = Result.success(Unit)
    override suspend fun pendingPayments(page: Long, perPage: Long) = pendingResult
    override suspend fun approvePayment(paymentId: Long): Result<PaymentActionResponseDto> {
        approvedIds.add(paymentId)
        return approveResult
    }
    override suspend fun rejectPayment(paymentId: Long, reason: String): Result<PaymentActionResponseDto> {
        rejectedCalls.add(paymentId to reason)
        return rejectResult
    }
    override suspend fun downloadReceipt(paymentId: Long): Result<PaymentReceiptFile> = downloadReceiptResult
    override suspend fun requestReceipt(paymentId: Long, message: String?): Result<Unit> {
        requestedReceiptCalls.add(paymentId to message)
        return requestReceiptResult
    }
    override suspend fun invoicePreview(bookingId: Long) = Result.failure<com.hotelapp.staff.data.dto.InvoicePreviewDto>(UnsupportedOperationException())
    override suspend fun generateInvoice(bookingId: Long) = Result.failure<com.hotelapp.staff.data.dto.InvoiceDto>(UnsupportedOperationException())
    override suspend fun downloadInvoicePdf(bookingId: Long): Result<ByteArray> = downloadInvoicePdfResult
    override suspend fun refundDeposit(bookingId: Long, request: RefundDepositRequestDto) = Result.success(Unit)
    override suspend fun forfeitDeposit(bookingId: Long, request: ForfeitDepositRequestDto) = Result.success(Unit)
    override suspend fun voidPayment(paymentId: Long, reason: String): Result<Unit> {
        voidedPayments.add(paymentId to reason)
        return voidPaymentResult
    }
}

class FakeEkycRepository : EkycRepository {
    var listResult: Result<EkycAdminListResponseDto> = Result.success(EkycAdminListResponseDto())
    var detailResult: Result<EkycApplicationDetailDto> = Result.failure(UnsupportedOperationException())
    var actionResult: Result<EkycApplicationDetailDto> = Result.failure(UnsupportedOperationException())
    var codesResult: Result<List<EkycReasonCodeDto>> = Result.success(emptyList())
    var documentBytesResult: Result<ByteArray> = Result.failure(UnsupportedOperationException("Not configured"))
    var revealResult: Result<EkycSensitiveRevealResponseDto> = Result.failure(UnsupportedOperationException("Not configured"))
    val actionsTaken = mutableListOf<Pair<Long, EkycReviewActionRequestDto>>()
    val revealCalls = mutableListOf<Triple<Long, String, String>>()

    override suspend fun dashboard(): Result<EkycDashboardMetricsDto> = Result.success(EkycDashboardMetricsDto())
    override suspend fun applications(status: String?, riskLevel: String?, search: String?, page: Long) = listResult
    override suspend fun applicationDetail(id: Long) = detailResult
    override suspend fun applyAction(id: Long, request: EkycReviewActionRequestDto): Result<EkycApplicationDetailDto> {
        actionsTaken.add(id to request)
        return actionResult
    }
    override suspend fun reasonCodes() = codesResult
    override suspend fun fetchDocumentBytes(id: Long, kind: String): Result<ByteArray> = documentBytesResult
    override suspend fun revealSensitive(id: Long, field: String, reason: String): Result<EkycSensitiveRevealResponseDto> {
        revealCalls.add(Triple(id, field, reason))
        return revealResult
    }
}

class FakeNotificationsRepository : NotificationsRepository {
    var listResult: Result<StaffNotificationsResponseDto> = Result.success(StaffNotificationsResponseDto())
    var markReadResult: Result<Unit> = Result.success(Unit)
    var markAllReadResult: Result<Unit> = Result.success(Unit)
    val markedReadIds = mutableListOf<Long>()
    var markAllReadCalls = 0

    override suspend fun list(): Result<StaffNotificationsResponseDto> = listResult
    override suspend fun markRead(id: Long): Result<Unit> {
        markedReadIds.add(id)
        if (markReadResult.isSuccess) {
            listResult.getOrNull()?.let { cur ->
                val updatedItems = cur.items.map { item ->
                    if (item.id == id && item.readAt == null) item.copy(readAt = "2026-06-01T12:00:00Z") else item
                }
                val nextUnread = updatedItems.count { it.readAt == null && it.actionPending }.toLong()
                listResult = Result.success(
                    cur.copy(
                        unread = nextUnread,
                        urgentUnread = 0L.coerceAtLeast(if (nextUnread == 0L) 0L else cur.urgentUnread),
                        items = updatedItems,
                    ),
                )
            }
        }
        return markReadResult
    }
    override suspend fun markAllRead(): Result<Unit> {
        markAllReadCalls += 1
        if (markAllReadResult.isSuccess) {
            listResult.getOrNull()?.let { cur ->
                listResult = Result.success(
                    cur.copy(
                        unread = 0L,
                        urgentUnread = 0L,
                        items = cur.items.map { item -> item.copy(readAt = item.readAt ?: "2026-06-01T12:00:00Z") },
                    ),
                )
            }
        }
        return markAllReadResult
    }
}

class FakeSupportRepository : SupportRepository {
    val sampleConversation = SupportConversationDto(
        id = 42L,
        conversationNumber = "SUP-0042",
        guestId = 10L,
        guestName = "Amina Rahman",
        roomNumber = "204",
        bookingReference = "BK-101",
        category = "general",
        status = "open",
        priority = "normal",
        queue = "front_desk",
        version = 3L,
        lastActivityAt = "2026-12-05T10:00:00Z",
    )
    val sampleSummary = SupportConversationSummaryDto(
        id = 42L,
        conversationNumber = "SUP-0042",
        guestId = 10L,
        guestName = "Amina Rahman",
        roomNumber = "204",
        bookingReference = "BK-101",
        category = "general",
        status = "open",
        priority = "normal",
        queue = "front_desk",
        lastMessagePreview = "Need extra towels please",
        lastActivityAt = "2026-12-05T10:00:00Z",
        version = 3L,
    )
    var listResult: Result<SupportConversationListResponseDto> = Result.success(
        SupportConversationListResponseDto(
            items = listOf(sampleSummary),
            total = 1L,
            metrics = SupportQueueMetricsDto(totalOpen = 1L, unassigned = 1L, waitingForStaff = 1L),
        ),
    )
    var detailResult: Result<SupportConversationDetailDto> = Result.success(
        SupportConversationDetailDto(
            conversation = sampleConversation,
            messages = listOf(
                SupportMessageDto(
                    id = 1L,
                    conversationId = 42L,
                    authorType = "guest",
                    authorName = "Amina Rahman",
                    body = "Need extra towels please",
                    createdAt = "2026-12-05T10:00:00Z",
                ),
            ),
        ),
    )
    var agentsResult: Result<List<SupportAgentDto>> = Result.success(
        listOf(SupportAgentDto(id = 7L, name = "Mei Ling", isAvailable = true)),
    )
    var sendMessageResult: Result<SupportConversationDetailDto>? = null
    var applyActionResult: Result<SupportConversationDetailDto>? = null
    val listQueries = mutableListOf<Triple<String?, String?, String?>>()
    val detailCalls = mutableListOf<Long>()
    val sentMessages = mutableListOf<Pair<Long, SupportMessageRequestDto>>()
    val appliedActions = mutableListOf<Pair<Long, SupportActionRequestDto>>()

    fun failNextMessageWith409() {
        sendMessageResult = Result.failure(GenericApiException("Version mismatch", statusCode = 409))
    }

    override suspend fun list(
        queue: String?,
        status: String?,
        priority: String?,
        search: String?,
        page: Long,
        pageSize: Long,
    ): Result<SupportConversationListResponseDto> {
        listQueries.add(Triple(queue, status, search))
        return listResult
    }

    override suspend fun detail(id: Long): Result<SupportConversationDetailDto> {
        detailCalls.add(id)
        return detailResult
    }

    override suspend fun agents(): Result<List<SupportAgentDto>> = agentsResult

    override suspend fun sendMessage(
        id: Long,
        request: SupportMessageRequestDto,
    ): Result<SupportConversationDetailDto> {
        sentMessages.add(id to request)
        sendMessageResult?.let { return it }
        val base = detailResult.getOrThrow()
        val updated = base.copy(
            conversation = base.conversation.copy(version = base.conversation.version + 1),
            messages = base.messages + SupportMessageDto(
                id = 99L,
                conversationId = id,
                authorType = "staff",
                authorName = "Admin Staff",
                body = request.message,
                createdAt = "2026-12-05T10:01:00Z",
            ),
        )
        detailResult = Result.success(updated)
        return Result.success(updated)
    }

    override suspend fun applyAction(
        id: Long,
        request: SupportActionRequestDto,
    ): Result<SupportConversationDetailDto> {
        appliedActions.add(id to request)
        applyActionResult?.let { return it }
        val base = detailResult.getOrThrow()
        val updated = base.copy(
            conversation = base.conversation.copy(
                version = base.conversation.version + 1,
                status = if (request.action == "resolve") "resolved" else base.conversation.status,
            ),
        )
        detailResult = Result.success(updated)
        return Result.success(updated)
    }
}

class FakeOperationsRepository : OperationsRepository {
    val sampleRun = NightAuditRunWithUserDto(
        id = 55L,
        auditDate = "2026-12-05",
        runByUsername = "admin",
        status = "completed",
        totalBookingsPosted = 6,
        totalRevenue = BigDecimal("1850.00"),
        occupancyRate = BigDecimal("75.0"),
    )
    var previewResult: Result<NightAuditPreviewDto> = Result.success(
        NightAuditPreviewDto(
            auditDate = "2026-12-05",
            canRun = true,
            alreadyRun = false,
            totalUnposted = 3,
            estimatedRevenue = BigDecimal("920.00"),
        ),
    )
    var listResult: Result<NightAuditListResponseDto> = Result.success(
        NightAuditListResponseDto(data = listOf(sampleRun), total = 1L),
    )
    var detailsResult: Result<AuditDetailsResponseDto> = Result.success(
        AuditDetailsResponseDto(auditRun = sampleRun),
    )
    var runResult: Result<NightAuditResponseDto> = Result.success(
        NightAuditResponseDto(
            success = true,
            auditRun = sampleRun,
            message = "Night audit completed.",
        ),
    )
    val previewDates = mutableListOf<String>()
    val runRequests = mutableListOf<RunNightAuditRequestDto>()
    var listCalls = 0

    override suspend fun nightAuditPreview(date: String): Result<NightAuditPreviewDto> {
        previewDates.add(date)
        return previewResult
    }

    override suspend fun guestRelationsOverview(): Result<GuestRelationsOverviewDto> =
        Result.success(GuestRelationsOverviewDto())

    override suspend fun listNightAudits(page: Int, pageSize: Int): Result<NightAuditListResponseDto> {
        listCalls += 1
        return listResult
    }

    override suspend fun nightAuditDetails(id: Long): Result<AuditDetailsResponseDto> = detailsResult

    override suspend fun runNightAudit(request: RunNightAuditRequestDto): Result<NightAuditResponseDto> {
        runRequests.add(request)
        return runResult
    }
}

class FakeGuestsRepository : GuestsRepository {
    val sampleGuest = GuestDto(
        id = 10L,
        nickName = "Amina",
        firstName = "Amina",
        lastName = "Rahman",
        email = "amina@example.com",
        phone = "+60123456789",
        vipStatus = "gold",
        isBlacklisted = false,
    )
    var listResult: Result<GuestPaginatedResponseDto> = Result.success(
        GuestPaginatedResponseDto(data = listOf(sampleGuest), total = 1L, page = 1L, pageSize = 25L),
    )
    var profileResult: Result<GuestProfileDto> = Result.success(
        GuestProfileDto(
            guest = sampleGuest,
            summary = GuestSummaryDto(completedStays = 2, totalNights = 5),
            ekycSummary = GuestEkycStatusSummaryDto(guestId = 10L, status = "approved"),
        ),
    )
    var updateTrustResult: Result<GuestDto>? = null
    val updatedTrustCalls = mutableListOf<Pair<Long, UpdateGuestTrustRequestDto>>()

    override suspend fun list(search: String?, page: Long): Result<GuestPaginatedResponseDto> = listResult
    override suspend fun profile(id: Long): Result<GuestProfileDto> = profileResult
    override suspend fun updateGuestTrust(id: Long, request: UpdateGuestTrustRequestDto): Result<GuestDto> {
        updatedTrustCalls.add(id to request)
        return updateTrustResult ?: Result.success(
            sampleGuest.copy(
                vipStatus = request.vipStatus ?: sampleGuest.vipStatus,
                isBlacklisted = request.isBlacklisted ?: sampleGuest.isBlacklisted,
                blacklistReason = request.blacklistReason ?: sampleGuest.blacklistReason,
            ),
        )
    }
}

class FakeShiftsRepository : ShiftsRepository {
    val sampleHandover = ShiftHandoverDto(
        id = 1L,
        shiftDate = "2026-12-15",
        shiftName = "morning",
        category = "vip",
        priority = "high",
        title = "VIP arrival Room 305",
        body = "Prepare fruit basket before 14:00",
        status = "open",
        isPinned = true,
        createdByName = "Reception",
    )
    var listResult: Result<ShiftHandoverListResponseDto> = Result.success(
        ShiftHandoverListResponseDto(items = listOf(sampleHandover), total = 1L),
    )
    val createdHandovers = mutableListOf<CreateHandoverRequestDto>()
    val acknowledgedIds = mutableListOf<Long>()
    val resolvedIds = mutableListOf<Long>()

    override suspend fun listHandovers(
        shiftName: String?,
        status: String?,
        pinnedOnly: Boolean?,
        page: Long,
        pageSize: Long,
    ): Result<ShiftHandoverListResponseDto> = listResult

    override suspend fun createHandover(request: CreateHandoverRequestDto): Result<ShiftHandoverDto> {
        createdHandovers.add(request)
        return Result.success(sampleHandover.copy(id = 2L, title = request.title, body = request.body))
    }

    override suspend fun acknowledgeHandover(id: Long): Result<ShiftHandoverDto> {
        acknowledgedIds.add(id)
        return Result.success(sampleHandover.copy(id = id, status = "acknowledged"))
    }

    override suspend fun resolveHandover(id: Long): Result<ShiftHandoverDto> {
        resolvedIds.add(id)
        return Result.success(sampleHandover.copy(id = id, status = "resolved"))
    }
}

class FakeLostAndFoundRepository : LostAndFoundRepository {
    val sampleItem = LostAndFoundItemDto(
        id = 1L,
        itemCode = "LF-20261215-0001",
        title = "Black Earbuds Case",
        category = "electronics",
        foundLocation = "Room 204",
        foundDate = "2026-12-15",
        status = "stored",
    )
    var listResult: Result<LostAndFoundListResponseDto> = Result.success(
        LostAndFoundListResponseDto(items = listOf(sampleItem), total = 1L),
    )
    var summaryResult: Result<LostAndFoundSummaryDto> = Result.success(
        LostAndFoundSummaryDto(total = 1L, stored = 1L, activeUnclaimed = 1L),
    )
    val createdItems = mutableListOf<CreateLostAndFoundRequestDto>()
    val claimedCalls = mutableListOf<Pair<Long, ClaimLostAndFoundRequestDto>>()
    val shippedCalls = mutableListOf<Pair<Long, ShipLostAndFoundRequestDto>>()
    val disposedCalls = mutableListOf<Pair<Long, String?>>()

    override suspend fun list(status: String?, search: String?, page: Long, pageSize: Long): Result<LostAndFoundListResponseDto> = listResult
    override suspend fun summary(): Result<LostAndFoundSummaryDto> = summaryResult
    override suspend fun create(request: CreateLostAndFoundRequestDto): Result<LostAndFoundItemDto> {
        createdItems.add(request)
        return Result.success(sampleItem.copy(id = 2L, title = request.title))
    }
    override suspend fun claim(id: Long, request: ClaimLostAndFoundRequestDto): Result<LostAndFoundItemDto> {
        claimedCalls.add(id to request)
        return Result.success(sampleItem.copy(id = id, status = "claimed", claimedByName = request.claimedByName))
    }
    override suspend fun ship(id: Long, request: ShipLostAndFoundRequestDto): Result<LostAndFoundItemDto> {
        shippedCalls.add(id to request)
        return Result.success(sampleItem.copy(id = id, status = "shipped", shippingTracking = request.shippingTracking))
    }
    override suspend fun dispose(id: Long, disposalNotes: String?): Result<LostAndFoundItemDto> {
        disposedCalls.add(id to disposalNotes)
        return Result.success(sampleItem.copy(id = id, status = "disposed", disposalNotes = disposalNotes))
    }
}

class FakeConciergeRepository : ConciergeRepository {
    val sampleRequest = GuestServiceRequestDto(
        id = 11L,
        bookingId = 101L,
        roomNumber = "204",
        guestName = "Amina Rahman",
        requestType = "extra_towels",
        priority = "high",
        subject = "Two extra bath towels",
        status = "pending",
    )
    val sampleWakeup = WakeupCallDto(
        id = 22L,
        bookingId = 101L,
        roomNumber = "204",
        guestName = "Amina Rahman",
        scheduledFor = "2026-12-16T06:30:00Z",
        status = "scheduled",
    )
    var requestsResult: Result<ServiceRequestListResponseDto> = Result.success(
        ServiceRequestListResponseDto(items = listOf(sampleRequest), total = 1L),
    )
    var wakeupResult: Result<WakeupCallListResponseDto> = Result.success(
        WakeupCallListResponseDto(items = listOf(sampleWakeup), total = 1L),
    )
    var summaryResult: Result<ConciergeSummaryDto> = Result.success(
        ConciergeSummaryDto(requestsPending = 1L, requestsOpen = 1L, wakeupScheduled = 1L),
    )
    val updatedRequests = mutableListOf<Pair<Long, UpdateServiceRequestInputDto>>()
    val updatedWakeups = mutableListOf<Pair<Long, UpdateWakeupCallInputDto>>()

    override suspend fun listRequests(status: String?, overdueOnly: Boolean?, page: Long, pageSize: Long): Result<ServiceRequestListResponseDto> = requestsResult
    override suspend fun updateRequest(id: Long, request: UpdateServiceRequestInputDto): Result<GuestServiceRequestDto> {
        updatedRequests.add(id to request)
        return Result.success(sampleRequest.copy(id = id, status = request.status ?: sampleRequest.status))
    }
    override suspend fun summary(): Result<ConciergeSummaryDto> = summaryResult
    override suspend fun listWakeupCalls(status: String?, page: Long, pageSize: Long): Result<WakeupCallListResponseDto> = wakeupResult
    override suspend fun updateWakeupCall(id: Long, request: UpdateWakeupCallInputDto): Result<WakeupCallDto> {
        updatedWakeups.add(id to request)
        return Result.success(sampleWakeup.copy(id = id, status = request.status ?: sampleWakeup.status))
    }
}

class FakeUtilitiesRepository : UtilitiesRepository {
    val sampleMeter = UtilityMeterDto(
        id = 10L,
        meterNumber = "EL-MAIN-01",
        name = "Main Electricity Meter",
        utilityType = "electricity",
        unit = "kWh",
        scope = "property",
        latestReadingValue = BigDecimal("14200.50"),
        latestReadingAt = "2026-12-15T08:00:00Z",
    )
    val sampleAnomaly = UtilityMeterReadingDto(
        id = 200L,
        meterId = 10L,
        meterNumber = "EL-MAIN-01",
        meterName = "Main Electricity Meter",
        utilityType = "electricity",
        unit = "kWh",
        scope = "property",
        readingAt = "2026-12-16T06:00:00Z",
        readingValue = BigDecimal("15500.00"),
        previousReading = BigDecimal("14200.50"),
        consumption = BigDecimal("1299.50"),
        estimatedCost = BigDecimal("649.75"),
        isAnomaly = true,
        anomalyReason = "spike_vs_avg",
    )
    val sampleBill = UtilityBillDto(
        id = 300L,
        billCode = "BILL-2026-01",
        utilityType = "electricity",
        providerName = "TNB Power",
        periodStart = "2026-11-01",
        periodEnd = "2026-11-30",
        totalAmount = BigDecimal("1250.00"),
        dueDate = "2026-12-10",
        status = "overdue",
    )
    val sampleAnalytics = UtilityAnalyticsResponseDto(
        months = 3,
        activeMeters = 1L,
        unacknowledgedAnomalies = 1L,
        overdueBillsCount = 1L,
        overdueBillsTotal = BigDecimal("1250.00"),
        totalCost = BigDecimal("4200.00"),
        totalOccupiedNights = 200L,
        cpor = BigDecimal("21.00"),
    )

    var metersResult: Result<List<UtilityMeterDto>> = Result.success(listOf(sampleMeter))
    var readingsResult: Result<List<UtilityMeterReadingDto>> = Result.success(listOf(sampleAnomaly))
    var billsResult: Result<List<UtilityBillDto>> = Result.success(listOf(sampleBill))
    var analyticsResult: Result<UtilityAnalyticsResponseDto> = Result.success(sampleAnalytics)
    var recordReadingResult: Result<UtilityMeterReadingDto>? = null
    var acknowledgeResult: Result<UtilityMeterReadingDto>? = null

    val recordedReadings = mutableListOf<Triple<Long, RecordUtilityReadingRequestDto, String?>>()
    val acknowledgedIds = mutableListOf<Pair<Long, String?>>()

    override suspend fun listMeters(
        utilityType: String?,
        scope: String?,
        isActive: Boolean?,
        search: String?,
    ): Result<List<UtilityMeterDto>> = metersResult

    override suspend fun listReadings(
        meterId: Long?,
        utilityType: String?,
        anomaliesOnly: Boolean?,
        unacknowledgedOnly: Boolean?,
        limit: Int?,
    ): Result<List<UtilityMeterReadingDto>> = readingsResult

    override suspend fun recordReading(
        meterId: Long,
        request: RecordUtilityReadingRequestDto,
        idempotencyKey: String?,
    ): Result<UtilityMeterReadingDto> {
        recordedReadings.add(Triple(meterId, request, idempotencyKey))
        return recordReadingResult ?: Result.success(
            sampleAnomaly.copy(
                id = 201L,
                meterId = meterId,
                readingAt = request.readingAt ?: "2026-12-16T08:00:00Z",
                readingValue = request.readingValue,
                isAnomaly = false,
                anomalyReason = null,
                idempotencyKey = idempotencyKey ?: request.idempotencyKey,
            ),
        )
    }

    override suspend fun acknowledgeReading(readingId: Long, notes: String?): Result<UtilityMeterReadingDto> {
        acknowledgedIds.add(readingId to notes)
        val res = acknowledgeResult ?: Result.success(
            sampleAnomaly.copy(
                id = readingId,
                anomalyAcknowledgedBy = 1L,
                anomalyAcknowledgedAt = "2026-12-16T09:00:00Z",
            ),
        )
        if (res.isSuccess) {
            readingsResult.getOrNull()?.let { cur ->
                readingsResult = Result.success(cur.filterNot { it.id == readingId })
            }
        }
        return res
    }

    override suspend fun listBills(status: String?, utilityType: String?): Result<List<UtilityBillDto>> = billsResult

    override suspend fun analytics(months: Int): Result<UtilityAnalyticsResponseDto> = analyticsResult
}

class FakeEventsRepository : EventsRepository {
    val todayEvent = HotelEventDto(
        id = 1L,
        eventCode = "EVT-20261216-AA01",
        title = "Annual Tech Gala",
        eventType = "banquet",
        venueId = 5L,
        venueCode = "BALL-1",
        venueName = "Grand Ballroom",
        venueLocation = "Level 2",
        startAt = "2026-12-16T10:00:00Z",
        endAt = "2026-12-16T15:00:00Z",
        setupMinutes = 60,
        teardownMinutes = 45,
        expectedAttendees = 180,
        guaranteedAttendees = 160,
        setupStyle = "banquet",
        status = "confirmed",
        organizerName = "Farah Tan",
    )
    val upcomingEvent = HotelEventDto(
        id = 2L,
        eventCode = "EVT-20261218-BB02",
        title = "Leadership Summit",
        eventType = "conference",
        venueId = 6L,
        venueCode = "CONF-A",
        venueName = "Conference Hall A",
        startAt = "2026-12-18T09:00:00Z",
        endAt = "2026-12-18T17:00:00Z",
        setupMinutes = 30,
        teardownMinutes = 30,
        expectedAttendees = 80,
        setupStyle = "theater",
        status = "tentative",
    )
    val sampleTask = EventTaskDto(
        id = 501L,
        eventId = 1L,
        title = "Stage AV soundcheck",
        department = "av",
        dueAt = "2026-12-16T09:00:00Z",
        assignedToName = "Hakim",
        status = "pending",
    )

    var eventsResult: Result<List<HotelEventDto>> = Result.success(listOf(todayEvent, upcomingEvent))
    var summaryResult: Result<EventsSummaryDto> = Result.success(
        EventsSummaryDto(totalEvents = 2L, confirmedEvents = 1L, upcomingEvents = 2L, totalVenues = 3L, activeVenues = 3L),
    )
    var tasksResult: Result<List<EventTaskDto>> = Result.success(listOf(sampleTask))
    var updateTaskResult: Result<EventTaskDto>? = null
    val updatedTasks = mutableListOf<Triple<Long, Long, UpdateEventTaskRequestDto>>()

    override suspend fun listEvents(status: String?, search: String?): Result<List<HotelEventDto>> = eventsResult
    override suspend fun summary(): Result<EventsSummaryDto> = summaryResult
    override suspend fun getEvent(id: Long): Result<HotelEventDto> = Result.success(todayEvent.copy(id = id))
    override suspend fun listTasks(eventId: Long): Result<List<EventTaskDto>> = tasksResult
    override suspend fun updateTask(
        eventId: Long,
        taskId: Long,
        request: UpdateEventTaskRequestDto,
    ): Result<EventTaskDto> {
        updatedTasks.add(Triple(eventId, taskId, request))
        return updateTaskResult ?: Result.success(
            sampleTask.copy(id = taskId, eventId = eventId, status = request.status ?: sampleTask.status),
        )
    }
}
