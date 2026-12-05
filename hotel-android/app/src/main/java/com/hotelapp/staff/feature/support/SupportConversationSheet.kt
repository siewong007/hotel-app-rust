package com.hotelapp.staff.feature.support

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.Send
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.AssistChipDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.design.HotelModalSheetContainer
import com.hotelapp.staff.core.design.HotelPrimaryButton
import com.hotelapp.staff.core.design.HotelTheme
import com.hotelapp.staff.core.design.InlineAlertBanner
import com.hotelapp.staff.core.design.StatusPill
import com.hotelapp.staff.core.design.hotelTextFieldColors
import com.hotelapp.staff.core.format.DateFormatter
import com.hotelapp.staff.core.format.StatusFormatter
import com.hotelapp.staff.data.dto.SupportAgentDto
import com.hotelapp.staff.data.dto.SupportMessageDto

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SupportConversationSheet(
    session: StaffSession,
    state: SupportUiState,
    onDismiss: () -> Unit,
    onClearConflict: () -> Unit,
    onClearError: () -> Unit,
    onSendMessage: (String, () -> Unit) -> Unit,
    onApplyAction: (
        action: String,
        assigneeId: Long?,
        priority: String?,
        reason: String?,
        resolutionSummary: String?,
        onDone: () -> Unit,
    ) -> Unit,
) {
    val colors = HotelTheme.colors
    var replyText by remember { mutableStateOf("") }
    var showAssignDialog by remember { mutableStateOf(false) }
    var reasonActionMode by remember { mutableStateOf<String?>(null) }

    HotelModalSheetContainer(
        onDismiss = onDismiss,
        dismissible = !state.isSubmitting,
    ) {
        val detail = state.selectedDetail
        if (detail == null) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(220.dp),
                contentAlignment = Alignment.Center,
            ) {
                CircularProgressIndicator(color = colors.primaryMain)
            }
            return@HotelModalSheetContainer
        }

        val conv = detail.conversation
        val normalizedStatus = conv.status.lowercase()
        val canAssign = session.hasPermission("support:assign")
        val canWrite = session.hasPermission("support:write")
        val canEscalate = session.hasPermission("support:escalate")
        val canManage = session.hasPermission("support:manage")

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp)
                .padding(bottom = 16.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.Top,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = conv.guestName.ifBlank { "Guest #${conv.guestId}" },
                        style = MaterialTheme.typography.titleLarge,
                        color = colors.textPrimary,
                    )
                    val metaLine = listOfNotNull(
                        conv.conversationNumber.takeIf { it.isNotBlank() },
                        conv.roomNumber?.takeIf { it.isNotBlank() }?.let { "Room $it" },
                        conv.bookingReference?.takeIf { it.isNotBlank() },
                        "v${conv.version}",
                    ).joinToString(" · ")
                    Text(
                        text = metaLine,
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.textSecondary,
                    )
                    if (!conv.subject.isNullOrBlank()) {
                        Spacer(modifier = Modifier.height(2.dp))
                        Text(
                            text = conv.subject,
                            style = MaterialTheme.typography.labelLarge,
                            color = colors.textPrimary,
                        )
                    }
                }
                IconButton(onClick = onDismiss, enabled = !state.isSubmitting) {
                    Icon(
                        imageVector = Icons.Outlined.Close,
                        contentDescription = "Close thread",
                        tint = colors.textSecondary,
                    )
                }
            }

            Spacer(modifier = Modifier.height(8.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                StatusPill(
                    label = StatusFormatter.humanize(conv.status),
                    tone = StatusFormatter.taskTone(conv.status, colors),
                )
                StatusPill(
                    label = StatusFormatter.humanize(conv.priority),
                    tone = StatusFormatter.priorityTone(conv.priority, colors),
                )
                if (conv.isSlaBreached) {
                    StatusPill(label = "SLA Breached", tone = colors.danger)
                } else if (conv.isSlaAtRisk) {
                    StatusPill(label = "SLA At Risk", tone = colors.warning)
                }
                conv.assignedToName?.takeIf { it.isNotBlank() }?.let { assignee ->
                    StatusPill(label = "Assigned: $assignee", tone = colors.info)
                }
            }

            if (!state.conflictBanner.isNullOrBlank()) {
                Spacer(modifier = Modifier.height(10.dp))
                InlineAlertBanner(
                    message = state.conflictBanner,
                    tone = colors.warning,
                    onDismiss = onClearConflict,
                )
            }

            if (!state.detailError.isNullOrBlank()) {
                Spacer(modifier = Modifier.height(10.dp))
                InlineAlertBanner(
                    message = state.detailError,
                    tone = colors.danger,
                    onDismiss = onClearError,
                )
            }

            val showActions = canAssign || canWrite || canEscalate || canManage
            if (showActions) {
                Spacer(modifier = Modifier.height(10.dp))
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    if (canAssign && conv.assignedToUserId != session.user.id) {
                        SupportActionChip(
                            label = "Claim",
                            enabled = !state.isSubmitting,
                            onClick = { onApplyAction("claim", null, null, null, null) {} },
                        )
                    }
                    if (canAssign && conv.assignedToUserId != null) {
                        SupportActionChip(
                            label = "Release",
                            enabled = !state.isSubmitting,
                            onClick = { onApplyAction("release", null, null, null, null) {} },
                        )
                    }
                    if (canAssign && state.agents.isNotEmpty()) {
                        SupportActionChip(
                            label = "Assign",
                            enabled = !state.isSubmitting,
                            onClick = { showAssignDialog = true },
                        )
                    }
                    if (canWrite && normalizedStatus !in setOf("resolved", "closed")) {
                        SupportActionChip(
                            label = "Resolve",
                            enabled = !state.isSubmitting,
                            onClick = { reasonActionMode = "resolve" },
                        )
                    }
                    if (canEscalate && normalizedStatus != "closed") {
                        SupportActionChip(
                            label = "Escalate",
                            enabled = !state.isSubmitting,
                            onClick = { reasonActionMode = "escalate" },
                        )
                    }
                    if (canManage && normalizedStatus != "closed") {
                        SupportActionChip(
                            label = "Close",
                            enabled = !state.isSubmitting,
                            onClick = { onApplyAction("close", null, null, null, null) {} },
                        )
                    }
                    if (canManage && normalizedStatus in setOf("resolved", "closed")) {
                        SupportActionChip(
                            label = "Reopen",
                            enabled = !state.isSubmitting,
                            onClick = { onApplyAction("reopen", null, null, null, null) {} },
                        )
                    }
                }
            }

            Spacer(modifier = Modifier.height(10.dp))
            HorizontalDivider(color = colors.borderSubtle, thickness = 1.dp)

            LazyColumn(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 140.dp, max = 340.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                item { Spacer(modifier = Modifier.height(4.dp)) }
                if (detail.messages.isEmpty()) {
                    item {
                        Text(
                            text = "No messages yet in this conversation.",
                            style = MaterialTheme.typography.bodySmall,
                            color = colors.textMuted,
                            modifier = Modifier.padding(vertical = 12.dp),
                        )
                    }
                } else {
                    items(detail.messages, key = { it.id }) { msg ->
                        SupportMessageBubble(msg = msg)
                    }
                }
                if (detail.events.isNotEmpty()) {
                    item {
                        Text(
                            text = "Activity Log",
                            style = MaterialTheme.typography.labelMedium,
                            color = colors.textMuted,
                            modifier = Modifier.padding(top = 6.dp),
                        )
                    }
                    items(detail.events, key = { "ev_${it.id}" }) { ev ->
                        val summaryText = listOfNotNull(
                            StatusFormatter.humanize(ev.eventType),
                            ev.actorName?.takeIf { it.isNotBlank() },
                            ev.body?.takeIf { it.isNotBlank() },
                        ).joinToString(" · ")
                        Text(
                            text = "$summaryText (${DateFormatter.formatRelativeTimestamp(ev.createdAt)})",
                            style = MaterialTheme.typography.labelSmall,
                            color = colors.textSecondary,
                        )
                    }
                }
            }

            if (canWrite && normalizedStatus != "closed") {
                Spacer(modifier = Modifier.height(10.dp))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.Bottom,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    OutlinedTextField(
                        value = replyText,
                        onValueChange = { replyText = it },
                        enabled = !state.isSubmitting,
                        placeholder = { Text("Reply to guest...") },
                        maxLines = 4,
                        shape = RoundedCornerShape(14.dp),
                        colors = hotelTextFieldColors(),
                        modifier = Modifier.weight(1f),
                    )
                    IconButton(
                        enabled = replyText.isNotBlank() && !state.isSubmitting,
                        onClick = {
                            onSendMessage(replyText) { replyText = "" }
                        },
                        modifier = Modifier
                            .size(48.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(
                                if (replyText.isNotBlank() && !state.isSubmitting) {
                                    colors.primaryMain
                                } else {
                                    colors.surfaceSunken
                                },
                            ),
                    ) {
                        if (state.isSubmitting) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(18.dp),
                                strokeWidth = 2.dp,
                                color = colors.primaryContrastText,
                            )
                        } else {
                            Icon(
                                imageVector = Icons.AutoMirrored.Outlined.Send,
                                contentDescription = "Send reply",
                                tint = if (replyText.isNotBlank()) colors.primaryContrastText else colors.textMuted,
                            )
                        }
                    }
                }
            }
        }
    }

    if (showAssignDialog) {
        AssignAgentDialog(
            agents = state.agents,
            isSubmitting = state.isSubmitting,
            onSelect = { agentId ->
                onApplyAction("assign", agentId, null, null, null) { showAssignDialog = false }
            },
            onDismiss = { showAssignDialog = false },
        )
    }

    reasonActionMode?.let { mode ->
        SupportActionInputDialog(
            title = if (mode == "escalate") "Escalate Conversation" else "Resolve Conversation",
            fieldLabel = if (mode == "escalate") "Escalation reason" else "Resolution summary (optional)",
            confirmLabel = if (mode == "escalate") "Escalate" else "Resolve",
            isSubmitting = state.isSubmitting,
            onConfirm = { text ->
                if (mode == "escalate") {
                    onApplyAction("escalate", null, null, text, null) { reasonActionMode = null }
                } else {
                    onApplyAction("resolve", null, null, null, text) { reasonActionMode = null }
                }
            },
            onDismiss = { reasonActionMode = null },
        )
    }
}

