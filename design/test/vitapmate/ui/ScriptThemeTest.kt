package vitapmate.ui

import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotEquals
import kotlin.test.assertNotNull
import vitapmate.core.DrawRecipe
import vitapmate.core.ThemeFont
import vitapmate.core.ThemeMotion
import vitapmate.core.ThemeRecipe
import vitapmate.core.ThemeSeed
import vitapmate.core.ThemeSurface
import vitapmate.core.ThemeSurfaceRole
import vitapmate.ui.system.DesignConfig
import vitapmate.ui.system.FONT_MONO
import vitapmate.ui.system.FONT_SERIF
import vitapmate.ui.system.MOTION_SNAPPY

class ScriptThemeTest {
    private fun sampleRecipe(seed: ThemeSeed? = ThemeSeed(hue = 210.0, chroma = 0.65)): ThemeRecipe = ThemeRecipe(
        id = "test",
        seed = seed,
        accent = ThemeSeed(hue = 12.0, chroma = 0.8),
        font = ThemeFont.MONO,
        motion = ThemeMotion.SNAPPY,
        cornerScale = 0.75,
        borderScale = 1.25,
        shadowScale = 0.5,
        densityScale = 0.95,
        surfaces = listOf(
            ThemeSurface(role = ThemeSurfaceRole.CARD, recipe = DrawRecipe(layers = emptyList())),
        ),
        atmosphere = DrawRecipe(layers = emptyList()),
    )

    @Test
    fun colorsProduceDistinctLightDarkAndPureBlackSchemes() {
        val recipe = sampleRecipe()
        val fallbackLight = lightColorScheme()
        val fallbackDark = darkColorScheme()
        val baseLightTones = AppPalette.of(fallbackLight, dark = false)
        val baseDarkTones = AppPalette.of(fallbackDark, dark = true)

        val (lightScheme, _) = recipe.colors(dark = false, scheme = fallbackLight, tones = baseLightTones)
        val (darkScheme, _) = recipe.colors(dark = true, scheme = fallbackDark, tones = baseDarkTones, pureBlack = false)
        val (blackScheme, _) = recipe.colors(dark = true, scheme = fallbackDark, tones = baseDarkTones, pureBlack = true)

        assertNotEquals(lightScheme.background, darkScheme.background)
        assertEquals(Color.Black, blackScheme.background)
        val scriptTheme = recipe.toScriptTheme(darkScheme to baseDarkTones)
        assertNotNull(scriptTheme.surfaces[ThemeSurfaceRole.CARD])
        assertNotNull(scriptTheme.atmosphere)
    }

    @Test
    fun applyToUpdatesDefaultsWhilePreservingStudentOverrides() {
        val recipe = sampleRecipe()
        val base = DesignConfig.Default
        val applied = recipe.applyTo(base, base)
        assertEquals(FONT_MONO, applied.fontId)
        assertEquals(MOTION_SNAPPY, applied.motionId)

        val customized = base.copy(fontId = FONT_SERIF)
        val preserved = recipe.applyTo(customized, base)
        assertEquals(FONT_SERIF, preserved.fontId)
        assertEquals(MOTION_SNAPPY, preserved.motionId)
    }
}
