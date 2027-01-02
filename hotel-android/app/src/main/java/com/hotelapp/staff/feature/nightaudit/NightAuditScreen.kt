package com.hotelapp.staff.feature.nightaudit

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowRight
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.NightlightRound
import androidx.compose.material.icons.outlined.PlayArrow
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.config.ServerConfigStore
import com.hotelapp.staff.core.design.EmptyStateView
import com.hotelapp.staff.core.design.ErrorStateView
import com.hotelapp.staff.core.design.HotelCard
import com.hotelapp.staff.core.design.HotelModalSheetContainer
import com.hotelapp.staff.core.design.HotelPrimaryButton
import com.hotelapp.staff.core.design.HotelPullToRefreshBox
import com.hotelapp.staff.core.design.HotelTheme
import com.hotelapp.staff.core.design.HotelTooltipIconButton
import com.hotelapp.staff.core.design.InlineAlertBanner
import com.hotelapp.staff.core.design.KeyValueRow
import com.hotelapp.staff.core.design.ListCardSkeletonItem
import com.hotelapp.staff.core.design.StatusPill
import com.hotelapp.staff.core.design.hotelTextFieldColors
import com.hotelapp.staff.core.design.rememberPlatformHaptics
import com.hotelapp.staff.core.format.DateFormatter
import com.hotelapp.staff.core.format.MoneyFormatter
import com.hotelapp.staff.core.format.StatusFormatter
import com.hotelapp.staff.data.dto.NightAuditRunWithUserDto

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NightAuditScreen(
    session: StaffSession,
    viewModel: NightAuditViewModel,
    serverConfigStore: ServerConfigStore,
    onBack: () -> Unit,
) {
    val colors = HotelTheme.colors
    val haptics = rememberPlatformHaptics()
    val state by viewModel.uiState.collectAsStateWithLifecycle()
    val config by serverConfigStore.config.collectAsStateWithLifecycle()
    val currency = config.currency
    val canExecute = session.hasPermission("night_audit:execute")
    var showRunDialog by remember { mutableStateOf(false) }

    Scaffold(
        containerColor = colors.surfaceApp,
        topBar = {
            TopAppBar(
                title = {
                    Text(
                        text = "Night Audit",
                        style = MaterialTheme.typography.titleLarge,
                        color = colors.textPrimary,
                    )
                },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(
                            imageVector = Icons.AutoMirrored.Outlined.ArrowBack,
                            contentDescription = "Back",
                            tint = colors.textPrimary,
                        )
                    }
                },
                actions = {
                    HotelTooltipIconButton(
                        tooltip = "Refresh night audit",
                        onClick = {
                            haptics.click()
                            viewModel.refresh()
                        },
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.Refresh,
                            contentDescription = "Refresh",
                            tint = colors.textSecondary,
                        )
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = colors.surfaceApp,
                    titleContentColor = colors.textPrimary,
                ),
            )
        },
    ) { innerPadding ->
        HotelPullToRefreshBox(
            isRefreshing = state.isRefreshing,
            onRefresh = { viewModel.refresh() },
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding),
        ) {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                if (state.isShowingCachedData) {
                    item {
                        InlineAlertBanner(
                            message = "Showing cached night audit data — pull to refresh when online.",
                            tone = colors.warning,
                        )
                    }
                }
                if (!state.actionNotice.isNullOrBlank()) {
                    item {
                        InlineAlertBanner(
                            message = state.actionNotice!!,
                            tone = colors.success,
                            onDismiss = viewModel::clearFeedback,
                        )
                    }
                }
                if (!state.actionError.isNullOrBlank()) {
                    item {
                        InlineAlertBanner(
                            message = state.actionError!!,
                            tone = colors.danger,
                            onDismiss = viewModel::clearFeedback,
                        )
                    }
                }

                item {
                    HotelCard {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column {
                                Text(
                                    text = "Audit Date",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = colors.textSecondary,
                                )
                                Text(
                                    text = DateFormatter.formatDate(state.auditDate),
                                    style = MaterialTheme.typography.titleMedium,
                                    color = colors.textPrimary,
                                )
                            }
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                IconButton(onClick = { viewModel.shiftDate(-1) }) {
                                    Icon(
                                        imageVector = Icons.AutoMirrored.Outlined.KeyboardArrowLeft,
                                        contentDescription = "Previous day",
                                        tint = colors.textPrimary,
                                    )
                                }
                                TextButton(onClick = { viewModel.selectToday() }) {
                                    Text("Today", color = colors.primaryOnSurface)
                                }
                                IconButton(onClick = { viewModel.shiftDate(1) }) {
                                    Icon(
                                        imageVector = Icons.AutoMirrored.Outlined.KeyboardArrowRight,
                                        contentDescription = "Next day",
                                        tint = colors.textPrimary,
                                    )
                                }
                            }
                        }

                        val preview = state.preview
                        if (preview != null) {
                            Spacer(modifier = Modifier.height(10.dp))
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                StatusPill(
                                    label = when {
                                        preview.alreadyRun -> "Already Run"
                                        preview.canRun -> "Ready to Run"
                                        else -> "Pending / Closed"
                                    },
                                    tone = when {
                                        preview.alreadyRun -> colors.success
                                        preview.canRun -> colors.info
                                        else -> colors.warning
                                    },
                                )
                                Text(
                                    text = "${preview.totalUnposted} unposted bookings",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = colors.textSecondary,
                                )
                            }
                            Spacer(modifier = Modifier.height(10.dp))
                            KeyValueRow(
                                "Estimated Revenue",
                                MoneyFormatter.format(preview.estimatedRevenue, currency),
                            )
                            val snap = preview.roomSnapshot
                            Spacer(modifier = Modifier.height(8.dp))
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(12.dp))
                                    .background(colors.surfaceSunken)
                                    .border(1.dp, colors.borderSubtle, RoundedCornerShape(12.dp))
                                    .padding(horizontal = 12.dp, vertical = 10.dp),
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                RoomMetricCell("Avail", snap.available)
                                RoomMetricCell("Occ", snap.occupied)
                                RoomMetricCell("Res", snap.reserved)
                                RoomMetricCell("Dirty", snap.dirty)
                                RoomMetricCell("Maint", snap.maintenance)
                            }

                            if (canExecute) {
                                Spacer(modifier = Modifier.height(12.dp))
                                HotelPrimaryButton(
                                    text = "Run Night Audit",
                                    icon = Icons.Outlined.PlayArrow,
                                    enabled = preview.canRun && !state.isRunningAudit,
                                    isLoading = state.isRunningAudit,
                                    onClick = { showRunDialog = true },
                                    modifier = Modifier.fillMaxWidth(),
                                )
                            }
                        } else if (state.isLoading) {
                            Spacer(modifier = Modifier.height(10.dp))
                            Text(
                                text = "Loading audit preview...",
                                style = MaterialTheme.typography.bodySmall,
                                color = colors.textSecondary,
                            )
                        }
                    }
                }

                item {
                    Text(
                        text = "Audit History",
                        style = MaterialTheme.typography.titleMedium,
                        color = colors.textPrimary,
                        modifier = Modifier
                            .padding(top = 4.dp)
                            .semantics { heading() },
                    )
                }

                when {
                    state.isLoading && state.history.isEmpty() -> {
                        items(3) { ListCardSkeletonItem() }
                    }
                    state.error != null && state.history.isEmpty() -> {
                        item {
                            ErrorStateView(
                                message = state.error!!,
                                onRetry = { viewModel.refresh() },
                            )
                        }
                    }
                    state.history.isEmpty() -> {
                        item {
                            EmptyStateView(
                                title = "No night audit runs yet",
                                subtitle = "Completed daily night audits and journal summaries appear here.",
                                icon = Icons.Outlined.NightlightRound,
                            )
                        }
                    }
                    else -> {
                        items(state.history, key = { it.id }) { run ->
                            NightAuditHistoryCard(
                                run = run,
                                currency = currency,
                                onClick = {
                                    haptics.click()
                                    viewModel.openAuditDetails(run.id)
                                },
                            )
                        }
                    }
                }
            }
        }
    }

    if (showRunDialog) {
        RunNightAuditDialog(
            auditDate = state.auditDate,
            isRunning = state.isRunningAudit,
            onConfirm = { notes ->
                viewModel.runNightAudit(notes = notes) {
                    showRunDialog = false
                }
            },
            onDismiss = { if (!state.isRunningAudit) showRunDialog = false },
        )
    }

    if (state.selectedDetails != null || state.isLoadingDetails) {
        NightAuditDetailsSheet(
            state = state,
            currency = currency,
            onDismiss = viewModel::closeAuditDetails,
        )
    }
}

