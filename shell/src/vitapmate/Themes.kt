package vitapmate

import vitapmate.themes.cyberpunk.CyberpunkPack
import vitapmate.themes.holiday.HolidayPack
import vitapmate.themes.liquidglass.LiquidGlassPack
import vitapmate.themes.notebook.NotebookPack
import vitapmate.themes.nothing.NothingPack
import vitapmate.themes.retropixel.RetroPixelPack
import vitapmate.ui.system.BuiltInExtrasPack
import vitapmate.ui.system.ExpressivePack
import vitapmate.ui.system.ThemePack
import vitapmate.ui.system.ThemeRegistry

/**
 * Every installed design pack, in the order Appearance and Theme Studio list them.
 * Mirrors [features] in `Features.kt`: adding a new `themes/<name>/` module only requires
 * registering its [ThemePack] here.
 */
val themePacks: List<ThemePack> = listOf(
    ExpressivePack,
    LiquidGlassPack,
    RetroPixelPack,
    HolidayPack,
    NotebookPack,
    NothingPack,
    CyberpunkPack,
    BuiltInExtrasPack,
)

val appThemeRegistry: ThemeRegistry = ThemeRegistry(themePacks)
