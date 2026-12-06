package vitapmate.ui

import vitapmate.ui.system.ATMOSPHERE_NONE
import vitapmate.ui.system.DesignConfig
import vitapmate.ui.system.EXPRESSIVE_ID
import vitapmate.ui.system.FONT_MONO
import vitapmate.ui.system.MOTION_FLUID
import vitapmate.ui.system.SavedPreset
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class DesignConfigTest {
    @Test
    fun roundtripPreservesAllAxesAndParamsAndSavedPresets() {
        val custom = DesignConfig(
            presetId = "liquid_glass",
            surfaceId = "retro_pixel",
            controlsId = "liquid_glass",
            navBarId = "holiday_bar",
            atmosphereId = "holiday_snow",
            paletteId = "winter_gala",
            customSeedArgb = 0xFF10B981L,
            fontId = FONT_MONO,
            motionId = MOTION_FLUID,
            cornerScale = 0.75f,
            borderScale = 1.5f,
            shadowScale = 1.25f,
            densityScale = 0.92f,
            atmosphereIntensity = 0.85f,
            params = mapOf("glass.blur" to 0.65f, "glass.refraction" to 0.8f, "holiday.wind" to 0.4f),
            savedPresets = listOf(
                SavedPreset(
                    id = "my_mix",
                    name = "Winter \"Glass\"",
                    config = DesignConfig(presetId = "holiday", navBarId = "liquid_glass"),
                ),
            ),
        )
        val encoded = custom.encode()
        val decoded = DesignConfig.decode(encoded)
        assertEquals(custom.normalized(), decoded)
    }

    @Test
    fun corruptOrBlankInputFallsBackToDefault() {
        assertEquals(DesignConfig.Default, DesignConfig.decode(null))
        assertEquals(DesignConfig.Default, DesignConfig.decode(""))
        assertEquals(DesignConfig.Default, DesignConfig.decode("{not json"))
        assertNull(DesignConfig.decodeShareable("bad"))
    }

    @Test
    fun outOfRangeValuesClampOnNormalize() {
        val raw = DesignConfig(
            presetId = "",
            atmosphereId = "",
            cornerScale = 99f,
            borderScale = -5f,
            shadowScale = 50f,
            densityScale = 0.1f,
            atmosphereIntensity = 4f,
        ).normalized()
        assertEquals(EXPRESSIVE_ID, raw.presetId)
        assertEquals(ATMOSPHERE_NONE, raw.atmosphereId)
        assertEquals(1.5f, raw.cornerScale)
        assertEquals(0f, raw.borderScale)
        assertEquals(2f, raw.shadowScale)
        assertEquals(0.85f, raw.densityScale)
        assertEquals(1f, raw.atmosphereIntensity)
    }
}
