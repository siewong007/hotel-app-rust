package com.hotelapp.staff.feature.rooms

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Block
import androidx.compose.material.icons.outlined.Build
import androidx.compose.material.icons.outlined.CheckCircleOutline
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.CleaningServices
import androidx.compose.material.icons.outlined.Event
import androidx.compose.material.icons.outlined.History
import androidx.compose.material.icons.outlined.Hotel
import androidx.compose.material.icons.outlined.LockOpen
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.hotelapp.staff.core.design.FilterChipRow
import com.hotelapp.staff.core.design.FilterOption
import com.hotelapp.staff.core.design.HotelCard
import com.hotelapp.staff.core.design.HotelLogoLoader
import com.hotelapp.staff.core.design.HotelModalSheetContainer
import com.hotelapp.staff.core.design.HotelOutlinedButton
import com.hotelapp.staff.core.design.HotelPrimaryButton
import com.hotelapp.staff.core.design.HotelTheme
import com.hotelapp.staff.core.design.InlineAlertBanner
import com.hotelapp.staff.core.design.KeyValueRow
import com.hotelapp.staff.core.design.StatusPill
import com.hotelapp.staff.core.design.hotelTextFieldColors
import com.hotelapp.staff.core.format.DateFormatter
import com.hotelapp.staff.core.format.StatusFormatter
import com.hotelapp.staff.data.dto.RoomBlockWithDetailsDto
import com.hotelapp.staff.data.dto.RoomDetailedStatusDto
import com.hotelapp.staff.data.dto.RoomHistoryEntryDto
import java.time.LocalDate
import java.util.Locale

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun RoomDetailSheet(
    detail: RoomDetailedStatusDto?,
    blocks: List<RoomBlockWithDetailsDto> = emptyList(),
    history: List<RoomHistoryEntryDto> = emptyList(),
    isLoading: Boolean,
    isLoadingExtras: Boolean = false,
    isMutating: Boolean,
    error: String?,
    canUpdateRooms: Boolean,
    canReadBookings: Boolean = true,
    onDismiss: () -> Unit,
    onClearError: () -> Unit = {},
    onOpenBookingDetail: (Long) -> Unit,
    onEndCleaning: (Long) -> Unit,
    onEndMaintenance: (Long) -> Unit,
    onUpdateStatus: (Long, String, String?) -> Unit,
    onCreateBlock: (
        roomId: Long,
        blockType: String,
        startDate: String,
        endDate: String,
        reason: String,
        onDone: () -> Unit,
    ) -> Unit = { _, _, _, _, _, _ -> },
    onReleaseBlock: (roomId: Long, blockId: Long) -> Unit = { _, _ -> },
    onCreateEvent: (
        roomId: Long,
        eventType: String,
        priority: String,
        scheduledDate: String?,
        notes: String?,
        onDone: () -> Unit,
    ) -> Unit = { _, _, _, _, _, _ -> },
    isOfflineFallback: Boolean = false,
) {
    val colors = HotelTheme.colors
    val normalizedStatus = detail?.status?.trim()?.lowercase(Locale.US).orEmpty()
    val isOccupied = normalizedStatus == "occupied" || detail?.currentBooking != null
    val manualStatusOptions = remember(isOccupied, colors) {
        buildList {
            if (!isOccupied) {
                add(FilterOption("available", "Available", dotColor = colors.success.fg))
            }
            add(FilterOption("dirty", "Dirty", dotColor = colors.orange.fg))
            add(FilterOption("maintenance", "Maintenance", dotColor = colors.danger.fg))
        }
    }
    var selectedTargetStatus by remember(detail?.id, normalizedStatus, isOccupied) {
        val defaultCandidate = manualStatusOptions.firstOrNull { it.value != normalizedStatus }?.value
            ?: manualStatusOptions.first().value
        mutableStateOf(defaultCandidate)
    }
    var statusNotes by remember(detail?.id) { mutableStateOf("") }
    var showBlockSheet by remember(detail?.id) { mutableStateOf(false) }
    var showEventSheet by remember(detail?.id) { mutableStateOf(false) }

    HotelModalSheetContainer(
        dismissible = !isMutating,
        onDismiss = { if (!isMutating) onDismiss() },
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            when {
                isLoading -> HotelLogoLoader(
                    message = "Loading room details...",
                    delayMs = 0L,
                    modifier = Modifier.height(180.dp),
                )
                detail != null -> {
                    val tone = StatusFormatter.roomTone(detail.status, colors)
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = "Room ${detail.roomNumber}",
                                style = MaterialTheme.typography.titleLarge,
                                color = colors.textPrimary,
                            )
                            Text(
                                text = detail.roomType,
                                style = MaterialTheme.typography.bodySmall,
                                color = colors.textSecondary,
                            )
                        }
                        StatusPill(
                            label = StatusFormatter.humanize(detail.status),
                            tone = tone,
                            leadingDot = true,
                        )
                    }

                    val hasPhysicalAttrs = detail.floor != null ||
                        !detail.building.isNullOrBlank() ||
                        !detail.wing.isNullOrBlank() ||
                        !detail.bedOverride.isNullOrBlank() ||
                        detail.isAccessible == true ||
                        detail.hasView == true ||
                        detail.isSmoking == true ||
                        detail.connectingRoomId != null

                    if (hasPhysicalAttrs) {
                        HotelCard {
                            Text(
                                text = "Room Attributes",
                                style = MaterialTheme.typography.titleSmall,
                                color = colors.textPrimary,
                            )
                            Spacer(modifier = Modifier.height(8.dp))
                            FlowRow(
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                detail.floor?.let { StatusPill("Floor $it", colors.neutral) }
                                detail.building?.takeIf { it.isNotBlank() }?.let { StatusPill(it, colors.neutral) }
                                detail.wing?.takeIf { it.isNotBlank() }?.let { StatusPill("Wing $it", colors.neutral) }
                                detail.bedOverride?.takeIf { it.isNotBlank() }?.let { StatusPill("Bed: $it", colors.info) }
                                if (detail.isAccessible == true) StatusPill("Accessible", colors.info)
                                if (detail.hasView == true) {
                                    val viewLabel = detail.viewType?.takeIf { it.isNotBlank() }?.let {
                                        StatusFormatter.humanize(it)
                                    } ?: "View"
                                    StatusPill(viewLabel, colors.success)
                                }
                                if (detail.isSmoking == true) StatusPill("Smoking", colors.warning)
                                detail.connectingRoomId?.let { StatusPill("Connecting #$it", colors.neutral) }
                            }
                        }
                    }

                    if (isOfflineFallback) {
                        InlineAlertBanner(
                            message = "Showing cached room summary — live details unavailable offline.",
                            tone = colors.warning,
                        )
                    }
                    if (error != null) {
                        InlineAlertBanner(message = error, tone = colors.danger)
                    }

                    detail.currentBooking?.let { cur ->
                        HotelCard(
                            onClick = if (canReadBookings) { { onOpenBookingDetail(cur.id) } } else null,
                            accentColor = colors.success.fg,
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Icon(
                                        imageVector = Icons.Outlined.Hotel,
                                        contentDescription = null,
                                        tint = colors.success.fg,
                                        modifier = Modifier.size(16.dp),
                                    )
                                    Spacer(modifier = Modifier.width(6.dp))
                                    Text(
                                        text = "Current Stay",
                                        style = MaterialTheme.typography.labelMedium,
                                        color = colors.success.fg,
                                    )
                                }
                                if (canReadBookings) {
                                    Icon(
                                        imageVector = Icons.Outlined.ChevronRight,
                                        contentDescription = "Open booking",
                                        tint = colors.textMuted,
                                        modifier = Modifier.size(18.dp),
                                    )
                                }
                            }
                            Spacer(modifier = Modifier.height(6.dp))
                            KeyValueRow("Guest", cur.guestName)
                            KeyValueRow("Booking #", cur.bookingNumber)
                            KeyValueRow("Dates", DateFormatter.formatDateRangeWithNights(cur.checkInDate, cur.checkOutDate))
                        }
                    }

                    detail.nextBooking?.let { next ->
                        HotelCard(
                            onClick = if (canReadBookings) { { onOpenBookingDetail(next.id) } } else null,
                            accentColor = colors.info.fg,
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Icon(
                                        imageVector = Icons.Outlined.Event,
                                        contentDescription = null,
                                        tint = colors.info.fg,
                                        modifier = Modifier.size(16.dp),
                                    )
                                    Spacer(modifier = Modifier.width(6.dp))
                                    Text(
                                        text = "Next Arrival",
                                        style = MaterialTheme.typography.labelMedium,
                                        color = colors.info.fg,
                                    )
                                }
                                if (canReadBookings) {
                                    Icon(
                                        imageVector = Icons.Outlined.ChevronRight,
                                        contentDescription = "Open booking",
                                        tint = colors.textMuted,
                                        modifier = Modifier.size(18.dp),
                                    )
                                }
                            }
                            Spacer(modifier = Modifier.height(6.dp))
                            KeyValueRow("Guest", next.guestName)
                            KeyValueRow("Dates", DateFormatter.formatDateRangeWithNights(next.checkInDate, next.checkOutDate))
                        }
                    }

                    if (!detail.statusNotes.isNullOrBlank() || !detail.maintenanceNotes.isNullOrBlank()) {
                        HotelCard {
                            detail.statusNotes?.takeIf { it.isNotBlank() }?.let {
                                Text("Status Notes", style = MaterialTheme.typography.labelMedium, color = colors.textSecondary)
                                Text(it, style = MaterialTheme.typography.bodySmall, color = colors.textPrimary)
                            }
                            detail.maintenanceNotes?.takeIf { it.isNotBlank() }?.let {
                                if (!detail.statusNotes.isNullOrBlank()) Spacer(modifier = Modifier.height(6.dp))
                                Text("Maintenance Notes", style = MaterialTheme.typography.labelMedium, color = colors.textSecondary)
                                Text(it, style = MaterialTheme.typography.bodySmall, color = colors.textSecondary)
                            }
                        }
                    }

                    // Active Room Blocks
                    HotelCard(accentColor = if (blocks.isNotEmpty()) colors.danger.fg else null) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Icon(
                                    imageVector = Icons.Outlined.Block,
                                    contentDescription = null,
                                    tint = if (blocks.isNotEmpty()) colors.danger.fg else colors.textSecondary,
                                    modifier = Modifier.size(16.dp),
                                )
                                Spacer(modifier = Modifier.width(6.dp))
                                Text(
                                    text = "Active Blocks (${blocks.size})",
                                    style = MaterialTheme.typography.titleSmall,
                                    color = colors.textPrimary,
                                )
                            }
                            if (canUpdateRooms && !isOfflineFallback) {
                                TextButton(
                                    onClick = {
                                        onClearError()
                                        showBlockSheet = true
                                    },
                                    enabled = !isMutating,
                                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
                                ) {
                                    Icon(
                                        imageVector = Icons.Outlined.Add,
                                        contentDescription = null,
                                        tint = colors.primaryOnSurface,
                                        modifier = Modifier.size(16.dp),
                                    )
                                    Spacer(modifier = Modifier.width(4.dp))
                                    Text("Block Room", color = colors.primaryOnSurface, style = MaterialTheme.typography.labelMedium)
                                }
                            }
                        }
                        if (blocks.isEmpty()) {
                            Spacer(modifier = Modifier.height(4.dp))
                            Text(
                                text = if (isLoadingExtras) "Checking active blocks..." else "No active out-of-order or management blocks.",
                                style = MaterialTheme.typography.bodySmall,
                                color = colors.textMuted,
                            )
                        } else {
                            Spacer(modifier = Modifier.height(8.dp))
                            blocks.forEachIndexed { idx, block ->
                                if (idx > 0) {
                                    HorizontalDivider(color = colors.borderSubtle, modifier = Modifier.padding(vertical = 8.dp))
                                }
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    StatusPill(
                                        label = StatusFormatter.humanize(block.blockType),
                                        tone = colors.danger,
                                    )
                                    Text(
                                        text = DateFormatter.formatDateRange(block.startDate, block.endDate),
                                        style = MaterialTheme.typography.labelSmall,
                                        color = colors.textSecondary,
                                    )
                                }
                                Spacer(modifier = Modifier.height(4.dp))
                                Text(
                                    text = block.reason,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = colors.textPrimary,
                                )
                                block.createdByName?.takeIf { it.isNotBlank() }?.let { by ->
                                    Text(
                                        text = "Blocked by $by",
                                        style = MaterialTheme.typography.labelSmall,
                                        color = colors.textMuted,
                                    )
                                }
                                if (canUpdateRooms && block.status.equals("active", ignoreCase = true) && !isOfflineFallback) {
                                    Spacer(modifier = Modifier.height(6.dp))
                                    HotelOutlinedButton(
                                        text = "Release Block",
                                        icon = Icons.Outlined.LockOpen,
                                        enabled = !isMutating,
                                        onClick = { onReleaseBlock(detail.id, block.id) },
                                        modifier = Modifier.fillMaxWidth(),
                                    )
                                }
                            }
                        }
                    }

                    // Recent Events & Status History Timeline
                    HotelCard {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Icon(
                                    imageVector = Icons.Outlined.History,
                                    contentDescription = null,
                                    tint = colors.textSecondary,
                                    modifier = Modifier.size(16.dp),
                                )
                                Spacer(modifier = Modifier.width(6.dp))
                                Text(
                                    text = "History & Room Events",
                                    style = MaterialTheme.typography.titleSmall,
                                    color = colors.textPrimary,
                                )
                            }
                            if (canUpdateRooms && !isOfflineFallback) {
                                TextButton(
                                    onClick = {
                                        onClearError()
                                        showEventSheet = true
                                    },
                                    enabled = !isMutating,
                                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
                                ) {
                                    Icon(
                                        imageVector = Icons.Outlined.Add,
                                        contentDescription = null,
                                        tint = colors.primaryOnSurface,
                                        modifier = Modifier.size(16.dp),
                                    )
                                    Spacer(modifier = Modifier.width(4.dp))
                                    Text("Log Event", color = colors.primaryOnSurface, style = MaterialTheme.typography.labelMedium)
                                }
                            }
                        }
                        if (detail.recentEvents.isEmpty() && history.isEmpty()) {
                            Spacer(modifier = Modifier.height(4.dp))
                            Text(
                                text = if (isLoadingExtras) "Loading room timeline..." else "No recent room events or status changes.",
                                style = MaterialTheme.typography.bodySmall,
                                color = colors.textMuted,
                            )
                        } else {
                            if (detail.recentEvents.isNotEmpty()) {
                                Spacer(modifier = Modifier.height(8.dp))
                                Text(
                                    text = "Room Events",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = colors.textSecondary,
                                )
                                Spacer(modifier = Modifier.height(4.dp))
                                detail.recentEvents.take(5).forEachIndexed { idx, ev ->
                                    if (idx > 0) {
                                        HorizontalDivider(color = colors.borderSubtle, modifier = Modifier.padding(vertical = 6.dp))
                                    }
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Row(
                                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                                            verticalAlignment = Alignment.CenterVertically,
                                            modifier = Modifier.weight(1f),
                                        ) {
                                            Text(
                                                text = StatusFormatter.humanize(ev.eventType),
                                                style = MaterialTheme.typography.labelLarge,
                                                color = colors.textPrimary,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                            ev.priority?.takeIf { it != "normal" }?.let { prio ->
                                                StatusPill(
                                                    label = StatusFormatter.humanize(prio),
                                                    tone = StatusFormatter.priorityTone(prio, colors),
                                                )
                                            }
                                        }
                                        Spacer(modifier = Modifier.width(8.dp))
                                        Text(
                                            text = DateFormatter.formatRelativeTimestamp(ev.createdAt),
                                            style = MaterialTheme.typography.labelSmall,
                                            color = colors.textMuted,
                                        )
                                    }
                                    ev.notes?.takeIf { it.isNotBlank() }?.let { note ->
                                        Spacer(modifier = Modifier.height(2.dp))
                                        Text(
                                            text = note,
                                            style = MaterialTheme.typography.bodySmall,
                                            color = colors.textSecondary,
                                        )
                                    }
                                }
                            }

                            if (history.isNotEmpty()) {
                                if (detail.recentEvents.isNotEmpty()) {
                                    HorizontalDivider(color = colors.borderSubtle, modifier = Modifier.padding(vertical = 8.dp))
                                } else {
                                    Spacer(modifier = Modifier.height(8.dp))
                                }
                                Text(
                                    text = "Status History",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = colors.textSecondary,
                                )
                                Spacer(modifier = Modifier.height(4.dp))
                                history.take(8).forEachIndexed { idx, entry ->
                                    if (idx > 0) {
                                        HorizontalDivider(color = colors.borderSubtle, modifier = Modifier.padding(vertical = 6.dp))
                                    }
                                    val transitionLabel = buildString {
                                        if (!entry.fromStatus.isNullOrBlank()) {
                                            append(StatusFormatter.humanize(entry.fromStatus))
                                            append(" -> ")
                                        }
                                        append(StatusFormatter.humanize(entry.toStatus))
                                    }
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text(
                                            text = transitionLabel,
                                            style = MaterialTheme.typography.labelLarge,
                                            fontWeight = FontWeight.Medium,
                                            color = colors.textPrimary,
                                            modifier = Modifier.weight(1f),
                                        )
                                        Text(
                                            text = DateFormatter.formatRelativeTimestamp(entry.changedAt ?: entry.createdAt),
                                            style = MaterialTheme.typography.labelSmall,
                                            color = colors.textMuted,
                                        )
                                    }
                                    val actorMeta = listOfNotNull(
                                        entry.changedByName?.takeIf { it.isNotBlank() }
                                            ?: entry.changedByUsername?.takeIf { it.isNotBlank() },
                                        entry.guestName?.takeIf { it.isNotBlank() }?.let { "Guest: $it" },
                                    ).joinToString(" · ")
                                    if (actorMeta.isNotBlank()) {
                                        Text(
                                            text = actorMeta,
                                            style = MaterialTheme.typography.labelSmall,
                                            color = colors.textMuted,
                                        )
                                    }
                                    entry.notes?.takeIf { it.isNotBlank() }?.let { note ->
                                        Text(
                                            text = note,
                                            style = MaterialTheme.typography.bodySmall,
                                            color = colors.textSecondary,
                                        )
                                    }
                                }
                            }
                        }
                    }

                    if (canUpdateRooms) {
                        HorizontalDivider(color = colors.borderSubtle)
                        Text("Quick Actions", style = MaterialTheme.typography.titleMedium, color = colors.textPrimary)

                        if (normalizedStatus == "cleaning") {
                            HotelPrimaryButton(
                                text = "Complete Cleaning",
                                icon = Icons.Outlined.CheckCircleOutline,
                                isLoading = isMutating,
                                containerColor = colors.success.fg,
                                contentColor = colors.primaryContrastText,
                                onClick = { onEndCleaning(detail.id) },
                                modifier = Modifier.fillMaxWidth(),
                            )
                        } else if (!isOccupied && normalizedStatus in setOf("dirty", "reserved_dirty")) {
                            HotelPrimaryButton(
                                text = "Mark Clean / Available",
                                icon = Icons.Outlined.CleaningServices,
                                isLoading = isMutating,
                                containerColor = colors.success.fg,
                                contentColor = colors.primaryContrastText,
                                onClick = { onUpdateStatus(detail.id, "available", "Cleaned") },
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                        if (normalizedStatus == "maintenance" || normalizedStatus == "out_of_order") {
                            HotelPrimaryButton(
                                text = "End Maintenance",
                                icon = Icons.Outlined.Build,
                                isLoading = isMutating,
                                containerColor = colors.info.fg,
                                contentColor = colors.primaryContrastText,
                                onClick = { onEndMaintenance(detail.id) },
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }

                        Text("Set Room Status", style = MaterialTheme.typography.labelMedium, color = colors.textSecondary)
                        FilterChipRow(
                            options = manualStatusOptions,
                            selected = selectedTargetStatus,
                            onSelect = { selectedTargetStatus = it },
                        )
                        OutlinedTextField(
                            value = statusNotes,
                            onValueChange = { statusNotes = it },
                            label = { Text("Notes / Reason (optional)") },
                            singleLine = true,
                            shape = RoundedCornerShape(12.dp),
                            colors = hotelTextFieldColors(),
                            modifier = Modifier.fillMaxWidth(),
                        )
                        HotelOutlinedButton(
                            text = if (isMutating) "Updating..." else "Apply Status Change",
                            isLoading = isMutating,
                            enabled = selectedTargetStatus != normalizedStatus,
                            onClick = { onUpdateStatus(detail.id, selectedTargetStatus, statusNotes) },
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }
                error != null -> InlineAlertBanner(message = error, tone = colors.danger)
            }
        }
    }

    if (showBlockSheet && detail != null) {
        CreateRoomBlockSheet(
            roomNumber = detail.roomNumber,
            isSubmitting = isMutating,
            error = error,
            onDismiss = { if (!isMutating) showBlockSheet = false },
            onSubmit = { blockType, startDate, endDate, reason ->
                onCreateBlock(detail.id, blockType, startDate, endDate, reason) {
                    showBlockSheet = false
                }
            },
        )
    }

    if (showEventSheet && detail != null) {
        CreateRoomEventSheet(
            roomNumber = detail.roomNumber,
            isSubmitting = isMutating,
            error = error,
            onDismiss = { if (!isMutating) showEventSheet = false },
            onSubmit = { eventType, priority, scheduledDate, notes ->
                onCreateEvent(detail.id, eventType, priority, scheduledDate, notes) {
                    showEventSheet = false
                }
            },
        )
    }
}