@Composable
private fun RoomMetricCell(label: String, count: Int) {
    val colors = HotelTheme.colors
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Text(
            text = count.toString(),
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.Bold,
            color = colors.textPrimary,
        )
        Text(
            text = label,
            style = MaterialTheme.typography.labelSmall,
            color = colors.textMuted,
        )
    }
}

@Composable
private fun NightAuditHistoryCard(
    run: NightAuditRunWithUserDto,
    currency: String,
    onClick: () -> Unit,
) {
    val colors = HotelTheme.colors
    HotelCard(onClick = onClick) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column {
                Text(
                    text = DateFormatter.formatDate(run.auditDate),
                    style = MaterialTheme.typography.titleSmall,
                    color = colors.textPrimary,
                )
                Text(
                    text = listOfNotNull(
                        run.runByUsername?.takeIf { it.isNotBlank() }?.let { "By $it" },
                        "${run.totalBookingsPosted} posted",
                    ).joinToString(" · "),
                    style = MaterialTheme.typography.bodySmall,
                    color = colors.textSecondary,
                )
            }
            StatusPill(
                label = StatusFormatter.humanize(run.status),
                tone = StatusFormatter.taskTone(run.status, colors),
            )
        }
        Spacer(modifier = Modifier.height(8.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = "Revenue: ${MoneyFormatter.format(run.totalRevenue, currency)}",
                style = MaterialTheme.typography.labelLarge,
                color = colors.textPrimary,
            )
            Text(
                text = "Occupancy: ${run.occupancyRate.stripTrailingZeros().toPlainString()}%",
                style = MaterialTheme.typography.labelLarge,
                color = colors.textSecondary,
            )
        }
    }
}

