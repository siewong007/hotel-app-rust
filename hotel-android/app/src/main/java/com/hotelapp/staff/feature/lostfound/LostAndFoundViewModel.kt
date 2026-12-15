package com.hotelapp.staff.feature.lostfound

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.network.RealtimeSocketClient
import com.hotelapp.staff.core.sync.OfflineOpsCoordinator
import com.hotelapp.staff.data.dto.ClaimLostAndFoundRequestDto
import com.hotelapp.staff.data.dto.CreateLostAndFoundRequestDto
import com.hotelapp.staff.data.dto.LostAndFoundItemDto
import com.hotelapp.staff.data.dto.LostAndFoundListResponseDto
import com.hotelapp.staff.data.dto.LostAndFoundSummaryDto
import com.hotelapp.staff.data.dto.ShipLostAndFoundRequestDto
import com.hotelapp.staff.data.repository.LostAndFoundRepository
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable

sealed interface LostAndFoundEffect {
    data class ShowMessage(val message: String, val isError: Boolean = false) : LostAndFoundEffect
}

@Serializable
data class LostAndFoundCachedSnapshot(
    val list: LostAndFoundListResponseDto = LostAndFoundListResponseDto(),
    val summary: LostAndFoundSummaryDto = LostAndFoundSummaryDto(),
)

data class LostAndFoundUiState(
    val statusFilter: String = "all",
    val searchQuery: String = "",
    val isLoading: Boolean = true,
    val isRefreshing: Boolean = false,
    val isLoadingMore: Boolean = false,
    val isShowingCachedData: Boolean = false,
    val isMutating: Boolean = false,
    val hasMore: Boolean = true,
    val hasLoadedOnce: Boolean = false,
    val items: List<LostAndFoundItemDto> = emptyList(),
    val summary: LostAndFoundSummaryDto = LostAndFoundSummaryDto(),
    val page: Long = 1,
    val total: Long = 0,
    val error: String? = null,
    val sheetError: String? = null,
)

