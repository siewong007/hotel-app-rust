package com.hotelapp.staff.widget

import android.content.Context
import android.content.Intent
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.net.toUri
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.action.actionStartActivity
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.provideContent
import androidx.glance.background
import androidx.glance.color.ColorProvider
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider as GlanceColorProvider
import com.hotelapp.staff.HotelStaffApp
import com.hotelapp.staff.MainActivity
import com.hotelapp.staff.core.design.DarkHotelColors
import com.hotelapp.staff.core.design.LightHotelColors
import com.hotelapp.staff.core.design.SeasonalTheme
import com.hotelapp.staff.core.design.resolveSeasonalHotelColors
import com.hotelapp.staff.core.network.HotelJson
import java.text.DateFormat
import java.util.Date

class HotelOpsWidget : GlanceAppWidget() {

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val (snapshot, seasonalTheme) = loadSnapshotAndTheme(context)
        provideContent {
            GlanceTheme {
                OpsWidgetContent(
                    context = context,
                    snapshot = snapshot,
                    seasonalTheme = seasonalTheme,
                )
            }
        }
    }

    private suspend fun loadSnapshotAndTheme(context: Context): Pair<OpsWidgetSnapshot, SeasonalTheme> {
        val app = context.applicationContext as? HotelStaffApp ?: return OpsWidgetSnapshot() to SeasonalTheme.NORMAL
        app.container.serverConfigStore.loadInitial()
        val config = app.container.serverConfigStore.config.value
        val activeSeason = config.effectiveSeasonalTheme
        if (config.biometricLockEnabled) {
            return redactWidgetSnapshotForLock(
                snapshot = OpsWidgetSnapshot(hotelName = config.hotelName, isAuthenticated = false),
                biometricLockEnabled = true,
                fallbackHotelName = config.hotelName,
            ) to activeSeason
        }
        val raw = app.container.localStore.getCache(OpsWidgetSnapshot.CACHE_KEY)?.payloadJson
            ?: return OpsWidgetSnapshot() to activeSeason
        val snap = runCatching {
            HotelJson.decodeFromString(OpsWidgetSnapshot.serializer(), raw)
        }.getOrDefault(OpsWidgetSnapshot())
        return snap to activeSeason
    }
}

internal data class WidgetThemePalette(
    val surface: GlanceColorProvider,
    val onSurface: GlanceColorProvider,
    val onSurfaceVariant: GlanceColorProvider,
    val surfaceVariant: GlanceColorProvider,
    val primary: GlanceColorProvider,
    val primaryContainer: GlanceColorProvider,
    val onPrimaryContainer: GlanceColorProvider,
)

@Composable
private fun rememberWidgetPalette(seasonalTheme: SeasonalTheme): WidgetThemePalette {
    if (seasonalTheme == SeasonalTheme.NORMAL) {
        val scheme = GlanceTheme.colors
        return WidgetThemePalette(
            surface = scheme.surface,
            onSurface = scheme.onSurface,
            onSurfaceVariant = scheme.onSurfaceVariant,
            surfaceVariant = scheme.surfaceVariant,
            primary = scheme.primary,
            primaryContainer = scheme.primaryContainer,
            onPrimaryContainer = scheme.onPrimaryContainer,
        )
    }
    val light = resolveSeasonalHotelColors(LightHotelColors, seasonalTheme)
    val dark = resolveSeasonalHotelColors(DarkHotelColors, seasonalTheme)
    return WidgetThemePalette(
        surface = ColorProvider(day = light.surfaceBase, night = dark.surfaceBase),
        onSurface = ColorProvider(day = light.textPrimary, night = dark.textPrimary),
        onSurfaceVariant = ColorProvider(day = light.textSecondary, night = dark.textSecondary),
        surfaceVariant = ColorProvider(day = light.surfaceRaised, night = dark.surfaceRaised),
        primary = ColorProvider(day = light.primaryMain, night = dark.primaryMain),
        primaryContainer = ColorProvider(day = light.primarySubtle, night = dark.primarySubtle),
        onPrimaryContainer = ColorProvider(day = light.primaryOnSurface, night = dark.primaryOnSurface),
    )
}

internal fun redactWidgetSnapshotForLock(
    snapshot: OpsWidgetSnapshot,
    biometricLockEnabled: Boolean,
    fallbackHotelName: String = snapshot.hotelName,
): OpsWidgetSnapshot = if (biometricLockEnabled) {
    OpsWidgetSnapshot(
        hotelName = fallbackHotelName,
        occupancyPercent = "—",
        isAuthenticated = false,
    )
} else {
    snapshot
}

