package com.hotelapp.staff.feature.utilities

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.format.StatusFormatter
import com.hotelapp.staff.core.network.RealtimeSocketClient
import com.hotelapp.staff.core.sync.OfflineOpsCoordinator
import com.hotelapp.staff.data.dto.RecordUtilityReadingRequestDto
import com.hotelapp.staff.data.dto.UtilitiesCacheSnapshotDto
import com.hotelapp.staff.data.dto.UtilityAnalyticsResponseDto
import com.hotelapp.staff.data.dto.UtilityBillDto
import com.hotelapp.staff.data.dto.UtilityMeterDto
import com.hotelapp.staff.data.dto.UtilityMeterReadingDto
import com.hotelapp.staff.data.repository.UtilitiesRepository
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
import java.math.BigDecimal
import java.time.Instant
import java.util.UUID

sealed interface UtilitiesEffect {
    data class ShowMessage(val message: String, val isError: Boolean = false) : UtilitiesEffect
}

enum class UtilitiesTab(val label: String) {
    METERS("Meters"),
    ANOMALIES("Anomalies"),
    OVERDUE_BILLS("Overdue Bills"),
}

data class UtilitiesUiState(
    val selectedTab: UtilitiesTab = UtilitiesTab.METERS,
    val searchQuery: String = "",
    val utilityTypeFilter: String = "all",
    val isLoading: Boolean = true,
    val isRefreshing: Boolean = false,
    val isShowingCachedData: Boolean = false,
    val isMutating: Boolean = false,
    val meters: List<UtilityMeterDto> = emptyList(),
    val anomalies: List<UtilityMeterReadingDto> = emptyList(),
    val overdueBills: List<UtilityBillDto> = emptyList(),
    val analytics: UtilityAnalyticsResponseDto? = null,
    val error: String? = null,
    val sheetError: String? = null,
    val actionNotice: String? = null,
) {
    val anomalyMeterIds: Set<Long>
        get() = anomalies.mapTo(mutableSetOf()) { it.meterId }
}

