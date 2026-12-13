//! 1:1 port of `vitap-mate`'s Compose design system (`Colors.kt`, `ColorTables.kt`, `Theme.kt`,
//! `Type.kt`, `ExpressivePack.kt`, `ListGroup.kt`, `GroupItem.kt`, `ConnectedChoice.kt`).

use rune::tok::{Family, TextStyle};
use rune::{Align, Color, El, Haptic, LineCap, Shape, Transition, canvas, col, el, row, text};

use crate::icons::{BadgeShape, Icon, expressive_badge, lucide};

/// Exact Material 3 Expressive springs matching `AppMotionScheme` (`Theme.kt`) and `Shell.kt`.
pub mod springs {
    use rune::Spring;

    /// `spring(dampingRatio, stiffness)` -> `Spring::from_stiffness_damping(stiffness, 2*dr*sqrt(k), 1.0)`
    pub fn m3(damping_ratio: f32, stiffness: f32) -> Spring {
        Spring::from_stiffness_damping(stiffness, 2.0 * damping_ratio * stiffness.sqrt(), 1.0)
    }

    pub fn default_spatial() -> Spring {
        m3(0.86, 1100.0)
    }
    pub fn fast_spatial() -> Spring {
        m3(0.85, 2000.0)
    }
    pub fn slow_spatial() -> Spring {
        m3(0.88, 650.0)
    }
    pub fn default_effects() -> Spring {
        m3(1.0, 3200.0)
    }
    pub fn fast_effects() -> Spring {
        m3(1.0, 5500.0)
    }
    pub fn slow_effects() -> Spring {
        m3(1.0, 1800.0)
    }
    pub fn pill_lead() -> Spring {
        m3(0.8, 900.0)
    }
    pub fn pill_trail() -> Spring {
        m3(0.9, 380.0)
    }
    pub fn tab_slide() -> Spring {
        m3(0.88, 950.0)
    }
    pub fn push_spatial() -> Spring {
        m3(0.94, 620.0)
    }
    pub fn pop_spatial() -> Spring {
        m3(0.95, 720.0)
    }
    pub fn nav_bar() -> Spring {
        m3(0.92, 700.0)
    }
    pub fn nav_lift() -> Spring {
        m3(0.85, 1600.0)
    }
    pub fn nav_scroll_snap() -> Spring {
        m3(0.9, 1400.0)
    }
}

/// Exact palettes from `Colors.kt` & `ColorTables.kt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AppPaletteId {
    #[default]
    Graphite,
    Indigo,
    Ocean,
    Violet,
}

impl AppPaletteId {
    pub const ALL: [Self; 4] = [Self::Graphite, Self::Indigo, Self::Ocean, Self::Violet];

