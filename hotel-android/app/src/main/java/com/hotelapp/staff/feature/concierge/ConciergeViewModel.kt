package com.hotelapp.staff.feature.concierge

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.network.RealtimeSocketClient
import com.hotelapp.staff.core.sync.OfflineOpsCoordinator
import com.hotelapp.staff.data.dto.ConciergeSummaryDto
import com.hotelapp.staff.data.dto.GuestServiceRequestDto
import com.hotelapp.staff.data.dto.ServiceRequestListResponseDto
import com.hotelapp.staff.data.dto.UpdateServiceRequestInputDto
import com.hotelapp.staff.data.dto.UpdateWakeupCallInputDto
import com.hotelapp.staff.data.dto.WakeupCallDto
import com.hotelapp.staff.data.dto.WakeupCallListResponseDto
import com.hotelapp.staff.data.repository.ConciergeRepository
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable

enum class ConciergeTab { REQUESTS, WAKEUP_CALLS }

sealed interface ConciergeEffect {
    data class ShowMessage(val message: String, val isError: Boolean = false) : ConciergeEffect
}

@Serializable
data class ConciergeCachedSnapshot(
    val requests: ServiceRequestListResponseDto = ServiceRequestListResponseDto(),
    val wakeupCalls: WakeupCallListResponseDto = WakeupCallListResponseDto(),
    val summary: ConciergeSummaryDto = ConciergeSummaryDto(),
)

data class ConciergeUiState(
    val tab: ConciergeTab = ConciergeTab.REQUESTS,
    val requestFilter: String = "all",
    val wakeupFilter: String = "all",
    val isLoading: Boolean = true,
    val isRefreshing: Boolean = false,
    val isShowingCachedData: Boolean = false,
    val isMutating: Boolean = false,
    val requests: List<GuestServiceRequestDto> = emptyList(),
    val requestsTotal: Long = 0,
    val wakeupCalls: List<WakeupCallDto> = emptyList(),
    val wakeupTotal: Long = 0,
    val summary: ConciergeSummaryDto = ConciergeSummaryDto(),
    val error: String? = null,
)

