package com.hotelapp.staff.feature.lostfound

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
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.HowToReg
import androidx.compose.material.icons.outlined.Inventory2
import androidx.compose.material.icons.outlined.LocalShipping
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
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
import com.hotelapp.staff.core.design.HotelSearchBar
import com.hotelapp.staff.core.design.HotelSnackbarHost
import com.hotelapp.staff.core.design.HotelTheme
import com.hotelapp.staff.core.design.HotelTooltipIconButton
import com.hotelapp.staff.core.design.InlineAlertBanner
import com.hotelapp.staff.core.design.KeyValueRow
import com.hotelapp.staff.core.design.ListCardSkeleton
import com.hotelapp.staff.core.design.OnResumeRefreshEffect
import com.hotelapp.staff.core.design.StatusPill
import com.hotelapp.staff.core.design.hotelTextFieldColors
import com.hotelapp.staff.core.design.rememberPlatformHaptics
import com.hotelapp.staff.core.format.DateFormatter
import com.hotelapp.staff.core.format.StatusFormatter
import com.hotelapp.staff.core.ui.CollectEffects
import com.hotelapp.staff.data.dto.LostAndFoundItemDto

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun LostAndFoundScreen(
    session: StaffSession,
    viewModel: LostAndFoundViewModel,
    onBack: () -> Unit,
) {
    val colors = HotelTheme.colors
    val haptics = rememberPlatformHaptics()
    val state by viewModel.uiState.collectAsStateWithLifecycle()
    val canUpdate = session.hasAnyPermission("bookings:update", "housekeeping:update", "bookings:manage", "housekeeping:manage")
    val canDispose = session.hasPermission("bookings:manage")
    val scrollBehavior = TopAppBarDefaults.pinnedScrollBehavior()
    val snackbarHostState = remember { SnackbarHostState() }
    val listState = rememberLazyListState()

    var showCreateSheet by remember { mutableStateOf(false) }
    var claimTarget by remember { mutableStateOf<LostAndFoundItemDto?>(null) }
    var shipTarget by remember { mutableStateOf<LostAndFoundItemDto?>(null) }
    var disposeTarget by remember { mutableStateOf<LostAndFoundItemDto?>(null) }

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
            is LostAndFoundEffect.ShowMessage -> {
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
                    title = { Text("Lost & Found", color = colors.textPrimary) },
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
                    Icon(Icons.Outlined.Add, contentDescription = "Log Found Item")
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
            HotelSearchBar(
                query = state.searchQuery,
                onQueryChange = viewModel::setSearch,
                placeholder = "Search item code, title, location, guest",
            )
            Spacer(modifier = Modifier.height(8.dp))
            FilterChipRow(
                options = listOf(
                    FilterOption("all", "All", count = state.summary.total.toInt()),
                    FilterOption("stored", "Stored", count = state.summary.stored.toInt(), dotColor = colors.warning.fg),
                    FilterOption("matched", "Matched", count = state.summary.matched.toInt(), dotColor = colors.info.fg),
                    FilterOption("claimed", "Claimed", count = state.summary.claimed.toInt(), dotColor = colors.success.fg),
                    FilterOption("shipped", "Shipped", count = state.summary.shipped.toInt(), dotColor = colors.info.fg),
                    FilterOption("disposed", "Disposed", count = state.summary.disposed.toInt(), dotColor = colors.neutral.fg),
                ),
                selected = state.statusFilter,
                onSelect = viewModel::setStatusFilter,
            )
            if (state.isShowingCachedData) {
                Spacer(modifier = Modifier.height(8.dp))
                InlineAlertBanner(
                    message = "Showing cached Lost & Found records — pull to refresh when online.",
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
                                title = "No Lost & Found items",
                                subtitle = "Items logged by housekeeping or reception appear here.",
                                icon = Icons.Outlined.Inventory2,
                            )
                        }
                    } else {
                        LazyColumn(
                            state = listState,
                            contentPadding = PaddingValues(top = 4.dp, bottom = if (canUpdate) 88.dp else 16.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            item(key = "lf_summary_header") {
                                Text(
                                    text = "Inventory (${state.summary.activeUnclaimed} active · ${state.summary.olderThan30Days} >30d)",
                                    style = MaterialTheme.typography.titleMedium,
                                    color = colors.textPrimary,
                                    modifier = Modifier.semantics { heading() },
                                )
                            }
                            items(state.items, key = { it.id }) { item ->
                                val tone = when (item.status.lowercase()) {
                                    "claimed" -> colors.success
                                    "matched", "shipped" -> colors.info
                                    "disposed" -> colors.neutral
                                    else -> colors.warning
                                }
                                val isActive = item.status.lowercase() in setOf("stored", "matched")
                                HotelCard(
                                    accentColor = tone.fg,
                                    modifier = Modifier.animateItem(),
                                ) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Column(modifier = Modifier.weight(1f)) {
                                            Text(
                                                text = item.title,
                                                style = MaterialTheme.typography.titleMedium,
                                                fontWeight = FontWeight.SemiBold,
                                                color = colors.textPrimary,
                                            )
                                            Text(
                                                text = "${item.itemCode} · ${StatusFormatter.humanize(item.category)}",
                                                style = MaterialTheme.typography.labelSmall,
                                                color = colors.primaryOnSurface,
                                            )
                                        }
                                        StatusPill(StatusFormatter.humanize(item.status), tone)
                                    }
                                    Spacer(modifier = Modifier.height(8.dp))
                                    KeyValueRow("Found At", item.foundLocation)
                                    KeyValueRow("Found Date", DateFormatter.formatDate(item.foundDate))
                                    item.roomNumber?.let { KeyValueRow("Room", it) }
                                    item.guestName?.let { KeyValueRow("Guest", it) }
                                    item.storageLocation?.takeIf { it.isNotBlank() }?.let { KeyValueRow("Storage", it) }
                                    item.claimedByName?.takeIf { it.isNotBlank() }?.let { KeyValueRow("Claimed By", it) }
                                    item.shippingTracking?.takeIf { it.isNotBlank() }?.let { KeyValueRow("Tracking", it) }
                                    item.description?.takeIf { it.isNotBlank() }?.let {
                                        Spacer(modifier = Modifier.height(4.dp))
                                        Text(it, style = MaterialTheme.typography.bodySmall, color = colors.textSecondary)
                                    }
                                    if (isActive && (canUpdate || canDispose)) {
                                        Spacer(modifier = Modifier.height(10.dp))
                                        FlowRow(
                                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                                            verticalArrangement = Arrangement.spacedBy(8.dp),
                                        ) {
                                            if (canUpdate) {
                                                HotelPrimaryButton(
                                                    text = "Claim",
                                                    icon = Icons.Outlined.HowToReg,
                                                    enabled = !state.isMutating,
                                                    onClick = {
                                                        viewModel.clearSheetError()
                                                        claimTarget = item
                                                    },
                                                )
                                                HotelOutlinedButton(
                                                    text = "Ship",
                                                    icon = Icons.Outlined.LocalShipping,
                                                    enabled = !state.isMutating,
                                                    onClick = {
                                                        viewModel.clearSheetError()
                                                        shipTarget = item
                                                    },
                                                )
                                            }
                                            if (canDispose) {
                                                HotelOutlinedButton(
                                                    text = "Dispose",
                                                    icon = Icons.Outlined.DeleteOutline,
                                                    isDestructive = true,
                                                    enabled = !state.isMutating,
                                                    onClick = {
                                                        viewModel.clearSheetError()
                                                        disposeTarget = item
                                                    },
                                                )
                                            }
                                        }
                                    }
                                }
                            }
                            if (state.isLoadingMore) {
                                item(key = "lf_loading_more") {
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
        CreateLostAndFoundSheet(
            isSubmitting = state.isMutating,
            errorMessage = state.sheetError,
            onDismiss = {
                viewModel.clearSheetError()
                showCreateSheet = false
            },
            onSubmit = { title, category, foundLoc, storageLoc, desc, foundBy ->
                viewModel.createItem(title, category, foundLoc, storageLoc, desc, foundBy) {
                    showCreateSheet = false
                }
            },
        )
    }

    claimTarget?.let { target ->
        ClaimDialog(
            item = target,
            isSubmitting = state.isMutating,
            errorMessage = state.sheetError,
            onDismiss = {
                viewModel.clearSheetError()
                claimTarget = null
            },
            onConfirm = { name, idNo, notes ->
                viewModel.claimItem(target.id, name, idNo, notes) { claimTarget = null }
            },
        )
    }

    shipTarget?.let { target ->
        ShipDialog(
            item = target,
            isSubmitting = state.isMutating,
            errorMessage = state.sheetError,
            onDismiss = {
                viewModel.clearSheetError()
                shipTarget = null
            },
            onConfirm = { tracking, recipient, notes ->
                viewModel.shipItem(target.id, tracking, recipient, notes) { shipTarget = null }
            },
        )
    }

    disposeTarget?.let { target ->
        DisposeDialog(
            item = target,
            isSubmitting = state.isMutating,
            errorMessage = state.sheetError,
            onDismiss = {
                viewModel.clearSheetError()
                disposeTarget = null
            },
            onConfirm = { notes ->
                viewModel.disposeItem(target.id, notes) { disposeTarget = null }
            },
        )
    }
}

@Composable
private fun CreateLostAndFoundSheet(
    isSubmitting: Boolean,
    errorMessage: String?,
    onDismiss: () -> Unit,
    onSubmit: (title: String, category: String, foundLoc: String, storageLoc: String?, desc: String?, foundBy: String?) -> Unit,
) {
    val colors = HotelTheme.colors
    var title by remember { mutableStateOf("") }
    var category by remember { mutableStateOf("electronics") }
    var foundLocation by remember { mutableStateOf("") }
    var storageLocation by remember { mutableStateOf("") }
    var foundByName by remember { mutableStateOf("") }
    var description by remember { mutableStateOf("") }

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
            Text("Log Found Item", style = MaterialTheme.typography.titleLarge, color = colors.textPrimary)
            if (!errorMessage.isNullOrBlank()) InlineAlertBanner(errorMessage, colors.danger)
            OutlinedTextField(
                value = title,
                onValueChange = { title = it },
                enabled = !isSubmitting,
                label = { Text("Item Title (required)") },
                singleLine = true,
                shape = RoundedCornerShape(12.dp),
                colors = hotelTextFieldColors(),
                modifier = Modifier.fillMaxWidth(),
            )
            Text("Category", style = MaterialTheme.typography.labelMedium, color = colors.textSecondary)
            FilterChipRow(
                options = listOf(
                    FilterOption("electronics", "Electronics"),
                    FilterOption("documents", "Documents"),
                    FilterOption("valuables", "Valuables"),
                    FilterOption("clothing", "Clothing"),
                    FilterOption("keys", "Keys"),
                    FilterOption("luggage", "Luggage"),
                    FilterOption("other", "Other"),
                ),
                selected = category,
                onSelect = { if (!isSubmitting) category = it },
            )
            OutlinedTextField(
                value = foundLocation,
                onValueChange = { foundLocation = it },
                enabled = !isSubmitting,
                label = { Text("Found Location (required)") },
                singleLine = true,
                shape = RoundedCornerShape(12.dp),
                colors = hotelTextFieldColors(),
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                value = storageLocation,
                onValueChange = { storageLocation = it },
                enabled = !isSubmitting,
                label = { Text("Storage Location (optional)") },
                singleLine = true,
                shape = RoundedCornerShape(12.dp),
                colors = hotelTextFieldColors(),
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                value = foundByName,
                onValueChange = { foundByName = it },
                enabled = !isSubmitting,
                label = { Text("Found By (optional)") },
                singleLine = true,
                shape = RoundedCornerShape(12.dp),
                colors = hotelTextFieldColors(),
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                value = description,
                onValueChange = { description = it },
                enabled = !isSubmitting,
                label = { Text("Description (optional)") },
                minLines = 2,
                shape = RoundedCornerShape(12.dp),
                colors = hotelTextFieldColors(),
                modifier = Modifier.fillMaxWidth(),
            )
            HotelPrimaryButton(
                text = if (isSubmitting) "Saving..." else "Log Found Item",
                isLoading = isSubmitting,
                enabled = !isSubmitting && title.trim().isNotEmpty() && foundLocation.trim().isNotEmpty(),
                onClick = { onSubmit(title, category, foundLocation, storageLocation, description, foundByName) },
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

@Composable
private fun ClaimDialog(
    item: LostAndFoundItemDto,
    isSubmitting: Boolean,
    errorMessage: String?,
    onDismiss: () -> Unit,
    onConfirm: (claimedByName: String, idNumber: String?, notes: String?) -> Unit,
) {
    val colors = HotelTheme.colors
    var name by remember { mutableStateOf(item.guestName.orEmpty()) }
    var idNo by remember { mutableStateOf("") }
    var notes by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = { if (!isSubmitting) onDismiss() },
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        shape = RoundedCornerShape(20.dp),
        containerColor = colors.surfaceOverlay,
        title = { Text("Claim ${item.itemCode}", style = MaterialTheme.typography.titleLarge, color = colors.textPrimary) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (!errorMessage.isNullOrBlank()) InlineAlertBanner(errorMessage, colors.danger)
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    enabled = !isSubmitting,
                    label = { Text("Claimant Name (required)") },
                    singleLine = true,
                    shape = RoundedCornerShape(12.dp),
                    colors = hotelTextFieldColors(),
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = idNo,
                    onValueChange = { idNo = it },
                    enabled = !isSubmitting,
                    label = { Text("ID / Passport # (optional)") },
                    singleLine = true,
                    shape = RoundedCornerShape(12.dp),
                    colors = hotelTextFieldColors(),
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = notes,
                    onValueChange = { notes = it },
                    enabled = !isSubmitting,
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
                text = if (isSubmitting) "Saving..." else "Confirm Claim",
                isLoading = isSubmitting,
                enabled = !isSubmitting && name.trim().isNotEmpty(),
                onClick = { onConfirm(name, idNo, notes) },
            )
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !isSubmitting) {
                Text("Cancel", color = colors.textSecondary)
            }
        },
    )
}

@Composable
private fun ShipDialog(
    item: LostAndFoundItemDto,
    isSubmitting: Boolean,
    errorMessage: String?,
    onDismiss: () -> Unit,
    onConfirm: (tracking: String, recipient: String?, notes: String?) -> Unit,
) {
    val colors = HotelTheme.colors
    var tracking by remember { mutableStateOf("") }
    var recipient by remember { mutableStateOf(item.guestName.orEmpty()) }
    var notes by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = { if (!isSubmitting) onDismiss() },
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        shape = RoundedCornerShape(20.dp),
        containerColor = colors.surfaceOverlay,
        title = { Text("Ship ${item.itemCode}", style = MaterialTheme.typography.titleLarge, color = colors.textPrimary) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (!errorMessage.isNullOrBlank()) InlineAlertBanner(errorMessage, colors.danger)
                OutlinedTextField(
                    value = tracking,
                    onValueChange = { tracking = it },
                    enabled = !isSubmitting,
                    label = { Text("Tracking Number (required)") },
                    singleLine = true,
                    shape = RoundedCornerShape(12.dp),
                    colors = hotelTextFieldColors(),
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = recipient,
                    onValueChange = { recipient = it },
                    enabled = !isSubmitting,
                    label = { Text("Recipient Name (optional)") },
                    singleLine = true,
                    shape = RoundedCornerShape(12.dp),
                    colors = hotelTextFieldColors(),
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = notes,
                    onValueChange = { notes = it },
                    enabled = !isSubmitting,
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
                text = if (isSubmitting) "Saving..." else "Mark Shipped",
                isLoading = isSubmitting,
                enabled = !isSubmitting && tracking.trim().isNotEmpty(),
                onClick = { onConfirm(tracking, recipient, notes) },
            )
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !isSubmitting) {
                Text("Cancel", color = colors.textSecondary)
            }
        },
    )
}