    pub fn label(self) -> &'static str {
        match self {
            Self::Graphite => "Graphite",
            Self::Indigo => "Indigo",
            Self::Ocean => "Ocean",
            Self::Violet => "Violet",
        }
    }

    pub fn swatch(self) -> Color {
        match self {
            Self::Graphite => rgb(0x3F3F46),
            Self::Indigo => rgb(0x4F46E5),
            Self::Ocean => rgb(0x0369A1),
            Self::Violet => rgb(0x7C3AED),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Tone {
    pub base: Color,
    pub subtle: Color,
    pub on_subtle: Color,
}

#[derive(Clone, Copy, Debug)]
pub struct Scheme {
    pub dark: bool,
    pub background: Color,
    pub surface: Color,
    pub card: Color,
    pub surface_container_low: Color,
    pub surface_container: Color,
    pub surface_container_high: Color,
    pub surface_container_highest: Color,
    pub on_background: Color,
    pub on_surface: Color,
    pub on_surface_variant: Color,
    pub primary: Color,
    pub on_primary: Color,
    pub primary_container: Color,
    pub on_primary_container: Color,
    pub secondary_container: Color,
    pub on_secondary_container: Color,
    pub outline: Color,
    pub outline_variant: Color,
    pub error: Color,
    pub on_error: Color,
    pub accent: Tone,
    pub success: Tone,
    pub warning: Tone,
    pub danger: Tone,
    pub lab: Tone,
    pub neutral: Tone,
    pub hair: f32,
    /// Available content width inside the 16dp horizontal page margins (responsive to viewport).
    pub content_w: f32,
    /// Mirrors `Settings → Appearance → Haptics`.
    pub haptics: bool,
}

thread_local! {
    static TEXT_SCALE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

/// Records Android's `Configuration.fontScale` (`Cx::system_text_scale`) for this view pass.
pub fn set_text_scale(scale: f32) {
    let s = if scale.is_finite() && scale > 0.0 {
        scale.clamp(0.75, 2.0)
    } else {
        1.0
    };
    TEXT_SCALE.with(|c| c.set(s));
}

thread_local! {
    static WIN_H: std::cell::Cell<f32> = const { std::cell::Cell::new(800.0) };
}

/// The window's height in dp for this view pass (pages fill it, as `fillMaxSize` does).
pub fn set_win_h(h: f32) {
    WIN_H.with(|c| c.set(h));
}

pub fn win_h() -> f32 {
    WIN_H.with(std::cell::Cell::get)
}

thread_local! {
    static EMPTY_DROP: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}

/// How far below its page's bottom padding an `empty_state` may centre: Kotlin's sub pages
/// centre `EmptyView` down to the screen's bottom edge, past the scroll's end padding.
pub fn set_empty_drop(dp: f32) {
    EMPTY_DROP.with(|c| c.set(dp));
}

pub fn text_scale() -> f32 {
    TEXT_SCALE.with(std::cell::Cell::get)
}

/// Scales a `TextStyle` by the host system's `fontScale` (matching Android `sp` in Compose).
pub trait SpFont {
    fn sp(self, style: TextStyle) -> Self;
}

impl SpFont for El {
    fn sp(self, mut style: TextStyle) -> Self {
        let ts = text_scale();
        if (ts - 1.0).abs() > 0.001 {
            style.size *= ts;
            style.line_height *= ts;
            style.tracking *= ts;
        }
        self.font(style)
    }
}

pub fn rgb(hex: u32) -> Color {
    Color::srgb(hex)
}

impl Scheme {
    /// Exact color tokens copied verbatim from `design/src/vitapmate/ui/ColorTables.kt`.
    pub fn resolve(
        palette: AppPaletteId,
        dark: bool,
        pure_black: bool,
        scale: f32,
        content_w: f32,
        haptics: bool,
    ) -> Self {
        let hair = (1.0 / scale.max(1.0)).max(0.5);
        let (accent, success, warning, danger, lab) = if dark {
            let acc = match palette {
                AppPaletteId::Graphite | AppPaletteId::Indigo => Tone {
                    base: rgb(0xC3C0FF),
                    subtle: rgb(0x3A394D),
                    on_subtle: rgb(0xE2DFFF),
                },
                AppPaletteId::Ocean => Tone {
                    base: rgb(0x94CCFF),
                    subtle: rgb(0x2E3D4B),
                    on_subtle: rgb(0xCDE5FF),
                },
                AppPaletteId::Violet => Tone {
                    base: rgb(0xD2BBFF),
                    subtle: rgb(0x3F384C),
                    on_subtle: rgb(0xEADDFF),
                },
            };
            (
                acc,
                Tone {
                    base: rgb(0x5FDDA8),
                    subtle: rgb(0x2A4035),
                    on_subtle: rgb(0x7DF9C2),
                },
                Tone {
                    base: rgb(0xFFB694),
                    subtle: rgb(0x503529),
                    on_subtle: rgb(0xFFDBCC),
                },
                Tone {
                    base: rgb(0xFFB2BC),
                    subtle: rgb(0x4F3438),
                    on_subtle: rgb(0xFFD9DD),
                },
                Tone {
                    base: rgb(0x69D7DD),
                    subtle: rgb(0x273F41),
                    on_subtle: rgb(0x87F3F9),
                },
            )
        } else {
            let acc = match palette {
                AppPaletteId::Graphite | AppPaletteId::Indigo => Tone {
                    base: rgb(0x4D44E3),
                    subtle: rgb(0xF2EFFF),
                    on_subtle: rgb(0x1D00A5),
                },
                AppPaletteId::Ocean => Tone {
                    base: rgb(0x006399),
                    subtle: rgb(0xE7F2FF),
                    on_subtle: rgb(0x003352),
                },
                AppPaletteId::Violet => Tone {
                    base: rgb(0x732EE4),
                    subtle: rgb(0xF7EDFF),
                    on_subtle: rgb(0x3F008E),
                },
            };
            (
                acc,
                Tone {
                    base: rgb(0x006C4B),
                    subtle: rgb(0xBEFFDC),
                    on_subtle: rgb(0x003825),
                },
                Tone {
                    base: rgb(0xA14002),
                    subtle: rgb(0xFFEDE6),
                    on_subtle: rgb(0x571F00),
                },
                Tone {
                    base: rgb(0xBD0047),
                    subtle: rgb(0xFFECED),
                    on_subtle: rgb(0x670023),
                },
                Tone {
                    base: rgb(0x00696E),
                    subtle: rgb(0xBFFCFF),
                    on_subtle: rgb(0x003739),
                },
            )
        };

        if dark {
            let bg = if pure_black {
                rgb(0x000000)
            } else {
                rgb(0x121414)
            };
            let on_bg = if pure_black {
                rgb(0xFFFFFF)
            } else {
                rgb(0xE3E2E2)
            };
            let (primary, on_primary, primary_container, on_primary_container, sec_c, on_sec_c) =
                match palette {
                    AppPaletteId::Graphite => (
                        rgb(0xFFFFFF),
                        rgb(0x1B1B21),
                        rgb(0xD5D3DC),
                        rgb(0x000000),
                        rgb(0x474747),
                        rgb(0xE2E2E2),
                    ),
                    AppPaletteId::Indigo => (
                        rgb(0xC3C0FF),
                        rgb(0x1D00A5),
                        rgb(0x3323CC),
                        rgb(0xE2DFFF),
                        rgb(0x464559),
                        rgb(0xE3E0F9),
                    ),
                    AppPaletteId::Ocean => (
                        rgb(0x94CCFF),
                        rgb(0x003352),
                        rgb(0x004B74),
                        rgb(0xCDE5FF),
                        rgb(0x394857),
                        rgb(0xD4E4F6),
                    ),
                    AppPaletteId::Violet => (
                        rgb(0xD2BBFF),
                        rgb(0x3F008E),
                        rgb(0x5A00C6),
                        rgb(0xEADDFF),
                        rgb(0x4B4358),
                        rgb(0xE9DEF8),
                    ),
                };
            Self {
                dark: true,
                background: bg,
                surface: bg,
                card: rgb(0x1B1C1C),
                surface_container_low: rgb(0x1B1C1C),
                surface_container: rgb(0x1F2020),
                surface_container_high: rgb(0x292A2A),
                surface_container_highest: rgb(0x343535),
                on_background: on_bg,
                on_surface: on_bg,
                on_surface_variant: rgb(0xC7C6C6),
                primary,
                on_primary,
                primary_container,
                on_primary_container,
                secondary_container: sec_c,
                on_secondary_container: on_sec_c,
                outline: rgb(0x919090),
                outline_variant: rgb(0x464747),
                error: rgb(0xFFB4AB),
                on_error: rgb(0x690005),
                accent,
                success,
                warning,
                danger,
                lab,
                neutral: Tone {
                    base: rgb(0x919090),
                    subtle: rgb(0x292A2A),
                    on_subtle: rgb(0xC7C6C6),
                },
                hair,
                content_w,
                haptics,
            }
        } else {
            let (primary, on_primary, primary_container, on_primary_container, sec_c, on_sec_c) =
                match palette {
                    AppPaletteId::Graphite => (
                        rgb(0x000000),
                        rgb(0xE3E1EA),
                        rgb(0x3B3B42),
                        rgb(0xFFFFFF),
                        rgb(0xD4D4D4),
                        rgb(0x1B1B1B),
                    ),
                    AppPaletteId::Indigo => (
                        rgb(0x4D44E3),
                        rgb(0xFFFFFF),
                        rgb(0xE2DFFF),
                        rgb(0x3323CC),
                        rgb(0xE3E0F9),
                        rgb(0x464559),
                    ),
                    AppPaletteId::Ocean => (
                        rgb(0x006399),
                        rgb(0xFFFFFF),
                        rgb(0xCDE5FF),
                        rgb(0x004B74),
                        rgb(0xD4E4F6),
                        rgb(0x394857),
                    ),
                    AppPaletteId::Violet => (
                        rgb(0x732EE4),
                        rgb(0xFFFFFF),
                        rgb(0xEADDFF),
                        rgb(0x5A00C6),
                        rgb(0xE9DEF8),
                        rgb(0x4B4358),
                    ),
                };
            Self {
                dark: false,
                background: rgb(0xFBF9F9),
                surface: rgb(0xFBF9F9),
                card: rgb(0xFFFFFF),
                surface_container_low: rgb(0xF5F3F3),
                surface_container: rgb(0xEFEDED),
                surface_container_high: rgb(0xE9E8E7),
                surface_container_highest: rgb(0xE3E2E2),
                on_background: rgb(0x1B1C1C),
                on_surface: rgb(0x1B1C1C),
                on_surface_variant: rgb(0x464747),
                primary,
                on_primary,
                primary_container,
                on_primary_container,
                secondary_container: sec_c,
                on_secondary_container: on_sec_c,
                outline: rgb(0x777777),
                outline_variant: rgb(0xC7C6C6),
                error: rgb(0xBF0715),
                on_error: rgb(0xFFFFFF),
                accent,
                success,
                warning,
                danger,
                lab,
                neutral: Tone {
                    base: rgb(0x777777),
                    subtle: rgb(0xE9E8E7),
                    on_subtle: rgb(0x464747),
                },
                hair,
                content_w,
                haptics,
            }
        }
    }
}

/// Exact typography scale from `design/src/vitapmate/ui/Type.kt` (Google Sans Flex + Inter dynamic
/// tracking curve `em = -0.0223 + 0.185 * exp(-0.1745 * size)` + tabular nums).
pub mod ty {
    use super::*;

    /// Const approximation of `(-0.0223 + 0.185 * exp(-0.1745 * size)) * size` matching `Type.kt`.
    const fn dynamic_tracking(size: f32) -> f32 {
        let x = 0.1745 * size;
        let x2 = x * x;
        let x3 = x2 * x;
        let x4 = x2 * x2;
        let x5 = x4 * x;
        let x6 = x3 * x3;
        let x7 = x6 * x;
        let x8 = x4 * x4;
        let exp_pos = 1.0
            + x
            + x2 / 2.0
            + x3 / 6.0
            + x4 / 24.0
            + x5 / 120.0
            + x6 / 720.0
            + x7 / 5040.0
            + x8 / 40320.0;
        let exp_neg = 1.0 / exp_pos;
        (-0.0223 + 0.185 * exp_neg) * size
    }

    const fn style(size: f32, height: f32, weight: f32, nums: bool) -> TextStyle {
        TextStyle {
            size,
            weight,
            family: Family::Sans,
            line_height: size * height,
            tracking: dynamic_tracking(size),
            variations: "",
            features: if nums { "'tnum' 1" } else { "" },
            optical_size: rune::tok::OpticalSize::FontDefault,
            italic: false,
        }
    }

    const fn nav_style(size: f32, line_height: f32, weight: f32) -> TextStyle {
        TextStyle {
            size,
            weight,
            family: Family::Sans,
            line_height,
            tracking: 0.0,
            variations: "",
            features: "",
            optical_size: rune::tok::OpticalSize::FontDefault,
            italic: false,
        }
    }

    pub const fn nums(mut s: TextStyle) -> TextStyle {
        s.features = "'tnum' 1";
        s
    }

    pub const WRAPPED_H: TextStyle = style(40.0, 1.05, 800.0, false);
    pub const HERO_PERCENT: TextStyle = style(72.0, 0.98, 800.0, true);
    pub const HERO_PERCENT_SIGN: TextStyle = style(34.0, 1.0, 700.0, true);
    pub const DISPLAY_LARGE_EMPH: TextStyle = style(48.0, 1.15, 800.0, false);
    pub const DISPLAY_MEDIUM_EMPH: TextStyle = style(36.0, 1.2, 800.0, false);
    pub const DISPLAY_SMALL: TextStyle = style(30.0, 1.2, 700.0, false);
    pub const DISPLAY_SMALL_EMPH: TextStyle = style(30.0, 1.2, 800.0, false);
    pub const HEADLINE_LARGE_EMPH: TextStyle = style(30.0, 1.25, 700.0, false);
    pub const HEADLINE_LARGE_XBOLD: TextStyle = style(30.0, 1.25, 800.0, false);
    /// `PictureCard` title: titleSmall at 15.5sp, bold.
    pub const CARD_TITLE_BOLD: TextStyle = style(15.5, 1.4, 700.0, false);
    pub const PAGE_TITLE: TextStyle = style(26.0, 1.25, 600.0, false);
    pub const HEADLINE_MEDIUM_EMPH: TextStyle = style(26.0, 1.25, 700.0, false);
    pub const HEADLINE_SMALL_EMPH: TextStyle = style(22.0, 1.3, 700.0, false);
    pub const TITLE_LARGE: TextStyle = style(20.0, 1.35, 600.0, false);
    pub const TITLE_LARGE_EMPH: TextStyle = style(20.0, 1.35, 700.0, false);
    /// `SectionHeader`'s `type.lg`: 20sp on a 1.75 line, bold.
    pub const SECTION_LG: TextStyle = style(20.0, 1.75, 700.0, false);
    pub const TITLE_MEDIUM: TextStyle = style(18.0, 1.4, 500.0, false);
    pub const TITLE_MEDIUM_EMPH: TextStyle = style(18.0, 1.4, 700.0, false);
    pub const TITLE_MEDIUM_SEMI: TextStyle = style(18.0, 1.4, 600.0, false);
    pub const TITLE_SMALL: TextStyle = style(16.0, 1.4, 500.0, false);
    pub const TITLE_SMALL_EMPH: TextStyle = style(16.0, 1.4, 600.0, false);
    pub const TITLE_SMALL_BOLD: TextStyle = style(16.0, 1.4, 700.0, false);
    pub const BODY_LARGE: TextStyle = style(16.0, 1.5, 400.0, false);
    pub const BODY_MEDIUM: TextStyle = style(14.0, 1.45, 400.0, false);
    /// `bodyMedium` with `FontWeight.Medium`.
    pub const BODY_MEDIUM_500: TextStyle = style(14.0, 1.45, 500.0, false);
    pub const BODY_MEDIUM_EMPH: TextStyle = style(14.0, 1.45, 600.0, false);
    pub const BODY_MEDIUM_BOLD: TextStyle = style(14.0, 1.45, 700.0, false);
    pub const BODY_SMALL: TextStyle = style(12.0, 1.35, 400.0, false);
    pub const LABEL_LARGE: TextStyle = style(14.0, 1.4, 500.0, false);
    pub const LABEL_LARGE_EMPH: TextStyle = style(14.0, 1.4, 700.0, false);
    pub const LABEL_MEDIUM: TextStyle = style(12.0, 1.35, 500.0, false);
    pub const LABEL_MEDIUM_SEMI: TextStyle = style(12.0, 1.35, 600.0, false);
    pub const LABEL_SMALL: TextStyle = style(11.0, 1.3, 500.0, false);
    pub const NAV_LABEL_ACTIVE: TextStyle = nav_style(10.5, 12.0, 600.0);
    pub const NAV_LABEL: TextStyle = nav_style(10.5, 12.0, 500.0);
    /// `ToneBadge.kt`: `numStyle(10.5.sp, W700, lineHeight 1.3em, letterSpacing 0.4sp)`.
    pub const TONE_BADGE: TextStyle = TextStyle {
        size: 10.5,
        weight: 700.0,
        family: Family::Sans,
        line_height: 10.5 * 1.3,
        tracking: 0.4,
        variations: "",
        features: "'tnum' 1",
        optical_size: rune::tok::OpticalSize::FontDefault,
        italic: false,
    };
    pub const BADGE_NUM_LG: TextStyle = style(18.5, 1.1, 800.0, true);
    pub const BADGE_NUM_SM: TextStyle = style(15.5, 1.1, 800.0, true);
    pub const ROOM_NUM: TextStyle = style(15.0, 1.15, 800.0, true);
}

/// Exact M3 `TopTitleAlphaEasing = CubicBezierEasing(0.8f, 0f, 0.8f, 0.15f)` used by
/// `MediumFlexibleTopAppBar` to reveal the compact 20sp title as the 26sp expanded title collapses.
pub fn top_title_alpha_easing(fraction: f32) -> f32 {
    let x = fraction.clamp(0.0, 1.0);
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    // Control points P1=(0.8, 0.0), P2=(0.8, 0.15): solve Bx(u) = x via Newton-Raphson.
    let mut u = x;
    for _ in 0..6 {
        let inv = 1.0 - u;
        let bx = 3.0 * inv * inv * u * 0.8 + 3.0 * inv * u * u * 0.8 + u * u * u;
        let dbx = 3.0 * inv * inv * 0.8 + 6.0 * inv * u * (0.8 - 0.8) + 3.0 * u * u * (1.0 - 0.8);
        if dbx.abs() < 1e-6 {
            break;
        }
        u = (u - (bx - x) / dbx).clamp(0.0, 1.0);
    }
    let inv = 1.0 - u;
    (3.0 * inv * u * u * 0.15 + u * u * u).clamp(0.0, 1.0)
}

/// Exact `ListItemDefaults.segmentedShapes` outer/inner radii (26dp outer, 4dp inner gap).
pub fn segmented_corners(index: usize, count: usize, outer: f32, inner: f32) -> [f32; 4] {
    if count <= 1 {
        [outer, outer, outer, outer]
    } else if index == 0 {
        [outer, outer, inner, inner]
    } else if index + 1 == count {
        [inner, inner, outer, outer]
    } else {
        [inner, inner, inner, inner]
    }
}

/// Exact `SectionCard`: `card` surface, 26dp (`extraLargeIncreased`) corners, 16dp padding.
pub fn section_card(s: Scheme, key: impl Into<String>) -> El {
    let k: String = key.into();
    col()
        .key(k)
        .w_full()
        .padding(16.0)
        .corners([26.0; 4])
        .fill(s.card)
}

/// Exact `StatusChip` (`StatusChip.kt`): pill fill `tone.subtle` (or solid `tone.base`).
pub fn status_chip(label: impl Into<String>, tone: Tone, solid: bool, card_bg: Color) -> El {
    let l: String = label.into();
    let fg = if solid { card_bg } else { tone.on_subtle };
    let bg = if solid { tone.base } else { tone.subtle };
    row()
        .px(10.0)
        .py(4.0)
        .radius(999.0)
        .fill(bg)
        .center_y()
        .gap(4.0)
        .child(text(l).sp(ty::LABEL_MEDIUM_SEMI).color(fg))
}

/// Exact `KindChip`: Theory / Lab / Project pill with icon matching `KindChip.kt`.
pub fn kind_chip(is_lab: bool, is_project: bool, s: Scheme) -> El {
    let (label, icon, tone) = if is_project {
        ("Project", Icon::FlaskConical, s.lab)
    } else if is_lab {
        ("Lab", Icon::FlaskConical, s.lab)
    } else {
        ("Theory", Icon::BookOpen, s.accent)
    };
    row()
        .px(8.0)
        .py(3.0)
        .gap(5.0)
        .radius(10.0)
        .fill(tone.subtle)
        .center_y()
        .child(lucide(icon, 13.0, tone.on_subtle))
        .child(text(label).sp(ty::LABEL_MEDIUM_SEMI).color(tone.on_subtle))
}

/// Inline semester dropdown trigger (`Fall 2026-27 ⌄`) matching `Marks`, `Exams`, `Grades`, `Calendar`.
/// Uses `onSurfaceVariant` when showing the app's active semester, and `accent.base` when viewing another.
pub fn semester_dropdown(
    s: &crate::state::AppState,
    target: crate::state::SemesterTarget,
    sc: Scheme,
) -> El {
    let (label, is_other) = s.semester_for(target);
    let fg = if is_other {
        sc.accent.base
    } else {
        sc.on_surface_variant
    };
    row()
        .key("page.semester")
        .role("button")
        .label(format!("Semester {label}"))
        .focusable(true)
        .py(4.0)
        .px(4.0)
        .gap(6.0)
        .center_y()
        .radius(10.0)
        .press_scale(0.96)
        .on_press(move |s: &mut crate::state::AppState| s.semester_sheet_target = Some(target))
        .child(text(label).sp(ty::TITLE_MEDIUM).color(fg))
        .child(lucide(Icon::ChevronDown, 16.0, fg))
}

/// Exact `AttendanceLine` (`8dp` height, rounded track, vertical 75% threshold tick with halo).
pub fn attendance_line(
    key: impl Into<String>,
    percent: f64,
    bar_color: Color,
    s: Scheme,
    show_threshold: bool,
) -> El {
    // `DefaultProgressTrack`: 8dp bar; with a threshold the canvas grows 8dp, the track starts 3dp
    // after the fill, and a 3dp ink tick with a 7dp card-coloured halo sits at 75%.
    let k: String = key.into();
    let h = 8.0_f32;
    let p = (percent as f32).clamp(0.0, 100.0);
    let rest = (100.0 - p).max(0.0);
    let gap = if show_threshold { 3.0 } else { 0.0 };
    let total_h = if show_threshold { h + 8.0 } else { h };

    let mut track = row().w_full().h(h);
    if p > 0.0 {
        track = track.child(
            el().key("bar")
                .h(h)
                .min_w(h)
                .grow(p)
                .shrink()
                .radius(h / 2.0)
                .fill(bar_color)
                .motion(springs::slow_spatial()),
        );
    }
    if rest > 0.0 {
        if p > 0.0 && gap > 0.0 {
            track = track.child(el().w(gap).h(h));
        }
        track = track.child(
            el().h(h)
                .grow(rest)
                .shrink()
                .radius(h / 2.0)
                .fill(s.surface_container_highest),
        );
    }

    let mut wrapper = el().key(k).w_full().h(total_h).center_y().child(track);
    if show_threshold {
        let tick = row()
            .w_full()
            .h(total_h)
            .absolute(0.0, 0.0)
            .center_y()
            .child(el().grow(THRESHOLD_PCT).shrink().h(1.0))
            .child(
                el().w(7.0)
                    .h(total_h + 4.0)
                    .mx(-3.5)
                    .radius(3.5)
                    .fill(s.card)
                    .center()
                    .child(el().w(3.0).h(total_h).radius(1.5).fill(s.on_surface)),
            )
            .child(el().grow(100.0 - THRESHOLD_PCT).shrink().h(1.0));
        wrapper = wrapper.child(tick);
    }
    wrapper
}

const THRESHOLD_PCT: f32 = 75.0;

/// Exact `StandingBadge` (`62x62dp` Material Cookie9 / Sunny / Burst scalloped polygon).
pub fn standing_badge(
    shape: BadgeShape,
    label: String,
    tone: Tone,
    solid: bool,
    card_bg: Color,
) -> El {
    let fill = if solid { tone.base } else { tone.subtle };
    let ink = if solid { card_bg } else { tone.on_subtle };
    let font = if label.len() > 3 {
        ty::BADGE_NUM_SM
    } else {
        ty::BADGE_NUM_LG
    };
    expressive_badge(shape, 62.0, fill, text(label).sp(font).color(ink))
}

/// Exact `WeightBar` (`MarksCard` -> `WeightBar.kt`: 12dp pill-clipped multi-segment canvas).
pub fn weight_bar(segments: &[(f32, f32, Color)], s: Scheme) -> El {
    let w = (s.content_w - 32.0).max(200.0);
    let h = 12.0_f32;
    let gap = 2.5_f32;
    let sum_w: f32 = segments.iter().map(|(wt, _, _)| *wt).sum();
    let total = sum_w.max(100.0);
    let room = (w - gap * segments.len() as f32).max(1.0);
    let mut x = 0.0_f32;
    let mut sh = Shape::new();
    for &(weight, fill_ratio, color) in segments {
        let seg_w = (room * weight / total).max(2.0);
        sh = sh.fill(rect_pts(x, 0.0, seg_w, h), color.alpha(0.25));
        let fw = (seg_w * fill_ratio.clamp(0.0, 1.0)).min(seg_w);
        if fw > 0.5 {
            sh = sh.fill(rect_pts(x, 0.0, fw, h), color);
        }
        x += seg_w + gap;
    }
    if x < w {
        sh = sh.fill(rect_pts(x, 0.0, w - x, h), s.surface_container_highest);
    }
    el().w_full()
        .h(h)
        .radius(6.0)
        .clip_rounded(6.0)
        .child(canvas(sh.view_box(w, h)).w_full().h(h))
}

fn rect_pts(x: f32, y: f32, w: f32, h: f32) -> Vec<[f32; 2]> {
    vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}

/// Exact `ListGroup` (`ListGroup.kt`): primary title + 24dp clipped column with 2dp segmented gap.
pub fn list_group(s: Scheme, key: &str, title: Option<&str>, rows: Vec<El>) -> El {
    let mut root = col().key(key).w_full().gap(8.0);
    if let Some(t) = title {
        root = root.child(text(t).sp(ty::TITLE_SMALL).color(s.primary).ml(16.0));
    }
    let count = rows.len();
    let mut stack = col().w_full().gap(2.0).radius(24.0).clip_rounded(24.0);
    for (idx, item) in rows.into_iter().enumerate() {
        let c = segmented_corners(idx, count, 24.0, 4.0);
        stack = stack.child(item.corners(c));
    }
    root.child(stack)
}

/// Exact `GroupItem` (`GroupItem.kt`): 40x40 rounded icon box + headline + supporting + trailing.
pub fn group_item_row(
    s: Scheme,
    key: impl Into<String>,
    title: impl Into<String>,
    supporting: Option<String>,
    icon: Icon,
    icon_tone: Option<Tone>,
    trailing: Option<El>,
) -> El {
    let k: String = key.into();
    let title_s: String = title.into();
    let fill = icon_tone.map(|t| t.subtle).unwrap_or(s.secondary_container);
    let tint = icon_tone
        .map(|t| t.base)
        .unwrap_or(s.on_secondary_container);

    let lead = el()
        .size(40.0, 40.0)
        .radius(20.0)
        .fill(fill)
        .center()
        .child(lucide(icon, 20.0, tint));

    let title_label = title_s.clone();
    let title_el = if title_s.contains(' ') {
        text(title_s).sp(ty::BODY_LARGE).color(s.on_surface).wrap()
    } else {
        text(title_s)
            .sp(ty::BODY_LARGE)
            .color(s.on_surface)
            .truncate()
    };
    let mut text_col = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(title_el);
    if let Some(sup) = supporting {
        text_col = text_col.child(
            text(sup)
                .sp(ty::BODY_MEDIUM)
                .color(s.on_surface_variant)
                .wrap(),
        );
    }

    let mut r = row()
        .key(k)
        .role("button")
        .label(title_label)
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .center_y()
        .fill(s.card)
        .child(lead)
        .child(text_col);
    if let Some(tr) = trailing {
        r = r.child(tr);
    }
    r
}

pub fn format_minutes(mins: i32) -> String {
    let h24 = (mins / 60).rem_euclid(24);
    let m = mins.rem_euclid(60);
    let suffix = if h24 >= 12 { "PM" } else { "AM" };
    let h12 = match h24 % 12 {
        0 => 12,
        n => n,
    };
    format!("{h12}:{m:02} {suffix}")
}

pub fn format_epoch_day(day: i32) -> String {
    let (wd, d, mon) = civil_parts(day);
    format!("{wd}, {d} {mon}")
}

pub fn civil_parts(day: i32) -> (&'static str, i64, &'static str) {
    let z = i64::from(day) + 719_468;
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mon = months.get((m - 1) as usize).copied().unwrap_or("Jan");
    let wdays = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    let wd = wdays[day.rem_euclid(7) as usize];
    (wd, d, mon)
}

/// Draws a tiny horizontal divider line.
pub fn divider(s: Scheme) -> El {
    el().w_full().h(s.hair).fill(s.outline_variant.alpha(0.5))
}

// ---------------------------------------------------------------------------------------------
// Dates (`vtop-proto/src/dates.rs` owns the math in the app; these only format epoch days).

pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
pub const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// `(year, month 1..=12, day)` of an epoch day.
pub fn civil(day: i32) -> (i64, usize, i64) {
    let z = i64::from(day) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m as usize, d)
}

/// 0 = Monday.
pub fn weekday(day: i32) -> usize {
    (day + 3).rem_euclid(7) as usize
}

pub fn monday_of(day: i32) -> i32 {
    day - weekday(day) as i32
}

/// "Thu 12 Nov"
pub fn eee_d_mmm(day: i32) -> String {
    let (_, m, d) = civil(day);
    format!(
        "{} {d} {}",
        &WEEKDAYS[weekday(day)][..3],
        &MONTHS[m - 1][..3]
    )
}

/// "Thu, 12 Nov"
pub fn eee_comma_d_mmm(day: i32) -> String {
    let (_, m, d) = civil(day);
    format!(
        "{}, {d} {}",
        &WEEKDAYS[weekday(day)][..3],
        &MONTHS[m - 1][..3]
    )
}

/// "12 November"
pub fn d_mmmm(day: i32) -> String {
    let (_, m, d) = civil(day);
    format!("{d} {}", MONTHS[m - 1])
}

/// "Thursday"
pub fn eeee(day: i32) -> &'static str {
    WEEKDAYS[weekday(day)]
}

/// "November 2026"
pub fn mmmm_yyyy(day: i32) -> String {
    let (y, m, _) = civil(day);
    format!("{} {y}", MONTHS[m - 1])
}

/// "12 Nov"
pub fn d_mmm(day: i32) -> String {
    let (_, m, d) = civil(day);
    format!("{d} {}", &MONTHS[m - 1][..3])
}

/// "1h 20m", "45m", "2h".
pub fn compact_minutes(mins: i32) -> String {
    let (h, m) = (mins / 60, mins % 60);
    match (h, m) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

/// "9:00" style without the period, for compact ranges.
pub fn short_time(mins: i32) -> String {
    let h24 = (mins / 60).rem_euclid(24);
    let m = mins.rem_euclid(60);
    let h12 = match h24 % 12 {
        0 => 12,
        n => n,
    };
    format!("{h12}:{m:02}")
}

// ---------------------------------------------------------------------------------------------
// Shared expressive primitives (`Pips.kt`, `ProgressBar.kt`, `ConnectedChoice.kt`, `Button.kt`).

/// A circular progress ring drawn from 12 o'clock, clockwise (`ScoreRing` / `AttendanceRing`).
pub fn ring(size: f32, stroke: f32, frac: f32, track: Color, color: Color) -> El {
    let r = (size - stroke) * 0.5;
    let c = size * 0.5;
    let arc = |from: f32, to: f32| -> Vec<[f32; 2]> {
        let steps = ((to - from) * 96.0).ceil().max(2.0) as usize;
        (0..=steps)
            .map(|i| {
                let t = from + (to - from) * i as f32 / steps as f32;
                let a = t * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                [c + r * a.cos(), c + r * a.sin()]
            })
            .collect()
    };
    let f = frac.clamp(0.0, 1.0);
    let mut sh = Shape::new().stroke(arc(0.0, 1.0), stroke, track);
    if f > 0.005 {
        sh = sh.stroke(arc(0.0, f), stroke, color);
        let a = -std::f32::consts::FRAC_PI_2;
        let b = f * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        // Round caps.
        sh = sh
            .fill(
                circle_at(c + r * a.cos(), c + r * a.sin(), stroke * 0.5),
                color,
            )
            .fill(
                circle_at(c + r * b.cos(), c + r * b.sin(), stroke * 0.5),
                color,
            );
    }
    canvas(sh.view_box(size, size)).size(size, size)
}

fn circle_at(x: f32, y: f32, r: f32) -> Vec<[f32; 2]> {
    (0..24)
        .map(|i| {
            let a = i as f32 / 24.0 * std::f32::consts::TAU;
            [x + r * a.cos(), y + r * a.sin()]
        })
        .collect()
}

/// A dashed vertical line `h` tall (timeline gaps).
pub fn dashed_vline(h: f32, w: f32, color: Color) -> El {
    let mut sh = Shape::new();
    let mut y = 2.0;
    while y < h {
        sh = sh.line(
            [w * 0.5, y],
            [w * 0.5, (y + 4.0).min(h)],
            2.0,
            LineCap::Round,
            color,
        );
        y += 8.0;
    }
    canvas(sh.view_box(w, h.max(1.0))).w(w).h(h.max(1.0))
}

/// A dashed horizontal line (exam gaps).
pub fn dashed_hline(w: f32, color: Color) -> El {
    let mut sh = Shape::new();
    let mut x = 1.0;
    while x < w {
        sh = sh.line(
            [x, 1.0],
            [(x + 5.0).min(w), 1.0],
            2.0,
            LineCap::Round,
            color,
        );
        x += 9.0;
    }
    canvas(sh.view_box(w, 2.0)).w(w).h(2.0)
}

/// `Pips.kt`: one 6dp pill per item, 3dp apart; done items filled.
pub fn pips(total: usize, done: usize, on: Color, off: Color) -> El {
    let mut r = row().w_full().gap(3.0);
    for i in 0..total {
        r = r.child(
            el().grow(1.0)
                .shrink()
                .h(6.0)
                .radius(3.0)
                .fill(if i < done { on } else { off }),
        );
    }
    r
}

/// `ProgressBar.kt`: a rounded track with a springy fill.
pub fn progress_bar(key: impl Into<String>, frac: f32, h: f32, color: Color, track: Color) -> El {
    let f = frac.clamp(0.0, 1.0);
    let mut bar = row()
        .key(key.into())
        .w_full()
        .h(h)
        .radius(h * 0.5)
        .fill(track);
    if f > 0.0 {
        bar = bar.child(
            el().key("fill")
                .h(h)
                .grow(f * 1000.0)
                .shrink()
                .radius(h * 0.5)
                .fill(color)
                .motion(springs::slow_spatial()),
        );
    }
    if f < 1.0 {
        bar = bar.child(el().h(h).grow((1.0 - f) * 1000.0).shrink());
    }
    bar
}

/// One `ConnectedChoice` option.
pub struct Choice {
    pub key: String,
    pub label: String,
    pub icon: Option<Icon>,
    pub badge: Option<i32>,
}

impl Choice {
    pub fn new(key: impl Into<String>, label: impl Into<String>, icon: Option<Icon>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            icon,
            badge: None,
        }
    }
}

/// `ConnectedChoice.kt` (M3 Expressive connected button group): 2dp gaps, outer pill ends and
/// 8dp inner corners on `surfaceContainer`, and a primary pill that springs between options.
/// Labels every button whenever they fit in equal cells; falls back to icon-only unselected cells
/// (`label_on_selected`) only when labels overflow at large font scales or narrow widths.
pub fn connected_choice<S: 'static>(
    sc: Scheme,
    key: &str,
    width: f32,
    options: Vec<Choice>,
    selected: usize,
    label_on_selected: bool,
    on_select: fn(&mut S, usize),
) -> El {
    let n = options.len().max(1);
    let gap = 2.0_f32;
    let h = 40.0_f32;
    let room = (width - gap * (n as f32 - 1.0)).max(1.0);
    let slot = room / n as f32;
    let ts = text_scale();
    let any_icon = options.iter().any(|o| o.icon.is_some());
    let all_have_icons = !options.is_empty() && options.iter().all(|o| o.icon.is_some());
    let text_widths: Vec<f32> = options
        .iter()
        .map(|o| {
            let badge_w = if o.badge.is_some_and(|b| b > 0) {
                24.0
            } else {
                0.0
            };
            (o.label.chars().count() as f32) * 7.6 * ts + badge_w
        })
        .collect();
    let icon_space = 28.0_f32; // ToggleButtonDefaults: 20dp icon + 8dp spacing
    let roomy_sides = 32.0_f32; // ButtonDefaults.SmallContentPadding: 16dp each side
    let tight_sides = 12.0_f32;
    let show_icons_every = any_icon
        && text_widths
            .iter()
            .all(|&tw| tw + roomy_sides + icon_space <= slot);
    let even = text_widths.iter().all(|&tw| tw + tight_sides <= slot);
    let growing = label_on_selected && all_have_icons && !even;

    let weights: Vec<f32> = (0..n)
        .map(|i| if growing && i == selected { 2.6 } else { 1.0 })
        .collect();
    let total_w: f32 = weights.iter().sum();
    let x = (0..selected)
        .map(|i| room * weights[i] / total_w + gap)
        .sum::<f32>();
    let pill_w = room * weights[selected.min(n - 1)] / total_w;

    let pill = el()
        .key(format!("{key}-pill"))
        .absolute(x, 0.0)
        .w(pill_w)
        .h(h)
        .radius(h * 0.5)
        .fill(sc.primary)
        .lead(springs::pill_lead(), springs::pill_trail())
        .motion(springs::fast_spatial());

    let mut r = row().w(width).h(h).gap(gap);
    for (i, opt) in options.into_iter().enumerate() {
        let on = i == selected;
        let inner = 8.0;
        let outer = h * 0.5;
        let corners = if n == 1 {
            [outer; 4]
        } else if i == 0 {
            [outer, inner, inner, outer]
        } else if i + 1 == n {
            [inner, outer, outer, inner]
        } else {
            [inner; 4]
        };
        let fg = if on {
            sc.on_primary
        } else {
            sc.on_surface_variant
        };
        let show_label = !growing || on || opt.icon.is_none();
        let show_icon = opt.icon.is_some() && (growing || show_icons_every);
        let mut b = row()
            .key(format!("{key}.{}", opt.key))
            .role("tab")
            .label(opt.label.clone())
            .checked(on)
            .focusable(true)
            .w(room * weights[i] / total_w)
            .h(h)
            .px(6.0)
            .gap(6.0)
            .center()
            .corners(corners)
            .fill(if on {
                Color::TRANSPARENT
            } else {
                sc.surface_container
            })
            .press_scale(0.96)
            .motion(springs::fast_spatial())
            .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                if sc.haptics {
                    tx.haptic(Haptic::Selection);
                }
                on_select(s, i);
            });
        if show_icon && let Some(ic) = opt.icon {
            b = b.child(lucide(ic, 18.0, fg));
        }
        if show_label {
            b = b.child(text(opt.label).sp(ty::LABEL_LARGE).color(fg).truncate());
        }
        if let Some(badge) = opt.badge.filter(|b| *b > 0) {
            b = b.child(
                el().px(5.0)
                    .min_w(18.0)
                    .radius(9.0)
                    .fill(sc.accent.base)
                    .center()
                    .child(text(format!("{badge}")).sp(ty::LABEL_SMALL).color(sc.card)),
            );
        }
        r = r.child(b);
    }
    el().key(key.to_string()).w(width).h(h).child(pill).child(r)
}

