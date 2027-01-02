package com.hotelapp.staff.feature.events

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.format.StatusFormatter
import com.hotelapp.staff.core.network.RealtimeSocketClient
import com.hotelapp.staff.core.sync.OfflineOpsCoordinator
import com.hotelapp.staff.data.dto.EventTaskDto
import com.hotelapp.staff.data.dto.EventsCacheSnapshotDto
import com.hotelapp.staff.data.dto.EventsSummaryDto
import com.hotelapp.staff.data.dto.HotelEventDto
import com.hotelapp.staff.data.dto.UpdateEventTaskRequestDto
import com.hotelapp.staff.data.repository.EventsRepository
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
import java.time.Instant
import java.time.LocalDate
import java.time.OffsetDateTime
import java.time.ZoneId

sealed interface EventsEffect {
    data class ShowMessage(val message: String, val isError: Boolean = false) : EventsEffect
}

data class EventsUiState(
    val searchQuery: String = "",
    val scheduleFilter: String = "schedule",
    val isLoading: Boolean = true,
    val isRefreshing: Boolean = false,
    val isShowingCachedData: Boolean = false,
    val isLoadingTasks: Boolean = false,
    val isMutatingTask: Boolean = false,
    val events: List<HotelEventDto> = emptyList(),
    val todayEvents: List<HotelEventDto> = emptyList(),
    val upcomingEvents: List<HotelEventDto> = emptyList(),
    val summary: EventsSummaryDto? = null,
    val selectedEvent: HotelEventDto? = null,
    val selectedEventTasks: List<EventTaskDto> = emptyList(),
    val error: String? = null,
    val sheetError: String? = null,
    val actionNotice: String? = null,
)