class UtilitiesViewModel(
    private val session: StaffSession,
    private val repository: UtilitiesRepository,
    realtimeSocketClient: RealtimeSocketClient? = null,
    private val offlineOps: OfflineOpsCoordinator? = null,
    private val sessionProvider: () -> StaffSession = { session },
) : ViewModel() {

    private val _uiState = MutableStateFlow(UtilitiesUiState())
    val uiState: StateFlow<UtilitiesUiState> = _uiState.asStateFlow()

    private val _effects = Channel<UtilitiesEffect>(Channel.BUFFERED)
    val effects = _effects.receiveAsFlow()

    private var refreshJob: Job? = null

    init {
        refresh()
        if (realtimeSocketClient != null) {
            viewModelScope.launch {
                realtimeSocketClient.domainEvents.collect { domain ->
                    if (domain == "utilities" || domain == "maintenance") {
                        refresh(silent = true)
                    }
                }
            }
        }
    }

    fun selectTab(tab: UtilitiesTab) {
        _uiState.update { it.copy(selectedTab = tab) }
    }

    fun setSearchQuery(query: String) {
        _uiState.update { it.copy(searchQuery = query) }
    }

    fun setUtilityTypeFilter(type: String) {
        _uiState.update { it.copy(utilityTypeFilter = type) }
    }

    fun clearSheetError() {
        _uiState.update { it.copy(sheetError = null) }
    }

    fun clearNotice() {
        _uiState.update { it.copy(actionNotice = null) }
    }

    fun refresh(silent: Boolean = false) {
        refreshJob?.cancel()
        refreshJob = viewModelScope.launch {
            _uiState.update { cur ->
                if (silent) cur else cur.copy(
                    isLoading = cur.meters.isEmpty() && cur.anomalies.isEmpty() && cur.overdueBills.isEmpty(),
                    isRefreshing = cur.meters.isNotEmpty() || cur.anomalies.isNotEmpty() || cur.overdueBills.isNotEmpty(),
                    error = null,
                )
            }
            coroutineScope {
                val metersDef = async { repository.listMeters(isActive = true) }
                val anomaliesDef = async {
                    repository.listReadings(
                        anomaliesOnly = true,
                        unacknowledgedOnly = true,
                        limit = 100,
                    )
                }
                val billsDef = async { repository.listBills(status = "overdue") }
                val analyticsDef = async { repository.analytics(months = 3) }

                val metersRes = metersDef.await()
                val anomaliesRes = anomaliesDef.await()
                val billsRes = billsDef.await()
                val analyticsRes = analyticsDef.await()

                val allFailed = metersRes.isFailure &&
                    anomaliesRes.isFailure &&
                    billsRes.isFailure &&
                    analyticsRes.isFailure

                if (!allFailed) {
                    val cur = _uiState.value
                    val nextMeters = metersRes.getOrElse { cur.meters }
                    val nextAnomalies = anomaliesRes.getOrElse { cur.anomalies }
                    val nextBills = billsRes.getOrElse { cur.overdueBills }
                    val nextAnalytics = analyticsRes.getOrElse { cur.analytics }
                    val snapshot = UtilitiesCacheSnapshotDto(
                        meters = nextMeters,
                        anomalies = nextAnomalies,
                        overdueBills = nextBills,
                        analytics = nextAnalytics,
                    )
                    offlineOps?.saveCache(CACHE_KEY, UtilitiesCacheSnapshotDto.serializer(), snapshot)
                    val partialErr = if (metersRes.isFailure && nextMeters.isEmpty()) {
                        metersRes.exceptionOrNull()?.message
                    } else null
                    _uiState.update {
                        it.copy(
                            isLoading = false,
                            isRefreshing = false,
                            isShowingCachedData = false,
                            meters = nextMeters,
                            anomalies = nextAnomalies,
                            overdueBills = nextBills,
                            analytics = nextAnalytics,
                            error = partialErr,
                        )
                    }
                } else {
                    val err = metersRes.exceptionOrNull()
                        ?: anomaliesRes.exceptionOrNull()
                        ?: billsRes.exceptionOrNull()
                        ?: analyticsRes.exceptionOrNull()
                    val cached = if (_uiState.value.meters.isEmpty() && _uiState.value.anomalies.isEmpty()) {
                        offlineOps?.loadCache(CACHE_KEY, UtilitiesCacheSnapshotDto.serializer())
                    } else null
                    _uiState.update { cur ->
                        if (cached != null) {
                            cur.copy(
                                isLoading = false,
                                isRefreshing = false,
                                isShowingCachedData = true,
                                meters = cached.meters,
                                anomalies = cached.anomalies,
                                overdueBills = cached.overdueBills,
                                analytics = cached.analytics,
                                error = null,
                            )
                        } else {
                            cur.copy(
                                isLoading = false,
                                isRefreshing = false,
                                isShowingCachedData = cur.meters.isNotEmpty() || cur.anomalies.isNotEmpty(),
                                error = if (silent && (cur.meters.isNotEmpty() || cur.anomalies.isNotEmpty())) {
                                    cur.error
                                } else {
                                    err?.message ?: "Unable to load utility metrics."
                                },
                            )
                        }
                    }
                }
            }
        }
    }

    fun recordMeterReading(
        meterId: Long,
        rawValue: String,
        notes: String?,
        idempotencyKey: String? = null,
        onSuccess: () -> Unit = {},
    ) {
        if (!sessionProvider().hasAnyPermission("maintenance:write", "maintenance:manage")) {
            _uiState.update { it.copy(sheetError = "Your role lacks permission to record meter readings.") }
            return
        }
        if (_uiState.value.isMutating) return
        val parsedValue = rawValue.trim().toBigDecimalOrNull()
        if (parsedValue == null || parsedValue < BigDecimal.ZERO) {
            _uiState.update { it.copy(sheetError = "Enter a valid non-negative meter reading.") }
            return
        }
        val cleanNotes = notes?.trim()?.takeIf { it.isNotEmpty() }
        val resolvedKey = idempotencyKey?.takeIf { it.isNotBlank() } ?: UUID.randomUUID().toString()
        val capturedAt = Instant.now().toString()
        val request = RecordUtilityReadingRequestDto(
            readingAt = capturedAt,
            readingValue = parsedValue,
            notes = cleanNotes,
            idempotencyKey = resolvedKey,
        )

        viewModelScope.launch {
            _uiState.update { it.copy(isMutating = true, sheetError = null) }
            repository.recordReading(
                meterId = meterId,
                request = request,
                idempotencyKey = resolvedKey,
            ).onSuccess { reading ->
                val msg = if (reading.isAnomaly) {
                    val reasonText = reading.anomalyReason?.let { StatusFormatter.humanize(it) } ?: "Check usage"
                    "Reading saved — anomaly flagged ($reasonText)."
                } else {
                    "Meter reading recorded."
                }
                _uiState.update { cur ->
                    val updatedMeters = cur.meters.map { m ->
                        if (m.id == meterId) {
                            m.copy(
                                latestReadingValue = reading.readingValue,
                                latestReadingAt = reading.readingAt,
                            )
                        } else m
                    }
                    val updatedAnomalies = if (reading.isAnomaly && reading.anomalyAcknowledgedAt == null) {
                        listOf(reading) + cur.anomalies.filterNot { it.id == reading.id }
                    } else cur.anomalies
                    cur.copy(
                        isMutating = false,
                        meters = updatedMeters,
                        anomalies = updatedAnomalies,
                        actionNotice = msg,
                        sheetError = null,
                    )
                }
                _effects.trySend(UtilitiesEffect.ShowMessage(msg))
                onSuccess()
                refresh(silent = true)
            }.onFailure { err ->
                if (offlineOps?.isQueueableNetworkFailure(err) == true) {
                    offlineOps.enqueueUtilityReadingCreate(
                        meterId = meterId,
                        request = request,
                        idempotencyKey = resolvedKey,
                    )
                    val queuedMsg = "Offline — meter reading queued for sync."
                    _uiState.update { cur ->
                        val updatedMeters = cur.meters.map { m ->
                            if (m.id == meterId) {
                                m.copy(
                                    latestReadingValue = parsedValue,
                                    latestReadingAt = capturedAt,
                                )
                            } else m
                        }
                        val snapshot = UtilitiesCacheSnapshotDto(
                            meters = updatedMeters,
                            anomalies = cur.anomalies,
                            overdueBills = cur.overdueBills,
                            analytics = cur.analytics,
                        )
                        cur.copy(
                            isMutating = false,
                            meters = updatedMeters,
                            actionNotice = queuedMsg,
                            sheetError = null,
                        ).also {
                            viewModelScope.launch {
                                offlineOps.saveCache(CACHE_KEY, UtilitiesCacheSnapshotDto.serializer(), snapshot)
                            }
                        }
                    }
                    _effects.trySend(UtilitiesEffect.ShowMessage(queuedMsg))
                    onSuccess()
                } else {
                    _uiState.update {
                        it.copy(
                            isMutating = false,
                            sheetError = err.message ?: "Unable to record meter reading.",
                        )
                    }
                }
            }
        }
    }

    fun acknowledgeAnomaly(readingId: Long, notes: String? = null) {
        if (!sessionProvider().hasAnyPermission("maintenance:write", "maintenance:manage")) {
            _effects.trySend(UtilitiesEffect.ShowMessage("Your role lacks permission to acknowledge anomalies.", isError = true))
            return
        }
        if (_uiState.value.isMutating) return
        viewModelScope.launch {
            _uiState.update { it.copy(isMutating = true) }
            repository.acknowledgeReading(readingId, notes)
                .onSuccess {
                    val msg = "Anomaly acknowledged."
                    _uiState.update { cur ->
                        val remaining = cur.anomalies.filterNot { it.id == readingId }
                        val nextAnalytics = cur.analytics?.let { a ->
                            a.copy(unacknowledgedAnomalies = remaining.size.toLong())
                        }
                        cur.copy(
                            isMutating = false,
                            anomalies = remaining,
                            analytics = nextAnalytics,
                            actionNotice = msg,
                        )
                    }
                    _effects.trySend(UtilitiesEffect.ShowMessage(msg))
                    refresh(silent = true)
                }
                .onFailure { err ->
                    _uiState.update { it.copy(isMutating = false) }
                    _effects.trySend(
                        UtilitiesEffect.ShowMessage(
                            err.message ?: "Unable to acknowledge anomaly.",
                            isError = true,
                        ),
                    )
                }
        }
    }

    companion object {
        private const val CACHE_KEY = "utilities_overview_v1"
    }
}