/// `Button.kt` variants.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Filled,
    Tonal,
    Outlined,
    Ghost,
}

pub fn button(
    sc: Scheme,
    key: impl Into<String>,
    label: impl Into<String>,
    icon: Option<Icon>,
    kind: ButtonKind,
) -> El {
    let l: String = label.into();
    let (bg, fg) = match kind {
        ButtonKind::Filled => (sc.primary, sc.on_primary),
        ButtonKind::Tonal => (sc.secondary_container, sc.on_secondary_container),
        // M3 `OutlinedButton` labels in onSurfaceVariant; `TextButton` in primary.
        ButtonKind::Outlined => (Color::TRANSPARENT, sc.on_surface_variant),
        ButtonKind::Ghost => (Color::TRANSPARENT, sc.primary),
    };
    // `ButtonSize.Md`: 44dp min height, 20×10dp padding, 8dp gap; M3 `labelLarge`; the pressed
    // state layer is the content colour at 10%.
    let pressed = if bg == Color::TRANSPARENT {
        fg.alpha(0.10)
    } else {
        bg.mix(fg, 0.10)
    };
    let mut b = row()
        .key(key.into())
        .role("button")
        .label(l.clone())
        .focusable(true)
        .min_h(44.0)
        // M3's clickable `Surface` keeps a 48dp touch target, so the 44dp pill sits 2dp in.
        .my(2.0)
        .px(20.0)
        .py(10.0)
        .gap(8.0)
        .center()
        .radius(22.0)
        .fill(bg)
        .press_fill(pressed);
    if kind == ButtonKind::Outlined {
        b = b.border(1.0, sc.outline_variant);
    }
    if let Some(ic) = icon {
        b = b.child(lucide(ic, 18.0, fg));
    }
    b.child(text(l).sp(ty::LABEL_LARGE).color(fg))
}

