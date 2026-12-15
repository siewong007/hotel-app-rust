package com.hotelapp.staff.feature.shifts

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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.AssignmentTurnedIn
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.DoneAll
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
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
import com.hotelapp.staff.core.design.HotelModalSheetContainer
import com.hotelapp.staff.core.design.HotelOutlinedButton
import com.hotelapp.staff.core.design.HotelPrimaryButton
import com.hotelapp.staff.core.design.HotelPullToRefreshBox
import com.hotelapp.staff.core.design.HotelSnackbarHost
import com.hotelapp.staff.core.design.HotelTheme
import com.hotelapp.staff.core.design.HotelTooltipIconButton
import com.hotelapp.staff.core.design.InlineAlertBanner
import com.hotelapp.staff.core.design.ListCardSkeleton
import com.hotelapp.staff.core.design.OnResumeRefreshEffect
import com.hotelapp.staff.core.design.StatusPill
import com.hotelapp.staff.core.design.hotelTextFieldColors
import com.hotelapp.staff.core.design.rememberPlatformHaptics
import com.hotelapp.staff.core.format.DateFormatter
import com.hotelapp.staff.core.format.StatusFormatter
import com.hotelapp.staff.core.ui.CollectEffects

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ShiftsScreen(
    session: StaffSession,
    viewModel: ShiftsViewModel,
    onBack: () -> Unit,
) {
    val colors = HotelTheme.colors
    val haptics = rememberPlatformHaptics()
    val state by viewModel.uiState.collectAsStateWithLifecycle()
    val canUpdate = session.hasAnyPermission("bookings:update", "bookings:manage")
    val scrollBehavior = TopAppBarDefaults.pinnedScrollBehavior()
    val snackbarHostState = remember { SnackbarHostState() }
    val listState = rememberLazyListState()
    var showCreateSheet by remember { mutableStateOf(false) }

    val shouldLoadMore by remember(state.items.size, state.total, state.hasMore, state.isLoadingMore) {
        derivedStateOf {
            val lastVisible = listState.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0
            state.hasMore && state.items.isNotEmpty() && state.items.size < state.total && !state.isLoadingMore && lastVisible >= state.items.size - 3
        }
    }
    LaunchedEffect(shouldLoadMore) {
        if (shouldLoadMore) viewModel.loadMore()
    }

    CollectEffects(viewModel.effects) { effect ->
        when (effect) {
            is ShiftsEffect.ShowMessage -> {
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
                    title = { Text("Shift Handover Logbook", color = colors.textPrimary) },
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
        floatingActionButton = {
            if (canUpdate) {
                FloatingActionButton(
                    onClick = {
                        viewModel.clearSheetError()
                        showCreateSheet = true
                    },
                    containerColor = colors.primaryMain,
                    contentColor = colors.primaryContrastText,
                ) {
                    Icon(Icons.Outlined.Add, contentDescription = "Log Shift Handover")
                }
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
            FilterChipRow(
                options = listOf(
                    FilterOption("all", "All Statuses"),
                    FilterOption("open", "Open", dotColor = colors.warning.fg),
                    FilterOption("acknowledged", "Acknowledged", dotColor = colors.info.fg),
                    FilterOption("resolved", "Resolved", dotColor = colors.success.fg),
                ),
                selected = state.statusFilter,
                onSelect = viewModel::setStatusFilter,
            )
            Spacer(modifier = Modifier.height(6.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                FilterChip(
                    selected = state.pinnedOnly,
                    onClick = viewModel::togglePinnedOnly,
                    label = { Text("Pinned") },
                    leadingIcon = {
                        Icon(
                            Icons.Outlined.PushPin,
                            contentDescription = null,
                            modifier = Modifier.size(16.dp),
                        )
                    },
                    colors = FilterChipDefaults.filterChipColors(
                        selectedContainerColor = colors.primarySubtle,
                        selectedLabelColor = colors.primaryOnSurface,
                        selectedLeadingIconColor = colors.primaryOnSurface,
                    ),
                )
                Box(modifier = Modifier.weight(1f)) {
                    FilterChipRow(
                        options = listOf(
                            FilterOption("all", "All Shifts"),
                            FilterOption("morning", "Morning"),
                            FilterOption("afternoon", "Afternoon"),
                            FilterOption("night", "Night"),
                        ),
                        selected = state.shiftFilter,
                        onSelect = viewModel::setShiftFilter,
                    )
                }
            }
            if (state.isShowingCachedData) {
                Spacer(modifier = Modifier.height(8.dp))
                InlineAlertBanner(
                    message = "Showing cached shift handovers — pull to refresh when online.",
                    tone = colors.warning,
                )
            }
            Spacer(modifier = Modifier.height(6.dp))

            when {
                state.isLoading -> ListCardSkeleton()
                state.error != null && state.items.isEmpty() -> ErrorStateView(
                    message = state.error!!,
                    onRetry = { viewModel.refresh() },
                )
                else -> HotelPullToRefreshBox(
                    isRefreshing = state.isRefreshing,
                    onRefresh = { viewModel.refresh() },
                    modifier = Modifier.fillMaxSize(),
                ) {
                    if (state.items.isEmpty()) {
                        Box(
                            modifier = Modifier
                                .fillMaxSize()
                                .verticalScroll(rememberScrollState()),
                            contentAlignment = Alignment.Center,
                        ) {
                            EmptyStateView(
                                title = "No handover notes",
                                subtitle = "Shift notes, pinned alerts, and pending follow-ups appear here.",
                                icon = Icons.Outlined.AssignmentTurnedIn,
                            )
                        }
                    } else {
                        LazyColumn(
                            state = listState,
                            contentPadding = PaddingValues(top = 4.dp, bottom = if (canUpdate) 88.dp else 16.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            item(key = "shifts_header") {
                                Text(
                                    text = "Handover Notes (${state.total})",
                                    style = MaterialTheme.typography.titleMedium,
                                    color = colors.textPrimary,
                                    modifier = Modifier.semantics { heading() },
                                )
                            }
                            items(state.items, key = { it.id }) { handover ->
                                val statusTone = when (handover.status.lowercase()) {
                                    "resolved" -> colors.success
                                    "acknowledged" -> colors.info
                                    else -> colors.warning
                                }
                                val prioTone = StatusFormatter.priorityTone(handover.priority, colors)
                                HotelCard(
                                    accentColor = if (handover.isPinned) colors.primaryMain else statusTone.fg,
                                    modifier = Modifier.animateItem(),
                                ) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text(
                                            text = handover.title,
                                            style = MaterialTheme.typography.titleMedium,
                                            fontWeight = FontWeight.SemiBold,
                                            color = colors.textPrimary,
                                            modifier = Modifier.weight(1f),
                                        )
                                        StatusPill(
                                            label = StatusFormatter.humanize(handover.status),
                                            tone = statusTone,
                                        )
                                    }
                                    Spacer(modifier = Modifier.height(6.dp))
                                    FlowRow(
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                        verticalArrangement = Arrangement.spacedBy(6.dp),
                                    ) {
                                        if (handover.isPinned) {
                                            StatusPill("Pinned", colors.info)
                                        }
                                        StatusPill(
                                            "${DateFormatter.formatDate(handover.shiftDate)} · ${StatusFormatter.humanize(handover.shiftName)}",
                                            colors.neutral,
                                        )
                                        StatusPill(StatusFormatter.humanize(handover.category), colors.neutral)
                                        if (handover.priority != "normal") {
                                            StatusPill(StatusFormatter.humanize(handover.priority), prioTone)
                                        }
                                        handover.roomNumber?.let { StatusPill("Room $it", colors.info) }
                                        handover.bookingNumber?.let { StatusPill(it, colors.neutral) }
                                    }
                                    Spacer(modifier = Modifier.height(8.dp))
                                    Text(
                                        text = handover.body,
                                        style = MaterialTheme.typography.bodyMedium,
                                        color = colors.textSecondary,
                                    )
                                    Spacer(modifier = Modifier.height(8.dp))
                                    val meta = listOfNotNull(
                                        handover.createdByName?.let { "Logged by $it" },
                                        handover.acknowledgedByName?.let { "Ack by $it" },
                                        handover.resolvedByName?.let { "Resolved by $it" },
                                    ).joinToString(" · ")
                                    if (meta.isNotEmpty()) {
                                        Text(
                                            text = meta,
                                            style = MaterialTheme.typography.labelSmall,
                                            color = colors.textMuted,
                                        )
                                    }
                                    if (canUpdate && handover.status.lowercase() != "resolved") {
                                        Spacer(modifier = Modifier.height(10.dp))
                                        Row(
                                            modifier = Modifier.fillMaxWidth(),
                                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                                        ) {
                                            if (handover.status.lowercase() == "open") {
                                                HotelOutlinedButton(
                                                    text = "Acknowledge",
                                                    icon = Icons.Outlined.Check,
                                                    enabled = !state.isMutating,
                                                    onClick = { viewModel.acknowledge(handover.id) },
                                                    modifier = Modifier.weight(1f),
                                                )
                                            }
                                            HotelPrimaryButton(
                                                text = "Resolve",
                                                icon = Icons.Outlined.DoneAll,
                                                enabled = !state.isMutating,
                                                onClick = { viewModel.resolve(handover.id) },
                                                modifier = Modifier.weight(1f),
                                            )
                                        }
                                    }
                                }
                            }
                            if (state.isLoadingMore) {
                                item(key = "shifts_loading_more") {
                                    Box(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(vertical = 12.dp),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        CircularProgressIndicator(modifier = Modifier.size(22.dp), color = colors.primaryMain)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if (showCreateSheet) {
        CreateHandoverSheet(
            isSubmitting = state.isMutating,
            errorMessage = state.sheetError,
            onDismiss = {
                viewModel.clearSheetError()
                showCreateSheet = false
            },
            onSubmit = { shiftName, category, priority, title, body, isPinned ->
                viewModel.createHandover(shiftName, category, priority, title, body, isPinned) {
                    showCreateSheet = false
                }
            },
        )
    }
}

@Composable
private fun CreateHandoverSheet(
    isSubmitting: Boolean,
    errorMessage: String?,
    onDismiss: () -> Unit,
    onSubmit: (shiftName: String, category: String, priority: String, title: String, body: String, isPinned: Boolean) -> Unit,
) {
    val colors = HotelTheme.colors
    var shiftName by remember { mutableStateOf("morning") }
    var category by remember { mutableStateOf("general") }
    var priority by remember { mutableStateOf("normal") }
    var title by remember { mutableStateOf("") }
    var body by remember { mutableStateOf("") }
    var isPinned by remember { mutableStateOf(false) }

    HotelModalSheetContainer(
        dismissible = !isSubmitting,
        onDismiss = { if (!isSubmitting) onDismiss() },
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = "Log Shift Handover",
                style = MaterialTheme.typography.titleLarge,
                color = colors.textPrimary,
            )
            if (!errorMessage.isNullOrBlank()) {
                InlineAlertBanner(message = errorMessage, tone = colors.danger)
            }
            Text("Shift", style = MaterialTheme.typography.labelMedium, color = colors.textSecondary)
            FilterChipRow(
                options = listOf(
                    FilterOption("morning", "Morning"),
                    FilterOption("afternoon", "Afternoon"),
                    FilterOption("night", "Night"),
                ),
                selected = shiftName,
                onSelect = { if (!isSubmitting) shiftName = it },
            )
            Text("Category", style = MaterialTheme.typography.labelMedium, color = colors.textSecondary)
            FilterChipRow(
                options = listOf(
                    FilterOption("general", "General"),
                    FilterOption("vip", "VIP"),
                    FilterOption("arrival", "Arrival"),
                    FilterOption("departure", "Departure"),
                    FilterOption("maintenance", "Maintenance"),
                    FilterOption("billing", "Billing"),
                    FilterOption("urgent", "Urgent"),
                ),
                selected = category,
                onSelect = { if (!isSubmitting) category = it },
            )
            Text("Priority", style = MaterialTheme.typography.labelMedium, color = colors.textSecondary)
            FilterChipRow(
                options = listOf(
                    FilterOption("low", "Low"),
                    FilterOption("normal", "Normal"),
                    FilterOption("high", "High"),
                    FilterOption("urgent", "Urgent"),
                ),
                selected = priority,
                onSelect = { if (!isSubmitting) priority = it },
            )
            OutlinedTextField(
                value = title,
                onValueChange = { title = it },
                enabled = !isSubmitting,
                label = { Text("Title (required)") },
                singleLine = true,
                shape = RoundedCornerShape(12.dp),
                colors = hotelTextFieldColors(),
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                value = body,
                onValueChange = { body = it },
                enabled = !isSubmitting,
                label = { Text("Handover Notes (required)") },
                minLines = 3,
                shape = RoundedCornerShape(12.dp),
                colors = hotelTextFieldColors(),
                modifier = Modifier.fillMaxWidth(),
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("Pin to top of shift log", style = MaterialTheme.typography.bodyMedium, color = colors.textPrimary)
                Switch(
                    checked = isPinned,
                    enabled = !isSubmitting,
                    onCheckedChange = { isPinned = it },
                    colors = SwitchDefaults.colors(
                        checkedThumbColor = colors.primaryContrastText,
                        checkedTrackColor = colors.primaryMain,
                    ),
                )
            }
            HotelPrimaryButton(
                text = if (isSubmitting) "Saving..." else "Post Handover",
                isLoading = isSubmitting,
                enabled = !isSubmitting && title.trim().isNotEmpty() && body.trim().isNotEmpty(),
                onClick = { onSubmit(shiftName, category, priority, title, body, isPinned) },
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}
