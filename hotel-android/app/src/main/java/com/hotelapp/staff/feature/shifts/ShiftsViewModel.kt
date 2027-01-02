package com.hotelapp.staff.feature.shifts

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.network.RealtimeSocketClient
import com.hotelapp.staff.core.sync.OfflineOpsCoordinator
import com.hotelapp.staff.data.dto.CreateHandoverRequestDto
import com.hotelapp.staff.data.dto.ShiftHandoverDto
import com.hotelapp.staff.data.dto.ShiftHandoverListResponseDto
import com.hotelapp.staff.data.repository.ShiftsRepository
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

sealed interface ShiftsEffect {
    data class ShowMessage(val message: String, val isError: Boolean = false) : ShiftsEffect
}

data class ShiftsUiState(
    val statusFilter: String = "all",
    val shiftFilter: String = "all",
    val pinnedOnly: Boolean = false,
    val isLoading: Boolean = true,
    val isRefreshing: Boolean = false,
    val isLoadingMore: Boolean = false,
    val isShowingCachedData: Boolean = false,
    val isMutating: Boolean = false,
    val hasMore: Boolean = true,
    val hasLoadedOnce: Boolean = false,
    val items: List<ShiftHandoverDto> = emptyList(),
    val page: Long = 1,
    val total: Long = 0,
    val error: String? = null,
    val sheetError: String? = null,
)