@Composable
private fun RunNightAuditDialog(
    auditDate: String,
    isRunning: Boolean,
    onConfirm: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val colors = HotelTheme.colors
    var notes by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = { if (!isRunning) onDismiss() },
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        shape = RoundedCornerShape(20.dp),
        containerColor = colors.surfaceOverlay,
        title = { Text("Run Night Audit", color = colors.textPrimary, style = MaterialTheme.typography.titleLarge) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(
                    text = "Post daily room charges and close business date $auditDate?",
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.textSecondary,
                )
                OutlinedTextField(
                    value = notes,
                    onValueChange = { notes = it },
                    enabled = !isRunning,
                    label = { Text("Notes (optional)") },
                    minLines = 2,
                    shape = RoundedCornerShape(12.dp),
                    colors = hotelTextFieldColors(),
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            HotelPrimaryButton(
                text = if (isRunning) "Running..." else "Confirm Run",
                isLoading = isRunning,
                enabled = !isRunning,
                onClick = { onConfirm(notes) },
            )
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !isRunning) {
                Text("Cancel", color = colors.textSecondary)
            }
        },
    )
}

@Composable
private fun NightAuditDetailsSheet(
    state: NightAuditUiState,
    currency: String,
    onDismiss: () -> Unit,
) {
    val colors = HotelTheme.colors
    HotelModalSheetContainer(onDismiss = onDismiss) {
        val details = state.selectedDetails
        if (details == null) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(200.dp),
                contentAlignment = Alignment.Center,
            ) {
                CircularProgressIndicator(color = colors.primaryMain)
            }
            return@HotelModalSheetContainer
        }

        val run = details.auditRun
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp)
                .padding(bottom = 16.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column {
                    Text(
                        text = "Night Audit · ${DateFormatter.formatDate(run.auditDate)}",
                        style = MaterialTheme.typography.titleLarge,
                        color = colors.textPrimary,
                    )
                    run.runByUsername?.takeIf { it.isNotBlank() }?.let { by ->
                        Text(
                            text = "Run by $by",
                            style = MaterialTheme.typography.bodySmall,
                            color = colors.textSecondary,
                        )
                    }
                }
                IconButton(onClick = onDismiss) {
                    Icon(
                        imageVector = Icons.Outlined.Close,
                        contentDescription = "Close details",
                        tint = colors.textSecondary,
                    )
                }
            }

            Spacer(modifier = Modifier.height(8.dp))
            KeyValueRow("Revenue", MoneyFormatter.format(run.totalRevenue, currency))
            KeyValueRow("Bookings Posted", "${run.totalBookingsPosted}")
            KeyValueRow("Occupancy", "${run.occupancyRate.stripTrailingZeros().toPlainString()}%")

            Spacer(modifier = Modifier.height(10.dp))
            HorizontalDivider(color = colors.borderSubtle, thickness = 1.dp)

            LazyColumn(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 120.dp, max = 360.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (details.journalSections.isNotEmpty()) {
                    item {
                        Text(
                            text = "Journal Sections",
                            style = MaterialTheme.typography.titleSmall,
                            color = colors.textPrimary,
                            modifier = Modifier.padding(top = 8.dp),
                        )
                    }
                    items(details.journalSections, key = { it.entryType }) { sec ->
                        HotelCard {
                            Text(
                                text = sec.displayName.ifBlank { StatusFormatter.humanize(sec.entryType) },
                                style = MaterialTheme.typography.labelLarge,
                                color = colors.textPrimary,
                            )
                            Spacer(modifier = Modifier.height(4.dp))
                            KeyValueRow("Total Debit", MoneyFormatter.format(sec.totalDebit, currency))
                            KeyValueRow("Total Credit", MoneyFormatter.format(sec.totalCredit, currency))
                        }
                    }
                }

                if (details.postedBookings.isNotEmpty()) {
                    item {
                        Text(
                            text = "Posted Bookings (${details.postedBookings.size})",
                            style = MaterialTheme.typography.titleSmall,
                            color = colors.textPrimary,
                            modifier = Modifier.padding(top = 6.dp),
                        )
                    }
                    items(details.postedBookings, key = { it.bookingId }) { booking ->
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(10.dp))
                                .background(colors.surfaceSunken)
                                .border(1.dp, colors.borderSubtle, RoundedCornerShape(10.dp))
                                .padding(horizontal = 10.dp, vertical = 8.dp),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = "${booking.bookingNumber} · Room ${booking.roomNumber}",
                                    style = MaterialTheme.typography.labelLarge,
                                    color = colors.textPrimary,
                                )
                                Text(
                                    text = booking.guestName,
                                    style = MaterialTheme.typography.labelSmall,
                                    color = colors.textSecondary,
                                )
                            }
                            Spacer(modifier = Modifier.width(8.dp))
                            Text(
                                text = MoneyFormatter.format(booking.totalAmount, currency),
                                style = MaterialTheme.typography.labelLarge,
                                color = colors.textPrimary,
                            )
                        }
                    }
                }
            }
        }
    }
}