/// `ButtonSize.Sm`: 40dp min height, 16×8dp padding, 6dp gap.
pub fn button_sm(
    sc: Scheme,
    key: impl Into<String>,
    label: impl Into<String>,
    icon: Option<Icon>,
    kind: ButtonKind,
) -> El {
    button(sc, key, label, icon, kind)
        .min_h(40.0)
        .my(4.0)
        .px(16.0)
        .py(8.0)
        .gap(6.0)
        .radius(20.0)
}

/// `Tile.kt`/`StatTile`: small label over a value on a tinted cell.
pub fn stat_tile(sc: Scheme, label: &str, value: String, fill: Color, corners: [f32; 4]) -> El {
    col()
        .grow(1.0)
        .shrink()
        .px(12.0)
        .py(10.0)
        .gap(2.0)
        .corners(corners)
        .fill(fill)
        .child(
            text(label.to_string())
                .sp(ty::LABEL_MEDIUM)
                .color(sc.on_surface_variant)
                .truncate(),
        )
        .child(
            text(value)
                .sp(ty::TITLE_MEDIUM_EMPH)
                .color(sc.on_surface)
                .truncate(),
        )
}

/// Corners for one of `n` cells in a connected row (outer `o`, inner `i`).
pub fn row_corners(index: usize, n: usize, o: f32, i: f32) -> [f32; 4] {
    if n <= 1 {
        [o; 4]
    } else if index == 0 {
        [o, i, i, o]
    } else if index + 1 == n {
        [i, o, o, i]
    } else {
        [i; 4]
    }
}

