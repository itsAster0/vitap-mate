package vitapmate.ui

import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue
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
            ThemeSurface(role = ThemeSurfaceRole.NAV_BAR, recipe = DrawRecipe(layers = emptyList())),
            ThemeSurface(role = ThemeSurfaceRole.WATERMARK, recipe = DrawRecipe(layers = emptyList())),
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
        // Every role a recipe paints reaches the renderers, the nav bar's and the watermark's too.
        listOf(ThemeSurfaceRole.CARD, ThemeSurfaceRole.NAV_BAR, ThemeSurfaceRole.WATERMARK).forEach { assertNotNull(scriptTheme.surfaces[it], "$it") }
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

    @Test
    fun particlesArePlacedAlikeOnEveryPlatform() {
        // SplitMix64's published outputs for seed 0: SwiftUI draws the same seed with the same numbers.
        val random = SplitMix64(0)
        assertEquals(listOf(0xE220A8397B1DCDAFuL, 0x6E789E6AA1B965F4uL, 0x06C45D188009454FuL), List(3) { random.next() })
        assertEquals(0.7415648698806763f, SplitMix64(42).nextFloat())
        val floats = SplitMix64(7).let { r -> List(1_000) { r.nextFloat() } }
        assertTrue(floats.all { it >= 0f && it < 1f })
    }

    @Test
    fun pitchSpacesDotsAndLinesInPixelsAndCapsTheirCount() {
        val size = Size(300f, 100f)
        // 10 columns over 300 px is 30 px apart; a 20 px pitch packs them closer but no more than 10 across.
        assertEquals(30f, gridDots(10, size).let { it[1].x - it[0].x })
        val pitched = gridDots(10, size, pitch = 20f)
        assertEquals(20f, pitched[1].x - pitched[0].x)
        assertEquals(10, pitched.count { it.y == pitched[0].y })
        assertEquals(15, gridDots(40, size, pitch = 20f).count { it.y == 10f })
        // Horizontal lines over 100 px: 4 of them 25 px apart, or 20 px apart and only as many as fit.
        val even = parallelLines(4, 0.0, size).filterIndexed { i, _ -> i % 2 == 0 }.map { it.y }
        assertEquals(listOf(12.5f, 37.5f, 62.5f, 87.5f), even)
        assertEquals(5, parallelLines(50, 0.0, size, pitch = 20f).size / 2)
        assertEquals(3, parallelLines(3, 0.0, size, pitch = 20f).size / 2)
    }
}
