package com.hotelapp.staff.navigation

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CalendarMonth
import androidx.compose.material.icons.filled.CleaningServices
import androidx.compose.material.icons.filled.Dashboard
import androidx.compose.material.icons.filled.GridView
import androidx.compose.material.icons.filled.KingBed
import androidx.compose.material.icons.outlined.CalendarMonth
import androidx.compose.material.icons.outlined.CleaningServices
import androidx.compose.material.icons.outlined.Dashboard
import androidx.compose.material.icons.outlined.GridView
import androidx.compose.material.icons.outlined.KingBed
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.material.icons.outlined.NotificationsActive
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.TouchApp
import androidx.compose.material.icons.outlined.WarningAmber
import androidx.compose.material3.AssistChip
import androidx.compose.material3.AssistChipDefaults
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.NavigationRailItemDefaults
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Scaffold
import androidx.compose.material3.ScaffoldDefaults
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.VerticalDivider
import androidx.compose.material3.rememberTooltipState
import androidx.compose.material3.windowsizeclass.WindowWidthSizeClass
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation.NavDestination.Companion.hasRoute
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.toRoute
import com.hotelapp.staff.AppContainer
import com.hotelapp.staff.core.auth.AuthState
import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.core.design.EmptyStateView
import com.hotelapp.staff.core.design.HotelLogoMark
import com.hotelapp.staff.core.design.HotelSnackbarHost
import com.hotelapp.staff.core.design.HotelTheme
import com.hotelapp.staff.core.design.HotelTooltipIconButton
import com.hotelapp.staff.core.design.OnResumeRefreshEffect
import com.hotelapp.staff.core.design.SeasonalAmbientOverlay
import com.hotelapp.staff.core.design.rememberPlatformHaptics
import com.hotelapp.staff.core.design.rememberReducedMotion
import com.hotelapp.staff.core.network.RealtimeConnectionState
import com.hotelapp.staff.core.ui.rememberViewModel
import com.hotelapp.staff.feature.auth.AuthViewModel
import com.hotelapp.staff.feature.auth.LoginScreen
import com.hotelapp.staff.feature.auth.SplashScreen
import com.hotelapp.staff.feature.bookings.BookingDetailScreen
import com.hotelapp.staff.feature.bookings.BookingDetailViewModel
import com.hotelapp.staff.feature.bookings.BookingsScreen
import com.hotelapp.staff.feature.bookings.BookingsViewModel
import com.hotelapp.staff.feature.bookings.CreateBookingSheet
import com.hotelapp.staff.feature.concierge.ConciergeScreen
import com.hotelapp.staff.feature.concierge.ConciergeViewModel
import com.hotelapp.staff.feature.dashboard.DashboardScreen
import com.hotelapp.staff.feature.dashboard.DashboardViewModel
import com.hotelapp.staff.feature.ekyc.EkycQueueScreen
import com.hotelapp.staff.feature.ekyc.EkycViewModel
import com.hotelapp.staff.feature.events.EventsScreen
import com.hotelapp.staff.feature.events.EventsViewModel
import com.hotelapp.staff.feature.guests.GuestDetailScreen
import com.hotelapp.staff.feature.guests.GuestDetailViewModel
import com.hotelapp.staff.feature.guests.GuestsScreen
import com.hotelapp.staff.feature.guests.GuestsViewModel
import com.hotelapp.staff.feature.housekeeping.HousekeepingScreen
import com.hotelapp.staff.feature.housekeeping.HousekeepingViewModel
import com.hotelapp.staff.feature.lostfound.LostAndFoundScreen
import com.hotelapp.staff.feature.lostfound.LostAndFoundViewModel
import com.hotelapp.staff.feature.maintenance.MaintenanceScreen
import com.hotelapp.staff.feature.maintenance.MaintenanceViewModel
import com.hotelapp.staff.data.dto.StaffNotificationItemDto
import com.hotelapp.staff.feature.more.MoreScreen
import com.hotelapp.staff.feature.more.MoreViewModel
import com.hotelapp.staff.feature.nightaudit.NightAuditScreen
import com.hotelapp.staff.feature.nightaudit.NightAuditViewModel
import com.hotelapp.staff.feature.notifications.NotificationsModalSheet
import com.hotelapp.staff.feature.notifications.NotificationsViewModel
import com.hotelapp.staff.feature.notifications.effectivePriority
import com.hotelapp.staff.feature.notifications.notificationActionLabel
import com.hotelapp.staff.feature.payments.PendingPaymentsScreen
import com.hotelapp.staff.feature.payments.PendingPaymentsViewModel
import com.hotelapp.staff.feature.rooms.RoomsScreen
import com.hotelapp.staff.feature.rooms.RoomsViewModel
import com.hotelapp.staff.feature.search.SearchScreen
import com.hotelapp.staff.feature.search.SearchViewModel
import com.hotelapp.staff.feature.server.ServerConfigScreen
import com.hotelapp.staff.feature.shifts.ShiftsScreen
import com.hotelapp.staff.feature.shifts.ShiftsViewModel
import com.hotelapp.staff.feature.support.SupportInboxScreen
import com.hotelapp.staff.feature.support.SupportViewModel
import com.hotelapp.staff.feature.utilities.UtilitiesScreen
import com.hotelapp.staff.feature.utilities.UtilitiesViewModel
import com.hotelapp.staff.widget.WidgetRefreshWorker
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlin.reflect.KClass

private data class NavTab(
    val routeClass: KClass<*>,
    val destination: Any,
    val label: String,
    val selectedIcon: ImageVector,
    val unselectedIcon: ImageVector,
)

@Composable
fun HotelAppRoot(
    container: AppContainer,
    windowWidthSizeClass: WindowWidthSizeClass = WindowWidthSizeClass.Compact,
    pendingDeepLink: StateFlow<String?> = remember { MutableStateFlow(null) },
    onConsumeDeepLink: () -> Unit = {},
    deferDeepLinks: Boolean = false,
) {
    val authState by container.sessionManager.authState.collectAsStateWithLifecycle()
    val serverConfig by container.serverConfigStore.config.collectAsStateWithLifecycle()

    AnimatedContent(
        targetState = authState,
        contentKey = { it::class },
        transitionSpec = {
            fadeIn(tween(260)) togetherWith fadeOut(tween(180))
        },
        label = "auth_root_transition",
    ) { state ->
        when (state) {
            AuthState.Checking -> SplashScreen(hotelName = serverConfig.hotelName)
            AuthState.Unauthenticated -> UnauthenticatedNavHost(container)
            is AuthState.Authenticated -> AuthenticatedNavHost(
                container = container,
                session = state.session,
                windowWidthSizeClass = windowWidthSizeClass,
                pendingDeepLink = pendingDeepLink,
                onConsumeDeepLink = onConsumeDeepLink,
                deferDeepLinks = deferDeepLinks,
            )
        }
    }
}

