package com.hotelapp.staff.core.design

import androidx.compose.ui.graphics.Color
import com.hotelapp.staff.core.config.ServerConfig
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class SeasonalThemeTest {

    private fun linearize(channel: Float): Double {
        val c = channel.toDouble()
        return if (c <= 0.03928) c / 12.92 else ((c + 0.055) / 1.055).pow(2.4)
    }

    private fun relativeLuminance(color: Color): Double =
        0.2126 * linearize(color.red) +
            0.7152 * linearize(color.green) +
            0.0722 * linearize(color.blue)

    private fun contrastRatio(a: Color, b: Color): Double {
        val l1 = relativeLuminance(a)
        val l2 = relativeLuminance(b)
        val lighter = max(l1, l2)
        val darker = min(l1, l2)
        return (lighter + 0.05) / (darker + 0.05)
    }

    @Test
    fun `fromWireKey parses all 7 seasons case-insensitively and defaults to NORMAL`() {
        assertEquals(SeasonalTheme.NORMAL, SeasonalTheme.fromWireKey("normal"))
        assertEquals(SeasonalTheme.CHRISTMAS, SeasonalTheme.fromWireKey("  \"CHRISTMAS\" "))
        assertEquals(SeasonalTheme.HARI_RAYA, SeasonalTheme.fromWireKey("hari_raya"))
        assertEquals(SeasonalTheme.CHINESE_NEW_YEAR, SeasonalTheme.fromWireKey("chinese_new_year"))
        assertEquals(SeasonalTheme.DEEPAVALI, SeasonalTheme.fromWireKey("deepavali"))
        assertEquals(SeasonalTheme.NEW_YEAR, SeasonalTheme.fromWireKey("new_year"))
        assertEquals(SeasonalTheme.MERDEKA, SeasonalTheme.fromWireKey("MERDEKA"))
        assertEquals(SeasonalTheme.NORMAL, SeasonalTheme.fromWireKey("invalid"))
        assertEquals(SeasonalTheme.NORMAL, SeasonalTheme.fromWireKey(null))
    }

    @Test
    fun `parseAndroidSurfaceEnabled honors android_staff flag and safely defaults true`() {
        assertTrue(parseAndroidSurfaceEnabled(null))
        assertTrue(parseAndroidSurfaceEnabled(""))
        assertTrue(parseAndroidSurfaceEnabled("not json"))
        assertTrue(parseAndroidSurfaceEnabled("""{"staff_pms":false}"""))
        assertTrue(parseAndroidSurfaceEnabled("""{"android_staff":true}"""))
        assertFalse(parseAndroidSurfaceEnabled("""{"android_staff":false}"""))
    }

    @Test
    fun `effectiveSeasonalTheme respects both admin android_staff gate and local toggle`() {
        val disabledByAdmin = ServerConfig(
            seasonalTheme = SeasonalTheme.MERDEKA,
            seasonalAndroidEnabled = false,
            localSeasonalThemeEnabled = true,
        )
        assertEquals(SeasonalTheme.NORMAL, disabledByAdmin.effectiveSeasonalTheme)

        val disabledLocally = ServerConfig(
            seasonalTheme = SeasonalTheme.NEW_YEAR,
            seasonalAndroidEnabled = true,
            localSeasonalThemeEnabled = false,
        )
        assertEquals(SeasonalTheme.NORMAL, disabledLocally.effectiveSeasonalTheme)

        val enabled = ServerConfig(
            seasonalTheme = SeasonalTheme.CHINESE_NEW_YEAR,
            seasonalAndroidEnabled = true,
            localSeasonalThemeEnabled = true,
        )
        assertEquals(SeasonalTheme.CHINESE_NEW_YEAR, enabled.effectiveSeasonalTheme)
    }

    @Test
    fun `all 7 seasons preserve WCAG AA contrast in both dark and light modes`() {
        assertSame(DarkHotelColors, resolveSeasonalHotelColors(DarkHotelColors, SeasonalTheme.NORMAL))
        assertSame(LightHotelColors, resolveSeasonalHotelColors(LightHotelColors, SeasonalTheme.NORMAL))

        for (season in SeasonalTheme.entries) {
            for (base in listOf(DarkHotelColors, LightHotelColors)) {
                val resolved = resolveSeasonalHotelColors(base, season)
                val primaryTextContrast = contrastRatio(resolved.textPrimary, resolved.surfaceBase)
                val buttonContrast = contrastRatio(resolved.primaryContrastText, resolved.primaryMain)
                val secondaryTextContrast = contrastRatio(resolved.textSecondary, resolved.surfaceBase)
                val onSurfaceAccentContrast = contrastRatio(resolved.primaryOnSurface, resolved.surfaceBase)

                assertTrue(
                    "${season.wireKey} dark=${base.isDark} textPrimary contrast $primaryTextContrast < 4.5",
                    primaryTextContrast >= 4.5,
                )
                assertTrue(
                    "${season.wireKey} dark=${base.isDark} button contrast $buttonContrast < 4.5",
                    buttonContrast >= 4.5,
                )
                assertTrue(
                    "${season.wireKey} dark=${base.isDark} textSecondary contrast $secondaryTextContrast < 4.5",
                    secondaryTextContrast >= 4.5,
                )
                assertTrue(
                    "${season.wireKey} dark=${base.isDark} primaryOnSurface contrast $onSurfaceAccentContrast < 4.5",
                    onSurfaceAccentContrast >= 4.5,
                )
            }
        }
    }
}