@Composable
private fun OpsWidgetContent(
    context: Context,
    snapshot: OpsWidgetSnapshot,
    seasonalTheme: SeasonalTheme = SeasonalTheme.NORMAL,
) {
    val openDashboardIntent = deepLinkIntent(context, "hotelstaff://dashboard")
    val palette = rememberWidgetPalette(seasonalTheme)

    Column(
        modifier = GlanceModifier
            .fillMaxSize()
            .background(palette.surface)
            .cornerRadius(16.dp)
            .clickable(actionStartActivity(openDashboardIntent))
            .padding(14.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Row(
            modifier = GlanceModifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = GlanceModifier.defaultWeight()) {
                val titleSuffix = if (seasonalTheme != SeasonalTheme.NORMAL) " · ${seasonalTheme.label}" else ""
                Text(
                    text = "${snapshot.hotelName}$titleSuffix",
                    style = TextStyle(
                        color = palette.onSurface,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Bold,
                    ),
                    maxLines = 1,
                )
                if (snapshot.isAuthenticated && snapshot.updatedAtMs > 0L) {
                    val timeStr = DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(snapshot.updatedAtMs))
                    Text(
                        text = "Updated $timeStr",
                        style = TextStyle(
                            color = palette.onSurfaceVariant,
                            fontSize = 10.sp,
                        ),
                    )
                }
            }
            if (snapshot.isAuthenticated) {
                Box(
                    modifier = GlanceModifier
                        .background(palette.primaryContainer)
                        .cornerRadius(10.dp)
                        .padding(horizontal = 8.dp, vertical = 4.dp),
                ) {
                    Text(
                        text = "${snapshot.occupancyPercent} (${snapshot.occupiedRooms}/${snapshot.totalRooms})",
                        style = TextStyle(
                            color = palette.onPrimaryContainer,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.Bold,
                        ),
                    )
                }
            }
        }

        Spacer(modifier = GlanceModifier.height(10.dp))

        if (!snapshot.isAuthenticated) {
            Box(
                modifier = GlanceModifier
                    .fillMaxSize()
                    .background(palette.surfaceVariant)
                    .cornerRadius(12.dp)
                    .padding(12.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = "Sign in to view live occupancy, arrivals, and room status",
                    style = TextStyle(
                        color = palette.onSurfaceVariant,
                        fontSize = 12.sp,
                    ),
                )
            }
        } else {
            Row(
                modifier = GlanceModifier.fillMaxWidth().defaultWeight(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                WidgetStatTile(
                    label = "Arriving",
                    value = snapshot.arrivingToday.toString(),
                    intent = deepLinkIntent(context, "hotelstaff://bookings?view=arriving"),
                    palette = palette,
                    modifier = GlanceModifier.defaultWeight(),
                )
                Spacer(modifier = GlanceModifier.width(8.dp))
                WidgetStatTile(
                    label = "Dirty Rooms",
                    value = snapshot.dirtyRooms.toString(),
                    intent = deepLinkIntent(context, "hotelstaff://rooms"),
                    palette = palette,
                    modifier = GlanceModifier.defaultWeight(),
                )
                Spacer(modifier = GlanceModifier.width(8.dp))
                WidgetStatTile(
                    label = "Open Maint.",
                    value = snapshot.openMaintenance.toString(),
                    intent = deepLinkIntent(context, "hotelstaff://maintenance"),
                    palette = palette,
                    modifier = GlanceModifier.defaultWeight(),
                )
            }
        }
    }
}

@Composable
private fun WidgetStatTile(
    label: String,
    value: String,
    intent: Intent,
    palette: WidgetThemePalette,
    modifier: GlanceModifier = GlanceModifier,
) {
    Column(
        modifier = modifier
            .background(palette.surfaceVariant)
            .cornerRadius(12.dp)
            .clickable(actionStartActivity(intent))
            .padding(horizontal = 8.dp, vertical = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = value,
            style = TextStyle(
                color = palette.primary,
                fontSize = 18.sp,
                fontWeight = FontWeight.Bold,
            ),
        )
        Text(
            text = label,
            style = TextStyle(
                color = palette.onSurfaceVariant,
                fontSize = 10.sp,
            ),
            maxLines = 1,
        )
    }
}

private fun deepLinkIntent(context: Context, uriString: String): Intent =
    Intent(Intent.ACTION_VIEW, uriString.toUri(), context, MainActivity::class.java).apply {
        flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
    }
