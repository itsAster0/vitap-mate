package vitapmate

import androidx.compose.ui.graphics.Color
import androidx.glance.color.DayNightColorProvider
import androidx.glance.color.colorProviders
import androidx.glance.unit.ColorProvider
import androidx.glance.unit.FixedColorProvider
import vitapmate.core.ThemeMode
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertNotEquals
import kotlin.test.assertSame

class WidgetThemeTest {
    private val dayPrimary = Color(0xFF006399)
    private val nightPrimary = Color(0xFF94CCFF)
    private val dayWidgetBg = Color(0xFFE0F3FF)
    private val nightWidgetBg = Color(0xFF20333D)
    private val daySurface = Color(0xFFFFFBFE)
    private val nightSurface = Color(0xFF1C1B1F)
    private val daySurfaceVariant = Color(0xFFE7E0EC)
    private val nightSurfaceVariant = Color(0xFF49454F)
    private val dayOnSurface = Color(0xFF1C1B1F)
    private val nightOnSurface = Color(0xFFE6E1E5)
    private val dayError = Color(0xFFB3261E)
    private val nightError = Color(0xFFF2B8B5)

    private val base = colorProviders(
        primary = androidx.glance.color.ColorProvider(dayPrimary, nightPrimary),
        onPrimary = androidx.glance.color.ColorProvider(Color.White, Color(0xFF003352)),
        primaryContainer = androidx.glance.color.ColorProvider(Color(0xFFCDE5FF), Color(0xFF004B74)),
        onPrimaryContainer = androidx.glance.color.ColorProvider(Color(0xFF004B74), Color(0xFFCDE5FF)),
        secondary = androidx.glance.color.ColorProvider(Color(0xFF51606F), Color(0xFFB9C8DA)),
        onSecondary = androidx.glance.color.ColorProvider(Color.White, Color(0xFF233240)),
        secondaryContainer = androidx.glance.color.ColorProvider(Color(0xFFD4E4F6), Color(0xFF394857)),
        onSecondaryContainer = androidx.glance.color.ColorProvider(Color(0xFF394857), Color(0xFFD4E4F6)),
        tertiary = androidx.glance.color.ColorProvider(Color(0xFF67587A), Color(0xFFD2BFE7)),
        onTertiary = androidx.glance.color.ColorProvider(Color.White, Color(0xFF382A4A)),
        tertiaryContainer = androidx.glance.color.ColorProvider(Color(0xFFEEDCFF), Color(0xFF4F4061)),
        onTertiaryContainer = androidx.glance.color.ColorProvider(Color(0xFF4F4061), Color(0xFFEEDCFF)),
        error = androidx.glance.color.ColorProvider(dayError, nightError),
        errorContainer = androidx.glance.color.ColorProvider(Color(0xFFF9DEDC), Color(0xFF8C1D18)),
        onError = androidx.glance.color.ColorProvider(Color.White, Color(0xFF601410)),
        onErrorContainer = androidx.glance.color.ColorProvider(Color(0xFF410E0B), Color(0xFFF2B8B5)),
        background = androidx.glance.color.ColorProvider(daySurface, nightSurface),
        onBackground = androidx.glance.color.ColorProvider(dayOnSurface, nightOnSurface),
        surface = androidx.glance.color.ColorProvider(daySurface, nightSurface),
        onSurface = androidx.glance.color.ColorProvider(dayOnSurface, nightOnSurface),
        surfaceVariant = androidx.glance.color.ColorProvider(daySurfaceVariant, nightSurfaceVariant),
        onSurfaceVariant = androidx.glance.color.ColorProvider(Color(0xFF49454F), Color(0xFFCAC4D0)),
        outline = androidx.glance.color.ColorProvider(Color(0xFF79747E), Color(0xFF938F99)),
        inverseOnSurface = androidx.glance.color.ColorProvider(Color(0xFFF4EFF4), Color(0xFF313033)),
        inverseSurface = androidx.glance.color.ColorProvider(Color(0xFF313033), Color(0xFFE6E1E5)),
        inversePrimary = androidx.glance.color.ColorProvider(nightPrimary, dayPrimary),
        widgetBackground = androidx.glance.color.ColorProvider(dayWidgetBg, nightWidgetBg),
    )

    private fun dayOf(provider: ColorProvider): Color = (provider as DayNightColorProvider).day
    private fun nightOf(provider: ColorProvider): Color = (provider as DayNightColorProvider).night

