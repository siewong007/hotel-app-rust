package com.hotelapp.staff.feature.guests

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.hotelapp.staff.core.network.RealtimeSocketClient
import com.hotelapp.staff.core.sync.OfflineOpsCoordinator
import com.hotelapp.staff.data.dto.GuestDto
import com.hotelapp.staff.data.dto.GuestPaginatedResponseDto
import com.hotelapp.staff.data.dto.GuestProfileDto
import com.hotelapp.staff.data.dto.UpdateGuestTrustRequestDto
import com.hotelapp.staff.data.repository.GuestsRepository
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class GuestsUiState(
    val search: String = "",
    val isLoading: Boolean = true,
    val isRefreshing: Boolean = false,
    val isLoadingMore: Boolean = false,
    val isShowingCachedData: Boolean = false,
    val endReached: Boolean = false,
    val items: List<GuestDto> = emptyList(),
    val page: Long = 1,
    val total: Long = 0,
    val error: String? = null,
)

class GuestsViewModel(
    private val repository: GuestsRepository,
    realtimeSocketClient: RealtimeSocketClient,
    private val offlineOps: OfflineOpsCoordinator? = null,
) : ViewModel() {

    private val _uiState = MutableStateFlow(GuestsUiState())
    val uiState: StateFlow<GuestsUiState> = _uiState.asStateFlow()

    private var debounceJob: Job? = null
    private var loadJob: Job? = null

    init {
        load(1, replace = true)
        viewModelScope.launch {
            realtimeSocketClient.domainEvents.collect { domain ->
                if (domain == "guests" || domain == "bookings") {
                    load(1, replace = true, silent = true)
                }
            }
        }
    }

    fun setSearch(query: String) {
        _uiState.update { it.copy(search = query) }
        debounceJob?.cancel()
        debounceJob = viewModelScope.launch {
            delay(320)
            load(1, replace = true)
        }
    }

    fun refresh(silent: Boolean = false) {
        debounceJob?.cancel()
        load(1, replace = true, silent = silent)
    }

    fun retry() {
        debounceJob?.cancel()
        load(1, replace = true, silent = false)
    }

    fun loadMore() {
        val s = _uiState.value
        if (s.isLoadingMore || s.endReached || s.items.size >= s.total) return
        load(s.page + 1, replace = false)
    }

    private fun load(page: Long, replace: Boolean, silent: Boolean = false) {
        loadJob?.cancel()
        loadJob = viewModelScope.launch {
            val queryAtDispatch = _uiState.value.search
            _uiState.update {
                if (silent) it else it.copy(
                    isLoading = replace && it.items.isEmpty(),
                    isRefreshing = replace && it.items.isNotEmpty(),
                    isLoadingMore = !replace,
                    endReached = if (replace) false else it.endReached,
                    error = null,
                )
            }
            repository.list(search = queryAtDispatch, page = page)
                .onSuccess { res ->
                    if (page == 1L && queryAtDispatch.isBlank()) {
                        offlineOps?.saveCache(CACHE_KEY, GuestPaginatedResponseDto.serializer(), res)
                    }
                    _uiState.update { cur ->
                        if (cur.search != queryAtDispatch) {
                            return@update cur.copy(
                                isLoading = false,
                                isRefreshing = false,
                                isLoadingMore = false,
                            )
                        }
                        val preservePagedScroll = silent && replace && cur.page > 1 && cur.items.isNotEmpty()
                        val nextItems = when {
                            preservePagedScroll -> {
                                val updatedById = res.data.associateBy { it.id }
                                val mergedHead = res.data
                                val preservedTail = cur.items.filter { it.id !in updatedById }
                                (mergedHead + preservedTail).distinctBy { it.id }
                            }
                            replace -> res.data
                            else -> (cur.items + res.data).distinctBy { it.id }
                        }
                        val nextPage = if (preservePagedScroll) cur.page else res.page
                        val reachedEnd = if (preservePagedScroll) {
                            nextItems.size >= res.total || cur.endReached
                        } else {
                            res.data.isEmpty() ||
                                nextItems.size >= res.total ||
                                (!replace && nextItems.size == cur.items.size)
                        }
                        cur.copy(
                            isLoading = false,
                            isRefreshing = false,
                            isLoadingMore = false,
                            isShowingCachedData = false,
                            endReached = reachedEnd,
                            items = nextItems,
                            page = nextPage,
                            total = res.total,
                            error = null,
                        )
                    }
                }
                .onFailure { err ->
                    val cached = if (replace && queryAtDispatch.isBlank() && _uiState.value.items.isEmpty()) {
                        offlineOps?.loadCache(CACHE_KEY, GuestPaginatedResponseDto.serializer())
                    } else null
                    _uiState.update { cur ->
                        if (cur.search != queryAtDispatch) {
                            return@update cur.copy(
                                isLoading = false,
                                isRefreshing = false,
                                isLoadingMore = false,
                            )
                        }
                        if (cached != null) {
                            cur.copy(
                                isLoading = false,
                                isRefreshing = false,
                                isLoadingMore = false,
                                isShowingCachedData = true,
                                endReached = true,
                                items = cached.data,
                                page = cached.page,
                                total = cached.total,
                                error = null,
                            )
                        } else {
                            cur.copy(
                                isLoading = false,
                                isRefreshing = false,
                                isLoadingMore = false,
                                isShowingCachedData = cur.items.isNotEmpty() && cur.isShowingCachedData,
                                error = if (silent && cur.items.isNotEmpty()) cur.error else err.message,
                            )
                        }
                    }
                }
        }
    }

    companion object {
        private const val CACHE_KEY = "guests_list_v1"
    }
}

