package com.hotelapp.staff.data.api

import com.hotelapp.staff.data.dto.AddBookingServiceRequestDto
import com.hotelapp.staff.data.dto.BookingBoardSummaryDto
import com.hotelapp.staff.data.dto.BookingCancellationRequestDto
import com.hotelapp.staff.data.dto.BookingDto
import com.hotelapp.staff.data.dto.BookingServiceItemDto
import com.hotelapp.staff.data.dto.BookingServicesResponseDto
import com.hotelapp.staff.data.dto.BookingStatusUpdateDto
import com.hotelapp.staff.data.dto.BookingTimelineEntryDto
import com.hotelapp.staff.data.dto.BookingWithDetailsDto
import com.hotelapp.staff.data.dto.CheckInAdvisoryDto
import com.hotelapp.staff.data.dto.CheckInRequestDto
import com.hotelapp.staff.data.dto.CreateBookingRequestDto
import com.hotelapp.staff.data.dto.CreateGroupBookingRequestDto
import com.hotelapp.staff.data.dto.GroupActionRequestDto
import com.hotelapp.staff.data.dto.GroupActionResultDto
import com.hotelapp.staff.data.dto.GroupBookingResponseDto
import com.hotelapp.staff.data.dto.GroupPayRequestDto
import com.hotelapp.staff.data.dto.NewReservationsResponseDto
import com.hotelapp.staff.data.dto.PaginatedResponseDto
import com.hotelapp.staff.data.dto.ReleaseBookingRequestDto
import com.hotelapp.staff.data.dto.ServiceCatalogItemDto
import com.hotelapp.staff.data.dto.VoidBookingServiceRequestDto
import kotlinx.serialization.json.JsonElement
import retrofit2.http.Body
import retrofit2.http.GET
import retrofit2.http.PATCH
import retrofit2.http.POST
import retrofit2.http.Path
import retrofit2.http.Query

interface BookingsApi {
    @GET("/api/bookings/summary")
    suspend fun summary(): BookingBoardSummaryDto

    @GET("/api/bookings/new-reservations")
    suspend fun newReservations(): NewReservationsResponseDto

    @GET("/api/bookings")
    suspend fun list(
        @Query("page") page: Long = 1,
        @Query("page_size") pageSize: Long = 25,
        @Query("search") search: String? = null,
        @Query("status") status: String? = null,
        @Query("view") view: String? = null,
    ): PaginatedResponseDto<BookingWithDetailsDto>

    @POST("/api/bookings")
    suspend fun create(@Body body: CreateBookingRequestDto): BookingDto

    @POST("/api/bookings/group")
    suspend fun createGroup(@Body body: CreateGroupBookingRequestDto): GroupBookingResponseDto

    @GET("/api/bookings/{id}")
    suspend fun get(@Path("id") id: Long): BookingWithDetailsDto

    @GET("/api/bookings/{id}/timeline")
    suspend fun timeline(@Path("id") id: Long): List<BookingTimelineEntryDto>

    @GET("/api/bookings/{id}/checkin-advisory")
    suspend fun checkinAdvisory(@Path("id") id: Long): CheckInAdvisoryDto

    @POST("/api/bookings/{id}/checkin")
    suspend fun checkIn(
        @Path("id") id: Long,
        @Body request: CheckInRequestDto = CheckInRequestDto(),
    ): BookingDto

    @PATCH("/api/bookings/{id}")
    suspend fun updateStatus(
        @Path("id") id: Long,
        @Body body: BookingStatusUpdateDto,
    ): BookingDto

    @POST("/api/bookings/void")
    suspend fun voidBooking(@Body body: BookingCancellationRequestDto): JsonElement

    @POST("/api/bookings/{id}/release")
    suspend fun releaseBooking(
        @Path("id") id: Long,
        @Body body: ReleaseBookingRequestDto,
    ): JsonElement

    @GET("/api/bookings/{id}/group")
    suspend fun bookingGroup(@Path("id") id: Long): JsonElement

    @POST("/api/bookings/{id}/reactivate")
    suspend fun reactivate(@Path("id") id: Long): BookingDto

    @POST("/api/bookings/{id}/group/reactivate")
    suspend fun groupReactivate(@Path("id") id: Long): JsonElement

    @POST("/api/bookings/{id}/group/pay")
    suspend fun groupPay(
        @Path("id") id: Long,
        @Body body: GroupPayRequestDto,
    ): JsonElement

    @POST("/api/bookings/{id}/group/checkin")
    suspend fun groupCheckIn(@Path("id") id: Long): GroupActionResultDto

    @POST("/api/bookings/{id}/group/checkout")
    suspend fun groupCheckOut(@Path("id") id: Long): GroupActionResultDto

    @POST("/api/bookings/{id}/group/cancel")
    suspend fun groupCancel(
        @Path("id") id: Long,
        @Body body: GroupActionRequestDto = GroupActionRequestDto(),
    ): GroupActionResultDto

    @GET("/api/services")
    suspend fun listServices(
        @Query("active_only") activeOnly: Boolean = true,
    ): List<ServiceCatalogItemDto>

    @GET("/api/bookings/{id}/services")
    suspend fun bookingServices(@Path("id") bookingId: Long): BookingServicesResponseDto

    @POST("/api/bookings/{id}/services")
    suspend fun addBookingService(
        @Path("id") bookingId: Long,
        @Body body: AddBookingServiceRequestDto,
    ): BookingServiceItemDto

    @POST("/api/bookings/{id}/services/{itemId}/void")
    suspend fun voidBookingService(
        @Path("id") bookingId: Long,
        @Path("itemId") itemId: String,
        @Body body: VoidBookingServiceRequestDto,
    ): BookingServiceItemDto
}