@Composable
private fun SupportActionChip(
    label: String,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    val colors = HotelTheme.colors
    AssistChip(
        onClick = onClick,
        enabled = enabled,
        shape = RoundedCornerShape(999.dp),
        label = { Text(label, style = MaterialTheme.typography.labelMedium) },
        colors = AssistChipDefaults.assistChipColors(
            containerColor = colors.surfaceRaised,
            labelColor = colors.textPrimary,
        ),
    )
}

@Composable
private fun SupportMessageBubble(msg: SupportMessageDto) {
    val colors = HotelTheme.colors
    val isStaff = msg.authorType.equals("staff", ignoreCase = true)
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(if (isStaff) colors.primarySubtle.copy(alpha = 0.5f) else colors.surfaceSunken)
            .border(
                1.dp,
                if (isStaff) colors.primarySubtleBorder else colors.borderSubtle,
                RoundedCornerShape(12.dp),
            )
            .padding(10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = msg.authorName?.takeIf { it.isNotBlank() } ?: if (isStaff) "Staff" else "Guest",
                style = MaterialTheme.typography.labelMedium,
                fontWeight = FontWeight.SemiBold,
                color = if (isStaff) colors.primaryOnSurface else colors.textPrimary,
            )
            Text(
                text = DateFormatter.formatRelativeTimestamp(msg.createdAt),
                style = MaterialTheme.typography.labelSmall,
                color = colors.textMuted,
            )
        }
        Spacer(modifier = Modifier.height(4.dp))
        Text(
            text = msg.body,
            style = MaterialTheme.typography.bodySmall,
            color = colors.textPrimary,
        )
    }
}