data class GuestDetailUiState(
    val isLoading: Boolean = true,
    val isRefreshing: Boolean = false,
    val isUpdatingTrust: Boolean = false,
    val profile: GuestProfileDto? = null,
    val error: String? = null,
    val refreshError: String? = null,
    val actionNotice: String? = null,
    val actionError: String? = null,
)

class GuestDetailViewModel(
    guestId: Long,
    private val repository: GuestsRepository,
) : ViewModel() {
    private var guestId: Long = guestId
    private val _uiState = MutableStateFlow(GuestDetailUiState())
    val uiState: StateFlow<GuestDetailUiState> = _uiState.asStateFlow()
    private var loadJob: Job? = null

    init {
        refresh()
    }

    fun setGuestId(newId: Long) {
        if (newId == guestId && (_uiState.value.profile != null || _uiState.value.isLoading)) {
            return
        }
        guestId = newId
        _uiState.value = GuestDetailUiState()
        refresh()
    }

    fun refresh(silent: Boolean = false) {
        val targetId = guestId
        loadJob?.cancel()
        loadJob = viewModelScope.launch {
            _uiState.update {
                if (silent) it else it.copy(
                    isLoading = it.profile == null,
                    isRefreshing = it.profile != null,
                    error = null,
                    refreshError = null,
                )
            }
            repository.profile(targetId)
                .onSuccess { p ->
                    if (guestId != targetId) return@onSuccess
                    _uiState.update {
                        it.copy(
                            isLoading = false,
                            isRefreshing = false,
                            profile = p,
                            error = null,
                            refreshError = null,
                        )
                    }
                }
                .onFailure { err ->
                    if (guestId != targetId) return@onFailure
                    _uiState.update {
                        val msg = err.message ?: "Unable to load guest profile."
                        it.copy(
                            isLoading = false,
                            isRefreshing = false,
                            error = if (it.profile == null) msg else it.error,
                            refreshError = if (it.profile != null && !silent) msg else it.refreshError,
                        )
                    }
                }
        }
    }

    fun clearFeedback() {
        _uiState.update { it.copy(actionNotice = null, actionError = null) }
    }

    fun updateTrustStatus(
        isBlacklisted: Boolean,
        blacklistReason: String?,
        vipStatus: String?,
        onSuccess: () -> Unit = {},
    ) {
        if (_uiState.value.isUpdatingTrust) return
        val trimmedReason = blacklistReason?.trim().orEmpty()
        if (isBlacklisted && trimmedReason.isEmpty()) {
            _uiState.update { it.copy(actionError = "Please enter a DNR / blacklist reason.") }
            return
        }
        val targetId = guestId
        _uiState.update { it.copy(isUpdatingTrust = true, actionError = null, actionNotice = null) }
        viewModelScope.launch {
            val normalizedVip = vipStatus?.trim()?.lowercase()?.takeIf { it.isNotEmpty() } ?: "none"
            repository.updateGuestTrust(
                id = targetId,
                request = UpdateGuestTrustRequestDto(
                    vipStatus = normalizedVip,
                    isBlacklisted = isBlacklisted,
                    blacklistReason = if (isBlacklisted) trimmedReason else "",
                ),
            ).onSuccess {
                _uiState.update {
                    it.copy(
                        isUpdatingTrust = false,
                        actionError = null,
                        actionNotice = "Guest DNR / VIP profile updated.",
                    )
                }
                refresh(silent = true)
                onSuccess()
            }.onFailure { err ->
                _uiState.update {
                    it.copy(
                        isUpdatingTrust = false,
                        actionError = err.message ?: "Unable to update guest profile.",
                    )
                }
            }
        }
    }
}
