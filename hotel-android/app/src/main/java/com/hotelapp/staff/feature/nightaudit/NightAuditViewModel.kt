package com.hotelapp.staff.feature.nightaudit

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.sync.OfflineOpsCoordinator
import com.hotelapp.staff.data.dto.AuditDetailsResponseDto
import com.hotelapp.staff.data.dto.NightAuditPreviewDto
import com.hotelapp.staff.data.dto.NightAuditRunWithUserDto
import com.hotelapp.staff.data.dto.RunNightAuditRequestDto
import com.hotelapp.staff.data.repository.OperationsRepository
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import java.time.LocalDate
import java.time.ZoneId

@Serializable
data class NightAuditCachedSnapshot(
    val preview: NightAuditPreviewDto? = null,
    val history: List<NightAuditRunWithUserDto> = emptyList(),
)

data class NightAuditUiState(
    val auditDate: String,
    val isLoading: Boolean = true,
    val isRefreshing: Boolean = false,
    val isShowingCachedData: Boolean = false,
    val preview: NightAuditPreviewDto? = null,
    val history: List<NightAuditRunWithUserDto> = emptyList(),
    val selectedDetails: AuditDetailsResponseDto? = null,
    val isLoadingDetails: Boolean = false,
    val isRunningAudit: Boolean = false,
    val error: String? = null,
    val actionError: String? = null,
    val actionNotice: String? = null,
)