class EventsViewModel(
    private val session: StaffSession,
    private val repository: EventsRepository,
    realtimeSocketClient: RealtimeSocketClient? = null,
    private val offlineOps: OfflineOpsCoordinator? = null,
    private val hotelTimezoneProvider: () -> String = { ZoneId.systemDefault().id },
    private val nowProvider: () -> Instant = { Instant.now() },
    private val sessionProvider: () -> StaffSession = { session },
) : ViewModel() {

    private val _uiState = MutableStateFlow(EventsUiState())
    val uiState: StateFlow<EventsUiState> = _uiState.asStateFlow()

    private val _effects = Channel<EventsEffect>(Channel.BUFFERED)
    val effects = _effects.receiveAsFlow()

    private var refreshJob: Job? = null
    private var detailJob: Job? = null

    init {
        refresh()
        if (realtimeSocketClient != null) {
            viewModelScope.launch {
                realtimeSocketClient.domainEvents.collect { domain ->
                    if (domain == "events" || domain == "bookings") {
                        refresh(silent = true)
                    }
                }
            }
        }
    }

    fun setSearchQuery(query: String) {
        _uiState.update { it.copy(searchQuery = query) }
    }

    fun setScheduleFilter(filter: String) {
        _uiState.update { it.copy(scheduleFilter = filter) }
    }

    fun clearNotice() {
        _uiState.update { it.copy(actionNotice = null) }
    }

    fun refresh(silent: Boolean = false) {
        refreshJob?.cancel()
        refreshJob = viewModelScope.launch {
            _uiState.update { cur ->
                if (silent) cur else cur.copy(
                    isLoading = cur.events.isEmpty(),
                    isRefreshing = cur.events.isNotEmpty(),
                    error = null,
                )
            }
            coroutineScope {
                val eventsDef = async { repository.listEvents() }
                val summaryDef = async { repository.summary() }

                val eventsRes = eventsDef.await()
                val summaryRes = summaryDef.await()

                eventsRes.onSuccess { list ->
                    val sorted = list.sortedBy { it.startAt }
                    val nextSummary = summaryRes.getOrNull() ?: _uiState.value.summary
                    offlineOps?.saveCache(
                        CACHE_KEY,
                        EventsCacheSnapshotDto.serializer(),
                        EventsCacheSnapshotDto(events = sorted, summary = nextSummary),
                    )
                    val (today, upcoming) = partitionSchedule(sorted)
                    _uiState.update { cur ->
                        val updatedSelected = cur.selectedEvent?.let { sel ->
                            sorted.find { it.id == sel.id } ?: sel
                        }
                        cur.copy(
                            isLoading = false,
                            isRefreshing = false,
                            isShowingCachedData = false,
                            events = sorted,
                            todayEvents = today,
                            upcomingEvents = upcoming,
                            summary = nextSummary,
                            selectedEvent = updatedSelected,
                            error = null,
                        )
                    }
                }.onFailure { err ->
                    val cached = if (_uiState.value.events.isEmpty()) {
                        offlineOps?.loadCache(CACHE_KEY, EventsCacheSnapshotDto.serializer())
                    } else null
                    _uiState.update { cur ->
                        if (cached != null) {
                            val (today, upcoming) = partitionSchedule(cached.events)
                            cur.copy(
                                isLoading = false,
                                isRefreshing = false,
                                isShowingCachedData = true,
                                events = cached.events,
                                todayEvents = today,
                                upcomingEvents = upcoming,
                                summary = cached.summary,
                                error = null,
                            )
                        } else {
                            cur.copy(
                                isLoading = false,
                                isRefreshing = false,
                                isShowingCachedData = cur.events.isNotEmpty(),
                                error = if (silent && cur.events.isNotEmpty()) cur.error else (err.message ?: "Unable to load events."),
                            )
                        }
                    }
                }
            }
        }
    }

    fun openEventDetail(event: HotelEventDto) {
        detailJob?.cancel()
        detailJob = viewModelScope.launch {
            _uiState.update {
                it.copy(
                    selectedEvent = event,
                    selectedEventTasks = emptyList(),
                    isLoadingTasks = true,
                    sheetError = null,
                )
            }
            repository.listTasks(event.id)
                .onSuccess { tasks ->
                    _uiState.update {
                        it.copy(
                            isLoadingTasks = false,
                            selectedEventTasks = tasks,
                            sheetError = null,
                        )
                    }
                }
                .onFailure { err ->
                    _uiState.update {
                        it.copy(
                            isLoadingTasks = false,
                            sheetError = err.message ?: "Unable to load run-sheet tasks.",
                        )
                    }
                }
        }
    }

    fun dismissEventDetail() {
        detailJob?.cancel()
        _uiState.update {
            it.copy(
                selectedEvent = null,
                selectedEventTasks = emptyList(),
                isLoadingTasks = false,
                sheetError = null,
            )
        }
    }

    fun toggleTaskCompletion(eventId: Long, task: EventTaskDto) {
        val nextStatus = if (task.status.equals("completed", ignoreCase = true)) {
            "pending"
        } else {
            "completed"
        }
        updateTaskStatus(eventId = eventId, taskId = task.id, nextStatus = nextStatus)
    }

    fun updateTaskStatus(eventId: Long, taskId: Long, nextStatus: String) {
        if (!sessionProvider().hasAnyPermission("bookings:update", "bookings:manage")) {
            _uiState.update { it.copy(sheetError = "Your role lacks permission to update run-sheet tasks.") }
            return
        }
        if (_uiState.value.isMutatingTask) return
        viewModelScope.launch {
            _uiState.update { it.copy(isMutatingTask = true, sheetError = null) }
            repository.updateTask(
                eventId = eventId,
                taskId = taskId,
                request = UpdateEventTaskRequestDto(status = nextStatus),
            ).onSuccess { updated ->
                val msg = "Task marked ${StatusFormatter.humanize(updated.status)}."
                _uiState.update { cur ->
                    cur.copy(
                        isMutatingTask = false,
                        selectedEventTasks = cur.selectedEventTasks.map { if (it.id == taskId) updated else it },
                        actionNotice = msg,
                        sheetError = null,
                    )
                }
                _effects.trySend(EventsEffect.ShowMessage(msg))
            }.onFailure { err ->
                _uiState.update {
                    it.copy(
                        isMutatingTask = false,
                        sheetError = err.message ?: "Unable to update task status.",
                    )
                }
            }
        }
    }

    private fun partitionSchedule(events: List<HotelEventDto>): Pair<List<HotelEventDto>, List<HotelEventDto>> {
        val zone = runCatching { ZoneId.of(hotelTimezoneProvider()) }.getOrElse { ZoneId.systemDefault() }
        val todayDate: LocalDate = nowProvider().atZone(zone).toLocalDate()
        val todayList = mutableListOf<HotelEventDto>()
        val upcomingList = mutableListOf<HotelEventDto>()

        for (ev in events) {
            val statusLower = ev.status.lowercase()
            if (statusLower == "cancelled") continue
            val startDate = parseDateInZone(ev.startAt, zone)
            val endDate = parseDateInZone(ev.endAt, zone) ?: startDate
            if (startDate == null || endDate == null) continue
            when {
                !startDate.isAfter(todayDate) && !endDate.isBefore(todayDate) -> todayList.add(ev)
                startDate.isAfter(todayDate) && statusLower != "completed" -> upcomingList.add(ev)
            }
        }
        return todayList to upcomingList
    }

    private fun parseDateInZone(raw: String, zone: ZoneId): LocalDate? =
        runCatching { Instant.parse(raw.trim()).atZone(zone).toLocalDate() }.getOrNull()
            ?: runCatching { OffsetDateTime.parse(raw.trim()).atZoneSameInstant(zone).toLocalDate() }.getOrNull()
            ?: runCatching { LocalDate.parse(raw.trim().take(10)) }.getOrNull()

    companion object {
        private const val CACHE_KEY = "events_schedule_v1"
    }
}
