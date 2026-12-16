package com.hotelapp.staff.feature.events

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.AccessTime
import androidx.compose.material.icons.outlined.Celebration
import androidx.compose.material.icons.outlined.EventAvailable
import androidx.compose.material.icons.outlined.Groups
import androidx.compose.material.icons.outlined.LocationOn
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.config.ServerConfigStore
import com.hotelapp.staff.core.design.EmptyStateView
import com.hotelapp.staff.core.design.ErrorStateView
import com.hotelapp.staff.core.design.FilterChipRow
import com.hotelapp.staff.core.design.FilterOption
import com.hotelapp.staff.core.design.HotelCard
import com.hotelapp.staff.core.design.HotelLogoLoader
import com.hotelapp.staff.core.design.HotelModalSheetContainer
import com.hotelapp.staff.core.design.HotelPullToRefreshBox
import com.hotelapp.staff.core.design.HotelSearchBar
import com.hotelapp.staff.core.design.HotelSnackbarHost
import com.hotelapp.staff.core.design.HotelTheme
import com.hotelapp.staff.core.design.HotelTooltipIconButton
import com.hotelapp.staff.core.design.InlineAlertBanner
import com.hotelapp.staff.core.design.KeyValueRow
import com.hotelapp.staff.core.design.ListCardSkeleton
import com.hotelapp.staff.core.design.OnResumeRefreshEffect
import com.hotelapp.staff.core.design.StatusPill
import com.hotelapp.staff.core.design.StatusTone
import com.hotelapp.staff.core.design.rememberPlatformHaptics
import com.hotelapp.staff.core.format.DateFormatter
import com.hotelapp.staff.core.format.StatusFormatter
import com.hotelapp.staff.core.ui.CollectEffects
import com.hotelapp.staff.data.dto.EventTaskDto
import com.hotelapp.staff.data.dto.HotelEventDto
import java.time.ZoneId

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun EventsScreen(
    session: StaffSession,
    viewModel: EventsViewModel,
    serverConfigStore: ServerConfigStore,
    onBack: () -> Unit,
) {
    val colors = HotelTheme.colors
    val haptics = rememberPlatformHaptics()
    val state by viewModel.uiState.collectAsStateWithLifecycle()
    val config by serverConfigStore.config.collectAsStateWithLifecycle()
    val hotelZone = runCatching { ZoneId.of(config.hotelTimezone) }.getOrElse { ZoneId.systemDefault() }
    val canUpdateTasks = session.hasAnyPermission("bookings:update", "bookings:manage")
    val scrollBehavior = TopAppBarDefaults.pinnedScrollBehavior()
    val snackbarHostState = androidx.compose.runtime.remember { SnackbarHostState() }

    CollectEffects(viewModel.effects) { effect ->
        when (effect) {
            is EventsEffect.ShowMessage -> {
                if (effect.isError) haptics.reject() else haptics.confirm()
                snackbarHostState.currentSnackbarData?.dismiss()
                snackbarHostState.showSnackbar(effect.message)
                viewModel.clearNotice()
            }
        }
    }

    OnResumeRefreshEffect { viewModel.refresh(silent = true) }

    val q = state.searchQuery.trim().lowercase()
    fun matchesQuery(ev: HotelEventDto): Boolean =
        q.isEmpty() ||
            ev.title.lowercase().contains(q) ||
            ev.eventCode.lowercase().contains(q) ||
            (ev.venueName?.lowercase()?.contains(q) == true) ||
            (ev.organizerName?.lowercase()?.contains(q) == true)

    val filteredToday = state.todayEvents.filter(::matchesQuery)
    val filteredUpcoming = state.upcomingEvents.filter(::matchesQuery)
    val filteredAll = state.events.filter(::matchesQuery)

    Scaffold(
        modifier = Modifier.nestedScroll(scrollBehavior.nestedScrollConnection),
        containerColor = colors.surfaceApp,
        snackbarHost = { HotelSnackbarHost(snackbarHostState) },
        topBar = {
            Column {
                TopAppBar(
                    title = { Text("Events & Banquets", color = colors.textPrimary) },
                    navigationIcon = {
                        IconButton(onClick = onBack) {
                            Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = "Back", tint = colors.textPrimary)
                        }
                    },
                    actions = {
                        HotelTooltipIconButton(
                            tooltip = "Refresh",
                            onClick = { viewModel.refresh() },
                        ) {
                            Icon(Icons.Outlined.Refresh, contentDescription = "Refresh", tint = colors.textPrimary)
                        }
                    },
                    scrollBehavior = scrollBehavior,
                    colors = TopAppBarDefaults.topAppBarColors(
                        containerColor = colors.surfaceBase,
                        scrolledContainerColor = colors.surfaceRaised,
                    ),
                )
                HorizontalDivider(color = colors.borderSubtle, thickness = 1.dp)
            }
        },
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .padding(horizontal = 16.dp),
        ) {
            Spacer(modifier = Modifier.height(10.dp))
            state.summary?.let { sum ->
                HotelCard(
                    accentColor = colors.primaryMain,
                    contentPadding = PaddingValues(12.dp),
                ) {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        StatusPill("${state.todayEvents.size} Today", colors.info)
                        StatusPill("${sum.upcomingEvents} Upcoming", colors.success)
                        StatusPill("${sum.inProgressEvents} In Progress", colors.warning)
                        StatusPill("${sum.activeVenues}/${sum.totalVenues} Venues", colors.neutral)
                    }
                }
                Spacer(modifier = Modifier.height(10.dp))
            }
            HotelSearchBar(
                query = state.searchQuery,
                onQueryChange = viewModel::setSearchQuery,
                placeholder = "Search event, venue, or organizer",
            )
            Spacer(modifier = Modifier.height(8.dp))
            FilterChipRow(
                options = listOf(
                    FilterOption("schedule", "Today & Upcoming", count = filteredToday.size + filteredUpcoming.size),
                    FilterOption("today", "Today", count = filteredToday.size, dotColor = colors.info.fg),
                    FilterOption("upcoming", "Upcoming", count = filteredUpcoming.size, dotColor = colors.success.fg),
                    FilterOption("all", "All Events", count = filteredAll.size),
                ),
                selected = state.scheduleFilter,
                onSelect = viewModel::setScheduleFilter,
            )
            if (state.isShowingCachedData) {
                Spacer(modifier = Modifier.height(8.dp))
                InlineAlertBanner(
                    message = "Showing cached event schedule — pull to refresh when online.",
                    tone = colors.warning,
                )
            }
            Spacer(modifier = Modifier.height(8.dp))

            when {
                state.isLoading -> ListCardSkeleton()
                state.error != null && state.events.isEmpty() -> ErrorStateView(
                    message = state.error!!,
                    onRetry = { viewModel.refresh() },
                )
                else -> HotelPullToRefreshBox(
                    isRefreshing = state.isRefreshing,
                    onRefresh = { viewModel.refresh() },
                    modifier = Modifier.fillMaxSize(),
                ) {
                    val hasAnyForView = when (state.scheduleFilter) {
                        "today" -> filteredToday.isNotEmpty()
                        "upcoming" -> filteredUpcoming.isNotEmpty()
                        "all" -> filteredAll.isNotEmpty()
                        else -> filteredToday.isNotEmpty() || filteredUpcoming.isNotEmpty()
                    }
                    if (!hasAnyForView) {
                        Box(
                            modifier = Modifier
                                .fillMaxSize()
                                .verticalScroll(rememberScrollState()),
                            contentAlignment = Alignment.Center,
                        ) {
                            EmptyStateView(
                                title = "No scheduled events",
                                subtitle = "Today's and upcoming banquet or conference functions appear here.",
                                icon = Icons.Outlined.Celebration,
                            )
                        }
                    } else {
                        LazyColumn(
                            contentPadding = PaddingValues(top = 4.dp, bottom = 20.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            if (state.scheduleFilter == "schedule" || state.scheduleFilter == "today") {
                                if (filteredToday.isNotEmpty()) {
                                    item(key = "hdr_today") {
                                        Text(
                                            text = "Today (${filteredToday.size})",
                                            style = MaterialTheme.typography.titleMedium,
                                            color = colors.textPrimary,
                                            modifier = Modifier.semantics { heading() },
                                        )
                                    }
                                    items(filteredToday, key = { "today_${it.id}" }) { ev ->
                                        EventScheduleCard(
                                            event = ev,
                                            zoneId = hotelZone,
                                            onClick = { viewModel.openEventDetail(ev) },
                                            modifier = Modifier.animateItem(),
                                        )
                                    }
                                }
                            }
                            if (state.scheduleFilter == "schedule" || state.scheduleFilter == "upcoming") {
                                if (filteredUpcoming.isNotEmpty()) {
                                    item(key = "hdr_upcoming") {
                                        Text(
                                            text = "Upcoming (${filteredUpcoming.size})",
                                            style = MaterialTheme.typography.titleMedium,
                                            color = colors.textPrimary,
                                            modifier = Modifier
                                                .padding(top = if (filteredToday.isNotEmpty() && state.scheduleFilter == "schedule") 6.dp else 0.dp)
                                                .semantics { heading() },
                                        )
                                    }
                                    items(filteredUpcoming, key = { "upcoming_${it.id}" }) { ev ->
                                        EventScheduleCard(
                                            event = ev,
                                            zoneId = hotelZone,
                                            onClick = { viewModel.openEventDetail(ev) },
                                            modifier = Modifier.animateItem(),
                                        )
                                    }
                                }
                            }
                            if (state.scheduleFilter == "all") {
                                items(filteredAll, key = { "all_${it.id}" }) { ev ->
                                    EventScheduleCard(
                                        event = ev,
                                        zoneId = hotelZone,
                                        onClick = { viewModel.openEventDetail(ev) },
                                        modifier = Modifier.animateItem(),
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    state.selectedEvent?.let { selected ->
        EventDetailSheet(
            event = selected,
            tasks = state.selectedEventTasks,
            isLoadingTasks = state.isLoadingTasks,
            isMutatingTask = state.isMutatingTask,
            error = state.sheetError,
            canUpdateTasks = canUpdateTasks,
            zoneId = hotelZone,
            onDismiss = viewModel::dismissEventDetail,
            onToggleTask = { task -> viewModel.toggleTaskCompletion(selected.id, task) },
            onChangeTaskStatus = { taskId, status -> viewModel.updateTaskStatus(selected.id, taskId, status) },
        )
    }
}

@Composable
private fun eventStatusTone(status: String): StatusTone {
    val colors = HotelTheme.colors
    return when (status.trim().lowercase()) {
        "in_progress" -> colors.warning
        "confirmed" -> colors.success
        "tentative", "inquiry" -> colors.info
        "completed" -> colors.neutral
        "cancelled" -> colors.danger
        else -> colors.neutral
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun EventScheduleCard(
    event: HotelEventDto,
    zoneId: ZoneId,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = HotelTheme.colors
    val tone = eventStatusTone(event.status)
    HotelCard(
        onClick = onClick,
        accentColor = tone.fg,
        modifier = modifier,
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = event.title,
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    color = colors.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = "${event.eventCode} · ${StatusFormatter.humanize(event.eventType)}",
                    style = MaterialTheme.typography.bodySmall,
                    color = colors.textSecondary,
                )
            }
            Spacer(modifier = Modifier.width(8.dp))
            StatusPill(label = StatusFormatter.humanize(event.status), tone = tone, leadingDot = true)
        }
        Spacer(modifier = Modifier.height(8.dp))
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            event.venueName?.takeIf { it.isNotBlank() }?.let { venue ->
                StatusPill(venue, colors.info, leadingIcon = Icons.Outlined.LocationOn)
            }
            StatusPill(
                "${event.expectedAttendees} guests",
                colors.neutral,
                leadingIcon = Icons.Outlined.Groups,
            )
            StatusPill(StatusFormatter.humanize(event.setupStyle), colors.neutral)
        }
        Spacer(modifier = Modifier.height(8.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(
                imageVector = Icons.Outlined.AccessTime,
                contentDescription = null,
                tint = colors.textMuted,
                modifier = Modifier.size(15.dp),
            )
            Spacer(modifier = Modifier.width(6.dp))
            Text(
                text = "${DateFormatter.formatTimestamp(event.startAt, zoneId)} – ${DateFormatter.formatTimestamp(event.endAt, zoneId)}",
                style = MaterialTheme.typography.labelMedium,
                color = colors.textSecondary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (event.setupMinutes > 0 || event.teardownMinutes > 0) {
            Spacer(modifier = Modifier.height(4.dp))
            Text(
                text = "Setup ${event.setupMinutes}m · Teardown ${event.teardownMinutes}m",
                style = MaterialTheme.typography.labelSmall,
                color = colors.textMuted,
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun EventDetailSheet(
    event: HotelEventDto,
    tasks: List<EventTaskDto>,
    isLoadingTasks: Boolean,
    isMutatingTask: Boolean,
    error: String?,
    canUpdateTasks: Boolean,
    zoneId: ZoneId,
    onDismiss: () -> Unit,
    onToggleTask: (EventTaskDto) -> Unit,
    onChangeTaskStatus: (taskId: Long, status: String) -> Unit,
) {
    val colors = HotelTheme.colors
    val tone = eventStatusTone(event.status)
    HotelModalSheetContainer(
        dismissible = !isMutatingTask,
        onDismiss = { if (!isMutatingTask) onDismiss() },
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = event.title,
                        style = MaterialTheme.typography.titleLarge,
                        color = colors.textPrimary,
                    )
                    Text(
                        text = "${event.eventCode} · ${StatusFormatter.humanize(event.eventType)}",
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.textSecondary,
                    )
                }
                Spacer(modifier = Modifier.width(8.dp))
                StatusPill(label = StatusFormatter.humanize(event.status), tone = tone, leadingDot = true)
            }

            if (error != null) {
                InlineAlertBanner(message = error, tone = colors.danger)
            }

            HotelCard {
                Text("Venue & Schedule", style = MaterialTheme.typography.titleSmall, color = colors.textPrimary)
                Spacer(modifier = Modifier.height(6.dp))
                val venueText = buildString {
                    append(event.venueName ?: "Venue #${event.venueId}")
                    event.venueCode?.takeIf { it.isNotBlank() }?.let { append(" ($it)") }
                    event.venueLocation?.takeIf { it.isNotBlank() }?.let { append(" · $it") }
                }
                KeyValueRow("Venue", venueText)
                KeyValueRow("Starts", DateFormatter.formatTimestamp(event.startAt, zoneId))
                KeyValueRow("Ends", DateFormatter.formatTimestamp(event.endAt, zoneId))
                KeyValueRow("Setup / Teardown", "${event.setupMinutes} min setup · ${event.teardownMinutes} min teardown")
                KeyValueRow("Setup Style", StatusFormatter.humanize(event.setupStyle))
                val headcount = if (event.guaranteedAttendees != null) {
                    "${event.expectedAttendees} expected · ${event.guaranteedAttendees} guaranteed"
                } else {
                    "${event.expectedAttendees} expected"
                }
                KeyValueRow("Headcount", headcount)
                event.organizerName?.takeIf { it.isNotBlank() }?.let { KeyValueRow("Organizer", it) }
                event.organizerPhone?.takeIf { it.isNotBlank() }?.let { KeyValueRow("Phone", it) }
                event.companyName?.takeIf { it.isNotBlank() }?.let { KeyValueRow("Company", it) }
            }

            if (!event.avNotes.isNullOrBlank() || !event.dietaryNotes.isNullOrBlank() || !event.internalNotes.isNullOrBlank()) {
                HotelCard {
                    Text("Function Notes", style = MaterialTheme.typography.titleSmall, color = colors.textPrimary)
                    Spacer(modifier = Modifier.height(6.dp))
                    event.avNotes?.takeIf { it.isNotBlank() }?.let { KeyValueRow("AV Notes", it) }
                    event.dietaryNotes?.takeIf { it.isNotBlank() }?.let { KeyValueRow("Dietary Notes", it) }
                    event.internalNotes?.takeIf { it.isNotBlank() }?.let { KeyValueRow("Internal Notes", it) }
                }
            }

            HotelCard {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(
                            imageVector = Icons.Outlined.EventAvailable,
                            contentDescription = null,
                            tint = colors.primaryOnSurface,
                            modifier = Modifier.size(18.dp),
                        )
                        Spacer(modifier = Modifier.width(6.dp))
                        Text(
                            text = "Run-Sheet Tasks (${tasks.size})",
                            style = MaterialTheme.typography.titleSmall,
                            color = colors.textPrimary,
                        )
                    }
                    if (tasks.isNotEmpty()) {
                        val completedCount = tasks.count { it.status.equals("completed", ignoreCase = true) }
                        Text(
                            text = "$completedCount/${tasks.size} done",
                            style = MaterialTheme.typography.labelMedium,
                            color = colors.textSecondary,
                        )
                    }
                }
                Spacer(modifier = Modifier.height(8.dp))
                when {
                    isLoadingTasks -> HotelLogoLoader(
                        message = "Loading run-sheet tasks...",
                        delayMs = 0L,
                        modifier = Modifier.height(100.dp),
                    )
                    tasks.isEmpty() -> Text(
                        text = "No run-sheet tasks scheduled for this event.",
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.textMuted,
                    )
                    else -> {
                        tasks.forEachIndexed { idx, task ->
                            if (idx > 0) {
                                HorizontalDivider(color = colors.borderSubtle, modifier = Modifier.padding(vertical = 8.dp))
                            }
                            val isDone = task.status.equals("completed", ignoreCase = true)
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.Top,
                            ) {
                                Checkbox(
                                    checked = isDone,
                                    enabled = canUpdateTasks && !isMutatingTask,
                                    onCheckedChange = { onToggleTask(task) },
                                    colors = CheckboxDefaults.colors(
                                        checkedColor = colors.success.fg,
                                        checkmarkColor = colors.primaryContrastText,
                                    ),
                                )
                                Column(modifier = Modifier.weight(1f).padding(top = 4.dp)) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text(
                                            text = task.title,
                                            style = MaterialTheme.typography.bodyMedium,
                                            fontWeight = FontWeight.SemiBold,
                                            textDecoration = if (isDone) TextDecoration.LineThrough else TextDecoration.None,
                                            color = if (isDone) colors.textMuted else colors.textPrimary,
                                            modifier = Modifier.weight(1f),
                                        )
                                        Spacer(modifier = Modifier.width(6.dp))
                                        StatusPill(
                                            label = StatusFormatter.humanize(task.status),
                                            tone = StatusFormatter.taskTone(task.status, colors),
                                        )
                                    }
                                    Spacer(modifier = Modifier.height(4.dp))
                                    FlowRow(
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                        verticalArrangement = Arrangement.spacedBy(6.dp),
                                    ) {
                                        StatusPill(StatusFormatter.humanize(task.department), colors.neutral)
                                        task.dueAt?.let { due ->
                                            StatusPill(DateFormatter.formatTimestamp(due, zoneId), colors.info)
                                        }
                                        task.assignedToName?.takeIf { it.isNotBlank() }?.let { assignee ->
                                            StatusPill(assignee, colors.neutral)
                                        }
                                    }
                                    task.notes?.takeIf { it.isNotBlank() }?.let { note ->
                                        Spacer(modifier = Modifier.height(4.dp))
                                        Text(
                                            text = note,
                                            style = MaterialTheme.typography.bodySmall,
                                            color = colors.textSecondary,
                                        )
                                    }
                                    if (canUpdateTasks) {
                                        Spacer(modifier = Modifier.height(6.dp))
                                        FilterChipRow(
                                            options = listOf(
                                                FilterOption("pending", "Pending", dotColor = colors.warning.fg),
                                                FilterOption("in_progress", "In Progress", dotColor = colors.info.fg),
                                                FilterOption("completed", "Completed", dotColor = colors.success.fg),
                                            ),
                                            selected = task.status.lowercase(),
                                            onSelect = { next ->
                                                if (!isMutatingTask && !next.equals(task.status, ignoreCase = true)) {
                                                    onChangeTaskStatus(task.id, next)
                                                }
                                            },
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
