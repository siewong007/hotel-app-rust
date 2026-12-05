package com.hotelapp.staff.feature.support

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.network.ApiException
import com.hotelapp.staff.core.network.RealtimeSocketClient
import com.hotelapp.staff.data.dto.SupportActionRequestDto
import com.hotelapp.staff.data.dto.SupportAgentDto
import com.hotelapp.staff.data.dto.SupportConversationDetailDto
import com.hotelapp.staff.data.dto.SupportConversationSummaryDto
import com.hotelapp.staff.data.dto.SupportMessageRequestDto
import com.hotelapp.staff.data.dto.SupportQueueMetricsDto
import com.hotelapp.staff.data.repository.SupportRepository
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import java.util.UUID

data class SupportUiState(
    val isLoading: Boolean = true,
    val isRefreshing: Boolean = false,
    val items: List<SupportConversationSummaryDto> = emptyList(),
    val metrics: SupportQueueMetricsDto = SupportQueueMetricsDto(),
    val queueFilter: String = "all",
    val statusFilter: String = "open",
    val searchQuery: String = "",
    val selectedDetail: SupportConversationDetailDto? = null,
    val isLoadingDetail: Boolean = false,
    val agents: List<SupportAgentDto> = emptyList(),
    val isSubmitting: Boolean = false,
    val error: String? = null,
    val detailError: String? = null,
    val conflictBanner: String? = null,
    val actionNotice: String? = null,
)