@Composable
private fun AssignAgentDialog(
    agents: List<SupportAgentDto>,
    isSubmitting: Boolean,
    onSelect: (Long) -> Unit,
    onDismiss: () -> Unit,
) {
    val colors = HotelTheme.colors
    AlertDialog(
        onDismissRequest = { if (!isSubmitting) onDismiss() },
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        shape = RoundedCornerShape(20.dp),
        containerColor = colors.surfaceOverlay,
        title = { Text("Assign Agent", color = colors.textPrimary, style = MaterialTheme.typography.titleLarge) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                agents.forEach { agent ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(10.dp))
                            .background(colors.surfaceRaised)
                            .clickable(enabled = !isSubmitting) { onSelect(agent.id) }
                            .padding(horizontal = 12.dp, vertical = 10.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = agent.name.ifBlank { "Staff #${agent.id}" },
                                style = MaterialTheme.typography.bodyMedium,
                                color = colors.textPrimary,
                            )
                            agent.email?.takeIf { it.isNotBlank() }?.let { email ->
                                Text(
                                    text = email,
                                    style = MaterialTheme.typography.labelSmall,
                                    color = colors.textSecondary,
                                )
                            }
                        }
                        if (!agent.isAvailable) {
                            StatusPill(label = "Away", tone = colors.neutral)
                        }
                    }
                }
            }
        },
        confirmButton = {},
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !isSubmitting) {
                Text("Cancel", color = colors.textSecondary)
            }
        },
    )
}

@Composable
private fun SupportActionInputDialog(
    title: String,
    fieldLabel: String,
    confirmLabel: String,
    isSubmitting: Boolean,
    onConfirm: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val colors = HotelTheme.colors
    var input by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = { if (!isSubmitting) onDismiss() },
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        shape = RoundedCornerShape(20.dp),
        containerColor = colors.surfaceOverlay,
        title = { Text(title, color = colors.textPrimary, style = MaterialTheme.typography.titleLarge) },
        text = {
            OutlinedTextField(
                value = input,
                onValueChange = { input = it },
                enabled = !isSubmitting,
                label = { Text(fieldLabel) },
                minLines = 2,
                shape = RoundedCornerShape(12.dp),
                colors = hotelTextFieldColors(),
                modifier = Modifier.fillMaxWidth(),
            )
        },
        confirmButton = {
            HotelPrimaryButton(
                text = confirmLabel,
                isLoading = isSubmitting,
                enabled = !isSubmitting,
                onClick = { onConfirm(input) },
            )
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !isSubmitting) {
                Text("Cancel", color = colors.textSecondary)
            }
        },
    )
}