class ConciergeViewModel(
    private val session: StaffSession,
    private val repository: ConciergeRepository,
    realtimeSocketClient: RealtimeSocketClient? = null,
    private val offlineOps: OfflineOpsCoordinator? = null,
    private val sessionProvider: () -> StaffSession = { session },
) : ViewModel() {

    private val _uiState = MutableStateFlow(ConciergeUiState())
    val uiState: StateFlow<ConciergeUiState> = _uiState.asStateFlow()

    private val _effects = Channel<ConciergeEffect>(Channel.BUFFERED)
    val effects = _effects.receiveAsFlow()

    private var refreshJob: Job? = null

    init {
        refresh()
        if (realtimeSocketClient != null) {
            viewModelScope.launch {
                realtimeSocketClient.domainEvents.collect { domain ->
                    if (domain == "bookings" || domain == "concierge") {
                        refresh(silent = true)
                    }
                }
            }
        }
    }

    fun setTab(tab: ConciergeTab) {
        _uiState.update { it.copy(tab = tab) }
    }

    fun setRequestFilter(filter: String) {
        if (_uiState.value.requestFilter == filter) return
        _uiState.update { it.copy(requestFilter = filter, requests = emptyList(), isShowingCachedData = false) }
        refresh()
    }

    fun setWakeupFilter(filter: String) {
        if (_uiState.value.wakeupFilter == filter) return
        _uiState.update { it.copy(wakeupFilter = filter, wakeupCalls = emptyList(), isShowingCachedData = false) }
        refresh()
    }

    fun refresh(silent: Boolean = false) {
        refreshJob?.cancel()
        refreshJob = viewModelScope.launch {
            val s = _uiState.value
            val reqFilter = s.requestFilter
            val wakeFilter = s.wakeupFilter
            if (!silent) {
                _uiState.update {
                    val hasAny = it.requests.isNotEmpty() || it.wakeupCalls.isNotEmpty()
                    it.copy(
                        isLoading = !hasAny,
                        isRefreshing = hasAny,
                        error = null,
                    )
                }
            }
            coroutineScope {
                val reqDef = async {
                    repository.listRequests(
                        status = reqFilter,
                        overdueOnly = if (reqFilter == "overdue") true else null,
                    )
                }
                val wakeDef = async { repository.listWakeupCalls(status = wakeFilter) }
                val sumDef = async { repository.summary().getOrNull() }

                val reqRes = reqDef.await()
                val wakeRes = wakeDef.await()
                val sumRes = sumDef.await()

                val anySuccess = reqRes.isSuccess || wakeRes.isSuccess
                val bothFailed = reqRes.isFailure && wakeRes.isFailure

                if (anySuccess) {
                    val cur = _uiState.value
                    val nextReq = reqRes.getOrNull() ?: ServiceRequestListResponseDto(items = cur.requests, total = cur.requestsTotal)
                    val nextWake = wakeRes.getOrNull() ?: WakeupCallListResponseDto(items = cur.wakeupCalls, total = cur.wakeupTotal)
                    val nextSum = sumRes ?: cur.summary
                    offlineOps?.saveCache(
                        cacheKeyFor(reqFilter, wakeFilter),
                        ConciergeCachedSnapshot.serializer(),
                        ConciergeCachedSnapshot(requests = nextReq, wakeupCalls = nextWake, summary = nextSum),
                    )
                }

                val cached = if (bothFailed && _uiState.value.requests.isEmpty() && _uiState.value.wakeupCalls.isEmpty()) {
                    offlineOps?.loadCache(cacheKeyFor(reqFilter, wakeFilter), ConciergeCachedSnapshot.serializer())
                } else null

                val firstError = reqRes.exceptionOrNull() ?: wakeRes.exceptionOrNull()
                _uiState.update { cur ->
                    if (cur.requestFilter != reqFilter || cur.wakeupFilter != wakeFilter) {
                        return@update cur.copy(isLoading = false, isRefreshing = false)
                    }
                    if (cached != null) {
                        cur.copy(
                            isLoading = false,
                            isRefreshing = false,
                            isShowingCachedData = true,
                            requests = cached.requests.items,
                            requestsTotal = cached.requests.total,
                            wakeupCalls = cached.wakeupCalls.items,
                            wakeupTotal = cached.wakeupCalls.total,
                            summary = cached.summary,
                            error = null,
                        )
                    } else {
                        val nextReqs = reqRes.getOrNull()?.items ?: cur.requests
                        val nextWakes = wakeRes.getOrNull()?.items ?: cur.wakeupCalls
                        cur.copy(
                            isLoading = false,
                            isRefreshing = false,
                            isShowingCachedData = if (anySuccess) false else cur.isShowingCachedData,
                            requests = nextReqs,
                            requestsTotal = reqRes.getOrNull()?.total ?: cur.requestsTotal,
                            wakeupCalls = nextWakes,
                            wakeupTotal = wakeRes.getOrNull()?.total ?: cur.wakeupTotal,
                            summary = sumRes ?: cur.summary,
                            error = if (bothFailed && nextReqs.isEmpty() && nextWakes.isEmpty()) {
                                firstError?.message ?: "Unable to load concierge board."
                            } else {
                                null
                            },
                        )
                    }
                }
            }
        }
    }

    fun updateRequestStatus(id: Long, status: String, staffNotes: String? = null) {
        if (!sessionProvider().hasAnyPermission("bookings:update", "housekeeping:update", "bookings:manage", "housekeeping:manage")) {
            _effects.trySend(ConciergeEffect.ShowMessage("Permission denied.", isError = true))
            return
        }
        if (_uiState.value.isMutating) return
        _uiState.update { it.copy(isMutating = true) }
        viewModelScope.launch {
            repository.updateRequest(
                id,
                UpdateServiceRequestInputDto(
                    status = status,
                    staffNotes = staffNotes?.trim()?.takeIf { it.isNotEmpty() },
                ),
            ).onSuccess { updated ->
                _uiState.update { cur ->
                    cur.copy(
                        isMutating = false,
                        requests = cur.requests.map { if (it.id == id) updated else it },
                    )
                }
                _effects.trySend(ConciergeEffect.ShowMessage("Request updated to ${status.replace('_', ' ')}."))
                refresh(silent = true)
            }.onFailure { err ->
                _uiState.update { it.copy(isMutating = false) }
                _effects.trySend(ConciergeEffect.ShowMessage(err.message ?: "Failed to update request.", isError = true))
            }
        }
    }

    fun updateWakeupStatus(id: Long, status: String, notes: String? = null) {
        if (!sessionProvider().hasAnyPermission("bookings:update", "bookings:manage")) {
            _effects.trySend(ConciergeEffect.ShowMessage("Permission denied.", isError = true))
            return
        }
        if (_uiState.value.isMutating) return
        _uiState.update { it.copy(isMutating = true) }
        viewModelScope.launch {
            repository.updateWakeupCall(
                id,
                UpdateWakeupCallInputDto(
                    status = status,
                    notes = notes?.trim()?.takeIf { it.isNotEmpty() },
                ),
            ).onSuccess { updated ->
                _uiState.update { cur ->
                    cur.copy(
                        isMutating = false,
                        wakeupCalls = cur.wakeupCalls.map { if (it.id == id) updated else it },
                    )
                }
                _effects.trySend(ConciergeEffect.ShowMessage("Wake-up call updated to ${status.replace('_', ' ')}."))
                refresh(silent = true)
            }.onFailure { err ->
                _uiState.update { it.copy(isMutating = false) }
                _effects.trySend(ConciergeEffect.ShowMessage(err.message ?: "Failed to update wake-up call.", isError = true))
            }
        }
    }

    private fun cacheKeyFor(reqFilter: String, wakeFilter: String): String =
        "concierge_${reqFilter}_${wakeFilter}"
}
