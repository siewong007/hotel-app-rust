package com.hotelapp.staff.feature.support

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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.SupportAgent
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.design.EmptyStateView
import com.hotelapp.staff.core.design.ErrorStateView
import com.hotelapp.staff.core.design.FilterChipRow
import com.hotelapp.staff.core.design.FilterOption
import com.hotelapp.staff.core.design.HotelAvatar
import com.hotelapp.staff.core.design.HotelCard
import com.hotelapp.staff.core.design.HotelPullToRefreshBox
import com.hotelapp.staff.core.design.HotelSearchBar
import com.hotelapp.staff.core.design.HotelTheme
import com.hotelapp.staff.core.design.HotelTooltipIconButton
import com.hotelapp.staff.core.design.InlineAlertBanner
import com.hotelapp.staff.core.design.ListCardSkeletonItem
import com.hotelapp.staff.core.design.StatusPill
import com.hotelapp.staff.core.design.StatusTone
import com.hotelapp.staff.core.design.rememberPlatformHaptics
import com.hotelapp.staff.core.format.DateFormatter
import com.hotelapp.staff.core.format.StatusFormatter
import com.hotelapp.staff.data.dto.SupportConversationSummaryDto

private val QUEUE_OPTIONS = listOf(
    FilterOption("all", "All Queues"),
    FilterOption("unassigned", "Unassigned"),
    FilterOption("mine", "Mine"),
    FilterOption("escalated", "Escalated"),
    FilterOption("sla_at_risk", "SLA Risk"),
)

