package com.hotelapp.staff.core.design

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.PowerManager
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin

internal fun shouldAnimateSeasonalOverlay(
    seasonalTheme: SeasonalTheme,
    isPowerSaveMode: Boolean,
    isReducedMotion: Boolean,
): Boolean = seasonalTheme != SeasonalTheme.NORMAL && !isPowerSaveMode && !isReducedMotion

private data class AmbientParticle(
    val xFraction: Float,
    val yOffset: Float,
    val radiusDp: Float,
    val speedFactor: Float,
    val swayAmplitudeDp: Float,
    val phaseOffset: Float,
    val useSecondary: Boolean,
)

private val SEASONAL_PARTICLES = listOf(
    AmbientParticle(0.12f, 0.08f, 3.0f, 1.0f, 10f, 0.0f, false),
    AmbientParticle(0.28f, 0.24f, 2.2f, 0.85f, 8f, 1.1f, true),
    AmbientParticle(0.45f, 0.14f, 3.5f, 1.15f, 12f, 2.2f, false),
    AmbientParticle(0.64f, 0.38f, 2.5f, 0.9f, 9f, 3.0f, true),
    AmbientParticle(0.81f, 0.18f, 3.2f, 1.05f, 11f, 4.1f, false),
    AmbientParticle(0.92f, 0.52f, 2.0f, 0.8f, 7f, 5.2f, true),
    AmbientParticle(0.19f, 0.65f, 2.6f, 0.95f, 9f, 1.8f, false),
    AmbientParticle(0.54f, 0.72f, 3.0f, 1.1f, 10f, 3.7f, true),
    AmbientParticle(0.75f, 0.84f, 2.4f, 0.88f, 8f, 4.9f, false),
)

@Composable
fun rememberPowerSaveMode(): Boolean {
    if (LocalInspectionMode.current) return false
    val context = LocalContext.current
    val powerManager = remember(context) { context.getSystemService(PowerManager::class.java) }
    var isPowerSave by remember(powerManager) {
        mutableStateOf(powerManager?.isPowerSaveMode == true)
    }
    DisposableEffect(context, powerManager) {
        isPowerSave = powerManager?.isPowerSaveMode == true
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(ctx: Context?, intent: Intent?) {
                isPowerSave = powerManager?.isPowerSaveMode == true
            }
        }
        val filter = IntentFilter(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED)
        ContextCompat.registerReceiver(
            context.applicationContext,
            receiver,
            filter,
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        onDispose {
            runCatching { context.applicationContext.unregisterReceiver(receiver) }
        }
    }
    return isPowerSave
}

/**
 * Lightweight, non-interactive seasonal ambient canvas overlay.
 * Automatically pauses particle animation when Android Battery Saver is active
 * or when system animator duration scale is 0 (reduced motion).
 */
@Composable
fun SeasonalAmbientOverlay(
    seasonalTheme: SeasonalTheme,
    modifier: Modifier = Modifier,
) {
    if (seasonalTheme == SeasonalTheme.NORMAL) return

    val colors = HotelTheme.colors
    val isPowerSave = rememberPowerSaveMode()
    val isReducedMotion = rememberReducedMotion()
    val animate = shouldAnimateSeasonalOverlay(
        seasonalTheme = seasonalTheme,
        isPowerSaveMode = isPowerSave,
        isReducedMotion = isReducedMotion,
    )

    val phase = if (animate) {
        val infinite = rememberInfiniteTransition(label = "seasonal_ambient_phase")
        val state = infinite.animateFloat(
            initialValue = 0f,
            targetValue = 1f,
            animationSpec = infiniteRepeatable(
                animation = tween(durationMillis = 16_000, easing = LinearEasing),
                repeatMode = RepeatMode.Restart,
            ),
            label = "seasonal_ambient_progress",
        )
        state.value
    } else {
        0f
    }

    val primaryAccent = colors.primaryMain
    val secondaryAccent = colors.secondaryMain
    val isFloatingUp = seasonalTheme == SeasonalTheme.CHINESE_NEW_YEAR ||
        seasonalTheme == SeasonalTheme.DEEPAVALI

    Canvas(modifier = modifier.fillMaxSize()) {
        // Subtle corner aura (zero frame cost when static under battery saver / reduced motion).
        drawCircle(
            brush = Brush.radialGradient(
                colors = listOf(primaryAccent.copy(alpha = 0.08f), Color.Transparent),
                center = Offset(size.width * 0.9f, size.height * 0.08f),
                radius = size.minDimension * 0.55f,
            ),
            radius = size.minDimension * 0.55f,
            center = Offset(size.width * 0.9f, size.height * 0.08f),
        )
        drawCircle(
            brush = Brush.radialGradient(
                colors = listOf(secondaryAccent.copy(alpha = 0.06f), Color.Transparent),
                center = Offset(size.width * 0.1f, size.height * 0.92f),
                radius = size.minDimension * 0.45f,
            ),
            radius = size.minDimension * 0.45f,
            center = Offset(size.width * 0.1f, size.height * 0.92f),
        )

        if (!animate) return@Canvas

        SEASONAL_PARTICLES.forEach { particle ->
            val rawTravel = (particle.yOffset + phase * particle.speedFactor) % 1f
            val yFraction = if (isFloatingUp) 1f - rawTravel else rawTravel
            val swayPx = sin((phase * 2f * PI + particle.phaseOffset).toDouble()).toFloat() *
                particle.swayAmplitudeDp.dp.toPx()
            val x = (size.width * particle.xFraction + swayPx).coerceIn(0f, size.width)
            val y = size.height * yFraction
            val radius = particle.radiusDp.dp.toPx()
            val tint = (if (particle.useSecondary) secondaryAccent else primaryAccent)
                .copy(alpha = 0.16f)

            when (seasonalTheme) {
                SeasonalTheme.CHRISTMAS -> {
                    drawCircle(color = tint, radius = radius, center = Offset(x, y))
                }
                SeasonalTheme.NEW_YEAR, SeasonalTheme.MERDEKA -> {
                    val arm = radius * 1.6f
                    drawLine(tint, Offset(x - arm, y), Offset(x + arm, y), strokeWidth = 1.2.dp.toPx())
                    drawLine(tint, Offset(x, y - arm), Offset(x, y + arm), strokeWidth = 1.2.dp.toPx())
                }
                SeasonalTheme.HARI_RAYA, SeasonalTheme.DEEPAVALI, SeasonalTheme.CHINESE_NEW_YEAR -> {
                    val glowRadius = radius * (1.8f + 0.3f * cos((phase * 2f * PI + particle.phaseOffset).toDouble()).toFloat())
                    drawCircle(color = tint.copy(alpha = 0.08f), radius = glowRadius, center = Offset(x, y))
                    drawCircle(color = tint, radius = radius * 0.85f, center = Offset(x, y))
                }
                SeasonalTheme.NORMAL -> Unit
            }
        }
    }
}