@Composable
private fun CreateRoomBlockSheet(
    roomNumber: String,
    isSubmitting: Boolean,
    error: String?,
    onDismiss: () -> Unit,
    onSubmit: (blockType: String, startDate: String, endDate: String, reason: String) -> Unit,
) {
    val colors = HotelTheme.colors
    var blockType by remember { mutableStateOf("out_of_order") }
    var startDate by remember { mutableStateOf(LocalDate.now().toString()) }
    var endDate by remember { mutableStateOf(LocalDate.now().plusDays(1).toString()) }
    var reason by remember { mutableStateOf("") }

    HotelModalSheetContainer(
        dismissible = !isSubmitting,
        onDismiss = onDismiss,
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
                text = "Block Room $roomNumber",
                style = MaterialTheme.typography.titleLarge,
                color = colors.textPrimary,
            )
            if (error != null) {
                InlineAlertBanner(message = error, tone = colors.danger)
            }
            Text("Block Type", style = MaterialTheme.typography.labelMedium, color = colors.textSecondary)
            FilterChipRow(
                options = listOf(
                    FilterOption("out_of_order", "Out of Order", dotColor = colors.danger.fg),
                    FilterOption("out_of_service", "Out of Service", dotColor = colors.warning.fg),
                    FilterOption("renovation", "Renovation", dotColor = colors.orange.fg),
                    FilterOption("management_hold", "Management Hold", dotColor = colors.info.fg),
                ),
                selected = blockType,
                onSelect = { blockType = it },
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                OutlinedTextField(
                    value = startDate,
                    onValueChange = { startDate = it },
                    label = { Text("Start Date") },
                    placeholder = { Text("YYYY-MM-DD") },
                    singleLine = true,
                    shape = RoundedCornerShape(12.dp),
                    colors = hotelTextFieldColors(),
                    modifier = Modifier.weight(1f),
                )
                OutlinedTextField(
                    value = endDate,
                    onValueChange = { endDate = it },
                    label = { Text("End Date") },
                    placeholder = { Text("YYYY-MM-DD") },
                    singleLine = true,
                    shape = RoundedCornerShape(12.dp),
                    colors = hotelTextFieldColors(),
                    modifier = Modifier.weight(1f),
                )
            }
            OutlinedTextField(
                value = reason,
                onValueChange = { reason = it },
                label = { Text("Reason *") },
                placeholder = { Text("e.g., HVAC repair or scheduled painting") },
                minLines = 2,
                maxLines = 4,
                shape = RoundedCornerShape(12.dp),
                colors = hotelTextFieldColors(),
                modifier = Modifier.fillMaxWidth(),
            )
            HotelPrimaryButton(
                text = if (isSubmitting) "Blocking..." else "Create Room Block",
                isLoading = isSubmitting,
                enabled = reason.isNotBlank() && startDate.isNotBlank() && endDate.isNotBlank(),
                onClick = { onSubmit(blockType, startDate, endDate, reason) },
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

@Composable
private fun CreateRoomEventSheet(
    roomNumber: String,
    isSubmitting: Boolean,
    error: String?,
    onDismiss: () -> Unit,
    onSubmit: (eventType: String, priority: String, scheduledDate: String?, notes: String?) -> Unit,
) {
    val colors = HotelTheme.colors
    var eventType by remember { mutableStateOf("maintenance") }
    var priority by remember { mutableStateOf("normal") }
    var scheduledDate by remember { mutableStateOf("") }
    var notes by remember { mutableStateOf("") }

    HotelModalSheetContainer(
        dismissible = !isSubmitting,
        onDismiss = onDismiss,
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
                text = "Log Room Event · $roomNumber",
                style = MaterialTheme.typography.titleLarge,
                color = colors.textPrimary,
            )
            if (error != null) {
                InlineAlertBanner(message = error, tone = colors.danger)
            }
            Text("Event Type", style = MaterialTheme.typography.labelMedium, color = colors.textSecondary)
            FilterChipRow(
                options = listOf(
                    FilterOption("maintenance", "Maintenance", dotColor = colors.danger.fg),
                    FilterOption("reserved", "Reserved Hold", dotColor = colors.violet.fg),
                ),
                selected = eventType,
                onSelect = { eventType = it },
            )
            Text("Priority", style = MaterialTheme.typography.labelMedium, color = colors.textSecondary)
            FilterChipRow(
                options = listOf(
                    FilterOption("low", "Low"),
                    FilterOption("normal", "Normal"),
                    FilterOption("high", "High", dotColor = colors.orange.fg),
                    FilterOption("urgent", "Urgent", dotColor = colors.danger.fg),
                ),
                selected = priority,
                onSelect = { priority = it },
            )
            OutlinedTextField(
                value = scheduledDate,
                onValueChange = { scheduledDate = it },
                label = { Text("Scheduled Date (optional)") },
                placeholder = { Text("YYYY-MM-DD") },
                singleLine = true,
                shape = RoundedCornerShape(12.dp),
                colors = hotelTextFieldColors(),
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                value = notes,
                onValueChange = { notes = it },
                label = { Text("Notes (optional)") },
                minLines = 2,
                maxLines = 4,
                shape = RoundedCornerShape(12.dp),
                colors = hotelTextFieldColors(),
                modifier = Modifier.fillMaxWidth(),
            )
            HotelPrimaryButton(
                text = if (isSubmitting) "Saving..." else "Log Room Event",
                isLoading = isSubmitting,
                onClick = { onSubmit(eventType, priority, scheduledDate.takeIf { it.isNotBlank() }, notes.takeIf { it.isNotBlank() }) },
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}