/// `EmptyView.kt`: grey 80dp Cookie9 badge, 32dp grey icon, centred vertically in the page.
pub fn empty_state(sc: Scheme, key: &str, icon: Icon, title: &str, body: &str) -> El {
    // `ScrollCentered`: grows into the page's free height and centres there.
    empty_view(sc, key, icon, title, body)
        .grow(1.0)
        .mb(-EMPTY_DROP.with(std::cell::Cell::get))
}

/// `EmptyView` as a plain list item (48dp above and below), where Kotlin doesn't centre it.
pub fn empty_view(sc: Scheme, key: &str, icon: Icon, title: &str, body: &str) -> El {
    let mut c = col()
        .key(key.to_string())
        .w_full()
        .py(48.0)
        .px(24.0)
        .center()
        .child(expressive_badge(
            BadgeShape::Cookie9,
            80.0,
            sc.surface_container_highest,
            lucide(icon, 32.0, sc.on_surface_variant),
        ))
        .child(
            text(title.to_string())
                .sp(ty::TITLE_LARGE_EMPH)
                .color(sc.on_surface)
                .align(Align::Center)
                .mt(24.0),
        );
    if !body.is_empty() {
        c = c.child(
            text(body.to_string())
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap()
                .align(Align::Center)
                .mt(4.0),
        );
    }
    c
}

/// Compact `EmptyView.kt` for sheets and inline sections (no tall `min_h`).
pub fn empty_state_compact(sc: Scheme, key: &str, icon: Icon, title: &str, body: &str) -> El {
    let mut c = col()
        .key(key.to_string())
        .w_full()
        .py(32.0)
        .px(24.0)
        .center()
        .child(expressive_badge(
            BadgeShape::Cookie9,
            80.0,
            sc.surface_container_highest,
            lucide(icon, 32.0, sc.on_surface_variant),
        ))
        .child(
            text(title.to_string())
                .sp(ty::TITLE_LARGE_EMPH)
                .color(sc.on_surface)
                .align(Align::Center)
                .mt(20.0),
        );
    if !body.is_empty() {
        c = c.child(
            text(body.to_string())
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap()
                .align(Align::Center)
                .mt(4.0),
        );
    }
    c
}

/// `ToneBadge.kt`: a small tonal pill label (`10.5sp` W700).
pub fn tone_badge(label: impl Into<String>, tone: Tone) -> El {
    el().px(8.0)
        .py(3.0)
        .radius(999.0)
        .fill(tone.subtle)
        .child(text(label.into()).sp(ty::TONE_BADGE).color(tone.on_subtle))
}

/// The grade colours of `GradeTone.kt`.
pub fn grade_tone(grade: &str, sc: Scheme) -> Tone {
    match grade.trim() {
        "S" => sc.success,
        "A" => sc.lab,
        "B" => sc.accent,
        "C" | "D" => sc.warning,
        "E" | "F" | "N" => sc.danger,
        _ => sc.neutral,
    }
}

/// `SectionHeader.kt`: `type.lg` (20sp, weight 700) in `onSurface`, inset 2dp, trailing 16sp muted.
pub fn section_header(sc: Scheme, title: impl Into<String>, trailing: Option<String>) -> El {
    let trailing_el = trailing.map(|t| text(t).sp(ty::TITLE_SMALL).color(sc.on_surface_variant));
    section_header_el(sc, title, trailing_el)
}

/// `SectionHeader.kt` at its real `type.lg` line box (20sp × 1.75), for lists that space their
/// items the Kotlin way (8dp) instead of absorbing the shorter box in wider gaps.
pub fn section_header_lg(sc: Scheme, title: impl Into<String>, trailing: Option<String>) -> El {
    let mut r = row()
        .w_full()
        .px(2.0)
        .pt(16.0)
        .pb(10.0)
        .gap(8.0)
        .justify_between()
        .center_y()
        .child(
            text(title.into())
                .sp(ty::SECTION_LG)
                .color(sc.on_surface)
                .truncate()
                .shrink()
                .min_w(0.0),
        );
    if let Some(t) = trailing {
        r = r.child(text(t).sp(ty::TITLE_SMALL).color(sc.on_surface_variant));
    }
    r
}