private val STATUS_OPTIONS = listOf(
    FilterOption("open", "Open"),
    FilterOption("waiting_for_staff", "Waiting Staff"),
    FilterOption("resolved", "Resolved"),
    FilterOption("closed", "Closed"),
    FilterOption("all", "All"),
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SupportInboxScreen(
    session: StaffSession,
    viewModel: SupportViewModel,
    onBack: () -> Unit,
) {
    val colors = HotelTheme.colors
    val haptics = rememberPlatformHaptics()
    val state by viewModel.uiState.collectAsStateWithLifecycle()

    Scaffold(
        containerColor = colors.surfaceApp,
        topBar = {
            TopAppBar(
                title = {
                    Text(
                        text = "Support Inbox",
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
                        tooltip = "Refresh inbox",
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
                item {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        SupportMetricChip("Open", state.metrics.totalOpen, colors.info, Modifier.weight(1f))
                        SupportMetricChip("Waiting", state.metrics.waitingForStaff, colors.warning, Modifier.weight(1f))
                        SupportMetricChip("Unassigned", state.metrics.unassigned, colors.neutral, Modifier.weight(1f))
                        SupportMetricChip(
                            "Breached",
                            state.metrics.breached,
                            if (state.metrics.breached > 0) colors.danger else colors.neutral,
                            Modifier.weight(1f),
                        )
                    }
                }

                item {
                    HotelSearchBar(
                        query = state.searchQuery,
                        onQueryChange = viewModel::setSearchQuery,
                        placeholder = "Search guest, booking #, or conversation #...",
                    )
                }

                item {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChipRow(
                            options = QUEUE_OPTIONS,
                            selected = state.queueFilter,
                            onSelect = viewModel::setQueueFilter,
                        )
                        FilterChipRow(
                            options = STATUS_OPTIONS,
                            selected = state.statusFilter,
                            onSelect = viewModel::setStatusFilter,
                        )
                    }
                }

                if (!state.actionNotice.isNullOrBlank() && state.selectedDetail == null) {
                    item {
                        InlineAlertBanner(
                            message = state.actionNotice!!,
                            tone = colors.success,
                            onDismiss = viewModel::clearNotice,
                        )
                    }
                }

                when {
                    state.isLoading && state.items.isEmpty() -> {
                        items(4) { ListCardSkeletonItem() }
                    }
                    state.error != null && state.items.isEmpty() -> {
                        item {
                            ErrorStateView(
                                message = state.error!!,
                                onRetry = { viewModel.refresh() },
                            )
                        }
                    }
                    state.items.isEmpty() -> {
                        item {
                            EmptyStateView(
                                title = "No support conversations",
                                subtitle = "No conversations match the current queue and status filters.",
                                icon = Icons.Outlined.SupportAgent,
                            )
                        }
                    }
                    else -> {
                        items(state.items, key = { it.id }) { item ->
                            SupportConversationCard(
                                item = item,
                                onClick = {
                                    haptics.click()
                                    viewModel.openConversation(item.id)
                                },
                            )
                        }
                    }
                }
            }
        }
    }

    if (state.selectedDetail != null || state.isLoadingDetail) {
        SupportConversationSheet(
            session = session,
            state = state,
            onDismiss = viewModel::closeConversation,
            onClearConflict = viewModel::clearConflictBanner,
            onClearError = viewModel::clearDetailError,
            onSendMessage = { body, clearInput ->
                viewModel.sendMessage(body, onSuccess = clearInput)
            },
            onApplyAction = { action, assigneeId, priority, reason, summary, onDone ->
                viewModel.applyAction(
                    action = action,
                    assigneeId = assigneeId,
                    priority = priority,
                    reason = reason,
                    resolutionSummary = summary,
                    onSuccess = onDone,
                )
            },
        )
    }
}

@Composable
private fun SupportMetricChip(
    label: String,
    count: Long,
    tone: StatusTone,
    modifier: Modifier = Modifier,
) {
    val colors = HotelTheme.colors
    Column(
        modifier = modifier
            .clip(RoundedCornerShape(12.dp))
            .background(tone.bg)
            .border(1.dp, tone.border, RoundedCornerShape(12.dp))
            .padding(horizontal = 8.dp, vertical = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            text = count.toString(),
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.Bold,
            color = tone.fg,
        )
        Text(
            text = label,
            style = MaterialTheme.typography.labelSmall,
            color = colors.textSecondary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun SupportConversationCard(
    item: SupportConversationSummaryDto,
    onClick: () -> Unit,
) {
    val colors = HotelTheme.colors
    val accent = when {
        item.isSlaBreached -> colors.danger.fg
        item.isSlaAtRisk -> colors.warning.fg
        item.unreadCount > 0 -> colors.primaryMain
        else -> null
    }
    HotelCard(
        onClick = onClick,
        accentColor = accent,
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.Top,
        ) {
            Row(
                modifier = Modifier.weight(1f),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                HotelAvatar(name = item.guestName.ifBlank { "Guest" }, size = 38.dp)
                Spacer(modifier = Modifier.width(10.dp))
                Column(modifier = Modifier.weight(1f)) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            text = item.guestName.ifBlank { "Guest #${item.guestId}" },
                            style = MaterialTheme.typography.titleSmall,
                            color = colors.textPrimary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f, fill = false),
                        )
                        if (item.unreadCount > 0) {
                            Box(
                                modifier = Modifier
                                    .clip(CircleShape)
                                    .background(colors.primaryMain)
                                    .padding(horizontal = 6.dp, vertical = 1.dp),
                            ) {
                                Text(
                                    text = "${item.unreadCount}",
                                    style = MaterialTheme.typography.labelSmall,
                                    color = colors.primaryContrastText,
                                )
                            }
                        }
                    }
                    val contextLine = listOfNotNull(
                        item.conversationNumber.takeIf { it.isNotBlank() },
                        item.roomNumber?.takeIf { it.isNotBlank() }?.let { "Room $it" },
                        item.bookingReference?.takeIf { it.isNotBlank() },
                    ).joinToString(" · ")
                    if (contextLine.isNotEmpty()) {
                        Text(
                            text = contextLine,
                            style = MaterialTheme.typography.labelSmall,
                            color = colors.textSecondary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
            Spacer(modifier = Modifier.width(8.dp))
            Text(
                text = DateFormatter.formatRelativeTimestamp(item.lastActivityAt),
                style = MaterialTheme.typography.labelSmall,
                color = colors.textMuted,
            )
        }

        if (!item.lastMessagePreview.isNullOrBlank()) {
            Spacer(modifier = Modifier.height(8.dp))
            Text(
                text = item.lastMessagePreview,
                style = MaterialTheme.typography.bodySmall,
                color = colors.textSecondary,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }

        Spacer(modifier = Modifier.height(8.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            StatusPill(
                label = StatusFormatter.humanize(item.status),
                tone = StatusFormatter.taskTone(item.status, colors),
            )
            StatusPill(
                label = StatusFormatter.humanize(item.priority),
                tone = StatusFormatter.priorityTone(item.priority, colors),
            )
            if (item.isSlaBreached) {
                StatusPill(label = "SLA Breached", tone = colors.danger)
            } else if (item.isSlaAtRisk) {
                StatusPill(label = "SLA Risk", tone = colors.warning)
            }
            Spacer(modifier = Modifier.weight(1f))
            Text(
                text = item.assignedToName?.takeIf { it.isNotBlank() } ?: "Unassigned",
                style = MaterialTheme.typography.labelSmall,
                color = colors.textMuted,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
