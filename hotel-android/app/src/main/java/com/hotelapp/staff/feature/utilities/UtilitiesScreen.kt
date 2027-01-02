package com.hotelapp.staff.feature.utilities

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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.ReceiptLong
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.ElectricBolt
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Speed
import androidx.compose.material.icons.outlined.WarningAmber
import androidx.compose.material3.AlertDialog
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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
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
import com.hotelapp.staff.core.design.HotelModalSheetContainer
import com.hotelapp.staff.core.design.HotelOutlinedButton
import com.hotelapp.staff.core.design.HotelPrimaryButton
import com.hotelapp.staff.core.design.HotelPullToRefreshBox
import com.hotelapp.staff.core.design.HotelSearchBar
import com.hotelapp.staff.core.design.HotelSegmentedControl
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
import com.hotelapp.staff.core.format.MoneyFormatter
import com.hotelapp.staff.core.format.StatusFormatter
import com.hotelapp.staff.core.ui.CollectEffects
import com.hotelapp.staff.data.dto.UtilityAnalyticsResponseDto
import com.hotelapp.staff.data.dto.UtilityBillDto
import com.hotelapp.staff.data.dto.UtilityMeterDto
import com.hotelapp.staff.data.dto.UtilityMeterReadingDto
import java.math.BigDecimal
import java.util.UUID

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun UtilitiesScreen(
    session: StaffSession,
    viewModel: UtilitiesViewModel,
    serverConfigStore: ServerConfigStore,
    onBack: () -> Unit,
) {
    val colors = HotelTheme.colors
    val haptics = rememberPlatformHaptics()
    val state by viewModel.uiState.collectAsStateWithLifecycle()
    val config by serverConfigStore.config.collectAsStateWithLifecycle()
    val canWrite = session.hasAnyPermission("maintenance:write", "maintenance:manage")
    val scrollBehavior = TopAppBarDefaults.pinnedScrollBehavior()
    val snackbarHostState = remember { SnackbarHostState() }

    var captureTargetMeter by remember { mutableStateOf<UtilityMeterDto?>(null) }
    var showCaptureSheet by remember { mutableStateOf(false) }
    var captureIdempotencyKey by remember { mutableStateOf(UUID.randomUUID().toString()) }
    var ackTargetReading by remember { mutableStateOf<UtilityMeterReadingDto?>(null) }

    CollectEffects(viewModel.effects) { effect ->
        when (effect) {
            is UtilitiesEffect.ShowMessage -> {
                if (effect.isError) haptics.reject() else haptics.confirm()
                snackbarHostState.currentSnackbarData?.dismiss()
                snackbarHostState.showSnackbar(effect.message)
                viewModel.clearNotice()
            }
        }
    }

    OnResumeRefreshEffect { viewModel.refresh(silent = true) }

    val filteredMeters = remember(state.meters, state.searchQuery, state.utilityTypeFilter) {
        val q = state.searchQuery.trim().lowercase()
        state.meters.filter { meter ->
            val matchesType = state.utilityTypeFilter == "all" ||
                meter.utilityType.equals(state.utilityTypeFilter, ignoreCase = true)
            val matchesQuery = q.isEmpty() ||
                meter.name.lowercase().contains(q) ||
                meter.meterNumber.lowercase().contains(q) ||
                (meter.roomNumber?.lowercase()?.contains(q) == true) ||
                (meter.location?.lowercase()?.contains(q) == true)
            matchesType && matchesQuery
        }
    }

    val filteredAnomalies = remember(state.anomalies, state.searchQuery, state.utilityTypeFilter) {
        val q = state.searchQuery.trim().lowercase()
        state.anomalies.filter { reading ->
            val matchesType = state.utilityTypeFilter == "all" ||
                reading.utilityType.equals(state.utilityTypeFilter, ignoreCase = true)
            val matchesQuery = q.isEmpty() ||
                reading.meterName.lowercase().contains(q) ||
                reading.meterNumber.lowercase().contains(q) ||
                (reading.roomNumber?.lowercase()?.contains(q) == true)
            matchesType && matchesQuery
        }
    }

    val filteredBills = remember(state.overdueBills, state.searchQuery, state.utilityTypeFilter) {
        val q = state.searchQuery.trim().lowercase()
        state.overdueBills.filter { bill ->
            val matchesType = state.utilityTypeFilter == "all" ||
                bill.utilityType.equals(state.utilityTypeFilter, ignoreCase = true)
            val matchesQuery = q.isEmpty() ||
                bill.billCode.lowercase().contains(q) ||
                bill.providerName.lowercase().contains(q)
            matchesType && matchesQuery
        }
    }

    val utilityTypeOptions = remember(state.meters) {
        val distinctTypes = state.meters.map { it.utilityType.lowercase() }.distinct().sorted()
        buildList {
            add(FilterOption("all", "All Types"))
            distinctTypes.forEach { t ->
                add(FilterOption(t, StatusFormatter.humanize(t)))
            }
        }
    }

    Scaffold(
        modifier = Modifier.nestedScroll(scrollBehavior.nestedScrollConnection),
        containerColor = colors.surfaceApp,
        snackbarHost = { HotelSnackbarHost(snackbarHostState) },
        topBar = {
            Column {
                TopAppBar(
                    title = { Text("Utilities & Meters", color = colors.textPrimary) },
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
            if (canWrite && state.meters.isNotEmpty()) {
                FloatingActionButton(
                    onClick = {
                        viewModel.clearSheetError()
                        captureTargetMeter = filteredMeters.firstOrNull() ?: state.meters.firstOrNull()
                        captureIdempotencyKey = UUID.randomUUID().toString()
                        showCaptureSheet = true
                    },
                    containerColor = colors.primaryMain,
                    contentColor = colors.primaryContrastText,
                ) {
                    Icon(Icons.Outlined.Add, contentDescription = "Record Meter Reading")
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
            UtilitiesAnalyticsSummaryStrip(
                analytics = state.analytics,
                overdueBills = state.overdueBills,
                unacknowledgedCount = state.anomalies.size,
                activeMetersCount = state.meters.size,
                currency = config.currency,
            )
            Spacer(modifier = Modifier.height(10.dp))

            val anomalyCount = state.anomalies.size
            val overdueCount = state.overdueBills.size
            HotelSegmentedControl(
                options = listOf(
                    UtilitiesTab.METERS to "Meters (${state.meters.size})",
                    UtilitiesTab.ANOMALIES to if (anomalyCount > 0) "Anomalies ($anomalyCount)" else "Anomalies",
                    UtilitiesTab.OVERDUE_BILLS to if (overdueCount > 0) "Overdue ($overdueCount)" else "Overdue",
                ),
                selected = state.selectedTab,
                onSelect = viewModel::selectTab,
            )
            Spacer(modifier = Modifier.height(8.dp))
            HotelSearchBar(
                query = state.searchQuery,
                onQueryChange = viewModel::setSearchQuery,
                placeholder = "Search meters, rooms, or bills",
            )
            if (utilityTypeOptions.size > 1) {
                Spacer(modifier = Modifier.height(8.dp))
                FilterChipRow(
                    options = utilityTypeOptions,
                    selected = state.utilityTypeFilter,
                    onSelect = viewModel::setUtilityTypeFilter,
                )
            }
            if (state.isShowingCachedData) {
                Spacer(modifier = Modifier.height(8.dp))
                InlineAlertBanner(
                    message = "Showing cached utility data — readings recorded offline will sync automatically.",
                    tone = colors.warning,
                )
            }
            Spacer(modifier = Modifier.height(8.dp))

            when {
                state.isLoading -> ListCardSkeleton()
                state.error != null && state.meters.isEmpty() && state.anomalies.isEmpty() -> ErrorStateView(
                    message = state.error!!,
                    onRetry = { viewModel.refresh() },
                )
                else -> HotelPullToRefreshBox(
                    isRefreshing = state.isRefreshing,
                    onRefresh = { viewModel.refresh() },
                    modifier = Modifier.fillMaxSize(),
                ) {
                    when (state.selectedTab) {
                        UtilitiesTab.METERS -> {
                            if (filteredMeters.isEmpty()) {
                                Box(
                                    modifier = Modifier
                                        .fillMaxSize()
                                        .verticalScroll(rememberScrollState()),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    EmptyStateView(
                                        title = "No utility meters found",
                                        subtitle = "Adjust the search query or filter.",
                                        icon = Icons.Outlined.Speed,
                                    )
                                }
                            } else {
                                val anomalyMeterIds = state.anomalyMeterIds
                                LazyColumn(
                                    contentPadding = PaddingValues(top = 4.dp, bottom = if (canWrite) 88.dp else 16.dp),
                                    verticalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    items(filteredMeters, key = { it.id }) { meter ->
                                        MeterCard(
                                            meter = meter,
                                            hasAnomaly = meter.id in anomalyMeterIds,
                                            canWrite = canWrite,
                                            onCaptureReading = {
                                                viewModel.clearSheetError()
                                                captureTargetMeter = meter
                                                captureIdempotencyKey = UUID.randomUUID().toString()
                                                showCaptureSheet = true
                                            },
                                            modifier = Modifier.animateItem(),
                                        )
                                    }
                                }
                            }
                        }

                        UtilitiesTab.ANOMALIES -> {
                            if (filteredAnomalies.isEmpty()) {
                                Box(
                                    modifier = Modifier
                                        .fillMaxSize()
                                        .verticalScroll(rememberScrollState()),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    EmptyStateView(
                                        title = "No unacknowledged anomalies",
                                        subtitle = "All utility consumption readings look normal.",
                                        icon = Icons.Outlined.WarningAmber,
                                    )
                                }
                            } else {
                                LazyColumn(
                                    contentPadding = PaddingValues(top = 4.dp, bottom = if (canWrite) 88.dp else 16.dp),
                                    verticalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    items(filteredAnomalies, key = { it.id }) { reading ->
                                        AnomalyReadingCard(
                                            reading = reading,
                                            currency = config.currency,
                                            canWrite = canWrite,
                                            isMutating = state.isMutating,
                                            onAcknowledge = { ackTargetReading = reading },
                                            modifier = Modifier.animateItem(),
                                        )
                                    }
                                }
                            }
                        }

                        UtilitiesTab.OVERDUE_BILLS -> {
                            if (filteredBills.isEmpty()) {
                                Box(
                                    modifier = Modifier
                                        .fillMaxSize()
                                        .verticalScroll(rememberScrollState()),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    EmptyStateView(
                                        title = "No overdue utility bills",
                                        subtitle = "All utility provider invoices are up to date.",
                                        icon = Icons.AutoMirrored.Outlined.ReceiptLong,
                                    )
                                }
                            } else {
                                LazyColumn(
                                    contentPadding = PaddingValues(top = 4.dp, bottom = if (canWrite) 88.dp else 16.dp),
                                    verticalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    items(filteredBills, key = { it.id }) { bill ->
                                        OverdueBillCard(
                                            bill = bill,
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
    }

    if (showCaptureSheet && state.meters.isNotEmpty()) {
        QuickMeterReadingCaptureSheet(
            meters = state.meters,
            initialMeter = captureTargetMeter ?: state.meters.first(),
            isSubmitting = state.isMutating,
            error = state.sheetError,
            onDismiss = {
                if (!state.isMutating) {
                    viewModel.clearSheetError()
                    showCaptureSheet = false
                }
            },
            onSubmit = { meterId, value, notes ->
                viewModel.recordMeterReading(
                    meterId = meterId,
                    rawValue = value,
                    notes = notes,
                    idempotencyKey = captureIdempotencyKey,
                    onSuccess = { showCaptureSheet = false },
                )
            },
        )
    }

    ackTargetReading?.let { target ->
        AcknowledgeAnomalyDialog(
            reading = target,
            isSubmitting = state.isMutating,
            onDismiss = { if (!state.isMutating) ackTargetReading = null },
            onConfirm = { notes ->
                viewModel.acknowledgeAnomaly(target.id, notes)
                ackTargetReading = null
            },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun UtilitiesAnalyticsSummaryStrip(
    analytics: UtilityAnalyticsResponseDto?,
    overdueBills: List<UtilityBillDto>,
    unacknowledgedCount: Int,
    activeMetersCount: Int,
    currency: String,
) {
    val colors = HotelTheme.colors
    val overdueCount = analytics?.overdueBillsCount ?: overdueBills.size.toLong()
    val overdueTotal = analytics?.overdueBillsTotal
        ?: overdueBills.fold(BigDecimal.ZERO) { acc, bill -> acc + bill.totalAmount }
    val anomalyTotal = analytics?.unacknowledgedAnomalies ?: unacknowledgedCount.toLong()
    val metersTotal = analytics?.activeMeters ?: activeMetersCount.toLong()

    HotelCard(
        accentColor = if (anomalyTotal > 0 || overdueCount > 0) colors.warning.fg else colors.primaryMain,
        contentPadding = PaddingValues(12.dp),
    ) {
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            StatusPill(
                label = "$metersTotal Active Meters",
                tone = colors.info,
                leadingIcon = Icons.Outlined.ElectricBolt,
            )
            StatusPill(
                label = "$anomalyTotal Anomalies",
                tone = if (anomalyTotal > 0) colors.danger else colors.success,
                leadingIcon = Icons.Outlined.WarningAmber,
            )
            StatusPill(
                label = if (overdueCount > 0) {
                    "$overdueCount Overdue (${MoneyFormatter.format(overdueTotal, currency)})"
                } else {
                    "0 Overdue Bills"
                },
                tone = if (overdueCount > 0) colors.warning else colors.success,
                leadingIcon = Icons.AutoMirrored.Outlined.ReceiptLong,
            )
            if (analytics != null) {
                StatusPill(
                    label = "CPOR ${MoneyFormatter.format(analytics.cpor, currency)}",
                    tone = colors.neutral,
                )
                StatusPill(
                    label = "${analytics.months}m Total ${MoneyFormatter.format(analytics.totalCost, currency)}",
                    tone = colors.neutral,
                )
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun MeterCard(
    meter: UtilityMeterDto,
    hasAnomaly: Boolean,
    canWrite: Boolean,
    onCaptureReading: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = HotelTheme.colors
    HotelCard(
        accentColor = if (hasAnomaly) colors.danger.fg else colors.info.fg,
        modifier = modifier,
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = meter.name,
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    color = colors.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = "${meter.meterNumber} · ${StatusFormatter.humanize(meter.utilityType)} (${meter.unit})",
                    style = MaterialTheme.typography.bodySmall,
                    color = colors.textSecondary,
                )
            }
            if (hasAnomaly) {
                Spacer(modifier = Modifier.width(8.dp))
                StatusPill(
                    label = "Anomaly",
                    tone = colors.danger,
                    leadingIcon = Icons.Outlined.WarningAmber,
                )
            }
        }
        Spacer(modifier = Modifier.height(6.dp))
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            StatusPill(StatusFormatter.humanize(meter.scope), colors.neutral)
            meter.roomNumber?.takeIf { it.isNotBlank() }?.let { StatusPill("Room $it", colors.info) }
            meter.floor?.let { StatusPill("Floor $it", colors.neutral) }
            meter.location?.takeIf { it.isNotBlank() }?.let { StatusPill(it, colors.neutral) }
        }
        Spacer(modifier = Modifier.height(8.dp))
        val latestLabel = if (meter.latestReadingValue != null) {
            "${meter.latestReadingValue.stripTrailingZeros().toPlainString()} ${meter.unit}" +
                (meter.latestReadingAt?.let { " · ${DateFormatter.formatRelativeTimestamp(it)}" } ?: "")
        } else {
            "No readings yet"
        }
        KeyValueRow("Latest Reading", latestLabel)
        if (canWrite) {
            Spacer(modifier = Modifier.height(8.dp))
            HotelOutlinedButton(
                text = "Record Reading",
                icon = Icons.Outlined.Speed,
                onClick = onCaptureReading,
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AnomalyReadingCard(
    reading: UtilityMeterReadingDto,
    currency: String,
    canWrite: Boolean,
    isMutating: Boolean,
    onAcknowledge: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = HotelTheme.colors
    HotelCard(
        accentColor = colors.danger.fg,
        modifier = modifier,
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = reading.meterName,
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    color = colors.textPrimary,
                )
                Text(
                    text = "${reading.meterNumber} · ${DateFormatter.formatRelativeTimestamp(reading.readingAt)}",
                    style = MaterialTheme.typography.bodySmall,
                    color = colors.textSecondary,
                )
            }
            reading.anomalyReason?.let { reason ->
                StatusPill(
                    label = StatusFormatter.humanize(reason),
                    tone = colors.danger,
                )
            }
        }
        Spacer(modifier = Modifier.height(8.dp))
        KeyValueRow(
            "Reading",
            "${reading.readingValue.stripTrailingZeros().toPlainString()} ${reading.unit}" +
                (reading.previousReading?.let { " (prev ${it.stripTrailingZeros().toPlainString()})" } ?: ""),
        )
        reading.consumption?.let { cons ->
            KeyValueRow("Consumption", "${cons.stripTrailingZeros().toPlainString()} ${reading.unit}")
        }
        reading.estimatedCost?.let { cost ->
            KeyValueRow("Est. Cost", MoneyFormatter.format(cost, currency))
        }
        reading.notes?.takeIf { it.isNotBlank() }?.let { note ->
            KeyValueRow("Notes", note)
        }
        if (canWrite) {
            Spacer(modifier = Modifier.height(10.dp))
            HotelPrimaryButton(
                text = "Acknowledge Anomaly",
                icon = Icons.Outlined.Check,
                isLoading = isMutating,
                onClick = onAcknowledge,
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

@Composable
private fun OverdueBillCard(
    bill: UtilityBillDto,
    modifier: Modifier = Modifier,
) {
    val colors = HotelTheme.colors
    HotelCard(
        accentColor = colors.warning.fg,
        modifier = modifier,
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = "${bill.billCode} · ${bill.providerName}",
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    color = colors.textPrimary,
                )
                Text(
                    text = StatusFormatter.humanize(bill.utilityType),
                    style = MaterialTheme.typography.bodySmall,
                    color = colors.textSecondary,
                )
            }
            StatusPill(
                label = StatusFormatter.humanize(bill.status),
                tone = colors.danger,
            )
        }
        Spacer(modifier = Modifier.height(8.dp))
        KeyValueRow("Amount Due", MoneyFormatter.format(bill.totalAmount, bill.currency), valueColor = colors.danger.fg)
        KeyValueRow("Due Date", DateFormatter.formatDate(bill.dueDate))
        KeyValueRow("Billing Period", DateFormatter.formatDateRange(bill.periodStart, bill.periodEnd))
        bill.invoiceNumber?.takeIf { it.isNotBlank() }?.let { KeyValueRow("Invoice #", it) }
    }
}

@Composable
private fun QuickMeterReadingCaptureSheet(
    meters: List<UtilityMeterDto>,
    initialMeter: UtilityMeterDto,
    isSubmitting: Boolean,
    error: String?,
    onDismiss: () -> Unit,
    onSubmit: (meterId: Long, value: String, notes: String?) -> Unit,
) {
    val colors = HotelTheme.colors
    var selectedMeterId by remember(initialMeter.id) { mutableStateOf(initialMeter.id) }
    val selectedMeter = meters.find { it.id == selectedMeterId } ?: initialMeter
    var readingValueText by remember(selectedMeterId) { mutableStateOf("") }
    var notesText by remember(selectedMeterId) { mutableStateOf("") }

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
                text = "Quick Meter Reading",
                style = MaterialTheme.typography.titleLarge,
                color = colors.textPrimary,
            )
            if (error != null) {
                InlineAlertBanner(message = error, tone = colors.danger)
            }
            if (meters.size > 1) {
                Text("Select Meter", style = MaterialTheme.typography.labelMedium, color = colors.textSecondary)
                FilterChipRow(
                    options = meters.map { m -> FilterOption(m.id, "${m.meterNumber} · ${m.name}") },
                    selected = selectedMeterId,
                    onSelect = { selectedMeterId = it },
                )
            }
            HotelCard(contentPadding = PaddingValues(12.dp)) {
                KeyValueRow("Meter", "${selectedMeter.name} (${selectedMeter.meterNumber})")
                KeyValueRow("Type / Unit", "${StatusFormatter.humanize(selectedMeter.utilityType)} (${selectedMeter.unit})")
                val prev = selectedMeter.latestReadingValue?.let {
                    "${it.stripTrailingZeros().toPlainString()} ${selectedMeter.unit}"
                } ?: "None yet"
                KeyValueRow("Previous Reading", prev)
            }
            OutlinedTextField(
                value = readingValueText,
                onValueChange = { readingValueText = it },
                label = { Text("Current Reading (${selectedMeter.unit}) *") },
                placeholder = { Text("e.g. 12450.5") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal),
                shape = RoundedCornerShape(12.dp),
                colors = hotelTextFieldColors(),
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                value = notesText,
                onValueChange = { notesText = it },
                label = { Text("Notes (optional)") },
                minLines = 2,
                maxLines = 3,
                shape = RoundedCornerShape(12.dp),
                colors = hotelTextFieldColors(),
                modifier = Modifier.fillMaxWidth(),
            )
            HotelPrimaryButton(
                text = if (isSubmitting) "Saving..." else "Save Meter Reading",
                isLoading = isSubmitting,
                enabled = readingValueText.isNotBlank(),
                onClick = { onSubmit(selectedMeter.id, readingValueText, notesText.takeIf { it.isNotBlank() }) },
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

@Composable
private fun AcknowledgeAnomalyDialog(
    reading: UtilityMeterReadingDto,
    isSubmitting: Boolean,
    onDismiss: () -> Unit,
    onConfirm: (String?) -> Unit,
) {
    val colors = HotelTheme.colors
    var notes by remember(reading.id) { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = { if (!isSubmitting) onDismiss() },
        shape = RoundedCornerShape(20.dp),
        containerColor = colors.surfaceOverlay,
        title = { Text("Acknowledge Anomaly", color = colors.textPrimary) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(
                    text = "Confirm review of anomaly on ${reading.meterName} (${reading.readingValue.stripTrailingZeros().toPlainString()} ${reading.unit}).",
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.textSecondary,
                )
                OutlinedTextField(
                    value = notes,
                    onValueChange = { notes = it },
                    label = { Text("Review Notes (optional)") },
                    minLines = 2,
                    maxLines = 3,
                    shape = RoundedCornerShape(12.dp),
                    colors = hotelTextFieldColors(),
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            HotelPrimaryButton(
                text = "Acknowledge",
                isLoading = isSubmitting,
                onClick = { onConfirm(notes.takeIf { it.isNotBlank() }) },
            )
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !isSubmitting) {
                Text("Cancel", color = colors.textSecondary)
            }
        },
    )
}