/// `SectionHeader.kt` with a custom trailing element (e.g. pill, button, or count).
pub fn section_header_el(sc: Scheme, title: impl Into<String>, trailing: Option<El>) -> El {
    let mut r = row()
        .w_full()
        .px(2.0)
        .pt(12.0)
        .pb(4.0)
        .gap(8.0)
        .justify_between()
        .center_y()
        .child(
            text(title.into())
                .sp(ty::TITLE_LARGE_EMPH)
                .color(sc.on_surface)
                .truncate()
                .shrink()
                .min_w(0.0),
        );
    if let Some(t) = trailing {
        r = r.child(t);
    }
    r
}

/// Extended `GroupItem.kt` supporting disabled 50% dimming, lit primary icon box (14dp corner vs
/// 20dp), and tone-colored title matching Kotlin's `GroupItem`.
#[allow(clippy::too_many_arguments)]
pub fn group_item_row_ex(
    sc: Scheme,
    key: impl Into<String>,
    title: impl Into<String>,
    sub: Option<String>,
    icon: Icon,
    tone: Option<Tone>,
    lit: bool,
    enabled: bool,
    trailing: Option<El>,
) -> El {
    let title_s = title.into();
    let label_s = match &sub {
        Some(d) if !d.is_empty() => format!("{title_s}, {d}"),
        _ => title_s.clone(),
    };
    let (icon_bg, icon_fg, title_fg) = if lit {
        (sc.primary, sc.on_primary, sc.on_surface)
    } else if let Some(t) = tone {
        (t.subtle, t.on_subtle, t.on_subtle)
    } else {
        (
            sc.secondary_container,
            sc.on_secondary_container,
            sc.on_surface,
        )
    };
    let icon_radius = if lit { 14.0 } else { 20.0 };
    let mut labels = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(text(title_s).sp(ty::BODY_LARGE).color(title_fg).wrap());
    if let Some(d) = sub
        && !d.is_empty()
    {
        labels = labels.child(
            text(d)
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
        );
    }
    let mut r = row()
        .key(key.into())
        .role("button")
        .label(label_s)
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(14.0)
        .center_y()
        .child(
            el().size(40.0, 40.0)
                .radius(icon_radius)
                .fill(icon_bg)
                .center()
                .motion(springs::default_spatial())
                .child(lucide(icon, 20.0, icon_fg)),
        )
        .child(labels);
    if let Some(tr) = trailing {
        r = r.child(tr);
    }
    if !enabled {
        r = r.opacity(0.5);
    }
    r
}

/// `UpdatedLine.kt` / `UpdatedFooter`: relative freshness caption at bottom of pages,
/// with an inline animated M3 `LoadingIndicator` when `refreshing` is true.
pub fn updated_footer(sc: Scheme, updated_ms: Option<i64>, now_ms: i64) -> El {
    updated_footer_live(sc, updated_ms, now_ms, false)
}

pub fn updated_footer_live(
    sc: Scheme,
    updated_ms: Option<i64>,
    now_ms: i64,
    refreshing: bool,
) -> El {
    if !refreshing && !updated_ms.is_some_and(|v| v > 0) {
        return el();
    }
    let label = if refreshing {
        "Updating…".to_string()
    } else {
        let at = updated_ms.unwrap_or(0);
        let diff_s = ((now_ms - at) / 1000).max(0);
        let ago = if diff_s < 60 {
            "just now".to_string()
        } else if diff_s < 3600 {
            format!("{}m ago", diff_s / 60)
        } else if diff_s < 86_400 {
            format!("{}h ago", diff_s / 3600)
        } else {
            format!("{}d ago", diff_s / 86_400)
        };
        format!("Updated {ago}")
    };
    let mut r = row().w_full().pt(8.0).pb(4.0).gap(6.0).center();
    if refreshing {
        r = r.child(loading_indicator(18.0, sc.accent.base));
    }
    r.child(
        text(label)
            .sp(ty::LABEL_MEDIUM)
            .color(sc.on_surface_variant.alpha(0.75)),
    )
}

// ---------------------------------------------------------------------------------------------
// Material 3 Expressive GPU-animated loading & progress primitives (`LoadingIndicator`,
// `PullToRefreshDefaults.LoadingIndicator`, `LinearWavyProgressIndicator`,
// `CircularWavyProgressIndicator`, pulsing `Skeleton`).
// All run natively on the GPU via `ElementShader::with_clock()` (zero CPU ticks / rebuilds).

const LOADING_INDICATOR_WGSL: &str = r#"
fn out_linear(rgb: vec3<f32>, alpha: f32) -> vec4<f32> {
    let a = clamp(alpha, 0.0, 1.0);
    if (u_rune.srgb_blend != 0u) {
        return vec4<f32>(rune_linear_to_srgb(rgb) * a, a);
    }
    return vec4<f32>(rgb * a, a);
}

fn sd_pentagon(p: vec2<f32>, rad: f32) -> f32 {
    let k = vec3<f32>(0.809016994, 0.587785252, 0.726542528);
    var q = vec2<f32>(abs(p.x), -p.y);
    q = q - 2.0 * min(dot(vec2<f32>(-k.x, k.y), q), 0.0) * vec2<f32>(-k.x, k.y);
    q = q - 2.0 * min(dot(vec2<f32>(k.x, k.y), q), 0.0) * vec2<f32>(k.x, k.y);
    q = q - vec2<f32>(clamp(q.x, -rad * k.z, rad * k.z), rad);
    return length(q) * sign(q.y);
}

fn m3_shape_sdf(q: vec2<f32>, idx: i32) -> f32 {
    let r = length(q);
    let a = atan2(q.y, q.x);
    if (idx == 0) {
        // SoftBurst (10 soft rounded petals)
        return r - (0.71 + 0.14 * cos(10.0 * a) + 0.025 * cos(20.0 * a));
    }
    if (idx == 1) {
        // Cookie9Sided (9 scalloped lobes)
        return r - (0.77 + 0.105 * cos(9.0 * a));
    }
    if (idx == 2) {
        // Rounded Pentagon
        return sd_pentagon(q, 0.62) - 0.22;
    }
    if (idx == 3) {
        // Pill (stadium capsule)
        return length(vec2<f32>(max(abs(q.x) - 0.34, 0.0), q.y)) - 0.48;
    }
    if (idx == 4) {
        // Sunny (8-lobe flower)
        return r - (0.74 + 0.13 * cos(8.0 * a) + 0.02 * cos(16.0 * a));
    }
    if (idx == 5) {
        // Cookie4Sided (4-lobe clover)
        return r - (0.73 + 0.145 * cos(4.0 * a) - 0.02 * cos(8.0 * a));
    }
    // Oval (plump ellipse)
    return (length(q * vec2<f32>(0.96, 1.32)) - 0.84) / 1.15;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let col = vec4<f32>(rune_param(0u), rune_param(1u), rune_param(2u), rune_param(3u));
    let mode_progress = rune_param(4u);
    let p = (in.uv - vec2<f32>(0.5)) * 2.0;

    var idx0: i32 = 0;
    var morph_t: f32 = 0.0;
    var rot: f32 = 0.0;
    var scale_pop: f32 = 1.0;

    if (mode_progress < 0.0) {
        let step_dur = 0.65;
        let t_total = max(u_rune.time, 0.0) / step_dur;
        let step_f = floor(t_total);
        let frac = fract(t_total);
        // Material 3 Expressive underdamped spring response per morph step.
        let spring_val = 1.0 - exp(-7.2 * frac) * (cos(9.2 * frac) + 0.78 * sin(9.2 * frac));
        idx0 = i32(step_f) % 7;
        morph_t = clamp(spring_val, 0.0, 1.0);
        rot = (step_f + spring_val) * 1.5707963 + max(u_rune.time, 0.0) * 0.85;
        scale_pop = 1.0 + 0.04 * sin(frac * 3.14159265) * exp(-2.5 * frac);
    } else {
        let prog = clamp(mode_progress, 0.0, 1.0);
        let t_total = prog * 1.5;
        let step_f = floor(t_total);
        let frac = fract(t_total);
        idx0 = i32(step_f) % 7;
        morph_t = frac * frac * (3.0 - 2.0 * frac);
        rot = prog * 3.6;
        scale_pop = 0.72 + 0.28 * prog;
    }

    let idx1 = (idx0 + 1) % 7;
    let c = cos(rot);
    let s = sin(rot);
    let q = vec2<f32>(p.x * c + p.y * s, -p.x * s + p.y * c) / max(scale_pop, 0.1);

    let d0 = m3_shape_sdf(q, idx0);
    let d1 = m3_shape_sdf(q, idx1);
    let d = mix(d0, d1, morph_t);
    let aa = 2.4 / max(min(u_rune.pixel_size.x, u_rune.pixel_size.y), 1.0);
    let cov = 1.0 - smoothstep(-aa, aa, d);
    return out_linear(col.rgb, col.a * cov);
}
"#;

const WAVY_PROGRESS_WGSL: &str = r#"
fn out_linear(rgb: vec3<f32>, alpha: f32) -> vec4<f32> {
    let a = clamp(alpha, 0.0, 1.0);
    if (u_rune.srgb_blend != 0u) {
        return vec4<f32>(rune_linear_to_srgb(rgb) * a, a);
    }
    return vec4<f32>(rgb * a, a);
}

fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - clamp(t, 0.0, 1.0);
    return 1.0 - u * u * u;
}

fn ease_in_out_cubic(t: f32) -> f32 {
    let x = clamp(t, 0.0, 1.0);
    if (x < 0.5) {
        return 4.0 * x * x * x;
    }
    let u = -2.0 * x + 2.0;
    return 1.0 - (u * u * u) * 0.5;
}

fn sd_wave_seg(pos: vec2<f32>, x0: f32, x1: f32, cy: f32, amp: f32, k: f32, phase: f32, r: f32) -> f32 {
    if (x1 <= x0 + 0.25) {
        return 1e5;
    }
    let cx = clamp(pos.x, x0, x1);
    let arg = (cx - phase) * k;
    let wy = cy + amp * sin(arg);
    let dx = pos.x - cx;
    let dy = pos.y - wy;
    if (abs(dx) > 0.0001) {
        return length(vec2<f32>(dx, dy)) - r;
    }
    let slope = amp * k * cos(arg);
    return abs(dy) / sqrt(1.0 + slope * slope) - r;
}