class SupportViewModel(
    session: StaffSession,
    private val repository: SupportRepository,
    realtimeSocketClient: RealtimeSocketClient? = null,
    initialConversationId: Long? = null,
    private val sessionProvider: () -> StaffSession = { session },
) : ViewModel() {

    private val _uiState = MutableStateFlow(SupportUiState())
    val uiState: StateFlow<SupportUiState> = _uiState.asStateFlow()

    private var refreshJob: Job? = null
    private var detailJob: Job? = null
    private var searchDebounceJob: Job? = null

    init {
        refresh()
        if (sessionProvider().hasAnyPermission("support:assign", "support:manage")) {
            viewModelScope.launch {
                repository.agents().onSuccess { list ->
                    _uiState.update { it.copy(agents = list) }
                }
            }
        }
        if (initialConversationId != null && initialConversationId > 0L) {
            openConversation(initialConversationId)
        }
        if (realtimeSocketClient != null) {
            viewModelScope.launch {
                realtimeSocketClient.domainEvents.collect { domain ->
                    if (domain == "support") {
                        refresh(silent = true)
                        _uiState.value.selectedDetail?.conversation?.id?.let { openId ->
                            reloadConversationSilently(openId)
                        }
                    }
                }
            }
        }
    }

    fun refresh(silent: Boolean = false) {
        refreshJob?.cancel()
        refreshJob = viewModelScope.launch {
            if (!silent) {
                _uiState.update {
                    it.copy(
                        isLoading = it.items.isEmpty(),
                        isRefreshing = it.items.isNotEmpty(),
                        error = null,
                    )
                }
            }
            val current = _uiState.value
            val apiStatus = when (current.statusFilter) {
                "waiting_for_staff" -> "waiting_for_staff"
                else -> current.statusFilter
            }
            repository.list(
                queue = current.queueFilter.takeUnless { it == "all" },
                status = apiStatus.takeUnless { it == "all" },
                search = current.searchQuery.trim().takeIf { it.isNotBlank() },
            ).onSuccess { resp ->
                _uiState.update {
                    it.copy(
                        isLoading = false,
                        isRefreshing = false,
                        items = resp.items,
                        metrics = resp.metrics,
                        error = null,
                    )
                }
            }.onFailure { err ->
                _uiState.update {
                    it.copy(
                        isLoading = false,
                        isRefreshing = false,
                        error = if (it.items.isEmpty() || !silent) {
                            err.message ?: "Unable to load support inbox."
                        } else {
                            it.error
                        },
                    )
                }
            }
        }
    }

    fun setQueueFilter(queue: String) {
        if (_uiState.value.queueFilter == queue) return
        _uiState.update { it.copy(queueFilter = queue) }
        refresh()
    }

    fun setStatusFilter(status: String) {
        if (_uiState.value.statusFilter == status) return
        _uiState.update { it.copy(statusFilter = status) }
        refresh()
    }

    fun setSearchQuery(query: String) {
        _uiState.update { it.copy(searchQuery = query) }
        searchDebounceJob?.cancel()
        searchDebounceJob = viewModelScope.launch {
            delay(250)
            refresh()
        }
    }

    fun openConversation(id: Long) {
        detailJob?.cancel()
        detailJob = viewModelScope.launch {
            _uiState.update {
                it.copy(
                    isLoadingDetail = true,
                    detailError = null,
                    conflictBanner = null,
                    actionNotice = null,
                )
            }
            repository.detail(id)
                .onSuccess { detail ->
                    _uiState.update {
                        it.copy(
                            isLoadingDetail = false,
                            selectedDetail = detail,
                            detailError = null,
                        )
                    }
                    refresh(silent = true)
                }
                .onFailure { err ->
                    _uiState.update {
                        it.copy(
                            isLoadingDetail = false,
                            detailError = err.message ?: "Unable to load conversation.",
                        )
                    }
                }
        }
    }

    fun closeConversation() {
        detailJob?.cancel()
        _uiState.update {
            it.copy(
                selectedDetail = null,
                isLoadingDetail = false,
                detailError = null,
                conflictBanner = null,
                actionNotice = null,
            )
        }
    }

    fun clearConflictBanner() {
        _uiState.update { it.copy(conflictBanner = null) }
    }

    fun clearDetailError() {
        _uiState.update { it.copy(detailError = null) }
    }

    fun clearNotice() {
        _uiState.update { it.copy(actionNotice = null) }
    }

    fun sendMessage(body: String, onSuccess: () -> Unit = {}) {
        val current = _uiState.value.selectedDetail ?: return
        if (!sessionProvider().hasPermission("support:write")) {
            _uiState.update { it.copy(detailError = "Your role lacks permission to reply to guest support threads.") }
            return
        }
        val trimmed = body.trim()
        if (trimmed.isEmpty() || _uiState.value.isSubmitting) return

        val convId = current.conversation.id
        val expectedVersion = current.conversation.version
        _uiState.update { it.copy(isSubmitting = true, detailError = null, conflictBanner = null) }
        viewModelScope.launch {
            repository.sendMessage(
                id = convId,
                request = SupportMessageRequestDto(
                    message = trimmed,
                    clientMessageId = UUID.randomUUID().toString(),
                    expectedVersion = expectedVersion,
                ),
            ).onSuccess { updated ->
                _uiState.update {
                    it.copy(
                        isSubmitting = false,
                        selectedDetail = updated,
                        detailError = null,
                        conflictBanner = null,
                        actionNotice = "Reply sent.",
                    )
                }
                refresh(silent = true)
                onSuccess()
            }.onFailure { err ->
                handleMutationFailure(
                    convId = convId,
                    err = err,
                    fallbackMsg = "Failed to send message.",
                )
            }
        }
    }

    fun applyAction(
        action: String,
        assigneeId: Long? = null,
        priority: String? = null,
        reason: String? = null,
        resolutionSummary: String? = null,
        onSuccess: () -> Unit = {},
    ) {
        val current = _uiState.value.selectedDetail ?: return
        val activeSession = sessionProvider()
        val requiredPermission = when (action.lowercase()) {
            "claim", "assign", "release" -> "support:assign"
            "resolve", "add_internal_note" -> "support:write"
            "escalate" -> "support:escalate"
            "set_priority", "close", "reopen" -> "support:manage"
            else -> "support:write"
        }
        if (!activeSession.hasPermission(requiredPermission)) {
            _uiState.update { it.copy(detailError = "Permission $requiredPermission is required for this action.") }
            return
        }
        if (_uiState.value.isSubmitting) return

        val convId = current.conversation.id
        val expectedVersion = current.conversation.version
        _uiState.update { it.copy(isSubmitting = true, detailError = null, conflictBanner = null) }
        viewModelScope.launch {
            repository.applyAction(
                id = convId,
                request = SupportActionRequestDto(
                    action = action,
                    expectedVersion = expectedVersion,
                    assigneeId = assigneeId,
                    priority = priority,
                    reason = reason?.trim()?.takeIf { it.isNotEmpty() },
                    resolutionSummary = resolutionSummary?.trim()?.takeIf { it.isNotEmpty() },
                    clientActionId = UUID.randomUUID().toString(),
                ),
            ).onSuccess { updated ->
                val verb = when (action.lowercase()) {
                    "claim" -> "Conversation claimed."
                    "release" -> "Conversation released."
                    "assign" -> "Conversation assigned."
                    "resolve" -> "Conversation resolved."
                    "escalate" -> "Conversation escalated."
                    "close" -> "Conversation closed."
                    "reopen" -> "Conversation reopened."
                    else -> "Action applied."
                }
                _uiState.update {
                    it.copy(
                        isSubmitting = false,
                        selectedDetail = updated,
                        detailError = null,
                        conflictBanner = null,
                        actionNotice = verb,
                    )
                }
                refresh(silent = true)
                onSuccess()
            }.onFailure { err ->
                handleMutationFailure(
                    convId = convId,
                    err = err,
                    fallbackMsg = "Unable to apply action.",
                )
            }
        }
    }

    private suspend fun handleMutationFailure(
        convId: Long,
        err: Throwable,
        fallbackMsg: String,
    ) {
        if ((err as? ApiException)?.statusCode == 409) {
            val reloaded = repository.detail(convId).getOrNull()
            _uiState.update {
                it.copy(
                    isSubmitting = false,
                    selectedDetail = reloaded ?: it.selectedDetail,
                    conflictBanner = CONFLICT_MESSAGE,
                    detailError = null,
                )
            }
            refresh(silent = true)
        } else {
            _uiState.update {
                it.copy(
                    isSubmitting = false,
                    detailError = err.message ?: fallbackMsg,
                )
            }
        }
    }

    private suspend fun reloadConversationSilently(convId: Long) {
        repository.detail(convId).onSuccess { updated ->
            _uiState.update { state ->
                if (state.selectedDetail?.conversation?.id == convId) {
                    state.copy(selectedDetail = updated)
                } else {
                    state
                }
            }
        }
    }

    companion object {
        const val CONFLICT_MESSAGE =
            "This conversation was updated elsewhere. Latest messages and status have been loaded."
    }
}