class NightAuditViewModel(
    session: StaffSession,
    private val repository: OperationsRepository,
    private val hotelTimezoneProvider: () -> String = { "Asia/Kuala_Lumpur" },
    private val sessionProvider: () -> StaffSession = { session },
    private val offlineOps: OfflineOpsCoordinator? = null,
) : ViewModel() {

    private val _uiState = MutableStateFlow(
        NightAuditUiState(auditDate = resolveHotelToday(hotelTimezoneProvider())),
    )
    val uiState: StateFlow<NightAuditUiState> = _uiState.asStateFlow()

    private var refreshJob: Job? = null
    private var detailsJob: Job? = null

    init {
        refresh()
    }

    fun refresh(silent: Boolean = false) {
        refreshJob?.cancel()
        refreshJob = viewModelScope.launch {
            val targetDate = _uiState.value.auditDate
            if (!silent) {
                _uiState.update {
                    it.copy(
                        isLoading = it.preview == null && it.history.isEmpty(),
                        isRefreshing = it.preview != null || it.history.isNotEmpty(),
                        error = null,
                    )
                }
            }
            coroutineScope {
                val previewDeferred = async { repository.nightAuditPreview(targetDate) }
                val historyDeferred = async { repository.listNightAudits(page = 1, pageSize = 20) }
                val previewResult = previewDeferred.await()
                val historyResult = historyDeferred.await()

                val failure = previewResult.exceptionOrNull() ?: historyResult.exceptionOrNull()
                val bothFailed = previewResult.isFailure && historyResult.isFailure
                val currentState = _uiState.value
                val cachedSnapshot = if (bothFailed && currentState.preview == null && currentState.history.isEmpty()) {
                    offlineOps?.loadCache(cacheKeyFor(targetDate), NightAuditCachedSnapshot.serializer())
                } else null

                _uiState.update { state ->
                    val nextPreview = previewResult.getOrNull() ?: state.preview ?: cachedSnapshot?.preview
                    val nextHistory = historyResult.getOrNull()?.data ?: if (state.history.isNotEmpty()) state.history else cachedSnapshot?.history.orEmpty()
                    state.copy(
                        isLoading = false,
                        isRefreshing = false,
                        isShowingCachedData = when {
                            previewResult.isSuccess || historyResult.isSuccess -> false
                            cachedSnapshot != null -> true
                            bothFailed && (nextPreview != null || nextHistory.isNotEmpty()) -> state.isShowingCachedData || (nextPreview != null || nextHistory.isNotEmpty())
                            else -> false
                        },
                        preview = nextPreview,
                        history = nextHistory,
                        error = if (bothFailed && nextPreview == null && nextHistory.isEmpty()) {
                            failure?.message ?: "Unable to load night audit data."
                        } else if (!silent && failure != null && nextPreview == null && cachedSnapshot == null) {
                            failure.message ?: "Unable to load night audit preview."
                        } else {
                            null
                        },
                    )
                }

                if (previewResult.isSuccess || historyResult.isSuccess) {
                    val snap = _uiState.value
                    offlineOps?.saveCache(
                        cacheKeyFor(targetDate),
                        NightAuditCachedSnapshot.serializer(),
                        NightAuditCachedSnapshot(preview = snap.preview, history = snap.history),
                    )
                }
            }
        }
    }

    fun selectDate(date: String) {
        if (date.isBlank() || _uiState.value.auditDate == date) return
        _uiState.update {
            it.copy(
                auditDate = date,
                preview = null,
                isShowingCachedData = false,
                actionError = null,
            )
        }
        refresh()
    }

    fun selectToday() {
        selectDate(resolveHotelToday(hotelTimezoneProvider()))
    }

    fun shiftDate(deltaDays: Long) {
        val base = runCatching { LocalDate.parse(_uiState.value.auditDate) }.getOrElse {
            LocalDate.now(ZoneId.of(hotelTimezoneProvider()))
        }
        selectDate(base.plusDays(deltaDays).toString())
    }

    fun runNightAudit(
        notes: String? = null,
        force: Boolean = false,
        onSuccess: () -> Unit = {},
    ) {
        if (!sessionProvider().hasPermission("night_audit:execute")) {
            _uiState.update { it.copy(actionError = "Your role lacks permission to execute night audits.") }
            return
        }
        if (_uiState.value.isRunningAudit) return
        val targetDate = _uiState.value.auditDate
        _uiState.update { it.copy(isRunningAudit = true, actionError = null, actionNotice = null) }
        viewModelScope.launch {
            repository.runNightAudit(
                RunNightAuditRequestDto(
                    auditDate = targetDate,
                    notes = notes?.trim()?.takeIf { it.isNotEmpty() },
                    force = force,
                ),
            ).onSuccess { resp ->
                val msg = resp.message.ifBlank { "Night audit completed for $targetDate." }
                _uiState.update {
                    it.copy(
                        isRunningAudit = false,
                        actionError = null,
                        actionNotice = msg,
                    )
                }
                refresh(silent = true)
                onSuccess()
            }.onFailure { err ->
                _uiState.update {
                    it.copy(
                        isRunningAudit = false,
                        actionError = err.message ?: "Unable to run night audit.",
                    )
                }
            }
        }
    }

    fun openAuditDetails(auditId: Long) {
        detailsJob?.cancel()
        detailsJob = viewModelScope.launch {
            _uiState.update { it.copy(isLoadingDetails = true, actionError = null) }
            repository.nightAuditDetails(auditId)
                .onSuccess { details ->
                    _uiState.update {
                        it.copy(
                            isLoadingDetails = false,
                            selectedDetails = details,
                        )
                    }
                }
                .onFailure { err ->
                    _uiState.update {
                        it.copy(
                            isLoadingDetails = false,
                            actionError = err.message ?: "Unable to load night audit details.",
                        )
                    }
                }
        }
    }

    fun closeAuditDetails() {
        detailsJob?.cancel()
        _uiState.update { it.copy(selectedDetails = null, isLoadingDetails = false) }
    }

    fun clearFeedback() {
        _uiState.update { it.copy(actionError = null, actionNotice = null) }
    }

    companion object {
        private fun cacheKeyFor(date: String): String = "night_audit_$date"

        internal fun resolveHotelToday(timezone: String): String =
            runCatching { LocalDate.now(ZoneId.of(timezone)) }
                .getOrElse { LocalDate.now() }
                .toString()
    }
}
