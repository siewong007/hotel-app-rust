package com.hotelapp.staff.data.api

import com.hotelapp.staff.data.dto.SupportActionRequestDto
import com.hotelapp.staff.data.dto.SupportAgentDto
import com.hotelapp.staff.data.dto.SupportConversationDetailDto
import com.hotelapp.staff.data.dto.SupportConversationListResponseDto
import com.hotelapp.staff.data.dto.SupportMessageRequestDto
import retrofit2.http.Body
import retrofit2.http.GET
import retrofit2.http.POST
import retrofit2.http.Path
import retrofit2.http.Query

interface SupportApi {
    @GET("/api/support/conversations")
    suspend fun list(
        @Query("queue") queue: String? = null,
        @Query("status") status: String? = null,
        @Query("priority") priority: String? = null,
        @Query("search") search: String? = null,
        @Query("page") page: Long = 1,
        @Query("page_size") pageSize: Long = 25,
    ): SupportConversationListResponseDto

    @GET("/api/support/conversations/{id}")
    suspend fun detail(@Path("id") id: Long): SupportConversationDetailDto

    @GET("/api/support/agents")
    suspend fun agents(): List<SupportAgentDto>

    @POST("/api/support/conversations/{id}/messages")
    suspend fun sendMessage(
        @Path("id") id: Long,
        @Body body: SupportMessageRequestDto,
    ): SupportConversationDetailDto

    @POST("/api/support/conversations/{id}/actions")
    suspend fun applyAction(
        @Path("id") id: Long,
        @Body body: SupportActionRequestDto,
    ): SupportConversationDetailDto
}