fn sd_flat_seg(pos: vec2<f32>, x0: f32, x1: f32, cy: f32, r: f32) -> f32 {
    if (x1 <= x0 + 0.25) {
        return 1e5;
    }
    let cx = clamp(pos.x, x0, x1);
    return length(vec2<f32>(pos.x - cx, pos.y - cy)) - r;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let fg_col = vec4<f32>(rune_param(0u), rune_param(1u), rune_param(2u), rune_param(3u));
    let bg_col = vec4<f32>(rune_param(4u), rune_param(5u), rune_param(6u), rune_param(7u));
    let prog = rune_param(8u);

    let w = max(u_rune.size.x, 1.0);
    let h = max(u_rune.size.y, 1.0);
    let pos = in.uv * vec2<f32>(w, h);
    let cy = h * 0.5;
    let r = 2.0;
    let amp = 2.4;
    let k = 6.2831853 / 38.0;
    let phase = max(u_rune.time, 0.0) * 42.0;
    let aa = 1.25 / max(u_rune.scale, 1.0);

    var d_fg: f32 = 1e5;
    var d_bg: f32 = 1e5;

    if (prog >= 0.0) {
        let f = clamp(prog, 0.0, 1.0);
        let split = r + (w - 2.0 * r) * f;
        if (f > 0.004) {
            d_fg = sd_wave_seg(pos, r, split, cy, amp, k, phase, r);
        }
        if (split + 6.0 < w - r) {
            d_bg = sd_flat_seg(pos, split + 6.0, w - r, cy, r);
        }
        if (f < 0.985) {
            let d_stop = length(pos - vec2<f32>(w - r, cy)) - r;
            d_fg = min(d_fg, d_stop);
        }
    } else {
        d_bg = sd_flat_seg(pos, r, w - r, cy, r);
        let cyc = fract(max(u_rune.time, 0.0) / 1.8);
        let h1 = ease_out_cubic(cyc / 0.65);
        let t1 = ease_in_out_cubic((cyc - 0.18) / 0.65);
        let x1_start = r + (w - 2.0 * r) * t1;
        let x1_end = r + (w - 2.0 * r) * h1;
        d_fg = min(d_fg, sd_wave_seg(pos, x1_start, x1_end, cy, amp, k, phase, r));

        let h2 = ease_out_cubic((cyc - 0.50) / 0.46);
        let t2 = ease_in_out_cubic((cyc - 0.68) / 0.32);
        let x2_start = r + (w - 2.0 * r) * t2;
        let x2_end = r + (w - 2.0 * r) * h2;
        d_fg = min(d_fg, sd_wave_seg(pos, x2_start, x2_end, cy, amp, k, phase, r));
    }

    let cov_t = (1.0 - smoothstep(-aa, aa, d_bg)) * bg_col.a;
    let cov_a = (1.0 - smoothstep(-aa, aa, d_fg)) * fg_col.a;
    let out_a = cov_a + cov_t * (1.0 - cov_a);
    if (out_a <= 0.0001) {
        return vec4<f32>(0.0);
    }
    let out_rgb = (fg_col.rgb * cov_a + bg_col.rgb * cov_t * (1.0 - cov_a)) / out_a;
    return out_linear(out_rgb, out_a);
}
"#;

const CIRCULAR_WAVY_WGSL: &str = r#"
fn out_linear(rgb: vec3<f32>, alpha: f32) -> vec4<f32> {
    let a = clamp(alpha, 0.0, 1.0);
    if (u_rune.srgb_blend != 0u) {
        return vec4<f32>(rune_linear_to_srgb(rgb) * a, a);
    }
    return vec4<f32>(rgb * a, a);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let fg_col = vec4<f32>(rune_param(0u), rune_param(1u), rune_param(2u), rune_param(3u));
    let bg_col = vec4<f32>(rune_param(4u), rune_param(5u), rune_param(6u), rune_param(7u));
    let prog = clamp(rune_param(8u), 0.0, 1.0);
    let stroke = max(rune_param(9u), 2.0);

    let sz = min(u_rune.size.x, u_rune.size.y);
    let pos = (in.uv - vec2<f32>(0.5)) * u_rune.size;
    let r_len = length(pos);
    let half_stroke = stroke * 0.5;
    let amp = 2.0;
    let base_r = max(sz * 0.5 - half_stroke - amp - 1.5, 4.0);
    let tau = 6.2831853;
    let a_raw = atan2(pos.x, -pos.y);
    let theta = select(a_raw + tau, a_raw, a_raw >= 0.0);
    let aa = 1.25 / max(u_rune.scale, 1.0);

    let phase = max(u_rune.time, 0.0) * 3.8;
    let waves = 10.0;
    let r_wave = base_r + amp * sin(theta * waves - phase);
    let end_theta = prog * tau;
    let gap = select(0.16, 0.0, prog >= 0.99 || prog <= 0.01);

    var d_fg: f32 = 1e5;
    if (prog > 0.005) {
        if (theta <= end_theta || prog >= 0.995) {
            d_fg = abs(r_len - r_wave) - half_stroke;
        }
        if (prog < 0.995) {
            let r0 = base_r + amp * sin(-phase);
            let p0 = vec2<f32>(0.0, -r0);
            let r1 = base_r + amp * sin(end_theta * waves - phase);
            let p1 = vec2<f32>(sin(end_theta) * r1, -cos(end_theta) * r1);
            d_fg = min(d_fg, min(length(pos - p0), length(pos - p1)) - half_stroke);
        }
    }

    var d_bg: f32 = 1e5;
    if (prog < 0.98) {
        let t_start = end_theta + gap;
        let t_end = tau - gap;
        if (t_end > t_start + 0.05) {
            if (theta >= t_start && theta <= t_end) {
                d_bg = abs(r_len - base_r) - half_stroke;
            }
            let ps = vec2<f32>(sin(t_start) * base_r, -cos(t_start) * base_r);
            let pe = vec2<f32>(sin(t_end) * base_r, -cos(t_end) * base_r);
            d_bg = min(d_bg, min(length(pos - ps), length(pos - pe)) - half_stroke);
        }
    }

    let cov_t = (1.0 - smoothstep(-aa, aa, d_bg)) * bg_col.a;
    let cov_a = (1.0 - smoothstep(-aa, aa, d_fg)) * fg_col.a;
    let out_a = cov_a + cov_t * (1.0 - cov_a);
    if (out_a <= 0.0001) {
        return vec4<f32>(0.0);
    }
    let out_rgb = (fg_col.rgb * cov_a + bg_col.rgb * cov_t * (1.0 - cov_a)) / out_a;
    return out_linear(out_rgb, out_a);
}
"#;

const SKELETON_PULSE_WGSL: &str = r#"
fn out_linear(rgb: vec3<f32>, alpha: f32) -> vec4<f32> {
    let a = clamp(alpha, 0.0, 1.0);
    if (u_rune.srgb_blend != 0u) {
        return vec4<f32>(rune_linear_to_srgb(rgb) * a, a);
    }
    return vec4<f32>(rgb * a, a);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let lo = vec4<f32>(rune_param(0u), rune_param(1u), rune_param(2u), rune_param(3u));
    let hi = vec4<f32>(rune_param(4u), rune_param(5u), rune_param(6u), rune_param(7u));
    // Matches `Skeleton.kt`: `tween(1100), RepeatMode.Reverse`
    let pulse = 0.5 - 0.5 * cos(max(u_rune.time, 0.0) * 3.14159265 / 1.1);
    let c = mix(lo, hi, pulse);
    return out_linear(c.rgb, c.a);
}
"#;

pub fn loading_indicator_spec() -> &'static rune::ShaderSpec {
    static SPEC: std::sync::OnceLock<rune::ShaderSpec> = std::sync::OnceLock::new();
    SPEC.get_or_init(|| rune::ShaderSpec::new(LOADING_INDICATOR_WGSL))
}

pub fn wavy_progress_spec() -> &'static rune::ShaderSpec {
    static SPEC: std::sync::OnceLock<rune::ShaderSpec> = std::sync::OnceLock::new();
    SPEC.get_or_init(|| rune::ShaderSpec::new(WAVY_PROGRESS_WGSL))
}

pub fn circular_wavy_spec() -> &'static rune::ShaderSpec {
    static SPEC: std::sync::OnceLock<rune::ShaderSpec> = std::sync::OnceLock::new();
    SPEC.get_or_init(|| rune::ShaderSpec::new(CIRCULAR_WAVY_WGSL))
}

pub fn skeleton_pulse_spec() -> &'static rune::ShaderSpec {
    static SPEC: std::sync::OnceLock<rune::ShaderSpec> = std::sync::OnceLock::new();
    SPEC.get_or_init(|| rune::ShaderSpec::new(SKELETON_PULSE_WGSL))
}

/// Material 3 Expressive `LoadingIndicator`: continuously rotating & morphing rounded polygons
/// (`SoftBurst` -> `Cookie9` -> `Pentagon` -> `Pill` -> `Sunny` -> `Cookie4` -> `Oval`).
pub fn loading_indicator(size: f32, color: Color) -> El {
    el().size(size, size).shader(
        rune::ElementShader::new(loading_indicator_spec())
            .with_clock()
            .uniform_color(color)
            .uniform_f32(-1.0),
    )
}

/// Material 3 Expressive `PullToRefreshDefaults.LoadingIndicator` / `ContainedLoadingIndicator`:
/// elevated `surfaceContainerHigh` circular container housing the morphing `LoadingIndicator`.
pub fn contained_loading_indicator(size: f32, container: Color, color: Color, dark: bool) -> El {
    el().size(size, size)
        .radius(size * 0.5)
        .fill(container)
        .shadow(
            3.0,
            10.0,
            Color::BLACK.alpha(if dark { 0.34 } else { 0.14 }),
        )
        .center()
        .child(loading_indicator(size * 0.72, color))
}