    @Test
    fun systemWithoutPureBlackReturnsBaseUntouched() {
        val resolved = resolveWidgetColors(base, ThemeMode.SYSTEM, pureBlack = false, ::dayOf, ::nightOf)
        assertSame(base, resolved)
    }

    @Test
    fun systemWithPureBlackKeepsLightDayAndUsesPureBlackNight() {
        val resolved = resolveWidgetColors(base, ThemeMode.SYSTEM, pureBlack = true, ::dayOf, ::nightOf)

        assertSame(base.primary, resolved.primary)
        assertSame(base.error, resolved.error)
        assertSame(base.onSurfaceVariant, resolved.onSurfaceVariant)

        val widgetBg = assertIs<DayNightColorProvider>(resolved.widgetBackground)
        assertEquals(dayWidgetBg, widgetBg.day)
        assertEquals(Color.Black, widgetBg.night)

        val bg = assertIs<DayNightColorProvider>(resolved.background)
        assertEquals(daySurface, bg.day)
        assertEquals(Color.Black, bg.night)

        val surface = assertIs<DayNightColorProvider>(resolved.surface)
        assertEquals(daySurface, surface.day)
        assertEquals(Color.Black, surface.night)

        val rowSurface = assertIs<DayNightColorProvider>(resolved.surfaceVariant)
        assertEquals(daySurfaceVariant, rowSurface.day)
        assertEquals(PureBlackSurfaceVariant, rowSurface.night)
        assertNotEquals(Color.Black, rowSurface.night)

        val onSurface = assertIs<DayNightColorProvider>(resolved.onSurface)
        assertEquals(dayOnSurface, onSurface.day)
        assertEquals(Color.White, onSurface.night)
    }

    @Test
    fun lightModeStaysLightEvenWhenPureBlackIsEnabled() {
        for (pureBlack in listOf(false, true)) {
            val resolved = resolveWidgetColors(base, ThemeMode.LIGHT, pureBlack = pureBlack, ::dayOf, ::nightOf)
            assertEquals(dayPrimary, assertIs<FixedColorProvider>(resolved.primary).color)
            assertEquals(dayWidgetBg, assertIs<FixedColorProvider>(resolved.widgetBackground).color)
            assertEquals(daySurface, assertIs<FixedColorProvider>(resolved.surface).color)
            assertEquals(daySurfaceVariant, assertIs<FixedColorProvider>(resolved.surfaceVariant).color)
            assertEquals(dayOnSurface, assertIs<FixedColorProvider>(resolved.onSurface).color)
        }
    }

    @Test
    fun darkModeWithoutPureBlackUsesNightColors() {
        val resolved = resolveWidgetColors(base, ThemeMode.DARK, pureBlack = false, ::dayOf, ::nightOf)
        assertEquals(nightPrimary, assertIs<FixedColorProvider>(resolved.primary).color)
        assertEquals(nightError, assertIs<FixedColorProvider>(resolved.error).color)
        assertEquals(nightWidgetBg, assertIs<FixedColorProvider>(resolved.widgetBackground).color)
        assertEquals(nightSurface, assertIs<FixedColorProvider>(resolved.surface).color)
        assertEquals(nightSurfaceVariant, assertIs<FixedColorProvider>(resolved.surfaceVariant).color)
        assertEquals(nightOnSurface, assertIs<FixedColorProvider>(resolved.onSurface).color)
    }

    @Test
    fun darkModeWithPureBlackUsesPureBlackSurfacesAndNightAccents() {
        val resolved = resolveWidgetColors(base, ThemeMode.DARK, pureBlack = true, ::dayOf, ::nightOf)
        assertEquals(nightPrimary, assertIs<FixedColorProvider>(resolved.primary).color)
        assertEquals(nightError, assertIs<FixedColorProvider>(resolved.error).color)
        assertEquals(Color.Black, assertIs<FixedColorProvider>(resolved.widgetBackground).color)
        assertEquals(Color.Black, assertIs<FixedColorProvider>(resolved.background).color)
        assertEquals(Color.Black, assertIs<FixedColorProvider>(resolved.surface).color)
        assertEquals(PureBlackSurfaceVariant, assertIs<FixedColorProvider>(resolved.surfaceVariant).color)
        assertEquals(Color.White, assertIs<FixedColorProvider>(resolved.onBackground).color)
        assertEquals(Color.White, assertIs<FixedColorProvider>(resolved.onSurface).color)
    }
}