@Composable
private fun DisposeDialog(
    item: LostAndFoundItemDto,
    isSubmitting: Boolean,
    errorMessage: String?,
    onDismiss: () -> Unit,
    onConfirm: (notes: String?) -> Unit,
) {
    val colors = HotelTheme.colors
    var notes by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = { if (!isSubmitting) onDismiss() },
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        shape = RoundedCornerShape(20.dp),
        containerColor = colors.surfaceOverlay,
        title = { Text("Dispose ${item.itemCode}", style = MaterialTheme.typography.titleLarge, color = colors.textPrimary) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (!errorMessage.isNullOrBlank()) InlineAlertBanner(errorMessage, colors.danger)
                Text(
                    text = "Mark \"${item.title}\" as disposed. This action is logged.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.textSecondary,
                )
                OutlinedTextField(
                    value = notes,
                    onValueChange = { notes = it },
                    enabled = !isSubmitting,
                    label = { Text("Disposal Notes (optional)") },
                    minLines = 2,
                    shape = RoundedCornerShape(12.dp),
                    colors = hotelTextFieldColors(),
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            HotelPrimaryButton(
                text = if (isSubmitting) "Disposing..." else "Dispose Item",
                isLoading = isSubmitting,
                enabled = !isSubmitting,
                containerColor = colors.danger.fg,
                contentColor = colors.primaryContrastText,
                onClick = { onConfirm(notes) },
            )
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !isSubmitting) {
                Text("Cancel", color = colors.textSecondary)
            }
        },
    )
}