class LostAndFoundViewModel(
    private val session: StaffSession,
    private val repository: LostAndFoundRepository,
    realtimeSocketClient: RealtimeSocketClient? = null,
    private val offlineOps: OfflineOpsCoordinator? = null,
    private val sessionProvider: () -> StaffSession = { session },
) : ViewModel() {

    private val _uiState = MutableStateFlow(LostAndFoundUiState())
    val uiState: StateFlow<LostAndFoundUiState> = _uiState.asStateFlow()

    private val _effects = Channel<LostAndFoundEffect>(Channel.BUFFERED)
    val effects = _effects.receiveAsFlow()

    private var debounceJob: Job? = null
    private var loadJob: Job? = null
    private var loadMoreJob: Job? = null

    init {
        refresh()
        if (realtimeSocketClient != null) {
            viewModelScope.launch {
                realtimeSocketClient.domainEvents.collect { domain ->
                    if (domain == "housekeeping" || domain == "lost-and-found") {
                        refresh(silent = true)
                    }
                }
            }
        }
    }

    fun setStatusFilter(status: String) {
        if (_uiState.value.statusFilter == status) return
        debounceJob?.cancel()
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

    fun setSearch(query: String) {
        _uiState.update { it.copy(searchQuery = query) }
        debounceJob?.cancel()
        debounceJob = viewModelScope.launch {
            delay(300)
            refresh()
        }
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

    fun createItem(
        title: String,
        category: String,
        foundLocation: String,
        storageLocation: String?,
        description: String?,
        foundByName: String?,
        onSuccess: () -> Unit,
    ) {
        if (!sessionProvider().hasAnyPermission("bookings:update", "housekeeping:update", "bookings:manage", "housekeeping:manage")) {
            _uiState.update { it.copy(sheetError = "Your role lacks permission to log lost & found items.") }
            return
        }
        if (_uiState.value.isMutating) return
        val cleanTitle = title.trim()
        val cleanLocation = foundLocation.trim()
        if (cleanTitle.isEmpty() || cleanLocation.isEmpty()) {
            _uiState.update { it.copy(sheetError = "Item title and found location are required.") }
            return
        }
        _uiState.update { it.copy(isMutating = true, sheetError = null) }
        viewModelScope.launch {
            repository.create(
                CreateLostAndFoundRequestDto(
                    title = cleanTitle,
                    category = category,
                    foundLocation = cleanLocation,
                    storageLocation = storageLocation?.trim()?.takeIf { it.isNotEmpty() },
                    description = description?.trim()?.takeIf { it.isNotEmpty() },
                    foundByName = foundByName?.trim()?.takeIf { it.isNotEmpty() },
                ),
            ).onSuccess { created ->
                _uiState.update { it.copy(isMutating = false, sheetError = null) }
                _effects.trySend(LostAndFoundEffect.ShowMessage("Logged ${created.itemCode}."))
                onSuccess()
                refresh(silent = true)
            }.onFailure { err ->
                _uiState.update { it.copy(isMutating = false, sheetError = err.message ?: "Unable to log item.") }
            }
        }
    }

    fun claimItem(
        id: Long,
        claimedByName: String,
        idNumber: String?,
        notes: String?,
        onSuccess: () -> Unit,
    ) {
        if (!sessionProvider().hasAnyPermission("bookings:update", "housekeeping:update", "bookings:manage", "housekeeping:manage")) {
            _uiState.update { it.copy(sheetError = "Permission denied.") }
            return
        }
        val cleanClaimant = claimedByName.trim()
        if (cleanClaimant.isEmpty()) {
            _uiState.update { it.copy(sheetError = "Claimant name is required.") }
            return
        }
        mutateItem(
            action = {
                repository.claim(
                    id,
                    ClaimLostAndFoundRequestDto(
                        claimedByName = cleanClaimant,
                        claimedIdNumber = idNumber?.trim()?.takeIf { it.isNotEmpty() },
                        notes = notes?.trim()?.takeIf { it.isNotEmpty() },
                    ),
                )
            },
            successMsg = "Item marked claimed.",
            onSuccess = onSuccess,
        )
    }

    fun shipItem(
        id: Long,
        tracking: String,
        recipientName: String?,
        notes: String?,
        onSuccess: () -> Unit,
    ) {
        if (!sessionProvider().hasAnyPermission("bookings:update", "housekeeping:update", "bookings:manage", "housekeeping:manage")) {
            _uiState.update { it.copy(sheetError = "Permission denied.") }
            return
        }
        val cleanTracking = tracking.trim()
        if (cleanTracking.isEmpty()) {
            _uiState.update { it.copy(sheetError = "Shipping tracking number is required.") }
            return
        }
        mutateItem(
            action = {
                repository.ship(
                    id,
                    ShipLostAndFoundRequestDto(
                        shippingTracking = cleanTracking,
                        claimedByName = recipientName?.trim()?.takeIf { it.isNotEmpty() },
                        notes = notes?.trim()?.takeIf { it.isNotEmpty() },
                    ),
                )
            },
            successMsg = "Item marked shipped.",
            onSuccess = onSuccess,
        )
    }

    fun disposeItem(
        id: Long,
        disposalNotes: String?,
        onSuccess: () -> Unit,
    ) {
        if (!sessionProvider().hasPermission("bookings:manage")) {
            _uiState.update { it.copy(sheetError = "Your role requires bookings:manage to dispose items.") }
            return
        }
        mutateItem(
            action = { repository.dispose(id, disposalNotes) },
            successMsg = "Item marked disposed.",
            onSuccess = onSuccess,
        )
    }

    private fun mutateItem(
        action: suspend () -> Result<LostAndFoundItemDto>,
        successMsg: String,
        onSuccess: () -> Unit,
    ) {
        if (_uiState.value.isMutating) return
        _uiState.update { it.copy(isMutating = true, sheetError = null) }
        viewModelScope.launch {
            action()
                .onSuccess {
                    _uiState.update { it.copy(isMutating = false, sheetError = null) }
                    _effects.trySend(LostAndFoundEffect.ShowMessage(successMsg))
                    onSuccess()
                    refresh(silent = true)
                }
                .onFailure { err ->
                    _uiState.update { it.copy(isMutating = false, sheetError = err.message ?: "Action failed.") }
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
            val searchAtDispatch = s.searchQuery
            _uiState.update {
                if (silent) it else it.copy(
                    isLoading = replace && it.items.isEmpty(),
                    isRefreshing = replace && it.items.isNotEmpty(),
                    isLoadingMore = !replace,
                    error = null,
                )
            }
            coroutineScope {
                val listDef = async { repository.list(status = statusAtDispatch, search = searchAtDispatch, page = page) }
                val summaryDef = if (replace) async { repository.summary().getOrNull() } else null
                val listRes = listDef.await()
                val summaryRes = summaryDef?.await()

                listRes.onSuccess { res ->
                    val nextSummary = summaryRes ?: _uiState.value.summary
                    if (page == 1L && searchAtDispatch.isBlank()) {
                        offlineOps?.saveCache(
                            cacheKeyFor(statusAtDispatch),
                            LostAndFoundCachedSnapshot.serializer(),
                            LostAndFoundCachedSnapshot(list = res, summary = nextSummary),
                        )
                    }
                    _uiState.update { cur ->
                        if (cur.statusFilter != statusAtDispatch || cur.searchQuery != searchAtDispatch) {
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
                            summary = nextSummary,
                            page = res.page,
                            total = res.total,
                            error = null,
                        )
                    }
                }.onFailure { err ->
                    val cached = if (replace && searchAtDispatch.isBlank() && _uiState.value.items.isEmpty()) {
                        offlineOps?.loadCache(cacheKeyFor(statusAtDispatch), LostAndFoundCachedSnapshot.serializer())
                    } else null
                    _uiState.update { cur ->
                        if (cur.statusFilter != statusAtDispatch || cur.searchQuery != searchAtDispatch) {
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
                                items = cached.list.items,
                                summary = cached.summary,
                                page = cached.list.page,
                                total = cached.list.total,
                                error = null,
                            )
                        } else {
                            cur.copy(
                                isLoading = false,
                                isRefreshing = false,
                                isLoadingMore = false,
                                error = if (silent && cur.hasLoadedOnce) cur.error else (err.message ?: "Unable to load Lost & Found."),
                            )
                        }
                    }
                }
            }
        }
        if (replace) loadJob = launched else loadMoreJob = launched
    }

    private fun cacheKeyFor(status: String): String = "lost_and_found_${status.lowercase()}"
}