@Composable
private fun UnauthenticatedNavHost(container: AppContainer) {
    val navController = rememberNavController()
    val authViewModel = rememberViewModel(key = "auth_vm") {
        AuthViewModel(container.authRepository)
    }

    NavHost(
        navController = navController,
        startDestination = LoginRoute,
        enterTransition = { slideInHorizontally(tween(220)) { it / 6 } + fadeIn(tween(220)) },
        exitTransition = { fadeOut(tween(160)) },
        popEnterTransition = { fadeIn(tween(200)) },
        popExitTransition = { slideOutHorizontally(tween(180)) { it / 6 } + fadeOut(tween(160)) },
    ) {
        composable<LoginRoute> {
            LoginScreen(
                viewModel = authViewModel,
                serverConfigStore = container.serverConfigStore,
                onOpenServerConfig = { navController.navigate(ServerConfigRoute) },
                credentialHelper = container.credentialHelper,
            )
        }
        composable<ServerConfigRoute> {
            ServerConfigScreen(
                serverConfigStore = container.serverConfigStore,
                serverRepository = container.serverRepository,
                onBack = { navController.popBackStack() },
                onSaved = { navController.popBackStack() },
            )
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AuthenticatedNavHost(
    container: AppContainer,
    session: StaffSession,
    windowWidthSizeClass: WindowWidthSizeClass,
    pendingDeepLink: StateFlow<String?>,
    onConsumeDeepLink: () -> Unit,
    deferDeepLinks: Boolean = false,
) {
    val colors = HotelTheme.colors
    val currentSession by rememberUpdatedState(session)
    val haptics = rememberPlatformHaptics()
    val navController = rememberNavController()
    val backStackEntry by navController.currentBackStackEntryAsState()
    val destination = backStackEntry?.destination

    val serverConfig by container.serverConfigStore.config.collectAsStateWithLifecycle()
    val wsState by container.realtimeSocketClient.connectionState.collectAsStateWithLifecycle()
    val isOnline by container.networkMonitor.isOnline.collectAsStateWithLifecycle()
    val pendingSyncCount by container.offlineOpsCoordinator.pendingCount.collectAsStateWithLifecycle()
    val incomingDeepLink by pendingDeepLink.collectAsStateWithLifecycle()

    val notifStoreOwner = remember(session.user.id) {
        object : ViewModelStoreOwner {
            override val viewModelStore: ViewModelStore = ViewModelStore()
        }
    }
    DisposableEffect(notifStoreOwner) {
        onDispose { notifStoreOwner.viewModelStore.clear() }
    }
    val notificationsViewModel = remember(notifStoreOwner, session.user.id) {
        ViewModelProvider(
            notifStoreOwner,
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T =
                    NotificationsViewModel(container.notificationsRepository, container.realtimeSocketClient) as T
            },
        )["notif_${session.user.id}", NotificationsViewModel::class.java]
    }
    val notificationsState by notificationsViewModel.uiState.collectAsStateWithLifecycle()
    var showNotificationsSheet by remember { mutableStateOf(false) }

    OnResumeRefreshEffect { notificationsViewModel.refresh(silent = true) }

    val useNavigationRail = windowWidthSizeClass != WindowWidthSizeClass.Compact
    val isExpandedWidth = windowWidthSizeClass == WindowWidthSizeClass.Expanded

    val snackbarHostState = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val showMessage: (String) -> Unit = remember(snackbarHostState, scope) {
        { message ->
            scope.launch {
                snackbarHostState.currentSnackbarData?.dismiss()
                snackbarHostState.showSnackbar(message)
            }
        }
    }

    val tabs = remember(session) {
        buildList {
            add(
                NavTab(
                    routeClass = DashboardRoute::class,
                    destination = DashboardRoute,
                    label = "Dashboard",
                    selectedIcon = Icons.Filled.Dashboard,
                    unselectedIcon = Icons.Outlined.Dashboard,
                ),
            )
            if (session.hasPermission("bookings:read")) {
                add(
                    NavTab(
                        routeClass = BookingsRoute::class,
                        destination = BookingsRoute("all"),
                        label = "Bookings",
                        selectedIcon = Icons.Filled.CalendarMonth,
                        unselectedIcon = Icons.Outlined.CalendarMonth,
                    ),
                )
            }
            if (session.hasPermission("rooms:read")) {
                add(
                    NavTab(
                        routeClass = RoomsRoute::class,
                        destination = RoomsRoute(),
                        label = "Rooms",
                        selectedIcon = Icons.Filled.KingBed,
                        unselectedIcon = Icons.Outlined.KingBed,
                    ),
                )
            }
            if (session.hasPermission("housekeeping:read")) {
                add(
                    NavTab(
                        routeClass = HousekeepingRoute::class,
                        destination = HousekeepingRoute,
                        label = "Housekeeping",
                        selectedIcon = Icons.Filled.CleaningServices,
                        unselectedIcon = Icons.Outlined.CleaningServices,
                    ),
                )
            }
            add(
                NavTab(
                    routeClass = MoreRoute::class,
                    destination = MoreRoute,
                    label = "More",
                    selectedIcon = Icons.Filled.GridView,
                    unselectedIcon = Icons.Outlined.GridView,
                ),
            )
        }
    }

    val isTopTab = tabs.any { tab -> destination?.hasRoute(tab.routeClass) == true }

    fun navigateTopTab(target: Any, resetToRoot: Boolean = false) {
        haptics.tick()
        navController.navigate(target) {
            popUpTo(navController.graph.findStartDestination().id) {
                saveState = !resetToRoot
            }
            launchSingleTop = true
            restoreState = !resetToRoot
        }
    }

    fun openStaffNotification(item: StaffNotificationItemDto) {
        haptics.click()
        showNotificationsSheet = false
        when (val decision = StaffNotificationRouter.resolve(item, session)) {
            is NotificationRouteResult.Navigate -> {
                notificationsViewModel.markRead(item.id)
                if (decision.isTopTab) {
                    navigateTopTab(decision.destination, resetToRoot = true)
                } else {
                    navController.navigate(decision.destination) { launchSingleTop = true }
                }
            }
            is NotificationRouteResult.Denied -> showMessage(decision.message)
            is NotificationRouteResult.Fallback -> showMessage(decision.message)
        }
    }

    LaunchedEffect(notificationsViewModel) {
        notificationsViewModel.incomingAlerts.collect { alert ->
            val ref = alert.subject?.takeIf { it.isNotBlank() }?.let { " · $it" }.orEmpty()
            snackbarHostState.currentSnackbarData?.dismiss()
            val result = snackbarHostState.showSnackbar(
                message = "${alert.title}$ref",
                actionLabel = notificationActionLabel(alert),
                withDismissAction = true,
                duration = SnackbarDuration.Long,
            )
            if (result == SnackbarResult.ActionPerformed) {
                openStaffNotification(alert)
            }
        }
    }

    LaunchedEffect(incomingDeepLink, session, deferDeepLinks) {
        if (deferDeepLinks) return@LaunchedEffect
        val raw = incomingDeepLink ?: return@LaunchedEffect
        val parsed = DeepLinkRouter.parse(raw)
        if (parsed != null) {
            if (!DeepLinkRouter.canAccess(parsed, session)) {
                showMessage("Your role does not have permission to open that section.")
            } else if (parsed == DashboardRoute || parsed is RoomsRoute || parsed == HousekeepingRoute || parsed == MoreRoute) {
                navigateTopTab(
                    target = parsed,
                    resetToRoot = parsed is RoomsRoute && parsed.focusRoomId != null,
                )
            } else if (parsed is BookingsRoute) {
                navController.navigate(parsed) {
                    popUpTo(navController.graph.findStartDestination().id) {
                        saveState = parsed.view == "all"
                    }
                    launchSingleTop = true
                    restoreState = parsed.view == "all"
                }
            } else {
                navController.navigate(parsed) {
                    launchSingleTop = true
                }
            }
        }
        onConsumeDeepLink()
    }

    val detailEnter = slideInHorizontally(tween(220)) { it / 6 } + fadeIn(tween(220))
    val detailExit = fadeOut(tween(150))
    val detailPopEnter = fadeIn(tween(180))
    val detailPopExit = slideOutHorizontally(tween(180)) { it / 6 } + fadeOut(tween(160))

    Scaffold(
        containerColor = colors.surfaceApp,
        contentWindowInsets = if (isTopTab) ScaffoldDefaults.contentWindowInsets else WindowInsets(0, 0, 0, 0),
        snackbarHost = {
            HotelSnackbarHost(
                hostState = snackbarHostState,
                modifier = if (!isTopTab) Modifier.navigationBarsPadding().imePadding() else Modifier,
            )
        },
        topBar = {
            if (isTopTab) {
                Column {
                    TopAppBar(
                        title = {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                HotelLogoMark(size = 28.dp)
                                Text(
                                    text = serverConfig.hotelName,
                                    color = colors.textPrimary,
                                    style = MaterialTheme.typography.titleMedium,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.weight(1f, fill = false),
                                )
                            }
                        },
                        actions = {
                            if (pendingSyncCount > 0) {
                                AssistChip(
                                    onClick = {
                                        haptics.click()
                                        container.triggerSyncNow()
                                        showMessage("Syncing $pendingSyncCount queued update(s)...")
                                    },
                                    shape = RoundedCornerShape(999.dp),
                                    label = {
                                        Text(
                                            text = "Queued $pendingSyncCount",
                                            style = MaterialTheme.typography.labelSmall,
                                            maxLines = 1,
                                        )
                                    },
                                    colors = AssistChipDefaults.assistChipColors(
                                        containerColor = colors.warning.bg,
                                        labelColor = colors.warning.fg,
                                    ),
                                    border = BorderStroke(1.dp, colors.warning.border),
                                )
                                Spacer(modifier = Modifier.width(4.dp))
                            }
                            RealtimeStatusChip(
                                isOnline = isOnline,
                                state = wsState,
                                showLabel = pendingSyncCount == 0,
                                onClick = {
                                    haptics.click()
                                    if (!isOnline) {
                                        showMessage("No network connection. Live sync resumes automatically when online.")
                                    } else if (wsState == RealtimeConnectionState.DISCONNECTED) {
                                        container.realtimeSocketClient.reconnectNow()
                                        showMessage("Reconnecting live updates...")
                                    } else {
                                        val label = if (wsState == RealtimeConnectionState.CONNECTED) {
                                            "Live sync active"
                                        } else {
                                            "Connecting live updates..."
                                        }
                                        showMessage(label)
                                    }
                                },
                            )
                            Spacer(modifier = Modifier.width(2.dp))
                            val canUseSearch = session.hasAnyPermission("bookings:read", "guests:read", "rooms:read", "ledgers:read")
                            if (canUseSearch) {
                                HotelTooltipIconButton(
                                    tooltip = "Global Search",
                                    onClick = {
                                        haptics.click()
                                        navController.navigate(SearchRoute) { launchSingleTop = true }
                                    },
                                ) {
                                    Icon(
                                        imageVector = Icons.Outlined.Search,
                                        contentDescription = "Search",
                                        tint = colors.textPrimary,
                                    )
                                }
                            }
                            HotelTooltipIconButton(
                                tooltip = "Notifications",
                                onClick = {
                                    haptics.click()
                                    notificationsViewModel.refresh(silent = true)
                                    showNotificationsSheet = true
                                },
                            ) {
                                val hasUrgent = notificationsState.urgentUnreadCount > 0
                                val reducedMotion = rememberReducedMotion()
                                val bellPulseAlphaState: State<Float> = if (hasUrgent && !reducedMotion) {
                                    val infinite = rememberInfiniteTransition(label = "bell_urgent_pulse")
                                    infinite.animateFloat(
                                        initialValue = 1f,
                                        targetValue = 0.5f,
                                        animationSpec = infiniteRepeatable(
                                            animation = tween(700),
                                            repeatMode = RepeatMode.Reverse,
                                        ),
                                        label = "bell_alpha",
                                    )
                                } else {
                                    remember { mutableFloatStateOf(1f) }
                                }
                                val badgeDesc = if (notificationsState.unreadCount > 0) {
                                    "Notifications, ${notificationsState.unreadCount} unread"
                                } else {
                                    "Notifications"
                                }
                                BadgedBox(
                                    badge = {
                                        if (notificationsState.unreadCount > 0) {
                                            Badge(
                                                containerColor = if (hasUrgent) colors.danger.fg else colors.primaryMain,
                                                contentColor = colors.primaryContrastText,
                                            ) {
                                                Text(notificationsState.unreadCount.coerceAtMost(99).toString())
                                            }
                                        }
                                    },
                                ) {
                                    Icon(
                                        imageVector = if (hasUrgent) Icons.Outlined.NotificationsActive else Icons.Outlined.Notifications,
                                        contentDescription = badgeDesc,
                                        tint = if (hasUrgent) colors.danger.fg else colors.textPrimary,
                                        modifier = Modifier.graphicsLayer { alpha = bellPulseAlphaState.value },
                                    )
                                }
                            }
                        },
                        colors = TopAppBarDefaults.topAppBarColors(containerColor = colors.surfaceBase),
                    )
                    val urgentPendingItems = remember(notificationsState.items) {
                        notificationsState.items.filter {
                            effectivePriority(it) == "urgent" && it.actionPending && it.readAt == null
                        }
                    }
                    val topUrgent = urgentPendingItems.firstOrNull()
                    if (topUrgent != null) {
                        Surface(
                            color = colors.danger.bg,
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable {
                                    haptics.click()
                                    showNotificationsSheet = true
                                }
                                .border(1.dp, colors.danger.border),
                        ) {
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(horizontal = 14.dp, vertical = 6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                Icon(
                                    imageVector = Icons.Outlined.WarningAmber,
                                    contentDescription = null,
                                    tint = colors.danger.fg,
                                    modifier = Modifier.size(18.dp),
                                )
                                Text(
                                    text = if (urgentPendingItems.size > 1) {
                                        "${urgentPendingItems.size} urgent · ${topUrgent.title}"
                                    } else {
                                        topUrgent.title
                                    },
                                    color = colors.danger.fg,
                                    style = MaterialTheme.typography.labelLarge,
                                    fontWeight = FontWeight.SemiBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.weight(1f),
                                )
                                TextButton(
                                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp),
                                    onClick = { openStaffNotification(topUrgent) },
                                ) {
                                    Text(
                                        text = notificationActionLabel(topUrgent),
                                        color = colors.danger.fg,
                                        fontWeight = FontWeight.Bold,
                                        style = MaterialTheme.typography.labelMedium,
                                    )
                                }
                            }
                        }
                    }
                    HorizontalDivider(color = colors.borderSubtle, thickness = 1.dp)
                }
            }
        },
        bottomBar = {
            if (isTopTab && !useNavigationRail) {
                Column {
                    HorizontalDivider(color = colors.borderSubtle, thickness = 1.dp)
                    NavigationBar(
                        containerColor = colors.surfaceBase,
                        tonalElevation = 0.dp,
                    ) {
                        tabs.forEach { tab ->
                            val selected = destination?.hasRoute(tab.routeClass) == true
                            NavigationBarItem(
                                selected = selected,
                                onClick = {
                                    if (!selected) {
                                        navigateTopTab(tab.destination)
                                    }
                                },
                                icon = {
                                    Icon(
                                        imageVector = if (selected) tab.selectedIcon else tab.unselectedIcon,
                                        contentDescription = tab.label,
                                    )
                                },
                                label = {
                                    Text(
                                        text = tab.label,
                                        fontSize = 10.sp,
                                        letterSpacing = 0.sp,
                                        maxLines = 1,
                                        softWrap = false,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                },
                                colors = NavigationBarItemDefaults.colors(
                                    selectedIconColor = colors.primaryOnSurface,
                                    selectedTextColor = colors.primaryOnSurface,
                                    unselectedIconColor = colors.textSecondary,
                                    unselectedTextColor = colors.textSecondary,
                                    indicatorColor = colors.primarySubtle,
                                ),
                            )
                        }
                    }
                }
            }
        },
    ) { padding ->
        val contentInsets = if (isTopTab) padding else PaddingValues(0.dp)
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(contentInsets)
                .consumeWindowInsets(contentInsets),
        ) {
            SeasonalAmbientOverlay(seasonalTheme = serverConfig.effectiveSeasonalTheme)
            Row(modifier = Modifier.fillMaxSize()) {
            if (isTopTab && useNavigationRail) {
                NavigationRail(
                    containerColor = colors.surfaceBase,
                    windowInsets = WindowInsets(0, 0, 0, 0),
                ) {
                    Spacer(modifier = Modifier.weight(0.15f))
                    tabs.forEach { tab ->
                        val selected = destination?.hasRoute(tab.routeClass) == true
                        NavigationRailItem(
                            selected = selected,
                            onClick = {
                                if (!selected) navigateTopTab(tab.destination)
                            },
                            icon = {
                                Icon(
                                    imageVector = if (selected) tab.selectedIcon else tab.unselectedIcon,
                                    contentDescription = tab.label,
                                )
                            },
                            label = {
                                Text(
                                    text = tab.label,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            },
                            colors = NavigationRailItemDefaults.colors(
                                selectedIconColor = colors.primaryOnSurface,
                                selectedTextColor = colors.primaryOnSurface,
                                unselectedIconColor = colors.textSecondary,
                                unselectedTextColor = colors.textSecondary,
                                indicatorColor = colors.primarySubtle,
                            ),
                        )
                    }
                    Spacer(modifier = Modifier.weight(1f))
                }
                VerticalDivider(color = colors.borderSubtle, thickness = 1.dp)
            }

            NavHost(
                navController = navController,
                startDestination = DashboardRoute,
                enterTransition = { fadeIn(tween(180)) },
                exitTransition = { fadeOut(tween(140)) },
                popEnterTransition = { fadeIn(tween(180)) },
                popExitTransition = { fadeOut(tween(140)) },
                modifier = Modifier.weight(1f).fillMaxHeight(),
            ) {
                composable<DashboardRoute> {
                    val vm = rememberViewModel(key = "dash_${session.user.id}") {
                        DashboardViewModel(
                            session = session,
                            bookingsRepository = container.bookingsRepository,
                            roomsRepository = container.roomsRepository,
                            realtimeSocketClient = container.realtimeSocketClient,
                            operationsRepository = container.operationsRepository,
                            paymentsRepository = container.paymentsRepository,
                            ekycRepository = container.ekycRepository,
                            hotelNameProvider = { container.serverConfigStore.config.value.hotelName },
                            onWidgetSnapshotReady = { snapshot ->
                                if (container.serverConfigStore.config.value.biometricLockEnabled) {
                                    WidgetRefreshWorker.clearWidget(
                                        context = container.application,
                                        localStore = container.localStore,
                                        hotelName = container.serverConfigStore.config.value.hotelName,
                                    )
                                } else {
                                    WidgetRefreshWorker.saveAndPush(
                                        context = container.application,
                                        localStore = container.localStore,
                                        snapshot = snapshot,
                                    )
                                }
                            },
                            hotelTimezoneProvider = { container.serverConfigStore.config.value.hotelTimezone },
                            sessionProvider = { currentSession },
                            offlineOps = container.offlineOpsCoordinator,
                        )
                    }
                    DashboardScreen(
                        session = session,
                        viewModel = vm,
                        serverConfigStore = container.serverConfigStore,
                        onOpenBookingsView = { view ->
                            navController.navigate(BookingsRoute(view)) {
                                popUpTo(navController.graph.findStartDestination().id) {
                                    saveState = false
                                }
                                launchSingleTop = true
                            }
                        },
                        onOpenBookingDetail = { id -> navController.navigate(BookingDetailRoute(id)) },
                        onOpenRooms = { navigateTopTab(RoomsRoute()) },
                        onOpenHousekeeping = { navigateTopTab(HousekeepingRoute) },
                        onOpenMaintenance = { navController.navigate(MaintenanceRoute) },
                        onOpenGuests = { navController.navigate(GuestsRoute) },
                        onOpenPendingPayments = { navController.navigate(PendingPaymentsRoute) },
                        onOpenEkycQueue = { navController.navigate(EkycQueueRoute) },
                    )
                }

                composable<BookingsRoute> { entry ->
                    val route = entry.toRoute<BookingsRoute>()
                    val vm = rememberViewModel(key = "bookings_${session.user.id}_${route.view}") {
                        BookingsViewModel(
                            initialView = route.view,
                            repository = container.bookingsRepository,
                            realtimeSocketClient = container.realtimeSocketClient,
                            offlineOps = container.offlineOpsCoordinator,
                        )
                    }
                    var selectedBookingId by rememberSaveable { mutableStateOf<Long?>(null) }
                    var showCreateBookingSheet by remember { mutableStateOf(false) }
                    val canCreateBooking = session.hasPermission("bookings:create")
                    if (isExpandedWidth) {
                        Row(modifier = Modifier.fillMaxSize()) {
                            BookingsScreen(
                                viewModel = vm,
                                serverConfigStore = container.serverConfigStore,
                                onOpenBookingDetail = { id -> selectedBookingId = id },
                                modifier = Modifier.weight(0.44f),
                                canCreateBooking = canCreateBooking,
                                onOpenCreateBooking = { showCreateBookingSheet = true },
                            )
                            VerticalDivider(color = colors.borderSubtle, thickness = 1.dp)
                            Box(modifier = Modifier.weight(0.56f).fillMaxHeight()) {
                                val detailId = selectedBookingId
                                if (detailId == null) {
                                    EmptyStateView(
                                        title = "Select a booking",
                                        subtitle = "Choose any reservation from the list to inspect folio and guest details.",
                                        icon = Icons.Outlined.TouchApp,
                                    )
                                } else {
                                    val detailVm = rememberViewModel(key = "booking_pane_${session.user.id}_${route.view}") {
                                        BookingDetailViewModel(
                                            bookingId = detailId,
                                            repository = container.bookingsRepository,
                                            paymentsRepository = container.paymentsRepository,
                                            canReadPayments = session.hasPermission("payments:read"),
                                            realtimeSocketClient = container.realtimeSocketClient,
                                            onBookingMutated = { vm.refresh(silent = true) },
                                            sessionProvider = { currentSession },
                                        )
                                    }
                                    LaunchedEffect(detailId) {
                                        detailVm.setBookingId(detailId)
                                    }
                                    key(detailId) {
                                        BookingDetailScreen(
                                            session = session,
                                            viewModel = detailVm,
                                            serverConfigStore = container.serverConfigStore,
                                            onBack = null,
                                            onOpenGuest = { guestId -> navController.navigate(GuestDetailRoute(guestId)) },
                                            onOpenBookingDetail = { targetId -> selectedBookingId = targetId },
                                        )
                                    }
                                }
                            }
                        }
                    } else {
                        BookingsScreen(
                            viewModel = vm,
                            serverConfigStore = container.serverConfigStore,
                            onOpenBookingDetail = { id -> navController.navigate(BookingDetailRoute(id)) },
                            canCreateBooking = canCreateBooking,
                            onOpenCreateBooking = { showCreateBookingSheet = true },
                        )
                    }

                    if (showCreateBookingSheet) {
                        CreateBookingSheet(
                            session = session,
                            currency = serverConfig.currency,
                            bookingsRepository = container.bookingsRepository,
                            guestsRepository = container.guestsRepository,
                            roomsRepository = container.roomsRepository,
                            onDismiss = { showCreateBookingSheet = false },
                            onCreated = { createdId ->
                                showCreateBookingSheet = false
                                vm.refresh(silent = true)
                                if (isExpandedWidth) {
                                    selectedBookingId = createdId
                                } else {
                                    navController.navigate(BookingDetailRoute(createdId))
                                }
                            },
                            hotelTimezone = serverConfig.hotelTimezone,
                        )
                    }
                }

                composable<BookingDetailRoute>(
                    enterTransition = { detailEnter },
                    exitTransition = { detailExit },
                    popEnterTransition = { detailPopEnter },
                    popExitTransition = { detailPopExit },
                ) { entry ->
                    val route = entry.toRoute<BookingDetailRoute>()
                    val vm = rememberViewModel(key = "user_${session.user.id}_booking_${route.bookingId}") {
                        BookingDetailViewModel(
                            bookingId = route.bookingId,
                            repository = container.bookingsRepository,
                            paymentsRepository = container.paymentsRepository,
                            canReadPayments = session.hasPermission("payments:read"),
                            realtimeSocketClient = container.realtimeSocketClient,
                            sessionProvider = { currentSession },
                        )
                    }
                    BookingDetailScreen(
                        session = session,
                        viewModel = vm,
                        serverConfigStore = container.serverConfigStore,
                        onBack = { navController.popBackStack() },
                        onOpenGuest = { guestId -> navController.navigate(GuestDetailRoute(guestId)) },
                        onOpenBookingDetail = { id -> navController.navigate(BookingDetailRoute(id)) },
                    )
                }

                composable<RoomsRoute> { entry ->
                    val route = entry.toRoute<RoomsRoute>()
                    val vm = rememberViewModel(key = "rooms_${session.user.id}") {
                        RoomsViewModel(
                            repository = container.roomsRepository,
                            realtimeSocketClient = container.realtimeSocketClient,
                            offlineOps = container.offlineOpsCoordinator,
                        )
                    }
                    RoomsScreen(
                        session = session,
                        viewModel = vm,
                        serverConfigStore = container.serverConfigStore,
                        onOpenBookingDetail = { id -> navController.navigate(BookingDetailRoute(id)) },
                        onShowMessage = showMessage,
                        focusRoomId = route.focusRoomId,
                    )
                }

                composable<HousekeepingRoute> {
                    val vm = rememberViewModel(key = "hk_${session.user.id}") {
                        HousekeepingViewModel(
                            session = session,
                            repository = container.housekeepingRepository,
                            realtimeSocketClient = container.realtimeSocketClient,
                            offlineOps = container.offlineOpsCoordinator,
                        )
                    }
                    HousekeepingScreen(
                        session = session,
                        viewModel = vm,
                        onShowMessage = showMessage,
                    )
                }

                composable<MoreRoute> {
                    val vm = rememberViewModel(key = "more_${session.user.id}") {
                        MoreViewModel(container.authRepository, container.serverConfigStore)
                    }
                    MoreScreen(
                        session = session,
                        viewModel = vm,
                        serverConfigStore = container.serverConfigStore,
                        onOpenMaintenance = { navController.navigate(MaintenanceRoute) },
                        onOpenGuests = { navController.navigate(GuestsRoute) },
                        onOpenServerConfig = { navController.navigate(ServerConfigRoute) },
                        onShowMessage = showMessage,
                        onOpenPendingPayments = { navController.navigate(PendingPaymentsRoute) },
                        onOpenEkycQueue = { navController.navigate(EkycQueueRoute) },
                        onOpenSupport = { navController.navigate(SupportRoute()) },
                        onOpenNightAudit = { navController.navigate(NightAuditRoute) },
                        onOpenShifts = { navController.navigate(ShiftsRoute) },
                        onOpenLostAndFound = { navController.navigate(LostAndFoundRoute) },
                        onOpenConcierge = { navController.navigate(ConciergeRoute) },
                        onOpenUtilities = { navController.navigate(UtilitiesRoute) },
                        onOpenEvents = { navController.navigate(EventsRoute) },
                        pendingSyncCount = pendingSyncCount,
                        onSyncNow = { container.triggerSyncNow() },
                        staffNotificationManager = container.staffNotificationManager,
                        onBiometricEnabled = {
                            container.markUnlockedInProcess()
                            scope.launch {
                                WidgetRefreshWorker.clearWidget(
                                    context = container.application,
                                    localStore = container.localStore,
                                    hotelName = serverConfig.hotelName,
                                )
                            }
                        },
                    )
                }

                composable<SearchRoute>(
                    enterTransition = { detailEnter },
                    exitTransition = { detailExit },
                    popEnterTransition = { detailPopEnter },
                    popExitTransition = { detailPopExit },
                ) {
                    val vm = rememberViewModel(key = "search_${session.user.id}") {
                        SearchViewModel(container.searchRepository, container.serverConfigStore)
                    }
                    SearchScreen(
                        viewModel = vm,
                        serverConfigStore = container.serverConfigStore,
                        onBack = { navController.popBackStack() },
                        onOpenBookingDetail = { id ->
                            if (session.hasPermission("bookings:read")) {
                                navController.navigate(BookingDetailRoute(id))
                            }
                        },
                        onOpenGuestDetail = { id ->
                            if (session.hasPermission("guests:read")) {
                                navController.navigate(GuestDetailRoute(id))
                            }
                        },
                        onOpenRooms = { roomId ->
                            if (session.hasPermission("rooms:read")) {
                                navigateTopTab(
                                    target = RoomsRoute(focusRoomId = roomId),
                                    resetToRoot = roomId != null,
                                )
                            }
                        },
                        session = session,
                        onShowMessage = showMessage,
                    )
                }

                composable<PendingPaymentsRoute>(
                    enterTransition = { detailEnter },
                    exitTransition = { detailExit },
                    popEnterTransition = { detailPopEnter },
                    popExitTransition = { detailPopExit },
                ) {
                    val vm = rememberViewModel(key = "pending_pay_${session.user.id}") {
                        PendingPaymentsViewModel(
                            repository = container.paymentsRepository,
                            realtimeSocketClient = container.realtimeSocketClient,
                            offlineOps = container.offlineOpsCoordinator,
                        )
                    }
                    PendingPaymentsScreen(
                        session = session,
                        viewModel = vm,
                        serverConfigStore = container.serverConfigStore,
                        onBack = { navController.popBackStack() },
                        onOpenBookingDetail = { id -> navController.navigate(BookingDetailRoute(id)) },
                    )
                }

                composable<EkycQueueRoute>(
                    enterTransition = { detailEnter },
                    exitTransition = { detailExit },
                    popEnterTransition = { detailPopEnter },
                    popExitTransition = { detailPopExit },
                ) {
                    val vm = rememberViewModel(key = "ekyc_${session.user.id}") {
                        EkycViewModel(
                            session = session,
                            repository = container.ekycRepository,
                            realtimeSocketClient = container.realtimeSocketClient,
                            sessionProvider = { currentSession },
                            offlineOps = container.offlineOpsCoordinator,
                        )
                    }
                    EkycQueueScreen(
                        session = session,
                        viewModel = vm,
                        onBack = { navController.popBackStack() },
                    )
                }

                composable<SupportRoute>(
                    enterTransition = { detailEnter },
                    exitTransition = { detailExit },
                    popEnterTransition = { detailPopEnter },
                    popExitTransition = { detailPopExit },
                ) { entry ->
                    val route = entry.toRoute<SupportRoute>()
                    val vm = rememberViewModel(key = "support_${session.user.id}_${route.conversationId ?: 0L}") {
                        SupportViewModel(
                            session = session,
                            repository = container.supportRepository,
                            realtimeSocketClient = container.realtimeSocketClient,
                            initialConversationId = route.conversationId,
                            sessionProvider = { currentSession },
                        )
                    }
                    SupportInboxScreen(
                        session = session,
                        viewModel = vm,
                        onBack = { navController.popBackStack() },
                    )
                }

                composable<NightAuditRoute>(
                    enterTransition = { detailEnter },
                    exitTransition = { detailExit },
                    popEnterTransition = { detailPopEnter },
                    popExitTransition = { detailPopExit },
                ) {
                    val vm = rememberViewModel(key = "night_audit_${session.user.id}") {
                        NightAuditViewModel(
                            session = session,
                            repository = container.operationsRepository,
                            hotelTimezoneProvider = { container.serverConfigStore.config.value.hotelTimezone },
                            sessionProvider = { currentSession },
                            offlineOps = container.offlineOpsCoordinator,
                        )
                    }
                    NightAuditScreen(
                        session = session,
                        viewModel = vm,
                        serverConfigStore = container.serverConfigStore,
                        onBack = { navController.popBackStack() },
                    )
                }

                composable<ShiftsRoute>(
                    enterTransition = { detailEnter },
                    exitTransition = { detailExit },
                    popEnterTransition = { detailPopEnter },
                    popExitTransition = { detailPopExit },
                ) {
                    val vm = rememberViewModel(key = "shifts_${session.user.id}") {
                        ShiftsViewModel(
                            session = session,
                            repository = container.shiftsRepository,
                            realtimeSocketClient = container.realtimeSocketClient,
                            offlineOps = container.offlineOpsCoordinator,
                            sessionProvider = { currentSession },
                        )
                    }
                    ShiftsScreen(
                        session = session,
                        viewModel = vm,
                        onBack = { navController.popBackStack() },
                    )
                }

                composable<LostAndFoundRoute>(
                    enterTransition = { detailEnter },
                    exitTransition = { detailExit },
                    popEnterTransition = { detailPopEnter },
                    popExitTransition = { detailPopExit },
                ) {
                    val vm = rememberViewModel(key = "lost_found_${session.user.id}") {
                        LostAndFoundViewModel(
                            session = session,
                            repository = container.lostAndFoundRepository,
                            realtimeSocketClient = container.realtimeSocketClient,
                            offlineOps = container.offlineOpsCoordinator,
                            sessionProvider = { currentSession },
                        )
                    }
                    LostAndFoundScreen(
                        session = session,
                        viewModel = vm,
                        onBack = { navController.popBackStack() },
                    )
                }

                composable<ConciergeRoute>(
                    enterTransition = { detailEnter },
                    exitTransition = { detailExit },
                    popEnterTransition = { detailPopEnter },
                    popExitTransition = { detailPopExit },
                ) {
                    val vm = rememberViewModel(key = "concierge_${session.user.id}") {
                        ConciergeViewModel(
                            session = session,
                            repository = container.conciergeRepository,
                            realtimeSocketClient = container.realtimeSocketClient,
                            offlineOps = container.offlineOpsCoordinator,
                            sessionProvider = { currentSession },
                        )
                    }
                    ConciergeScreen(
                        session = session,
                        viewModel = vm,
                        onBack = { navController.popBackStack() },
                    )
                }

                composable<UtilitiesRoute>(
                    enterTransition = { detailEnter },
                    exitTransition = { detailExit },
                    popEnterTransition = { detailPopEnter },
                    popExitTransition = { detailPopExit },
                ) {
                    val vm = rememberViewModel(key = "utilities_${session.user.id}") {
                        UtilitiesViewModel(
                            session = session,
                            repository = container.utilitiesRepository,
                            realtimeSocketClient = container.realtimeSocketClient,
                            offlineOps = container.offlineOpsCoordinator,
                            sessionProvider = { currentSession },
                        )
                    }
                    UtilitiesScreen(
                        session = session,
                        viewModel = vm,
                        serverConfigStore = container.serverConfigStore,
                        onBack = { navController.popBackStack() },
                    )
                }

                composable<EventsRoute>(
                    enterTransition = { detailEnter },
                    exitTransition = { detailExit },
                    popEnterTransition = { detailPopEnter },
                    popExitTransition = { detailPopExit },
                ) {
                    val vm = rememberViewModel(key = "events_${session.user.id}") {
                        EventsViewModel(
                            session = session,
                            repository = container.eventsRepository,
                            realtimeSocketClient = container.realtimeSocketClient,
                            offlineOps = container.offlineOpsCoordinator,
                            hotelTimezoneProvider = { container.serverConfigStore.config.value.hotelTimezone },
                            sessionProvider = { currentSession },
                        )
                    }
                    EventsScreen(
                        session = session,
                        viewModel = vm,
                        serverConfigStore = container.serverConfigStore,
                        onBack = { navController.popBackStack() },
                    )
                }

                composable<MaintenanceRoute>(
                    enterTransition = { detailEnter },
                    exitTransition = { detailExit },
                    popEnterTransition = { detailPopEnter },
                    popExitTransition = { detailPopExit },
                ) {
                    val vm = rememberViewModel(key = "maint_${session.user.id}") {
                        MaintenanceViewModel(
                            session = session,
                            repository = container.maintenanceRepository,
                            housekeepingRepository = container.housekeepingRepository,
                            roomsRepository = container.roomsRepository,
                            realtimeSocketClient = container.realtimeSocketClient,
                            offlineOps = container.offlineOpsCoordinator,
                        )
                    }
                    MaintenanceScreen(
                        session = session,
                        viewModel = vm,
                        serverConfigStore = container.serverConfigStore,
                        onBack = { navController.popBackStack() },
                    )
                }

                composable<GuestsRoute>(
                    enterTransition = { detailEnter },
                    exitTransition = { detailExit },
                    popEnterTransition = { detailPopEnter },
                    popExitTransition = { detailPopExit },
                ) {
                    val vm = rememberViewModel(key = "guests_${session.user.id}") {
                        GuestsViewModel(
                            repository = container.guestsRepository,
                            realtimeSocketClient = container.realtimeSocketClient,
                            offlineOps = container.offlineOpsCoordinator,
                        )
                    }
                    var selectedGuestId by rememberSaveable { mutableStateOf<Long?>(null) }
                    if (isExpandedWidth) {
                        Row(modifier = Modifier.fillMaxSize()) {
                            GuestsScreen(
                                viewModel = vm,
                                onBack = { navController.popBackStack() },
                                onOpenGuestDetail = { id -> selectedGuestId = id },
                                modifier = Modifier.weight(0.44f),
                                embeddedInSplitPane = true,
                            )
                            VerticalDivider(color = colors.borderSubtle, thickness = 1.dp)
                            Box(modifier = Modifier.weight(0.56f).fillMaxHeight()) {
                                val guestId = selectedGuestId
                                if (guestId == null) {
                                    EmptyStateView(
                                        title = "Select a guest",
                                        subtitle = "Choose a guest from the directory to view their 360 profile.",
                                        icon = Icons.Outlined.TouchApp,
                                    )
                                } else {
                                    val detailVm = rememberViewModel(key = "guest_pane_${session.user.id}") {
                                        GuestDetailViewModel(guestId, container.guestsRepository)
                                    }
                                    LaunchedEffect(guestId) {
                                        detailVm.setGuestId(guestId)
                                    }
                                    key(guestId) {
                                        GuestDetailScreen(
                                            viewModel = detailVm,
                                            serverConfigStore = container.serverConfigStore,
                                            onBack = null,
                                            onOpenBookingDetail = { id -> navController.navigate(BookingDetailRoute(id)) },
                                            canReadBookings = session.hasPermission("bookings:read"),
                                            canUpdateGuest = session.hasPermission("guests:update"),
                                        )
                                    }
                                }
                            }
                        }
                    } else {
                        GuestsScreen(
                            viewModel = vm,
                            onBack = { navController.popBackStack() },
                            onOpenGuestDetail = { id -> navController.navigate(GuestDetailRoute(id)) },
                        )
                    }
                }

                composable<GuestDetailRoute>(
                    enterTransition = { detailEnter },
                    exitTransition = { detailExit },
                    popEnterTransition = { detailPopEnter },
                    popExitTransition = { detailPopExit },
                ) { entry ->
                    val route = entry.toRoute<GuestDetailRoute>()
                    val vm = rememberViewModel(key = "user_${session.user.id}_guest_${route.guestId}") {
                        GuestDetailViewModel(route.guestId, container.guestsRepository)
                    }
                    GuestDetailScreen(
                        viewModel = vm,
                        serverConfigStore = container.serverConfigStore,
                        onBack = { navController.popBackStack() },
                        onOpenBookingDetail = { id -> navController.navigate(BookingDetailRoute(id)) },
                        canReadBookings = session.hasPermission("bookings:read"),
                        canUpdateGuest = session.hasPermission("guests:update"),
                    )
                }

                composable<ServerConfigRoute>(
                    enterTransition = { detailEnter },
                    exitTransition = { detailExit },
                    popEnterTransition = { detailPopEnter },
                    popExitTransition = { detailPopExit },
                ) {
                    ServerConfigScreen(
                        serverConfigStore = container.serverConfigStore,
                        serverRepository = container.serverRepository,
                        isAuthenticated = true,
                        pendingSyncCount = pendingSyncCount,
                        onBack = { navController.popBackStack() },
                        onSaved = { navController.popBackStack() },
                    )
                }
            }
        }
        }
    }

    if (showNotificationsSheet) {
        NotificationsModalSheet(
            viewModel = notificationsViewModel,
            onDismiss = { showNotificationsSheet = false },
            onOpenItem = ::openStaffNotification,
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun RealtimeStatusChip(
    isOnline: Boolean,
    state: RealtimeConnectionState,
    showLabel: Boolean = true,
    onClick: () -> Unit,
) {
    val colors = HotelTheme.colors
    val reducedMotion = rememberReducedMotion()
    val tone = when {
        !isOnline -> colors.danger
        state == RealtimeConnectionState.CONNECTED -> colors.success
        state == RealtimeConnectionState.CONNECTING -> colors.warning
        else -> colors.neutral
    }
    val label = when {
        !isOnline -> "No Net"
        state == RealtimeConnectionState.CONNECTED -> "Live"
        state == RealtimeConnectionState.CONNECTING -> "Syncing"
        else -> "Offline"
    }
    val tooltipText = when {
        !isOnline -> "Device offline — live updates pause until network returns"
        state == RealtimeConnectionState.CONNECTED -> "Live WebSocket updates active"
        state == RealtimeConnectionState.CONNECTING -> "Connecting to live updates"
        else -> "Live updates disconnected — tap to reconnect"
    }

    val pulseAlphaState: State<Float> = if (isOnline && state == RealtimeConnectionState.CONNECTING && !reducedMotion) {
        val infinite = rememberInfiniteTransition(label = "ws_pulse")
        infinite.animateFloat(
            initialValue = 1f,
            targetValue = 0.35f,
            animationSpec = infiniteRepeatable(
                animation = tween(650),
                repeatMode = RepeatMode.Reverse,
            ),
            label = "ws_dot_alpha",
        )
    } else {
        remember { mutableFloatStateOf(1f) }
    }

    TooltipBox(
        positionProvider = TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Below),
        tooltip = {
            PlainTooltip(
                containerColor = colors.surfaceOverlay,
                contentColor = colors.textPrimary,
            ) {
                Text(tooltipText, style = MaterialTheme.typography.bodySmall)
            }
        },
        state = rememberTooltipState(),
    ) {
        AssistChip(
            onClick = onClick,
            shape = RoundedCornerShape(999.dp),
            modifier = Modifier.semantics(mergeDescendants = true) {
                contentDescription = tooltipText
            },
            leadingIcon = if (showLabel) {
                {
                    Box(
                        modifier = Modifier
                            .size(7.dp)
                            .graphicsLayer { alpha = pulseAlphaState.value }
                            .clip(CircleShape)
                            .background(tone.fg),
                    )
                }
            } else {
                null
            },
            label = {
                if (showLabel) {
                    Text(
                        text = label,
                        style = MaterialTheme.typography.labelSmall,
                        maxLines = 1,
                        softWrap = false,
                    )
                } else {
                    Box(
                        modifier = Modifier
                            .size(8.dp)
                            .graphicsLayer { alpha = pulseAlphaState.value }
                            .clip(CircleShape)
                            .background(tone.fg),
                    )
                }
            },
            colors = AssistChipDefaults.assistChipColors(
                containerColor = tone.bg,
                labelColor = tone.fg,
            ),
            border = BorderStroke(1.dp, tone.border),
        )
    }
}