/// Pull-to-refresh indicator driven directly by a `Live<f32>` pull fraction (`0..1`) before
/// release, morphing & rotating under the user's finger with zero view rebuilds.
pub fn pull_loading_indicator(
    size: f32,
    container: Color,
    color: Color,
    dark: bool,
    progress: &rune::Live<f32>,
) -> El {
    let inner_sz = size * 0.72;
    el().size(size, size)
        .radius(size * 0.5)
        .fill(container)
        .shadow(
            3.0,
            10.0,
            Color::BLACK.alpha(if dark { 0.34 } else { 0.14 }),
        )
        .center()
        .child(
            el().size(inner_sz, inner_sz).shader(
                rune::ElementShader::new(loading_indicator_spec())
                    .uniform_color(color)
                    .live_f32(progress),
            ),
        )
}

/// Material 3 Expressive `LinearWavyProgressIndicator` (determinate `Some(0..1)` or indeterminate `None`).
pub fn wavy_progress_bar(
    key: impl Into<String>,
    progress: Option<f32>,
    track: Color,
    active: Color,
) -> El {
    el().key(key.into()).w_full().h(10.0).shader(
        rune::ElementShader::new(wavy_progress_spec())
            .with_clock()
            .uniform_color(active)
            .uniform_color(track)
            .uniform_f32(progress.unwrap_or(-1.0)),
    )
}

/// Material 3 Expressive `CircularWavyProgressIndicator` (`PlannerView.kt`: CGPA ring).
pub fn circular_wavy_progress(
    size: f32,
    stroke: f32,
    frac: f32,
    track: Color,
    active: Color,
) -> El {
    el().size(size, size).shader(
        rune::ElementShader::new(circular_wavy_spec())
            .with_clock()
            .uniform_color(active)
            .uniform_color(track)
            .uniform_f32(frac.clamp(0.0, 1.0))
            .uniform_f32(stroke),
    )
}

/// `Skeleton.kt`: rounded placeholder block pulsing smoothly between `surfaceContainerHigh`
/// and `surfaceContainerHighest` over 1100ms on the GPU.
pub fn skeleton_box(sc: Scheme, w: f32, h: f32, r: f32) -> El {
    let base = el()
        .h(h)
        .radius(r)
        .clip_rounded(r)
        .fill(sc.surface_container_high)
        .shader(
            rune::ElementShader::new(skeleton_pulse_spec())
                .with_clock()
                .uniform_color(sc.surface_container_high)
                .uniform_color(sc.surface_container_highest),
        );
    if w > 0.0 { base.w(w) } else { base.w_full() }
}

/// `SkeletonList.kt`: stack of placeholder cards (`44dp` icon + 2 text lines) while a page fetches.
pub fn skeleton_list(sc: Scheme, count: usize) -> El {
    let mut stack = col().w_full().gap(12.0);
    for i in 0..count {
        stack = stack.child(
            row()
                .key(format!("skeleton-{i}"))
                .w_full()
                .min_h(96.0)
                .padding(16.0)
                .gap(12.0)
                .center_y()
                .radius(24.0)
                .fill(sc.card)
                .child(skeleton_box(sc, 44.0, 44.0, 14.0))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(8.0)
                        .child(skeleton_box(sc, 180.0, 14.0, 7.0))
                        .child(skeleton_box(sc, 110.0, 11.0, 5.5)),
                ),
        );
    }
    stack
}

/// `ProblemBanner.kt`: compact inline warning/error strip with Retry button when cached data exists.
pub fn problem_banner(
    sc: Scheme,
    msg: impl Into<String>,
    on_retry: impl Fn(&mut crate::state::AppState) + 'static,
) -> El {
    row()
        .key("problem-banner")
        .w_full()
        .px(14.0)
        .py(12.0)
        .gap(10.0)
        .center_y()
        .radius(18.0)
        .fill(sc.warning.subtle)
        .child(lucide(Icon::TriangleAlert, 18.0, sc.warning.on_subtle))
        .child(
            text(msg.into())
                .sp(ty::BODY_MEDIUM)
                .color(sc.warning.on_subtle)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
        .child(
            el().key("problem-banner-retry")
                .role("button")
                .label("Retry")
                .focusable(true)
                .px(12.0)
                .py(7.0)
                .radius(12.0)
                .fill(sc.warning.base)
                .press_scale(0.95)
                .on_press(on_retry)
                .child(text("Retry").sp(ty::LABEL_LARGE_EMPH).color(sc.background)),
        )
}

/// `ProblemView.kt`: full-page error state with Cookie9 badge and Retry CTA.
pub fn problem_view(
    sc: Scheme,
    key: &str,
    title: &str,
    msg: impl Into<String>,
    on_retry: impl Fn(&mut crate::state::AppState) + 'static,
) -> El {
    empty_state(sc, key, Icon::TriangleAlert, title, &msg.into()).child(
        button(
            sc,
            format!("{key}.retry"),
            "Try again",
            Some(Icon::RefreshCw),
            ButtonKind::Filled,
        )
        .mt(8.0)
        .on_press(on_retry),
    )
}

/// `RegnoPill.kt`: filled accent copyable registration-number pill badge (34dp tall).
pub fn regno_pill(sc: Scheme, regno: impl Into<String>, key: impl Into<String>) -> El {
    let reg = regno.into();
    let copy_val = reg.clone();
    // `AppPalette.onAccent`: onPrimary in light, surface in dark.
    let on_accent = if sc.dark { sc.surface } else { sc.on_primary };
    row()
        .key(key.into())
        .role("button")
        .label(format!("Copy {reg}"))
        .focusable(true)
        .h(34.0)
        .px(13.0)
        .gap(7.0)
        .center_y()
        .radius(999.0)
        .fill(sc.accent.base)
        .press_scale(0.95)
        .on_press(move |s: &mut crate::state::AppState| {
            s.copy_text(&copy_val, "Registration number copied");
        })
        .child(
            text(reg)
                .sp(ty::nums(ty::LABEL_LARGE_EMPH))
                .color(on_accent),
        )
        .child(lucide(Icon::Copy, 14.0, on_accent))
}

/// `Toast.kt`: floating bottom-docked status pill with optional CTA button & swipe-to-dismiss.
pub fn toast_banner(
    sc: Scheme,
    title: impl Into<String>,
    subtitle: Option<&str>,
    tone: Tone,
    action_label: Option<&str>,
    drag_x: f32,
) -> El {
    let mut content = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
        text(title.into())
            .sp(ty::LABEL_LARGE_EMPH)
            .color(tone.on_subtle)
            .wrap(),
    );
    if let Some(sub) = subtitle
        && !sub.is_empty()
    {
        content = content.child(
            text(sub.to_string())
                .sp(ty::BODY_SMALL)
                .color(tone.on_subtle.alpha(0.85))
                .wrap(),
        );
    }
    let mut card = row()
        .key("toast-banner")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(10.0)
        .center_y()
        .radius(20.0)
        .fill(tone.subtle)
        .border(1.0, tone.base.alpha(0.35))
        .shadow(
            4.0,
            16.0,
            Color::BLACK.alpha(if sc.dark { 0.40 } else { 0.14 }),
        )
        .offset(drag_x, 0.0)
        .opacity((1.0 - (drag_x.abs() / 160.0)).clamp(0.25, 1.0))
        .on_drag(|s: &mut crate::state::AppState, d, _| match d.phase {
            rune::Phase::Down | rune::Phase::Move => {
                s.toast_drag_x = d.dx;
            }
            rune::Phase::Up => {
                let dismiss =
                    !d.cancelled() && (d.dx.abs() > 72.0 || d.velocity()[0].abs() > 420.0);
                s.toast_drag_x = 0.0;
                if dismiss {
                    s.toast = None;
                }
            }
        })
        .child(lucide(Icon::Info, 18.0, tone.on_subtle))
        .child(content);
    if let Some(lbl) = action_label {
        card = card.child(
            el().key("toast-action")
                .role("button")
                .label(lbl.to_string())
                .px(12.0)
                .py(6.0)
                .radius(999.0)
                .fill(tone.base)
                .focusable(true)
                .press_scale(0.94)
                .on_press(|s: &mut crate::state::AppState| s.run_toast_action())
                .child(
                    text(lbl.to_string())
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(if sc.dark { sc.on_primary } else { Color::WHITE }),
                ),
        );
    }
    card.child(
        el().key("toast-dismiss")
            .role("button")
            .label("Dismiss")
            .size(28.0, 28.0)
            .radius(14.0)
            .center()
            .focusable(true)
            .on_press(|s: &mut crate::state::AppState| {
                s.toast = None;
                s.toast_drag_x = 0.0;
            })
            .child(lucide(Icon::X, 15.0, tone.on_subtle)),
    )
}

/// `AppDialog.kt`: Material 3 Expressive modal dialog overlay (`28dp` corners).
pub fn modal_dialog(
    sc: Scheme,
    key: &'static str,
    icon: Option<Icon>,
    icon_tone: Tone,
    title: impl Into<String>,
    body: El,
    actions: El,
) -> El {
    let scrim = Color::BLACK.alpha(if sc.dark { 0.60 } else { 0.36 });
    let mut card = col()
        .key(key)
        .role("dialog")
        .w_full()
        .max_w(348.0)
        .padding(24.0)
        .gap(14.0)
        .radius(28.0)
        .fill(sc.surface_container_high)
        .border(1.0, sc.outline_variant.alpha(0.35))
        .shadow(8.0, 28.0, Color::BLACK.alpha(0.32))
        .motion(springs::push_spatial())
        .transition(Transition::opacity());
    if let Some(ic) = icon {
        card = card.child(row().w_full().center().child(expressive_badge(
            BadgeShape::Cookie9,
            52.0,
            icon_tone.subtle,
            lucide(ic, 24.0, icon_tone.on_subtle),
        )));
    }
    card = card
        .child(
            text(title.into())
                .sp(ty::HEADLINE_SMALL_EMPH)
                .color(sc.on_surface)
                .wrap(),
        )
        .child(body)
        .child(actions);

    el().key("dialog-backdrop")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(scrim)
        .px(24.0)
        .center()
        .child(
            el().key("dialog-scrim-tap")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .on_press(|s: &mut crate::state::AppState| s.close_dialog()),
        )
        .child(card)
}