class ShiftsViewModel(
    private val session: StaffSession,
    private val repository: ShiftsRepository,
    realtimeSocketClient: RealtimeSocketClient? = null,
    private val offlineOps: OfflineOpsCoordinator? = null,
    private val sessionProvider: () -> StaffSession = { session },
) : ViewModel() {

    private val _uiState = MutableStateFlow(ShiftsUiState())
    val uiState: StateFlow<ShiftsUiState> = _uiState.asStateFlow()

    private val _effects = Channel<ShiftsEffect>(Channel.BUFFERED)
    val effects = _effects.receiveAsFlow()

    private var loadJob: Job? = null
    private var loadMoreJob: Job? = null

    init {
        refresh()
        if (realtimeSocketClient != null) {
            viewModelScope.launch {
                realtimeSocketClient.domainEvents.collect { domain ->
                    if (domain == "bookings" || domain == "shifts") {
                        refresh(silent = true)
                    }
                }
            }
        }
    }

    fun setStatusFilter(status: String) {
        if (_uiState.value.statusFilter == status) return
        _uiState.update {
            it.copy(
                statusFilter = status,
                items = emptyList(),
                page = 1,
                total = 0,
                hasMore = true,
                hasLoadedOnce = false,
                isShowingCachedData = false,
            )
        }
        refresh()
    }

    fun setShiftFilter(shift: String) {
        if (_uiState.value.shiftFilter == shift) return
        _uiState.update {
            it.copy(
                shiftFilter = shift,
                items = emptyList(),
                page = 1,
                total = 0,
                hasMore = true,
                hasLoadedOnce = false,
                isShowingCachedData = false,
            )
        }
        refresh()
    }

    fun togglePinnedOnly() {
        _uiState.update {
            it.copy(
                pinnedOnly = !it.pinnedOnly,
                items = emptyList(),
                page = 1,
                total = 0,
                hasMore = true,
                hasLoadedOnce = false,
                isShowingCachedData = false,
            )
        }
        refresh()
    }

    fun clearSheetError() {
        _uiState.update { it.copy(sheetError = null) }
    }

    fun refresh(silent: Boolean = false) {
        loadMoreJob?.cancel()
        load(page = 1, replace = true, silent = silent)
    }

    fun loadMore() {
        val s = _uiState.value
        if (!s.hasMore || s.isLoadingMore || s.items.size >= s.total) return
        load(page = s.page + 1, replace = false, silent = false)
    }

    fun createHandover(
        shiftName: String,
        category: String,
        priority: String,
        title: String,
        body: String,
        isPinned: Boolean,
        onSuccess: () -> Unit,
    ) {
        if (!sessionProvider().hasAnyPermission("bookings:update", "bookings:manage")) {
            _uiState.update { it.copy(sheetError = "Your role lacks permission to log shift handovers.") }
            return
        }
        if (_uiState.value.isMutating) return
        val cleanTitle = title.trim()
        val cleanBody = body.trim()
        if (cleanTitle.isEmpty() || cleanBody.isEmpty()) {
            _uiState.update { it.copy(sheetError = "Title and handover notes are required.") }
            return
        }
        _uiState.update { it.copy(isMutating = true, sheetError = null) }
        viewModelScope.launch {
            repository.createHandover(
                CreateHandoverRequestDto(
                    shiftName = shiftName,
                    category = category,
                    priority = priority,
                    title = cleanTitle,
                    body = cleanBody,
                    isPinned = isPinned,
                ),
            ).onSuccess {
                _uiState.update { it.copy(isMutating = false, sheetError = null) }
                _effects.trySend(ShiftsEffect.ShowMessage("Shift handover logged."))
                onSuccess()
                refresh(silent = true)
            }.onFailure { err ->
                _uiState.update { it.copy(isMutating = false, sheetError = err.message ?: "Unable to log handover.") }
            }
        }
    }

    fun acknowledge(id: Long) {
        if (!sessionProvider().hasAnyPermission("bookings:update", "bookings:manage")) {
            _effects.trySend(ShiftsEffect.ShowMessage("Permission denied.", isError = true))
            return
        }
        if (_uiState.value.isMutating) return
        _uiState.update { it.copy(isMutating = true) }
        viewModelScope.launch {
            repository.acknowledgeHandover(id)
                .onSuccess { updated ->
                    _uiState.update { cur ->
                        cur.copy(
                            isMutating = false,
                            items = cur.items.map { if (it.id == id) updated else it },
                        )
                    }
                    _effects.trySend(ShiftsEffect.ShowMessage("Handover acknowledged."))
                }
                .onFailure { err ->
                    _uiState.update { it.copy(isMutating = false) }
                    _effects.trySend(ShiftsEffect.ShowMessage(err.message ?: "Unable to acknowledge.", isError = true))
                }
        }
    }

    fun resolve(id: Long) {
        if (!sessionProvider().hasAnyPermission("bookings:update", "bookings:manage")) {
            _effects.trySend(ShiftsEffect.ShowMessage("Permission denied.", isError = true))
            return
        }
        if (_uiState.value.isMutating) return
        _uiState.update { it.copy(isMutating = true) }
        viewModelScope.launch {
            repository.resolveHandover(id)
                .onSuccess { updated ->
                    _uiState.update { cur ->
                        cur.copy(
                            isMutating = false,
                            items = cur.items.map { if (it.id == id) updated else it },
                        )
                    }
                    _effects.trySend(ShiftsEffect.ShowMessage("Handover resolved."))
                }
                .onFailure { err ->
                    _uiState.update { it.copy(isMutating = false) }
                    _effects.trySend(ShiftsEffect.ShowMessage(err.message ?: "Unable to resolve.", isError = true))
                }
        }
    }

    private fun load(page: Long, replace: Boolean, silent: Boolean) {
        if (replace) {
            loadJob?.cancel()
            loadMoreJob?.cancel()
        } else {
            loadMoreJob?.cancel()
        }
        val launched = viewModelScope.launch {
            val s = _uiState.value
            val statusAtDispatch = s.statusFilter
            val shiftAtDispatch = s.shiftFilter
            val pinnedAtDispatch = s.pinnedOnly
            _uiState.update {
                if (silent) it else it.copy(
                    isLoading = replace && it.items.isEmpty(),
                    isRefreshing = replace && it.items.isNotEmpty(),
                    isLoadingMore = !replace,
                    error = null,
                )
            }
            repository.listHandovers(
                shiftName = shiftAtDispatch,
                status = statusAtDispatch,
                pinnedOnly = if (pinnedAtDispatch) true else null,
                page = page,
            ).onSuccess { res ->
                if (page == 1L) {
                    offlineOps?.saveCache(cacheKeyFor(statusAtDispatch, shiftAtDispatch, pinnedAtDispatch), ShiftHandoverListResponseDto.serializer(), res)
                }
                _uiState.update { cur ->
                    if (cur.statusFilter != statusAtDispatch || cur.shiftFilter != shiftAtDispatch || cur.pinnedOnly != pinnedAtDispatch) {
                        return@update cur.copy(isLoading = false, isRefreshing = false, isLoadingMore = false)
                    }
                    val merged = if (replace) res.items else (cur.items + res.items).distinctBy { it.id }
                    val more = res.items.isNotEmpty() && merged.size < res.total && (replace || merged.size > cur.items.size)
                    cur.copy(
                        isLoading = false,
                        isRefreshing = false,
                        isLoadingMore = false,
                        isShowingCachedData = false,
                        hasMore = more,
                        hasLoadedOnce = true,
                        items = merged,
                        page = res.page,
                        total = res.total,
                        error = null,
                    )
                }
            }.onFailure { err ->
                val cached = if (replace && _uiState.value.items.isEmpty()) {
                    offlineOps?.loadCache(cacheKeyFor(statusAtDispatch, shiftAtDispatch, pinnedAtDispatch), ShiftHandoverListResponseDto.serializer())
                } else null
                _uiState.update { cur ->
                    if (cur.statusFilter != statusAtDispatch || cur.shiftFilter != shiftAtDispatch || cur.pinnedOnly != pinnedAtDispatch) {
                        return@update cur.copy(isLoading = false, isRefreshing = false, isLoadingMore = false)
                    }
                    if (cached != null) {
                        cur.copy(
                            isLoading = false,
                            isRefreshing = false,
                            isLoadingMore = false,
                            isShowingCachedData = true,
                            hasMore = false,
                            hasLoadedOnce = true,
                            items = cached.items,
                            page = cached.page,
                            total = cached.total,
                            error = null,
                        )
                    } else {
                        cur.copy(
                            isLoading = false,
                            isRefreshing = false,
                            isLoadingMore = false,
                            error = if (silent && cur.hasLoadedOnce) cur.error else (err.message ?: "Unable to load shift handovers."),
                        )
                    }
                }
            }
        }
        if (replace) loadJob = launched else loadMoreJob = launched
    }

    private fun cacheKeyFor(status: String, shift: String, pinnedOnly: Boolean): String =
        "shifts_handovers_${status}_${shift}_$pinnedOnly"
}
