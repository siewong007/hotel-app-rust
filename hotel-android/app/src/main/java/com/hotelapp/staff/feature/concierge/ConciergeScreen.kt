package com.hotelapp.staff.feature.concierge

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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Alarm
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.DoneAll
import androidx.compose.material.icons.outlined.NotificationsActive
import androidx.compose.material.icons.outlined.PlayArrow
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.RoomService
import androidx.compose.material.icons.outlined.Snooze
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
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.design.EmptyStateView
import com.hotelapp.staff.core.design.ErrorStateView
import com.hotelapp.staff.core.design.FilterChipRow
import com.hotelapp.staff.core.design.FilterOption
import com.hotelapp.staff.core.design.HotelCard
import com.hotelapp.staff.core.design.HotelOutlinedButton
import com.hotelapp.staff.core.design.HotelPrimaryButton
import com.hotelapp.staff.core.design.HotelPullToRefreshBox
import com.hotelapp.staff.core.design.HotelSegmentedControl
import com.hotelapp.staff.core.design.HotelSnackbarHost
import com.hotelapp.staff.core.design.HotelTheme
import com.hotelapp.staff.core.design.HotelTooltipIconButton
import com.hotelapp.staff.core.design.InlineAlertBanner
import com.hotelapp.staff.core.design.KeyValueRow
import com.hotelapp.staff.core.design.ListCardSkeleton
import com.hotelapp.staff.core.design.OnResumeRefreshEffect
import com.hotelapp.staff.core.design.StatusPill
import com.hotelapp.staff.core.design.rememberPlatformHaptics
import com.hotelapp.staff.core.format.DateFormatter
import com.hotelapp.staff.core.format.StatusFormatter
import com.hotelapp.staff.core.ui.CollectEffects

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ConciergeScreen(
    session: StaffSession,
    viewModel: ConciergeViewModel,
    onBack: () -> Unit,
) {
    val colors = HotelTheme.colors
    val haptics = rememberPlatformHaptics()
    val state by viewModel.uiState.collectAsStateWithLifecycle()
    val canUpdateRequests = session.hasAnyPermission("bookings:update", "housekeeping:update", "bookings:manage", "housekeeping:manage")
    val canUpdateWakeups = session.hasAnyPermission("bookings:update", "bookings:manage")
    val scrollBehavior = TopAppBarDefaults.pinnedScrollBehavior()
    val snackbarHostState = androidx.compose.runtime.remember { SnackbarHostState() }

    CollectEffects(viewModel.effects) { effect ->
        when (effect) {
            is ConciergeEffect.ShowMessage -> {
                if (effect.isError) haptics.reject() else haptics.confirm()
                snackbarHostState.currentSnackbarData?.dismiss()
                snackbarHostState.showSnackbar(effect.message)
            }
        }
    }

    OnResumeRefreshEffect { viewModel.refresh(silent = true) }

    Scaffold(
        modifier = Modifier.nestedScroll(scrollBehavior.nestedScrollConnection),
        containerColor = colors.surfaceApp,
        snackbarHost = { HotelSnackbarHost(snackbarHostState) },
        topBar = {
            Column {
                TopAppBar(
                    title = { Text("Concierge & Wake-Up Calls", color = colors.textPrimary) },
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
            HotelSegmentedControl(
                options = listOf(
                    ConciergeTab.REQUESTS to "Requests (${state.summary.requestsOpen})",
                    ConciergeTab.WAKEUP_CALLS to "Wake-Ups (${state.summary.wakeupDueNextHour} due)",
                ),
                selected = state.tab,
                onSelect = viewModel::setTab,
            )
            Spacer(modifier = Modifier.height(8.dp))
            if (state.tab == ConciergeTab.REQUESTS) {
                FilterChipRow(
                    options = listOf(
                        FilterOption("all", "All"),
                        FilterOption("pending", "Pending", count = state.summary.requestsPending.toInt(), dotColor = colors.warning.fg),
                        FilterOption("acknowledged", "Ack", count = state.summary.requestsAcknowledged.toInt(), dotColor = colors.info.fg),
                        FilterOption("in_progress", "In Progress", count = state.summary.requestsInProgress.toInt(), dotColor = colors.info.fg),
                        FilterOption("overdue", "Overdue", count = state.summary.requestsOverdue.toInt(), dotColor = colors.danger.fg),
                        FilterOption("completed", "Done", count = state.summary.requestsCompleted.toInt(), dotColor = colors.success.fg),
                    ),
                    selected = state.requestFilter,
                    onSelect = viewModel::setRequestFilter,
                )
            } else {
                FilterChipRow(
                    options = listOf(
                        FilterOption("all", "All"),
                        FilterOption("scheduled", "Scheduled", count = state.summary.wakeupScheduled.toInt(), dotColor = colors.info.fg),
                        FilterOption("triggered", "Triggered", count = state.summary.wakeupTriggered.toInt(), dotColor = colors.warning.fg),
                        FilterOption("snoozed", "Snoozed", count = state.summary.wakeupSnoozed.toInt(), dotColor = colors.orange.fg),
                        FilterOption("answered", "Answered", count = state.summary.wakeupAnswered.toInt(), dotColor = colors.success.fg),
                        FilterOption("missed", "Missed", count = state.summary.wakeupMissed.toInt(), dotColor = colors.danger.fg),
                    ),
                    selected = state.wakeupFilter,
                    onSelect = viewModel::setWakeupFilter,
                )
            }
            if (state.isShowingCachedData) {
                Spacer(modifier = Modifier.height(8.dp))
                InlineAlertBanner(
                    message = "Showing cached concierge queue — pull to refresh when online.",
                    tone = colors.warning,
                )
            }
            Spacer(modifier = Modifier.height(6.dp))

            when {
                state.isLoading -> ListCardSkeleton()
                state.error != null && state.requests.isEmpty() && state.wakeupCalls.isEmpty() -> ErrorStateView(
                    message = state.error!!,
                    onRetry = { viewModel.refresh() },
                )
                else -> HotelPullToRefreshBox(
                    isRefreshing = state.isRefreshing,
                    onRefresh = { viewModel.refresh() },
                    modifier = Modifier.fillMaxSize(),
                ) {
                    if (state.tab == ConciergeTab.REQUESTS) {
                        if (state.requests.isEmpty()) {
                            Box(
                                modifier = Modifier
                                    .fillMaxSize()
                                    .verticalScroll(rememberScrollState()),
                                contentAlignment = Alignment.Center,
                            ) {
                                EmptyStateView(
                                    title = "No concierge requests",
                                    subtitle = "Guest service requests submitted from reception or the guest portal appear here.",
                                    icon = Icons.Outlined.RoomService,
                                )
                            }
                        } else {
                            LazyColumn(
                                contentPadding = PaddingValues(vertical = 8.dp),
                                verticalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                item(key = "concierge_req_header") {
                                    Text(
                                        text = "Service Requests (${state.requestsTotal})",
                                        style = MaterialTheme.typography.titleMedium,
                                        color = colors.textPrimary,
                                        modifier = Modifier.semantics { heading() },
                                    )
                                }
                                items(state.requests, key = { it.id }) { req ->
                                    val statusTone = StatusFormatter.taskTone(req.status, colors)
                                    val prioTone = StatusFormatter.priorityTone(req.priority, colors)
                                    HotelCard(
                                        accentColor = prioTone.fg,
                                        modifier = Modifier.animateItem(),
                                    ) {
                                        Row(
                                            modifier = Modifier.fillMaxWidth(),
                                            horizontalArrangement = Arrangement.SpaceBetween,
                                            verticalAlignment = Alignment.CenterVertically,
                                        ) {
                                            Text(
                                                text = req.subject,
                                                style = MaterialTheme.typography.titleMedium,
                                                fontWeight = FontWeight.SemiBold,
                                                color = colors.textPrimary,
                                                modifier = Modifier.weight(1f),
                                            )
                                            StatusPill(StatusFormatter.humanize(req.status), statusTone)
                                        }
                                        Spacer(modifier = Modifier.height(6.dp))
                                        FlowRow(
                                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                                            verticalArrangement = Arrangement.spacedBy(6.dp),
                                        ) {
                                            StatusPill(StatusFormatter.humanize(req.priority), prioTone)
                                            StatusPill(StatusFormatter.humanize(req.requestType), colors.neutral)
                                            req.roomNumber?.let { StatusPill("Room $it", colors.info) }
                                            req.guestName?.let { StatusPill(it, colors.neutral) }
                                        }
                                        req.details?.takeIf { it.isNotBlank() }?.let {
                                            Spacer(modifier = Modifier.height(6.dp))
                                            Text(it, style = MaterialTheme.typography.bodySmall, color = colors.textSecondary)
                                        }
                                        req.slaDueAt?.let {
                                            Spacer(modifier = Modifier.height(4.dp))
                                            KeyValueRow("SLA Due", DateFormatter.formatRelativeTimestamp(it))
                                        }
                                        val isTerminal = req.status.lowercase() in setOf("completed", "cancelled")
                                        if (canUpdateRequests && !isTerminal) {
                                            Spacer(modifier = Modifier.height(10.dp))
                                            FlowRow(
                                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                                verticalArrangement = Arrangement.spacedBy(8.dp),
                                            ) {
                                                if (req.status.lowercase() == "pending") {
                                                    HotelOutlinedButton(
                                                        text = "Acknowledge",
                                                        icon = Icons.Outlined.Check,
                                                        enabled = !state.isMutating,
                                                        onClick = { viewModel.updateRequestStatus(req.id, "acknowledged") },
                                                    )
                                                }
                                                if (req.status.lowercase() in setOf("pending", "acknowledged")) {
                                                    HotelOutlinedButton(
                                                        text = "Start",
                                                        icon = Icons.Outlined.PlayArrow,
                                                        enabled = !state.isMutating,
                                                        onClick = { viewModel.updateRequestStatus(req.id, "in_progress") },
                                                    )
                                                }
                                                HotelPrimaryButton(
                                                    text = "Complete",
                                                    icon = Icons.Outlined.DoneAll,
                                                    enabled = !state.isMutating,
                                                    onClick = { viewModel.updateRequestStatus(req.id, "completed") },
                                                )
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        if (state.wakeupCalls.isEmpty()) {
                            Box(
                                modifier = Modifier
                                    .fillMaxSize()
                                    .verticalScroll(rememberScrollState()),
                                contentAlignment = Alignment.Center,
                            ) {
                                EmptyStateView(
                                    title = "No wake-up calls",
                                    subtitle = "Scheduled guest wake-up calls appear here.",
                                    icon = Icons.Outlined.Alarm,
                                )
                            }
                        } else {
                            LazyColumn(
                                contentPadding = PaddingValues(vertical = 8.dp),
                                verticalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                item(key = "concierge_wake_header") {
                                    Text(
                                        text = "Wake-Up Calls (${state.wakeupTotal})",
                                        style = MaterialTheme.typography.titleMedium,
                                        color = colors.textPrimary,
                                        modifier = Modifier.semantics { heading() },
                                    )
                                }
                                items(state.wakeupCalls, key = { it.id }) { call ->
                                    val wakeTone = when (call.status.lowercase()) {
                                        "answered" -> colors.success
                                        "triggered" -> colors.warning
                                        "snoozed" -> colors.orange
                                        "missed", "cancelled" -> colors.danger
                                        else -> colors.info
                                    }
                                    HotelCard(
                                        accentColor = wakeTone.fg,
                                        modifier = Modifier.animateItem(),
                                    ) {
                                        Row(
                                            modifier = Modifier.fillMaxWidth(),
                                            horizontalArrangement = Arrangement.SpaceBetween,
                                            verticalAlignment = Alignment.CenterVertically,
                                        ) {
                                            Text(
                                                text = listOfNotNull(
                                                    call.roomNumber?.let { "Room $it" },
                                                    call.guestName,
                                                ).joinToString(" · ").ifEmpty { "Booking #${call.bookingId}" },
                                                style = MaterialTheme.typography.titleMedium,
                                                fontWeight = FontWeight.SemiBold,
                                                color = colors.textPrimary,
                                                modifier = Modifier.weight(1f),
                                            )
                                            StatusPill(StatusFormatter.humanize(call.status), wakeTone)
                                        }
                                        Spacer(modifier = Modifier.height(6.dp))
                                        KeyValueRow("Scheduled", DateFormatter.formatTimestamp(call.scheduledFor))
                                        call.bookingNumber?.let { KeyValueRow("Booking #", it) }
                                        call.notes?.takeIf { it.isNotBlank() }?.let {
                                            Spacer(modifier = Modifier.height(4.dp))
                                            Text(it, style = MaterialTheme.typography.bodySmall, color = colors.textSecondary)
                                        }
                                        val isTerminal = call.status.lowercase() in setOf("answered", "cancelled")
                                        if (canUpdateWakeups && !isTerminal) {
                                            Spacer(modifier = Modifier.height(10.dp))
                                            FlowRow(
                                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                                verticalArrangement = Arrangement.spacedBy(8.dp),
                                            ) {
                                                if (call.status.lowercase() in setOf("scheduled", "snoozed")) {
                                                    HotelOutlinedButton(
                                                        text = "Trigger",
                                                        icon = Icons.Outlined.NotificationsActive,
                                                        enabled = !state.isMutating,
                                                        onClick = { viewModel.updateWakeupStatus(call.id, "triggered") },
                                                    )
                                                }
                                                HotelOutlinedButton(
                                                    text = "Snooze",
                                                    icon = Icons.Outlined.Snooze,
                                                    enabled = !state.isMutating,
                                                    onClick = { viewModel.updateWakeupStatus(call.id, "snoozed") },
                                                )
                                                HotelPrimaryButton(
                                                    text = "Answered",
                                                    icon = Icons.Outlined.DoneAll,
                                                    enabled = !state.isMutating,
                                                    onClick = { viewModel.updateWakeupStatus(call.id, "answered") },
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
    }
}
