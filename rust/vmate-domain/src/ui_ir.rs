//! The UI a Luau screen or theme describes, as flat data: [`UiFrame`] patches down to the shell,
//! [`UiEvent`]s back up, [`HostEffect`]s for the host to run, and [`DrawRecipe`]s it draws natively.
//! `scripts/engine.d.luau` is the script's side of the same names.
//!
//! Nodes sit in an arena keyed by `u32`, and only [`UiOp::Children`] holds edges, so no type here is
//! recursive. Sizes, colours and spacing are roles (`Gap`, `Tone`, `TextStyle`): the shell resolves
//! them against the student's theme.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::ser::{self, Serializer};
use serde::{Deserialize, Serialize};

/// Nodes in one frame.
pub const MAX_UI_NODES: usize = 1_500;
/// Nodes from the root to the deepest leaf, both counted.
pub const MAX_UI_DEPTH: usize = 24;
/// UTF-8 bytes in any one string of a node.
pub const MAX_UI_TEXT_BYTES: usize = 2_000;
/// Entries in any one list a node carries itself (choices, chart points, calendar days).
pub const MAX_UI_ITEMS: usize = 512;
/// Layers in one [`DrawRecipe`].
pub const MAX_DRAW_LAYERS: usize = 64;
/// Points in one [`DrawRecipe`], over all its layers (see [`DrawOp::points`]).
pub const MAX_DRAW_POINTS: usize = 512;
/// Animations on one layer: one per [`AnimProp`].
pub const MAX_DRAW_ANIMS: usize = 6;

const fn one() -> f64 {
    1.0
}

/// Every icon the shell draws, sorted: the Lucide names `iconNamed` in
/// `design/src/vitapmate/ui/ScriptRenderer.kt` knows, and `Icon` in `scripts/engine.d.luau`.
/// Lowering refuses any other, as the shell would draw it as a plain dot.
pub const KNOWN_ICONS: &[&str] = &[
    "arrow-down",
    "arrow-down-right",
    "arrow-left",
    "arrow-left-right",
    "arrow-right",
    "arrow-up",
    "arrow-up-down",
    "arrow-up-right",
    "at-sign",
    "award",
    "badge-check",
    "ban",
    "banknote",
    "bed",
    "bed-double",
    "bell",
    "bell-off",
    "bell-ring",
    "book",
    "book-open",
    "book-open-check",
    "book-open-text",
    "book-x",
    "bookmark",
    "bookmark-plus",
    "bot",
    "briefcase",
    "bug",
    "building",
    "building-2",
    "bus",
    "cake",
    "calculator",
    "calendar",
    "calendar-check",
    "calendar-clock",
    "calendar-days",
    "calendar-minus",
    "calendar-off",
    "calendar-plus",
    "calendar-range",
    "calendar-x",
    "camera",
    "car",
    "chart-column",
    "chart-line",
    "chart-pie",
    "check",
    "check-check",
    "chevron-down",
    "chevron-left",
    "chevron-right",
    "chevron-up",
    "chevrons-down",
    "chevrons-up-down",
    "circle",
    "circle-alert",
    "circle-check",
    "circle-dot",
    "circle-minus",
    "circle-pause",
    "circle-user",
    "circle-x",
    "clipboard",
    "clipboard-list",
    "clock",
    "cloud",
    "cloud-download",
    "cloud-off",
    "cloud-rain",
    "code-xml",
    "coffee",
    "columns-3",
    "construction",
    "contact",
    "cookie",
    "copy",
    "crown",
    "database",
    "door-open",
    "dot",
    "download",
    "dumbbell",
    "ellipsis",
    "ellipsis-vertical",
    "external-link",
    "eye",
    "eye-off",
    "file",
    "file-braces",
    "file-code",
    "file-plus",
    "file-spreadsheet",
    "file-text",
    "file-x",
    "files",
    "fingerprint-pattern",
    "flag",
    "flame",
    "flask-conical",
    "folder-archive",
    "folder-down",
    "folder-open",
    "footprints",
    "forward",
    "funnel",
    "gauge",
    "gift",
    "github",
    "globe",
    "graduation-cap",
    "grip-vertical",
    "hash",
    "heart",
    "history",
    "hourglass",
    "house",
    "id-card",
    "image",
    "image-plus",
    "inbox",
    "indian-rupee",
    "info",
    "instagram",
    "key-round",
    "key-square",
    "keyboard",
    "languages",
    "laptop",
    "layers",
    "layout-grid",
    "leaf",
    "library",
    "lightbulb",
    "link",
    "list",
    "list-todo",
    "locate-fixed",
    "lock",
    "lock-keyhole",
    "log-in",
    "log-out",
    "luggage",
    "mail",
    "mail-check",
    "map-pin",
    "medal",
    "megaphone",
    "message-circle",
    "message-square",
    "message-square-text",
    "microscope",
    "minimize-2",
    "minus",
    "monitor",
    "moon",
    "music",
    "network",
    "notebook-pen",
    "package",
    "palette",
    "panel-bottom",
    "paperclip",
    "party-popper",
    "pause",
    "pen-line",
    "pencil",
    "pencil-line",
    "percent",
    "phone",
    "pin",
    "pizza",
    "plane",
    "play",
    "plus",
    "pointer",
    "presentation",
    "printer",
    "puzzle",
    "qr-code",
    "radio",
    "receipt",
    "refresh-ccw",
    "refresh-cw",
    "repeat",
    "reply",
    "rocket",
    "rotate-ccw",
    "rotate-cw",
    "route",
    "save",
    "scale",
    "scan",
    "scan-face",
    "school",
    "search",
    "send-horizontal",
    "server",
    "server-crash",
    "settings",
    "shapes",
    "share",
    "share-2",
    "sheet",
    "shield",
    "shield-check",
    "shield-x",
    "sigma",
    "signature",
    "sliders-horizontal",
    "smartphone",
    "smile",
    "snowflake",
    "soup",
    "sparkles",
    "split",
    "square-activity",
    "square-check-big",
    "star",
    "stethoscope",
    "sun",
    "sun-medium",
    "sun-moon",
    "sunrise",
    "sunset",
    "tag",
    "target",
    "thermometer",
    "thumbs-down",
    "thumbs-up",
    "ticket",
    "timer",
    "timer-off",
    "trash",
    "trash-2",
    "trending-down",
    "trending-up",
    "triangle-alert",
    "trophy",
    "umbrella",
    "undo-2",
    "unlink",
    "unplug",
    "user",
    "user-check",
    "user-plus",
    "user-round",
    "user-x",
    "users",
    "utensils",
    "utensils-crossed",
    "vibrate",
    "volleyball",
    "wallet",
    "wallpaper",
    "wand-sparkles",
    "wifi",
    "wrench",
    "x",
    "zap",
    "zoom-in",
];

/// True for a name in [`KNOWN_ICONS`].
pub fn is_known_icon(name: &str) -> bool {
    KNOWN_ICONS.binary_search(&name).is_ok()
}

// --- vocabulary ---------------------------------------------------------------------------------

/// One entry of a string map.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct Kv {
    pub key: String,
    pub value: String,
}

/// A colour role of `AppTheme.tones`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum Tone {
    #[default]
    Neutral,
    /// Live or selected.
    Accent,
    Success,
    Warning,
    Danger,
    /// Lab sessions, as against theory.
    Lab,
    /// Grey for what has no state yet, as a class not posted: an outline on a raised fill.
    Quiet,
}

/// A step of the `Space` scale.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum Gap {
    None,
    Xs,
    #[default]
    Sm,
    Md,
    Lg,
    Xl,
    Xxl,
}

/// A Material 3 type role, from `MaterialTheme.typography`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum TextStyle {
    DisplayLarge,
    DisplayMedium,
    DisplaySmall,
    HeadlineLarge,
    HeadlineMedium,
    HeadlineSmall,
    TitleLarge,
    TitleMedium,
    TitleSmall,
    BodyLarge,
    #[default]
    BodyMedium,
    BodySmall,
    LabelLarge,
    LabelMedium,
    LabelSmall,
}

/// Where children sit across their row or column.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum UiAlign {
    #[default]
    Start,
    Center,
    End,
}

/// What a hero header says before its words do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum HeroMood {
    /// A quiet card.
    #[default]
    Calm,
    /// The accent fill with the theme's watermark.
    Live,
    Celebrate,
    Caution,
    Urgent,
}

/// `ButtonVariant`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ButtonStyle {
    #[default]
    Primary,
    Tonal,
    Outline,
    Ghost,
    Danger,
}

/// `IconActionKind`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum IconButtonStyle {
    #[default]
    Plain,
    Tonal,
    Outline,
    Filled,
}

/// `ActionPhase`: what a button's action is doing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum UiPhase {
    #[default]
    Idle,
    Busy,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum CourseKind {
    Theory,
    Lab,
    Project,
}

/// The keyboard a text field opens. Passwords have none: they never reach a script.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum InputKind {
    #[default]
    Text,
    Number,
    Email,
    Phone,
    Search,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ChartKind {
    /// A trend that draws itself in, as the GPA trend.
    Line,
    Bars,
    /// One bar split by share, with a legend, as the grade mix.
    Stack,
}

/// `Haptics`. Switches, pickers and pulls already make their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum HapticStyle {
    Tick,
    Confirm,
    Reject,
    Threshold,
    LongPress,
    Open,
}

/// The list in More a screen is under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ScreenGroup {
    Academics,
    Campus,
    Tools,
    /// In no list: only its route opens it.
    Hidden,
}

/// A part the shell owns outright; a script only says where it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum NativeSlotKind {
    SemesterPicker,
    InsightsHint,
    InviteOnly,
    DownloadFolder,
    /// `arg`: the employee id.
    FacultySheet,
}

/// Which part of its parent a child fills. Only parents that say so have slots besides `Content`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum UiSlot {
    #[default]
    Content,
    /// Before the title, in place of the icon.
    Lead,
    /// At the title's end; a page's are its top bar actions.
    Trailing,
    /// Under the text: an empty state's button, a callout's links.
    Below,
}

/// What an interaction sends back to the screen's `update`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct UiAction {
    pub name: String,
    /// Which item, when one name serves many.
    pub arg: Option<String>,
}

// --- metadata -----------------------------------------------------------------------------------

/// A scripted screen as More, Settings and the nav bar list it (the shell's `Feature`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ScreenMeta {
    /// Stable: its route, settings key and log source.
    pub id: String,
    pub title: String,
    pub icon: String,
    pub group: ScreenGroup,
    /// Ascending within `group`.
    #[serde(default)]
    pub order: i32,
    /// Opens for one item, with `ScreenCtx.item`.
    #[serde(default)]
    pub detail: bool,
    /// Draws its own bars and insets, and is never a tab.
    #[serde(default)]
    pub full_screen: bool,
}

/// One slider a theme offers in Theme Studio (`ThemeParam`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ThemeParamSpec {
    pub key: String,
    pub label: String,
    pub default_value: f64,
    pub min: f64,
    pub max: f64,
    #[serde(default)]
    pub unit: String,
}

/// Where the student left one of those sliders.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ThemeParamVal {
    pub key: String,
    pub value: f64,
}

/// A scripted theme as Theme Studio lists it (`DesignPreset`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ThemeMeta {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub tagline: String,
    pub badge: Option<String>,
    #[serde(default)]
    pub params: Vec<ThemeParamSpec>,
}

/// A screen's script failed; its last good frame stays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ScriptUiError {
    pub mount_id: u64,
    pub screen: String,
    /// For the student.
    pub message: String,
    /// Script path, line and stack, for the Inspector.
    pub trace: Option<String>,
}

// --- frames -------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ScriptPagePhase {
    #[default]
    Loading,
    Ready,
    Failed,
    Paused,
    CacheOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ScriptPageStatus {
    pub page: String,
    pub phase: ScriptPagePhase,
    pub updated_at_ms: Option<i64>,
    pub refreshing: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
}

/// The tree of one mounted screen, or what changed in it. `base_rev` 0: the whole tree, replacing
/// any before it. Otherwise a patch that applies only on top of revision `base_rev`; a shell holding
/// another one asks for the whole tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct UiFrame {
    pub mount_id: u64,
    pub rev: u32,
    pub base_rev: u32,
    pub root: u32,
    /// In any order: a frame applies as one.
    pub ops: Vec<UiOp>,
    #[serde(default)]
    pub page_statuses: Vec<ScriptPageStatus>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
#[expect(
    clippy::large_enum_variant,
    reason = "BoltFFI requires the node inline in the wire operation"
)]
pub enum UiOp {
    /// Adds node `id`, or replaces its content and keeps its children.
    Put { id: u32, node: UiNode },
    /// All of `id`'s children, in order.
    Children { id: u32, ids: Vec<u32> },
    /// Drops `id`. Its children are dropped by their own ops.
    Remove { id: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct UiNode {
    /// The node's identity among its siblings, unique unless empty. An empty key means "by
    /// position"; [`UiNodeKind::children_need_keys`] parents take none.
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub slot: UiSlot,
    /// Takes the room its siblings leave (`Modifier.weight(1f)`).
    #[serde(default)]
    pub grow: bool,
    /// Room kept around the node, in place of the inset the shell would give it.
    #[serde(default)]
    pub pad: Option<UiPad>,
    /// Its share of a row's or column's room beside other growing siblings; implies `grow`.
    pub share: Option<f64>,
    /// The box it is drawn in, inside `pad`.
    pub frame: Option<UiBox>,
    pub kind: UiNodeKind,
}

/// Room around a node, in dp: the exact spacing a native screen uses, where [`Gap`]'s steps don't
/// reach. On a `lazy_list` it is the room inside the scroll, around its rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct UiPad {
    pub start: f64,
    pub top: f64,
    pub end: f64,
    pub bottom: f64,
}

impl UiPad {
    /// The most room a script may ask for on a side.
    pub const MAX: f64 = 64.0;
}

/// One choice of a [`UiNodeKind::ConnectedChoice`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct UiOption {
    pub id: String,
    pub label: String,
    pub icon: Option<String>,
    /// A count on the button; 0 shows none.
    #[serde(default)]
    pub badge: u32,
}

/// One span of a [`UiNodeKind::SpanBar`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct BarSpan {
    pub from: f64,
    pub to: f64,
    /// How much of it is filled, 0 to 1.
    #[serde(default = "one")]
    pub fill: f64,
    #[serde(default)]
    pub tone: Tone,
}

/// One marked day of a [`UiNodeKind::MonthGrid`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct MonthCell {
    /// Days since 1970-01-01, India.
    pub day: i32,
    /// Neighbours of one tone join into a band; `None` leaves the day plain.
    pub tone: Option<Tone>,
    /// Read out with the date.
    pub label: Option<String>,
}

/// One day of a [`UiNodeKind::WeekStrip`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct WeekCell {
    /// Days since 1970-01-01, India.
    pub day: i32,
    /// How many classes; 0 fades a free day.
    #[serde(default)]
    pub count: u32,
    /// An exam that day.
    #[serde(default)]
    pub marked: bool,
}

/// A positioned interval. Times are local minutes since midnight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct TimeBlock {
    pub start: i32,
    pub end: i32,
    pub title: String,
    pub subtitle: String,
    pub value: String,
    pub caption: String,
    pub tone: Tone,
    pub prefix: Option<String>,
    pub icon: Option<String>,
    /// Read out, in place of "title, start, value".
    #[serde(default)]
    pub label: Option<String>,
    pub on_press: UiAction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct TimeColumn {
    pub day: i32,
    pub label: String,
    pub note: Option<String>,
    pub blocks: Vec<TimeBlock>,
}

/// A font weight, over a text style's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum TextWeight {
    Regular,
    Medium,
    SemiBold,
    Bold,
    ExtraBold,
}

/// A rounded shape's corners, from the theme's scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum Corner {
    Large,
    ExtraLarge,
    ExtraLargeIncreased,
}

/// A run of a [`UiNodeKind::Text`]: its own weight, tone, size and spacing over the text's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct TextRun {
    pub text: String,
    pub weight: Option<TextWeight>,
    pub tone: Option<Tone>,
    /// The tone's deep shade, as on its own tint, in place of its base.
    #[serde(default)]
    pub deep: bool,
    /// In sp, 6 to 96.
    pub size: Option<f64>,
    /// Letter spacing in sp, -8 to 8.
    pub tracking: Option<f64>,
}

/// What fills a [`UiBox`]. The neutral fills are the theme's surfaces; `Veil` is the colour
/// written around it at 12%; `Ink` is that colour itself, and what is in it is written in the fill
/// around it, so a chip or medallion turns over on a solid card; `Tonal` and `Faded` are a tonal
/// control's fill, live and off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum BoxFill {
    Card,
    Surface,
    Low,
    Container,
    High,
    Highest,
    Veil,
    Ink,
    Accent,
    Tonal,
    Faded,
}

/// A box's outline, from the theme's shapes: its corner scale, the cookie, and its badges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum BoxShape {
    Pill,
    Small,
    Medium,
    Large,
    LargeIncreased,
    ExtraLarge,
    ExtraLargeIncreased,
    Tile,
    Card,
    Dialog,
    Cookie,
    HeroBadge,
    IconBadge,
}

/// The box any node can be drawn in: a fill (a neutral surface, or a `tone`'s tint, or its base
/// when `solid`) in a shape, a size, room inside (`inset`), and a press. What is in it is written
/// in the fill's own ink. In a [`Joined`] row or column, a box without a shape takes its place's.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct UiBox {
    pub fill: Option<BoxFill>,
    pub tone: Option<Tone>,
    #[serde(default)]
    pub solid: bool,
    pub shape: Option<BoxShape>,
    pub inset: Option<UiPad>,
    /// In dp, up to [`UiBox::MAX`].
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub min_height: Option<f64>,
    /// Centres what is in it, which then is only as big as itself.
    #[serde(default)]
    pub center: bool,
    pub on_press: Option<UiAction>,
    /// Read out for the press.
    pub label: Option<String>,
    /// An outline in the tone, as an open slot beside filled ones.
    pub border: Option<Tone>,
}

impl UiBox {
    /// The largest side a script may give a box.
    pub const MAX: f64 = 480.0;
}

/// A row or column whose children's boxes meet, as a connected button group: its ends round by
/// `outer` dp, the seams between by `inner`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct Joined {
    pub outer: f64,
    pub inner: f64,
}

/// One day of a [`UiNodeKind::DayGrid`]: toned, with up to four marks or a badge under it, and
/// a corner text or icon at its top end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct DayCell {
    pub day: i32,
    pub tone: Option<Tone>,
    #[serde(default)]
    pub marks: Vec<Tone>,
    pub badge: Option<String>,
    pub corner: Option<String>,
    pub icon: Option<String>,
    /// Read out, and the press's label.
    pub label: Option<String>,
    pub on_press: Option<UiAction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum TimePhase {
    Done,
    Now,
    Next,
    Later,
}

/// One value of a [`UiNodeKind::Chart`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ChartPoint {
    pub label: String,
    pub value: f64,
    #[serde(default)]
    pub tone: Tone,
}

/// What a node draws, each by the component of `design/src/vitapmate/ui/` it names. Children are in
/// [`UiOp::Children`]. Icons are Lucide names in kebab case (`"book-open"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum UiNodeKind {
    // Structure and paging
    /// `PageScaffold`, the root of a screen. It follows `pages`: skeleton while loading, the
    /// problem when nothing is saved, a toast when a refresh fails. Lowering puts `page`, the one
    /// whose status leads, first in `pages`, and sets it to the first of `pages` when left out.
    Page {
        page: Option<String>,
        #[serde(default)]
        pages: Vec<String>,
        #[serde(default)]
        pull_to_refresh: bool,
        /// The semester picker above it, which stays while the page loads or fails.
        #[serde(default)]
        semester: bool,
    },
    /// A `LazyColumn` that clears the nav bar.
    LazyList {
        #[serde(default)]
        gap: Gap,
    },
    Column {
        #[serde(default)]
        gap: Gap,
        /// An exact gap in dp, 0 to 64, over `gap`.
        space: Option<f64>,
        joined: Option<Joined>,
        #[serde(default)]
        align: UiAlign,
        /// Read out for the whole, in place of its children's own.
        label: Option<String>,
    },
    /// A `Row`, or a `FlowRow` when it wraps.
    Row {
        #[serde(default)]
        gap: Gap,
        /// An exact gap in dp, 0 to 64, over `gap`.
        space: Option<f64>,
        joined: Option<Joined>,
        #[serde(default)]
        align: UiAlign,
        #[serde(default)]
        wrap: bool,
        /// Scrolls sideways when its children do not fit, in place of wrapping.
        #[serde(default)]
        scrolls: bool,
        /// As a column's.
        label: Option<String>,
    },
    /// `SectionCard`.
    SectionCard {
        title: Option<String>,
        subtitle: Option<String>,
        on_press: Option<UiAction>,
        /// As a column's.
        label: Option<String>,
    },
    /// `SectionHeader`.
    SectionHeader {
        title: String,
        /// Stays on top while its section scrolls, as a direct child of a list.
        #[serde(default)]
        sticky: bool,
    },
    /// `ListGroup`: a `GroupItem` child is a row of it, any other child sits in a `GroupSegment`.
    ListGroup {
        title: Option<String>,
        title_end: Option<String>,
        footer: Option<String>,
    },
    /// `rememberSyncedPager` and a `HorizontalPager`: one child a page, `selected` by key.
    Pager {
        selected: String,
        on_select: Option<UiAction>,
    },
    /// `AnimatedVisibility`: children that fold away while not `open`.
    Reveal {
        open: bool,
    },

    // Data display
    Text {
        /// Empty with `runs`.
        #[serde(default)]
        text: String,
        #[serde(default)]
        style: TextStyle,
        /// `None`: the text colour. `Neutral`: muted.
        tone: Option<Tone>,
        #[serde(default)]
        emphasized: bool,
        #[serde(default)]
        align: UiAlign,
        max_lines: Option<u32>,
        /// A search query to mark in the text (`HighlightedText`).
        highlight: Option<String>,
        /// Digits that roll to a new value (`RollingText`).
        #[serde(default)]
        roll: bool,
        /// Read out as a heading.
        #[serde(default)]
        heading: bool,
        /// Tabular figures, so digits line up (`nums()`). `None` is on; turn it off for prose,
        /// where the font's tabular spaces would widen it.
        nums: Option<bool>,
        /// The colour's opacity, 0 to 1: a secondary line on a tinted card is 0.82.
        alpha: Option<f64>,
        /// The tone's deep shade, as on its own tint, in place of its base.
        #[serde(default)]
        deep: bool,
        /// A weight over the style's own.
        weight: Option<TextWeight>,
        /// Size and letter spacing in sp over the style's, 6 to 96 and -8 to 8, and line height as
        /// a multiple of the size, 0.5 to 3.
        size: Option<f64>,
        tracking: Option<f64>,
        leading: Option<f64>,
        /// Pieces in their own weight, tone or size, in place of `text`.
        #[serde(default)]
        runs: Vec<TextRun>,
    },
    /// An `Icon`, on an `IconCircle` when `circle`.
    Icon {
        icon: String,
        tone: Option<Tone>,
        #[serde(default)]
        circle: bool,
        /// Read out; `None` for decoration.
        label: Option<String>,
        /// In dp, 8 to 64; 16 when `None`.
        size: Option<f64>,
    },
    /// `ToneBadge`, or `StatusChip` for a state with `chip`.
    Badge {
        label: String,
        #[serde(default)]
        tone: Tone,
        icon: Option<String>,
        #[serde(default)]
        solid: bool,
        #[serde(default)]
        chip: bool,
        /// Large animated numeric badge. Takes precedence over chip and icon.
        #[serde(default)]
        status: bool,
        /// Turned over: filled with the ink around it and written in the fill around it.
        #[serde(default)]
        inverse: bool,
    },
    /// `KindChip`.
    KindChip {
        course: CourseKind,
        /// Over its tint, as on a tinted card.
        fill: Option<BoxFill>,
    },
    /// `StatTile`.
    StatTile {
        value: String,
        label: String,
        tone: Option<Tone>,
        icon: Option<String>,
    },
    /// `Tile`.
    Tile {
        title: String,
        text: String,
        icon: String,
        #[serde(default)]
        primary: bool,
        on_press: Option<UiAction>,
    },
    /// `GroupItem`, with `Lead`, `Trailing` and `Below` slots.
    GroupItem {
        title: String,
        supporting: Option<String>,
        icon: Option<String>,
        tone: Option<Tone>,
        /// `TrailingValue`.
        value: Option<String>,
        #[serde(default)]
        chevron: bool,
        /// Lights the icon, for a row whose setting is on.
        #[serde(default)]
        on: bool,
        #[serde(default)]
        highlight: bool,
        #[serde(default)]
        disabled: bool,
        /// A long press copies `value`.
        #[serde(default)]
        copy: bool,
        /// `value` is masked until tapped.
        #[serde(default)]
        secret: bool,
        on_press: Option<UiAction>,
    },
    /// `InfoRow`.
    InfoRow {
        icon: String,
        text: String,
        label: Option<String>,
        #[serde(default)]
        tone: Tone,
        /// What its copy button copies; `None` has no button.
        copy: Option<String>,
        on_press: Option<UiAction>,
    },
    /// `Callout`, with a `Below` slot.
    Callout {
        icon: String,
        text: String,
        title: Option<String>,
        #[serde(default)]
        tone: Tone,
    },
    /// A header with `Modifier.heroCookie`.
    Hero {
        title: String,
        subtitle: Option<String>,
        #[serde(default)]
        mood: HeroMood,
    },
    /// `EmptyState`, with a `Below` slot.
    EmptyState {
        icon: String,
        title: String,
        message: Option<String>,
    },
    /// `UpdatedLine` at `updated_at` (unix seconds), or the page's own `UpdatedFooter`.
    UpdatedLine {
        updated_at: Option<i64>,
        #[serde(default)]
        refreshing: bool,
    },

    // Controls and forms
    /// `Button`, or `ActionButton` once `phase` leaves `Idle`.
    Button {
        label: String,
        #[serde(default)]
        style: ButtonStyle,
        icon: Option<String>,
        #[serde(default)]
        small: bool,
        #[serde(default)]
        disabled: bool,
        #[serde(default)]
        phase: UiPhase,
        busy_label: Option<String>,
        done_label: Option<String>,
        on_press: UiAction,
    },
    /// `IconAction`.
    IconButton {
        icon: String,
        /// Read out.
        label: String,
        #[serde(default)]
        style: IconButtonStyle,
        #[serde(default)]
        disabled: bool,
        /// A 24 dp icon, as a top bar's own; a new icon turns in.
        #[serde(default)]
        large: bool,
        on_press: UiAction,
    },
    /// `ChoiceChip`.
    ChoiceChip {
        label: String,
        selected: bool,
        icon: Option<String>,
        #[serde(default)]
        disabled: bool,
        on_press: UiAction,
    },
    /// `ConnectedChoice`.
    ConnectedChoice {
        options: Vec<UiOption>,
        selected: String,
        #[serde(default)]
        icon_only: bool,
        /// Only the selected button shows its label when they do not all fit.
        #[serde(default)]
        label_on_selected: bool,
        /// The key of a pager in this frame whose swipe the pill follows, frame by frame.
        pager: Option<String>,
        on_select: UiAction,
    },
    /// `AppSwitch`.
    Toggle {
        /// Read out.
        label: String,
        on: bool,
        #[serde(default)]
        disabled: bool,
        on_change: UiAction,
    },
    /// `AppSlider`. Sends its value once the finger lifts.
    Slider {
        /// Read out.
        label: String,
        value: f64,
        min: f64,
        max: f64,
        /// Snaps to multiples of this from `min`.
        step: Option<f64>,
        #[serde(default)]
        disabled: bool,
        on_change: UiAction,
    },
    /// `Stepper`: minus, the number, plus.
    Stepper {
        label: String,
        value: i32,
        min: i32,
        max: i32,
        on_change: UiAction,
    },
    /// A text field on `rememberSyncedTextFieldState`.
    TextField {
        label: String,
        value: String,
        placeholder: Option<String>,
        #[serde(default)]
        input: InputKind,
        #[serde(default)]
        multiline: bool,
        error: Option<String>,
        max_chars: Option<u32>,
        #[serde(default)]
        disabled: bool,
        on_change: UiAction,
    },
    /// A field that opens `DayPicker`. Days since 1970-01-01, India.
    DayPicker {
        label: String,
        day: Option<i32>,
        first: i32,
        last: i32,
        error: Option<String>,
        on_pick: UiAction,
    },

    // Overlays and native slots
    /// `AppSheet`: open while in the tree.
    Sheet {
        title: Option<String>,
        /// Also stops half way up.
        #[serde(default)]
        half_stop: bool,
        /// Nine tenths of the screen high on the page's own colour, with a slim handle, as a
        /// detail sheet whose children lay themselves out.
        #[serde(default)]
        tall: bool,
        on_dismiss: UiAction,
    },
    NativeSlot {
        slot: NativeSlotKind,
        arg: Option<String>,
        /// Sent when the student closes a part that can close, as the faculty sheet.
        on_dismiss: Option<UiAction>,
    },

    // Drawn and animated natively at the display's rate, without calling the script
    /// `ProgressBar`, with the attendance line's `threshold` and `marker`. All from 0 to 1.
    ProgressBar {
        value: f64,
        #[serde(default)]
        tone: Tone,
        threshold: Option<f64>,
        /// Where it was before.
        marker: Option<f64>,
        /// Read out.
        label: Option<String>,
        /// In dp, 2 to 32; 6 when `None`.
        height: Option<f64>,
        /// A track of the ink around it, as on a tinted card.
        #[serde(default)]
        veil: bool,
        /// Written under the threshold.
        threshold_label: Option<String>,
        /// A live line in the ink around it, from `from_ms` to `to_ms` (Unix ms) over `value`.
        from_ms: Option<i64>,
        to_ms: Option<i64>,
    },
    /// `Pips`.
    Pips {
        filled: u32,
        total: u32,
    },
    /// Spans on one track, itself `from` to `to`: a day's classes, a course's weights.
    SpanBar {
        spans: Vec<BarSpan>,
        from: f64,
        to: f64,
        /// The track is today in minutes since midnight: draws the time now and fills up to it.
        #[serde(default)]
        clock: bool,
        /// Read out.
        label: Option<String>,
    },
    /// A month of days; today is marked by itself.
    MonthGrid {
        /// Its first day, since 1970-01-01, India.
        first: i32,
        cells: Vec<MonthCell>,
        selected: Option<i32>,
        on_select: Option<UiAction>,
    },
    /// A week of days with one pill that slides.
    WeekStrip {
        days: Vec<WeekCell>,
        on_previous: Option<UiAction>,
        on_next: Option<UiAction>,
        selected: i32,
        /// As [`UiNodeKind::ConnectedChoice`]'s.
        pager: Option<String>,
        on_select: UiAction,
    },
    /// Counts down to `at_ms` (unix ms) each second.
    Countdown {
        at_ms: i64,
        /// "until it ends", not "until it starts".
        #[serde(default)]
        ends: bool,
        /// Sent once, on reaching it.
        on_reached: Option<UiAction>,
    },
    Chart {
        chart: ChartKind,
        points: Vec<ChartPoint>,
        /// The axis's ends; `None` fits the points.
        min: Option<f64>,
        max: Option<f64>,
        /// Read out in place of the values.
        label: Option<String>,
    },
    /// Equal cells of a value over its key. A lone cell with no value reads as one sentence; among
    /// others, a cell with no value shows its key as an alert in `tone`.
    MetricStrip {
        metrics: Vec<Kv>,
    },
    TimeGrid {
        columns: Vec<TimeColumn>,
    },
    TimelineGap {
        icon: String,
        label: String,
        hint: String,
        #[serde(default)]
        active: bool,
        #[serde(default)]
        done: bool,
    },
    FactGrid {
        #[serde(default)]
        split_last: bool,
    },
    TimelineRow {
        block: TimeBlock,
        phase: TimePhase,
        minute: Option<i32>,
        first: bool,
        last: bool,
        muted: bool,
        /// No length or countdown under the times, as once the row says how it went.
        #[serde(default)]
        quiet: bool,
    },
    Panel {
        tone: Option<Tone>,
        #[serde(default)]
        solid: bool,
        #[serde(default)]
        gap: Gap,
        /// Its corners: a card's own when unset.
        corner: Option<Corner>,
        /// Untoned, one step above what it is on, as a box in a sheet.
        #[serde(default)]
        raised: bool,
        on_press: Option<UiAction>,
    },
    Medallion {
        tone: Option<Tone>,
        value: String,
        caption: String,
        #[serde(default)]
        large: bool,
        /// Read out, in place of "value, caption".
        label: Option<String>,
        /// Over the tone or the surface; `Ink` turns it over on a solid card.
        fill: Option<BoxFill>,
    },
    RingLabel {
        #[serde(default)]
        centered: bool,
        value: f64,
        label: String,
        hint: Option<String>,
        tone: Tone,
        #[serde(default)]
        backed: bool,
        /// Read out as one, in place of the label and hint.
        said: Option<String>,
    },
    /// A circle filled `value` (0 to 1) round in the tone: `size` dp across, `stroke` thick, on the
    /// tone's tint, or a grey track when `grey`.
    Ring {
        value: f64,
        tone: Tone,
        size: Option<f64>,
        stroke: Option<f64>,
        #[serde(default)]
        grey: bool,
    },
    /// One month of days under weekday initials, sliding when `first` changes. A record (the
    /// default) dims weekends and rings today; `pick` outlines only the listed days, which can be
    /// pressed, and fades the rest; `square` gives rounded squares for pills.
    DayGrid {
        /// Days since 1970-01-01 of the month's first.
        first: i32,
        cells: Vec<DayCell>,
        #[serde(default)]
        pick: bool,
        #[serde(default)]
        square: bool,
    },
    /// A hairline across, `faint` on a card.
    Divider {
        #[serde(default)]
        faint: bool,
    },
    /// Empty room, `size` dp high in a column and as wide in a row: a native screen's `Spacer`.
    Spacer {
        size: f64,
    },
    /// A canvas as wide as its parent, `aspect` times as wide as it is high.
    Draw {
        recipe: DrawRecipe,
        aspect: f64,
        /// What the recipe's `Progress` animations read; the shell animates to a new one.
        #[serde(default)]
        progress: f64,
        /// Read out; `None` for decoration.
        label: Option<String>,
        on_press: Option<UiAction>,
    },
}

impl UiNodeKind {
    /// True for parents whose children come and go, so identity by position would move a child's
    /// state (scroll, focus, animation) to its neighbour.
    pub const fn children_need_keys(&self) -> bool {
        matches!(self, Self::LazyList { .. } | Self::Pager { .. })
    }

    /// Every icon the node names, to check against [`KNOWN_ICONS`].
    pub fn icons(&self) -> Vec<&str> {
        match self {
            Self::Icon { icon, .. }
            | Self::Tile { icon, .. }
            | Self::TimelineGap { icon, .. }
            | Self::InfoRow { icon, .. }
            | Self::Callout { icon, .. }
            | Self::EmptyState { icon, .. }
            | Self::IconButton { icon, .. } => vec![icon],
            Self::DayGrid { cells, .. } => cells.iter().filter_map(|c| c.icon.as_deref()).collect(),
            Self::TimeGrid { columns } => columns
                .iter()
                .flat_map(|c| &c.blocks)
                .filter_map(|b| b.icon.as_deref())
                .collect(),
            Self::TimelineRow { block, .. } => block.icon.as_deref().into_iter().collect(),
            Self::Badge { icon, .. }
            | Self::StatTile { icon, .. }
            | Self::GroupItem { icon, .. }
            | Self::Button { icon, .. }
            | Self::ChoiceChip { icon, .. } => icon.iter().map(String::as_str).collect(),
            Self::ConnectedChoice { options, .. } => {
                options.iter().filter_map(|o| o.icon.as_deref()).collect()
            }
            _ => Vec::new(),
        }
    }
}

// --- events and effects -------------------------------------------------------------------------

/// What the student did, for the screen's `update`. `action` is the node's own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum UiEvent {
    Action {
        action: UiAction,
    },
    Text {
        action: UiAction,
        value: String,
    },
    /// A slider, stepper or day.
    Number {
        action: UiAction,
        value: f64,
    },
    Toggle {
        action: UiAction,
        on: bool,
    },
    /// A choice or page, by its id or key.
    Select {
        action: UiAction,
        id: String,
    },
    /// Pulled to refresh a page that watches none.
    Refresh,
    /// A [`HostEffect`] with an `id` ended. `error` is for the student.
    EffectDone {
        id: String,
        ok: bool,
        error: Option<String>,
    },
}

/// A script setting's value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum SettingValue {
    Bool { on: bool },
    Number { value: f64 },
    Text { value: String },
}

/// What a screen asks the host to do. The host decides: it may refuse, or ask the student first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum HostEffect {
    RefreshPage {
        page: String,
        #[serde(default)]
        args: Vec<Kv>,
    },
    WatchPage {
        page: String,
        #[serde(default)]
        args: Vec<Kv>,
    },
    UnwatchPage {
        page: String,
        #[serde(default)]
        args: Vec<Kv>,
    },
    /// Toggle local pending OD for a saved absence. The host verifies it against the open history.
    TogglePending {
        day: i32,
        index: Option<u32>,
    },
    SetSetting {
        key: String,
        value: SettingValue,
    },
    OpenDetail {
        screen: String,
        item: String,
        title: String,
    },
    OpenRoute {
        route: String,
    },
    /// `https`, `mailto` and `tel` only.
    OpenUrl {
        url: String,
    },
    Copy {
        text: String,
    },
    Toast {
        title: String,
        #[serde(default)]
        message: String,
        #[serde(default)]
        tone: Tone,
    },
    Haptic {
        style: HapticStyle,
    },
    /// A VTOP write. The host shows `summary` and sends only what the student confirms there;
    /// [`UiEvent::EffectDone`] comes once VTOP has answered.
    ProposeWrite {
        id: String,
        /// The write's name in the pack.
        write: String,
        title: String,
        summary: Vec<Kv>,
        fields: Vec<Kv>,
    },
    /// Saves a VTOP file to the student's download folder.
    DownloadFile {
        id: String,
        /// Path on VTOP, without the host.
        path: String,
        name: String,
    },
}

// --- themes and drawing -------------------------------------------------------------------------

/// A colour role of the theme in use, for drawing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum DrawColor {
    #[default]
    Primary,
    OnPrimary,
    Accent,
    Success,
    Warning,
    Danger,
    Lab,
    Surface,
    Card,
    OnSurface,
    Muted,
    Outline,
    Shadow,
}

/// A line's thickness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum DrawStroke {
    Hairline,
    Thin,
    Medium,
    Bold,
}

/// What a layer's lengths are in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum DrawUnit {
    /// 0 to 1 of the canvas, as [`DrawOp`] says.
    #[default]
    Canvas,
    /// Density-independent pixels, whatever the canvas's size: positions, sizes, radii, and how
    /// fast particles drift, in dp a second. A negative `x` or `y` counts in from the right or
    /// bottom edge, so `-16` is 16 dp from it.
    Dp,
}

/// How an outline is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum DrawDash {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

/// A point, 0 to 1 across and down the canvas, or dp in a [`DrawUnit::Dp`] layer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct DrawPoint {
    pub x: f64,
    pub y: f64,
}

/// One stop of a [`DrawOp::Gradient`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct DrawStop {
    pub at: f64,
    pub color: DrawColor,
    #[serde(default = "one")]
    pub alpha: f64,
}

/// One shape. Positions, widths and heights are 0 to 1 of the canvas; radii, `corner` and `size`
/// are 0 to 1 of its shorter side; angles are degrees clockwise. A [`DrawUnit::Dp`] layer has them
/// all in dp instead.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum DrawOp {
    Line {
        from: DrawPoint,
        to: DrawPoint,
    },
    Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        #[serde(default)]
        corner: f64,
    },
    Circle {
        x: f64,
        y: f64,
        r: f64,
    },
    Path {
        points: Vec<DrawPoint>,
        #[serde(default)]
        closed: bool,
        /// Curves through the points.
        #[serde(default)]
        smooth: bool,
    },
    /// A square grid of dots, `columns` across.
    DotGrid {
        columns: u32,
        r: f64,
        /// Dots this many dp apart, whatever the canvas's size; `columns` then caps them across.
        pitch_dp: Option<f64>,
    },
    /// `count` parallel lines, evenly over the canvas.
    Lines {
        count: u32,
        #[serde(default)]
        angle: f64,
        /// Lines this many dp apart, whatever the canvas's size; `count` then caps them.
        pitch_dp: Option<f64>,
    },
    /// Fills the canvas along `angle`, or out from its centre when `radial`.
    Gradient {
        stops: Vec<DrawStop>,
        #[serde(default)]
        angle: f64,
        #[serde(default)]
        radial: bool,
        /// A radial gradient's centre, in place of the canvas's.
        center: Option<DrawPoint>,
        /// A radial gradient's reach, in place of the farthest corner; 0 to 1 of the shorter side.
        radius: Option<f64>,
        /// A linear gradient's ends, both or neither, in place of `angle`.
        from: Option<DrawPoint>,
        to: Option<DrawPoint>,
    },
    /// Dots placed by `seed`. They drift `dx`, `dy` canvases (or dp) a second and wrap at the edges.
    Particles {
        count: u32,
        seed: u32,
        r: f64,
        #[serde(default)]
        dx: f64,
        #[serde(default)]
        dy: f64,
    },
    /// A watermark in the theme's font, centred on `x`, `y`.
    TextMark {
        text: String,
        x: f64,
        y: f64,
        size: f64,
        #[serde(default)]
        angle: f64,
    },
}

impl DrawOp {
    /// What the shape costs of [`MAX_DRAW_POINTS`]. A dot grid is one repeated tile, so only its
    /// columns count.
    pub const fn points(&self) -> usize {
        match self {
            Self::Path { points, .. } => points.len(),
            Self::Gradient { stops, .. } => stops.len(),
            Self::DotGrid { columns: n, .. }
            | Self::Lines { count: n, .. }
            | Self::Particles { count: n, .. } => *n as usize,
            Self::Line { .. } => 2,
            Self::Rect { .. } | Self::Circle { .. } | Self::TextMark { .. } => 1,
        }
    }
}

/// What an animation moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum AnimProp {
    /// Times the layer's own.
    Alpha,
    /// In canvas widths, whatever the layer's unit, so a shape drawn in dp can still cross it.
    TranslateX,
    /// In canvas heights, as `TranslateX`.
    TranslateY,
    /// About the shape's centre.
    Scale,
    /// Degrees, about the shape's centre.
    Rotate,
    /// How much of a line or path is drawn, 0 to 1.
    Trim,
}

/// What drives an animation from 0 to 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum AnimSource {
    /// Once every `period_ms`, over and over. Stands still when motion is reduced.
    Time { period_ms: u32 },
    /// The finger down on the surface, on the theme's spring.
    Press,
    /// The node's or control's own progress.
    Progress,
    /// A slider of the theme, over its range.
    Param { key: String },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum AnimCurve {
    #[default]
    Linear,
    EaseOut,
    /// There and back.
    PingPong,
    /// There and back, softly.
    Sine,
}

/// Moves `prop` between `from` and `to`, worked out natively each frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct DrawAnim {
    pub prop: AnimProp,
    pub source: AnimSource,
    pub from: f64,
    pub to: f64,
    #[serde(default)]
    pub curve: AnimCurve,
    /// Added to the source, 0 to 1, so layers do not move as one.
    #[serde(default)]
    pub phase: f64,
}

/// One shape, its paint and its animations. Gradients bring their own colours.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct DrawLayer {
    pub op: DrawOp,
    #[serde(default)]
    pub color: DrawColor,
    #[serde(default = "one")]
    pub alpha: f64,
    /// `None` fills the shape.
    pub stroke: Option<DrawStroke>,
    /// Dashes or dots along an outline: a line, an open path or a stroked shape.
    #[serde(default)]
    pub dash: DrawDash,
    #[serde(default)]
    pub unit: DrawUnit,
    #[serde(default)]
    pub anims: Vec<DrawAnim>,
}

/// Layers back to front, cached by `drawWithCache` and replayed without the script.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct DrawRecipe {
    pub layers: Vec<DrawLayer>,
}

/// What a theme's `recipe` is told of where it is drawn, so an atmosphere can stay out of the way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ThemeEnv {
    pub dark: bool,
    /// A black background, on an AMOLED screen: anything lit costs power and shows.
    pub pure_black: bool,
    /// The student has motion reduced; `Time` animations stand still anyway.
    pub reduced_motion: bool,
}

/// A colour a palette grows from: a CAM16 hue in degrees and how vivid, 0 to 1. The shell makes the
/// scheme, so contrast holds whatever a theme asks for.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ThemeSeed {
    pub hue: f64,
    pub chroma: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ThemeFont {
    #[default]
    Sans,
    Mono,
    Serif,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ThemeMotion {
    #[default]
    Expressive,
    Fluid,
    Snappy,
    Gentle,
}

/// A surface a theme can draw on: `SurfaceRole`, the nav bar and hero watermarks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ThemeSurfaceRole {
    Card,
    Panel,
    Tile,
    TilePrimary,
    Chip,
    Dialog,
    Sheet,
    Toast,
    TopBar,
    Input,
    NavBar,
    Watermark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ThemeSurface {
    pub role: ThemeSurfaceRole,
    pub recipe: DrawRecipe,
}

/// A whole theme. The scales multiply `DesignConfig`'s, which clamps them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ThemeRecipe {
    pub id: String,
    /// `None` keeps the student's palette.
    pub seed: Option<ThemeSeed>,
    /// `None` takes the seed's.
    pub accent: Option<ThemeSeed>,
    #[serde(default)]
    pub font: ThemeFont,
    #[serde(default)]
    pub motion: ThemeMotion,
    #[serde(default = "one")]
    pub corner_scale: f64,
    #[serde(default = "one")]
    pub border_scale: f64,
    #[serde(default = "one")]
    pub shadow_scale: f64,
    #[serde(default = "one")]
    pub density_scale: f64,
    /// Behind every surface of a role.
    #[serde(default)]
    pub surfaces: Vec<ThemeSurface>,
    /// Over the whole app, out of the way of touches.
    pub atmosphere: Option<DrawRecipe>,
}

// --- validation ---------------------------------------------------------------------------------

/// Why a frame or recipe was refused. `id` is a node of the frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiValidationError {
    /// `rev` does not follow `base_rev`.
    BadRevision {
        rev: u32,
        base_rev: u32,
    },
    MissingRoot {
        id: u32,
    },
    /// Two `Put`s or two `Children` for one node.
    DuplicateOp {
        id: u32,
    },
    /// A `Remove` in a whole tree, or of a node the frame also changes.
    BadRemove {
        id: u32,
    },
    /// Named as a parent or child, but not in the tree.
    UnknownNode {
        id: u32,
    },
    TooManyNodes {
        count: usize,
    },
    TooDeep {
        depth: usize,
    },
    /// `id` is on a loop, or below one.
    Cycle {
        id: u32,
    },
    /// `id` is a child twice.
    SharedNode {
        id: u32,
    },
    /// Not under the root.
    Unreachable {
        id: u32,
    },
    TextTooLong {
        id: u32,
        bytes: usize,
    },
    TooManyItems {
        id: u32,
        count: usize,
    },
    /// A NaN or infinite number.
    NotFinite {
        id: u32,
    },
    /// A child of a list or pager has no key.
    MissingKey {
        id: u32,
    },
    DuplicateKey {
        parent: u32,
        key: String,
    },
    TooManyLayers {
        count: usize,
    },
    TooManyPoints {
        count: usize,
    },
    BadLayer {
        layer: usize,
        why: &'static str,
    },
}

impl fmt::Display for UiValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadRevision { rev, base_rev } => {
                write!(f, "revision {rev} does not follow {base_rev}")
            }
            Self::MissingRoot { id } => write!(f, "root {id} is not in the tree"),
            Self::DuplicateOp { id } => write!(f, "node {id} is set twice"),
            Self::BadRemove { id } => write!(f, "node {id} cannot be removed here"),
            Self::UnknownNode { id } => write!(f, "node {id} is not in the tree"),
            Self::TooManyNodes { count } => {
                write!(f, "{count} nodes, over the limit of {MAX_UI_NODES}")
            }
            Self::TooDeep { depth } => {
                write!(f, "{depth} levels deep, over the limit of {MAX_UI_DEPTH}")
            }
            Self::Cycle { id } => write!(f, "node {id} is in a loop"),
            Self::SharedNode { id } => write!(f, "node {id} has two places"),
            Self::Unreachable { id } => write!(f, "node {id} is not under the root"),
            Self::TextTooLong { id, bytes } => write!(
                f,
                "node {id} has a string of {bytes} bytes, over the limit of {MAX_UI_TEXT_BYTES}"
            ),
            Self::TooManyItems { id, count } => write!(
                f,
                "node {id} has a list of {count}, over the limit of {MAX_UI_ITEMS}"
            ),
            Self::NotFinite { id } => write!(f, "node {id} has a number that is not finite"),
            Self::MissingKey { id } => write!(f, "node {id} is in a list and needs a key"),
            Self::DuplicateKey { parent, key } => {
                write!(f, "two children of node {parent} have the key {key:?}")
            }
            Self::TooManyLayers { count } => {
                write!(f, "{count} layers, over the limit of {MAX_DRAW_LAYERS}")
            }
            Self::TooManyPoints { count } => {
                write!(f, "{count} points, over the limit of {MAX_DRAW_POINTS}")
            }
            Self::BadLayer { layer, why } => write!(f, "layer {layer}: {why}"),
        }
    }
}

impl std::error::Error for UiValidationError {}

type Checked = Result<(), UiValidationError>;

/// Checks a frame before the shell sees it. A whole tree is checked in full. A patch is checked as
/// far as it shows: a node it only names is taken to be in the base tree, and depth counts from the
/// topmost node it mentions. So the differ validates each whole tree it renders, then sends the patch.
///
/// Linear in the frame and without recursion, as the frame is not yet trusted.
pub fn validate_frame(frame: &UiFrame) -> Checked {
    let &UiFrame {
        rev,
        base_rev,
        root,
        ref ops,
        ..
    } = frame;
    if rev <= base_rev {
        return Err(UiValidationError::BadRevision { rev, base_rev });
    }
    let whole = base_rev == 0;

    let mut nodes: BTreeMap<u32, &UiNode> = BTreeMap::new();
    let mut children: BTreeMap<u32, &[u32]> = BTreeMap::new();
    let mut removed: BTreeSet<u32> = BTreeSet::new();
    let mut edges = 0_usize;
    for op in ops {
        match op {
            UiOp::Put { id, node } => {
                if nodes.insert(*id, node).is_some() {
                    return Err(UiValidationError::DuplicateOp { id: *id });
                }
            }
            UiOp::Children { id, ids } => {
                if children.insert(*id, ids).is_some() {
                    return Err(UiValidationError::DuplicateOp { id: *id });
                }
                edges = edges.saturating_add(ids.len());
            }
            UiOp::Remove { id } => {
                if whole || !removed.insert(*id) {
                    return Err(UiValidationError::BadRemove { id: *id });
                }
            }
        }
        // A tree has fewer edges than nodes, so this bounds the walk below too.
        let count = nodes.len().max(edges);
        if count > MAX_UI_NODES {
            return Err(UiValidationError::TooManyNodes { count });
        }
    }
    if let Some(&id) = removed
        .iter()
        .find(|id| nodes.contains_key(id) || children.contains_key(id))
    {
        return Err(UiValidationError::BadRemove { id });
    }

    let known = |id: u32| nodes.contains_key(&id) || (!whole && !removed.contains(&id));
    if !known(root) {
        return Err(UiValidationError::MissingRoot { id: root });
    }
    for (&id, node) in &nodes {
        check_node(id, node)?;
    }
    for (&parent, ids) in &children {
        if let Some(&id) = [parent].iter().chain(*ids).find(|&&id| !known(id)) {
            return Err(UiValidationError::UnknownNode { id });
        }
        check_keys(parent, ids, &nodes)?;
    }
    check_shape(root, whole, &nodes, &children)
}

/// Siblings with a key have different ones, and every child of a list or pager has one.
fn check_keys(parent: u32, ids: &[u32], nodes: &BTreeMap<u32, &UiNode>) -> Checked {
    let needed = nodes
        .get(&parent)
        .is_some_and(|node| node.kind.children_need_keys());
    let mut seen = BTreeSet::new();
    for (&id, node) in ids.iter().filter_map(|id| Some((id, nodes.get(id)?))) {
        if node.key.is_empty() {
            if needed {
                return Err(UiValidationError::MissingKey { id });
            }
        } else if !seen.insert(node.key.as_str()) {
            let key = node.key.clone();
            return Err(UiValidationError::DuplicateKey { parent, key });
        }
    }
    Ok(())
}

/// One tree, not too deep: peels off nodes whose parents are all done (Kahn's algorithm), so what is
/// left over is a loop and what hangs below it.
fn check_shape(
    root: u32,
    whole: bool,
    nodes: &BTreeMap<u32, &UiNode>,
    children: &BTreeMap<u32, &[u32]>,
) -> Checked {
    let mut waiting: BTreeMap<u32, usize> = nodes
        .keys()
        .chain(children.keys())
        .map(|&id| (id, 0))
        .collect();
    let mut shared = None;
    for &id in children.values().copied().flatten() {
        let parents = waiting.entry(id).or_default();
        *parents += 1;
        if *parents > 1 {
            shared = Some(id);
        }
    }

    let mut ready: Vec<(u32, usize)> = waiting
        .iter()
        .filter(|&(_, &parents)| parents == 0)
        .map(|(&id, _)| (id, 1))
        .collect();
    let outside = ready.iter().map(|&(id, _)| id).find(|&id| id != root);
    let mut deepest = 0;
    while let Some((id, depth)) = ready.pop() {
        waiting.remove(&id);
        deepest = deepest.max(depth);
        for &child in children.get(&id).copied().unwrap_or_default() {
            if let Some(parents) = waiting.get_mut(&child) {
                *parents -= 1;
                if *parents == 0 {
                    ready.push((child, depth + 1));
                }
            }
        }
    }

    if let Some((&id, _)) = waiting.first_key_value() {
        return Err(UiValidationError::Cycle { id });
    }
    if let Some(id) = shared {
        return Err(UiValidationError::SharedNode { id });
    }
    if let Some(id) = outside.filter(|_| whole) {
        return Err(UiValidationError::Unreachable { id });
    }
    if deepest > MAX_UI_DEPTH {
        return Err(UiValidationError::TooDeep { depth: deepest });
    }
    Ok(())
}

fn check_node(id: u32, node: &UiNode) -> Checked {
    node.serialize(Limits).map_err(|excess| match excess {
        Excess::Text(bytes) => UiValidationError::TextTooLong { id, bytes },
        Excess::Items(count) => UiValidationError::TooManyItems { id, count },
        Excess::NotFinite | Excess::Other => UiValidationError::NotFinite { id },
    })?;
    match &node.kind {
        UiNodeKind::TimeGrid { columns } if columns.len() > 31 => {
            Err(UiValidationError::TooManyItems {
                id,
                count: columns.len(),
            })
        }
        // One view a pip.
        UiNodeKind::Pips { total, .. } if *total as usize > MAX_UI_ITEMS => {
            let count = *total as usize;
            Err(UiValidationError::TooManyItems { id, count })
        }
        UiNodeKind::Draw { recipe, .. } => validate_draw_recipe(recipe),
        _ => Ok(()),
    }
}

/// Checks a recipe before it is drawn: its size, and that every frame of it can be worked out.
pub fn validate_draw_recipe(recipe: &DrawRecipe) -> Checked {
    let count = recipe.layers.len();
    if count > MAX_DRAW_LAYERS {
        return Err(UiValidationError::TooManyLayers { count });
    }
    let count = recipe
        .layers
        .iter()
        .fold(0_usize, |sum, layer| sum.saturating_add(layer.op.points()));
    if count > MAX_DRAW_POINTS {
        return Err(UiValidationError::TooManyPoints { count });
    }
    for (layer, spec) in recipe.layers.iter().enumerate() {
        check_layer(spec).map_err(|why| UiValidationError::BadLayer { layer, why })?;
    }
    Ok(())
}

fn check_layer(layer: &DrawLayer) -> Result<(), &'static str> {
    layer.serialize(Limits).map_err(|excess| match excess {
        Excess::Text(_) => "its text is too long",
        Excess::Items(_) => "a list is too long",
        Excess::NotFinite | Excess::Other => "a number is not finite",
    })?;
    match &layer.op {
        DrawOp::DotGrid { columns: 0, .. } => return Err("a dot grid needs a column"),
        DrawOp::DotGrid {
            pitch_dp: Some(pitch),
            ..
        }
        | DrawOp::Lines {
            pitch_dp: Some(pitch),
            ..
        } if *pitch <= 0.0 => return Err("a pitch must be more than 0"),
        DrawOp::Gradient { stops, .. } if stops.len() < 2 => {
            return Err("a gradient needs two stops");
        }
        DrawOp::Gradient {
            radial,
            center,
            radius,
            from,
            to,
            ..
        } => {
            if radius.is_some_and(|r| r <= 0.0) {
                return Err("a gradient's radius must be more than 0");
            }
            if from.is_some() != to.is_some() {
                return Err("a gradient needs both ends or neither");
            }
            if *radial && from.is_some() {
                return Err("a radial gradient has a centre, not ends");
            }
            if !radial && (center.is_some() || radius.is_some()) {
                return Err("only a radial gradient has a centre and radius");
            }
        }
        _ => {}
    }
    let outline = layer.stroke.is_some()
        || match &layer.op {
            DrawOp::Line { .. } | DrawOp::Lines { .. } => true,
            DrawOp::Path { closed, .. } => !closed,
            _ => false,
        };
    if layer.dash != DrawDash::Solid && !outline {
        return Err("a dash needs a line or a stroke");
    }
    if layer.anims.len() > MAX_DRAW_ANIMS {
        return Err("too many animations");
    }
    let still = |anim: &DrawAnim| matches!(anim.source, AnimSource::Time { period_ms: 0 });
    if layer.anims.iter().any(still) {
        return Err("an animation has no period");
    }
    Ok(())
}

/// A serializer that writes nothing and stops at the first string, list or float over the limits,
/// so a field added to the IR is checked without anyone listing it here.
#[derive(Clone, Copy)]
struct Limits;

#[derive(Debug)]
enum Excess {
    Text(usize),
    Items(usize),
    NotFinite,
    /// Only a hand-written `Serialize` raises one; the IR derives all of its own.
    Other,
}

impl fmt::Display for Excess {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl std::error::Error for Excess {}

impl ser::Error for Excess {
    fn custom<T: fmt::Display>(_: T) -> Self {
        Self::Other
    }
}

type Within = Result<(), Excess>;

macro_rules! pass {
    ($($method:ident: $value:ty,)*) => {
        $(fn $method(self, _: $value) -> Within { Ok(()) })*
    };
}

impl Serializer for Limits {
    type Ok = ();
    type Error = Excess;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    pass! {
        serialize_bool: bool,
        serialize_i8: i8,
        serialize_i16: i16,
        serialize_i32: i32,
        serialize_i64: i64,
        serialize_u8: u8,
        serialize_u16: u16,
        serialize_u32: u32,
        serialize_u64: u64,
        serialize_char: char,
        serialize_unit_struct: &'static str,
    }

    fn serialize_f32(self, value: f32) -> Within {
        self.serialize_f64(value.into())
    }

    fn serialize_f64(self, value: f64) -> Within {
        if value.is_finite() {
            Ok(())
        } else {
            Err(Excess::NotFinite)
        }
    }

    fn serialize_str(self, value: &str) -> Within {
        self.serialize_bytes(value.as_bytes())
    }

    fn serialize_bytes(self, value: &[u8]) -> Within {
        if value.len() > MAX_UI_TEXT_BYTES {
            return Err(Excess::Text(value.len()));
        }
        Ok(())
    }

    fn serialize_none(self) -> Within {
        Ok(())
    }

    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Within {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Within {
        Ok(())
    }

    fn serialize_unit_variant(self, _: &'static str, _: u32, _: &'static str) -> Within {
        Ok(())
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _: &'static str, value: &T) -> Within {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        value: &T,
    ) -> Within {
        value.serialize(self)
    }

    fn serialize_seq(self, len: Option<usize>) -> Result<Self, Excess> {
        match len {
            Some(count) if count > MAX_UI_ITEMS => Err(Excess::Items(count)),
            _ => Ok(self),
        }
    }

    fn serialize_tuple(self, _: usize) -> Result<Self, Excess> {
        Ok(self)
    }

    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Self, Excess> {
        Ok(self)
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self, Excess> {
        Ok(self)
    }

    fn serialize_map(self, len: Option<usize>) -> Result<Self, Excess> {
        self.serialize_seq(len)
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self, Excess> {
        Ok(self)
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self, Excess> {
        Ok(self)
    }
}

macro_rules! visit_values {
    ($($part:ident: $method:ident($($name:ident: $type:ty)?),)*) => {
        $(impl ser::$part for Limits {
            type Ok = ();
            type Error = Excess;

            fn $method<T: Serialize + ?Sized>(&mut self, $($name: $type,)? value: &T) -> Within {
                value.serialize(*self)
            }

            fn end(self) -> Within {
                Ok(())
            }
        })*
    };
}

visit_values! {
    SerializeSeq: serialize_element(),
    SerializeTuple: serialize_element(),
    SerializeTupleStruct: serialize_field(),
    SerializeTupleVariant: serialize_field(),
    SerializeStruct: serialize_field(_name: &'static str),
    SerializeStructVariant: serialize_field(_name: &'static str),
}

impl ser::SerializeMap for Limits {
    type Ok = ();
    type Error = Excess;

    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Within {
        key.serialize(*self)
    }

    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Within {
        value.serialize(*self)
    }

    fn end(self) -> Within {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLUMN: UiNodeKind = UiNodeKind::Column {
        gap: Gap::Sm,
        space: None,
        joined: None,
        align: UiAlign::Start,
        label: None,
    };

    fn put(id: u32, key: &str, kind: UiNodeKind) -> UiOp {
        let node = UiNode {
            key: key.into(),
            slot: UiSlot::Content,
            grow: false,
            pad: None,
            share: None,
            frame: None,
            kind,
        };
        UiOp::Put { id, node }
    }

    fn column(id: u32) -> UiOp {
        put(id, "", COLUMN)
    }

    fn text(id: u32, key: &str, text: &str) -> UiOp {
        put(
            id,
            key,
            kind(serde_json::json!({"type": "text", "text": text})),
        )
    }

    fn kids(id: u32, ids: &[u32]) -> UiOp {
        let ids = ids.to_vec();
        UiOp::Children { id, ids }
    }

    fn kind(json: serde_json::Value) -> UiNodeKind {
        serde_json::from_value(json).unwrap()
    }

    /// A whole tree under node 1.
    fn tree(ops: Vec<UiOp>) -> UiFrame {
        UiFrame {
            mount_id: 7,
            page_statuses: vec![],
            rev: 1,
            base_rev: 0,
            root: 1,
            ops,
        }
    }

    fn patch(ops: Vec<UiOp>) -> UiFrame {
        UiFrame {
            rev: 5,
            base_rev: 4,
            ..tree(ops)
        }
    }

    /// Nodes 1 to `depth`, each the only child of the one before.
    fn chain(depth: u32) -> UiFrame {
        let mut ops: Vec<UiOp> = (1..=depth).map(column).collect();
        ops.extend((1..depth).map(|id| kids(id, &[id + 1])));
        tree(ops)
    }

    fn layer(op: DrawOp) -> DrawLayer {
        DrawLayer {
            op,
            color: DrawColor::Primary,
            alpha: 1.0,
            stroke: None,
            dash: DrawDash::Solid,
            unit: DrawUnit::Canvas,
            anims: Vec::new(),
        }
    }

    fn path(points: usize) -> DrawLayer {
        layer(DrawOp::Path {
            points: vec![DrawPoint { x: 0.5, y: 0.5 }; points],
            closed: false,
            smooth: true,
        })
    }

    fn recipe(layers: Vec<DrawLayer>) -> DrawRecipe {
        DrawRecipe { layers }
    }

    fn anim(source: AnimSource) -> DrawAnim {
        DrawAnim {
            prop: AnimProp::Alpha,
            source,
            from: 0.0,
            to: 1.0,
            curve: AnimCurve::Sine,
            phase: 0.25,
        }
    }

    fn roundtrip<T>(value: &T)
    where
        T: Serialize + for<'de> Deserialize<'de> + PartialEq + fmt::Debug,
    {
        let json = serde_json::to_string(value).unwrap();
        assert_eq!(&serde_json::from_str::<T>(&json).unwrap(), value, "{json}");
    }

    /// One of each kind, with only what it must have.
    fn every_kind() -> Vec<UiNodeKind> {
        let go = serde_json::json!({"name": "go"});
        let recipe = recipe(vec![path(3)]);
        let block = serde_json::json!({"start":540,"end":590,"title":"Talk","subtitle":"A","value":"2","caption":"Hall","tone":"accent","on_press":go});
        let mut kinds: Vec<UiNodeKind> = serde_json::from_value(serde_json::json!([
            {"type": "page"},
            {"type": "page", "page": "marks", "pages": ["marks", "grades"], "semester": true},
            {"type": "lazy_list"},
            {"type": "column"},
            {"type": "row"},
            {"type": "section_card"},
            {"type": "section_header", "title": "Today"},
            {"type": "list_group"},
            {"type": "pager", "selected": "theory"},
            {"type": "reveal", "open": true},
            {"type": "text", "text": "Hi"},
            {"type": "text", "text": "84%", "roll": true, "heading": true},
            {"type": "icon", "icon": "book-open"},
            {"type": "badge", "label": "New"},
            {"type": "badge", "label": "Approved", "chip": true},
            {"type": "kind_chip", "course": "lab"},
            {"type": "stat_tile", "value": "8.91", "label": "CGPA"},
            {"type": "tile", "title": "Marks", "text": "2 new", "icon": "chart-column"},
            {"type": "group_item", "title": "Semester"},
            {"type": "info_row", "icon": "mail", "text": "a@b.c"},
            {"type": "group_item", "title": "Room", "value": "114", "copy": true, "secret": true},
            {"type": "callout", "icon": "info", "text": "Posted at night"},
            {"type": "hero", "title": "Free day"},
            {"type": "empty_state", "icon": "inbox", "title": "Nothing yet"},
            {"type": "updated_line"},
            {"type": "button", "label": "Apply", "on_press": go},
            {"type": "icon_button", "icon": "x", "label": "Close", "on_press": go},
            {"type": "choice_chip", "label": "Lab", "selected": false, "on_press": go},
            {"type": "connected_choice", "options": [{"id": "a", "label": "A"}], "selected": "a", "on_select": go},
            {"type": "toggle", "label": "Alerts", "on": true, "on_change": go},
            {"type": "slider", "label": "Goal", "value": 75.0, "min": 0.0, "max": 100.0, "on_change": go},
            {"type": "stepper", "label": "Skip", "value": 1, "min": 0, "max": 9, "on_change": go},
            {"type": "text_field", "label": "Place", "value": "", "on_change": go},
            {"type": "day_picker", "label": "Day", "first": 1, "last": 9, "on_pick": go},
            {"type": "sheet", "on_dismiss": go},
            {"type": "native_slot", "slot": "semester_picker"},
            {"type": "native_slot", "slot": "faculty_sheet", "arg": "70001", "on_dismiss": go},
            {"type": "progress_bar", "value": 0.84},
            {"type": "pips", "filled": 2, "total": 5},
            {"type": "span_bar", "spans": [{"from": 540.0, "to": 590.0, "fill": 0.0, "tone": "lab"}], "from": 540.0, "to": 1_000.0},
            {"type": "month_grid", "first": 20_789, "cells": [{"day": 20_790}]},
            {"type": "week_strip", "days": [{"day": 20_789}], "selected": 20_789, "on_select": go},
            {"type": "countdown", "at_ms": 1_796_000_000_000_i64},
            {"type": "chart", "chart": "line", "points": [{"label": "Fall", "value": 8.9}]},
            {"type": "draw", "recipe": recipe, "aspect": 2.0},
        ]))
        .unwrap();
        kinds.extend(serde_json::from_value::<Vec<UiNodeKind>>(serde_json::json!([
            {"type": "fact_grid"},
            {"type": "spacer", "size": 10.0},
            {"type": "ring", "value": 0.8, "tone": "warning", "size": 32.0},
            {"type": "day_grid", "first": 20789, "cells": [{"day": 20790, "tone": "danger", "marks": ["success"], "icon": "x"}], "pick": true},
            {"type": "divider", "faint": true},
            {"type": "timeline_gap", "icon":"coffee", "label":"Break", "hint":"15m"},
            {"type": "panel"},
            {"type": "medallion", "value":"2","caption":"Hall"},
            {"type": "ring_label", "value":0.8,"label":"80%","tone":"accent"},
            {"type": "metric_strip", "metrics":[{"key":"Seats","value":"10"}]},
            {"type": "time_grid", "columns":[{"day":20789,"label":"Tue","blocks":[block]}]},
            {"type": "timeline_row", "block":block,"phase":"next","first":true,"last":true,"muted":false},
        ])).unwrap());
        kinds
    }

    #[test]
    fn every_kind_validates_and_survives_json() {
        let kinds = every_kind();
        let ids: Vec<u32> = (2..).take(kinds.len()).collect();
        let mut ops = vec![put(1, "", UiNodeKind::LazyList { gap: Gap::Md })];
        ops.push(kids(1, &ids));
        for (id, kind) in ids.iter().zip(kinds) {
            ops.push(put(*id, &format!("k{id}"), kind));
        }
        let frame = tree(ops);
        assert_eq!(validate_frame(&frame), Ok(()));
        roundtrip(&frame);
    }

    #[test]
    fn a_kind_refuses_a_prop_it_does_not_have() {
        for json in [
            r#"{"type": "text", "text": "Hi", "color": "red"}"#,
            r#"{"type": "list_group", "gap": "md"}"#,
            r#"{"type": "marquee"}"#,
            r#"{"type": "segmented"}"#,
            r#"{"type": "status_chip", "label": "Approved"}"#,
            r#"{"type": "text", "text": "Hi", "tone": "puce"}"#,
        ] {
            assert!(serde_json::from_str::<UiNodeKind>(json).is_err(), "{json}");
        }
    }

    #[test]
    fn events_effects_and_themes_survive_json() {
        let action = UiAction {
            name: "open".into(),
            arg: Some("CSE4007.theory".into()),
        };
        for event in [
            UiEvent::Action {
                action: action.clone(),
            },
            UiEvent::Number {
                action: action.clone(),
                value: 74.5,
            },
            UiEvent::Select {
                action,
                id: "lab".into(),
            },
            UiEvent::Refresh,
            UiEvent::EffectDone {
                id: "apply".into(),
                ok: false,
                error: Some("VTOP is busy".into()),
            },
        ] {
            roundtrip(&event);
        }
        let field = Kv {
            key: "place".into(),
            value: "Vijayawada".into(),
        };
        for effect in [
            HostEffect::RefreshPage {
                page: "marks".into(),
                args: vec![field.clone()],
            },
            HostEffect::SetSetting {
                key: "goal".into(),
                value: SettingValue::Number { value: 80.0 },
            },
            HostEffect::Haptic {
                style: HapticStyle::LongPress,
            },
            HostEffect::ProposeWrite {
                id: "apply".into(),
                write: "general_outing".into(),
                title: "Apply for an outing".into(),
                summary: vec![field.clone()],
                fields: vec![field],
            },
        ] {
            roundtrip(&effect);
        }
        let mut dots = layer(DrawOp::DotGrid {
            columns: 40,
            r: 0.004,
            pitch_dp: Some(12.0),
        });
        dots.unit = DrawUnit::Dp;
        dots.dash = DrawDash::Dotted;
        dots.anims = vec![
            anim(AnimSource::Time { period_ms: 4_000 }),
            anim(AnimSource::Press),
            anim(AnimSource::Param { key: "glow".into() }),
        ];
        roundtrip(&ThemeRecipe {
            id: "nothing".into(),
            seed: Some(ThemeSeed {
                hue: 27.0,
                chroma: 0.8,
            }),
            accent: None,
            font: ThemeFont::Mono,
            motion: ThemeMotion::Snappy,
            corner_scale: 0.5,
            border_scale: 1.0,
            shadow_scale: 0.0,
            density_scale: 1.0,
            surfaces: vec![ThemeSurface {
                role: ThemeSurfaceRole::TopBar,
                recipe: recipe(vec![dots]),
            }],
            atmosphere: Some(DrawRecipe::default()),
        });
    }

    #[test]
    fn a_script_can_leave_out_the_obvious() {
        let theme: ThemeRecipe = serde_json::from_value(serde_json::json!({
            "id": "dots",
            "atmosphere": {"layers": [{"op": {"shape": "dot_grid", "columns": 40, "r": 0.004}}]},
        }))
        .unwrap();
        assert_eq!((theme.corner_scale, theme.density_scale), (1.0, 1.0));
        let dots = layer(DrawOp::DotGrid {
            columns: 40,
            r: 0.004,
            pitch_dp: None,
        });
        assert_eq!(theme.atmosphere, Some(recipe(vec![dots])));
        roundtrip(&ThemeEnv {
            dark: true,
            pure_black: true,
            reduced_motion: false,
        });
        let span: BarSpan = serde_json::from_str(r#"{"from": 540, "to": 590}"#).unwrap();
        assert_eq!((span.fill, span.tone), (1.0, Tone::Neutral));
    }

    #[test]
    fn the_node_limit_is_inclusive() {
        let wide = |count: u32| {
            let ids: Vec<u32> = (2..=count).collect();
            let mut ops: Vec<UiOp> = (1..=count).map(column).collect();
            ops.push(kids(1, &ids));
            tree(ops)
        };
        let limit = u32::try_from(MAX_UI_NODES).unwrap();
        assert_eq!(validate_frame(&wide(limit)), Ok(()));
        assert_eq!(
            validate_frame(&wide(limit + 1)),
            Err(UiValidationError::TooManyNodes {
                count: MAX_UI_NODES + 1
            })
        );
        // One small node cannot name a flood of children either.
        let flood = tree(vec![column(1), kids(1, &vec![2; MAX_UI_NODES + 1])]);
        assert_eq!(
            validate_frame(&flood),
            Err(UiValidationError::TooManyNodes {
                count: MAX_UI_NODES + 1
            })
        );
    }

    #[test]
    fn the_depth_limit_is_inclusive_and_does_not_recurse() {
        let limit = u32::try_from(MAX_UI_DEPTH).unwrap();
        assert_eq!(validate_frame(&chain(limit)), Ok(()));
        for depth in [limit + 1, u32::try_from(MAX_UI_NODES).unwrap()] {
            let too_deep = UiValidationError::TooDeep {
                depth: depth as usize,
            };
            assert_eq!(validate_frame(&chain(depth)), Err(too_deep));
        }
    }

    #[test]
    fn a_frame_is_one_tree_under_its_root() {
        use UiValidationError as E;
        let three = |edges: &[(u32, &[u32])]| {
            let mut ops: Vec<UiOp> = (1..=3).map(column).collect();
            ops.extend(edges.iter().map(|(id, ids)| kids(*id, ids)));
            validate_frame(&tree(ops))
        };
        for (edges, expected) in [
            (&[(1, &[2, 3][..])][..], Ok(())),
            (&[(1, &[2]), (2, &[3])], Ok(())),
            // Loops: a node in itself, through the root, below it, and beside it.
            (&[(1, &[1, 2, 3])], Err(E::Cycle { id: 1 })),
            (&[(1, &[2, 3]), (3, &[1])], Err(E::Cycle { id: 1 })),
            (&[(1, &[2]), (2, &[3]), (3, &[2])], Err(E::Cycle { id: 2 })),
            (&[(2, &[3]), (3, &[2])], Err(E::Cycle { id: 2 })),
            (&[(1, &[2, 2, 3])], Err(E::SharedNode { id: 2 })),
            (&[(1, &[2, 3]), (2, &[3])], Err(E::SharedNode { id: 3 })),
            (&[(1, &[2])], Err(E::Unreachable { id: 3 })),
            (&[(1, &[2, 3, 9])], Err(E::UnknownNode { id: 9 })),
            (&[(1, &[2, 3]), (9, &[])], Err(E::UnknownNode { id: 9 })),
            (&[(1, &[2, 3]), (1, &[])], Err(E::DuplicateOp { id: 1 })),
        ] {
            assert_eq!(three(edges), expected, "{edges:?}");
        }
        for (ops, expected) in [
            (vec![], E::MissingRoot { id: 1 }),
            (vec![column(2)], E::MissingRoot { id: 1 }),
            (vec![column(1), column(1)], E::DuplicateOp { id: 1 }),
            (
                vec![column(1), UiOp::Remove { id: 2 }],
                E::BadRemove { id: 2 },
            ),
        ] {
            assert_eq!(validate_frame(&tree(ops)), Err(expected));
        }
    }

    #[test]
    fn a_patch_leans_on_its_base_but_not_on_what_it_drops() {
        use UiValidationError as E;
        for (ops, expected) in [
            (vec![], Ok(())),
            // Neither the root nor node 8 is here: both are in the base.
            (vec![text(9, "", "84%"), kids(3, &[8, 9])], Ok(())),
            (vec![kids(3, &[8]), UiOp::Remove { id: 9 }], Ok(())),
            (
                vec![kids(3, &[8, 9]), UiOp::Remove { id: 9 }],
                Err(E::UnknownNode { id: 9 }),
            ),
            (
                vec![column(9), UiOp::Remove { id: 9 }],
                Err(E::BadRemove { id: 9 }),
            ),
            (vec![UiOp::Remove { id: 1 }], Err(E::MissingRoot { id: 1 })),
            (vec![kids(3, &[4]), kids(4, &[3])], Err(E::Cycle { id: 3 })),
        ] {
            assert_eq!(validate_frame(&patch(ops.clone())), expected, "{ops:?}");
        }
        let stale = UiFrame {
            base_rev: 5,
            ..patch(vec![])
        };
        assert_eq!(
            validate_frame(&stale),
            Err(E::BadRevision {
                rev: 5,
                base_rev: 5
            })
        );
    }

    #[test]
    fn text_is_limited_in_bytes_wherever_it_sits() {
        let limit = "a".repeat(MAX_UI_TEXT_BYTES);
        let frame = tree(vec![text(1, &limit, &limit)]);
        assert_eq!(validate_frame(&frame), Ok(()));
        // 1,999 bytes of text and one 3-byte character.
        let over = format!("{}₹", "a".repeat(MAX_UI_TEXT_BYTES - 1));
        let bytes = MAX_UI_TEXT_BYTES + 2;
        let choice = serde_json::json!({
            "type": "connected_choice", "selected": "a", "on_select": {"name": "pick"},
            "options": [{"id": "a", "label": over}],
        });
        for op in [
            text(1, "", &over),
            text(1, &over, ""),
            put(1, "", kind(choice)),
            put(
                1,
                "",
                UiNodeKind::SectionCard {
                    title: None,
                    subtitle: None,
                    on_press: Some(UiAction {
                        name: "open".into(),
                        arg: Some(over.clone()),
                    }),
                    label: None,
                },
            ),
        ] {
            assert_eq!(
                validate_frame(&tree(vec![op])),
                Err(UiValidationError::TextTooLong { id: 1, bytes })
            );
        }
    }

    #[test]
    fn siblings_have_their_own_keys_and_lists_need_them() {
        let list = || put(1, "", UiNodeKind::LazyList { gap: Gap::Sm });
        let pair = |parent: UiOp, a: &str, b: &str| {
            let ops = vec![parent, text(2, a, "A"), text(3, b, "B"), kids(1, &[2, 3])];
            validate_frame(&tree(ops))
        };
        let twice = UiValidationError::DuplicateKey {
            parent: 1,
            key: "a".into(),
        };
        assert_eq!(pair(list(), "a", "b"), Ok(()));
        assert_eq!(pair(list(), "a", "a"), Err(twice.clone()));
        assert_eq!(
            pair(list(), "a", ""),
            Err(UiValidationError::MissingKey { id: 3 })
        );
        assert_eq!(pair(column(1), "", ""), Ok(()));
        assert_eq!(pair(column(1), "a", "a"), Err(twice));
        // Cousins may share one.
        let cousins = tree(vec![
            column(1),
            column(2),
            column(3),
            text(4, "a", "A"),
            text(5, "a", "B"),
            kids(1, &[2, 3]),
            kids(2, &[4]),
            kids(3, &[5]),
        ]);
        assert_eq!(validate_frame(&cousins), Ok(()));
    }

    #[test]
    fn lists_and_numbers_in_a_node_are_checked() {
        let over = MAX_UI_ITEMS + 1;
        let chart = |points: usize, value: f64| UiNodeKind::Chart {
            chart: ChartKind::Line,
            points: vec![
                ChartPoint {
                    label: String::new(),
                    value,
                    tone: Tone::Accent,
                };
                points
            ],
            min: None,
            max: None,
            label: None,
        };
        let pips = |total| UiNodeKind::Pips { filled: 1, total };
        let bar = |value, marker| UiNodeKind::ProgressBar {
            value,
            tone: Tone::Accent,
            threshold: None,
            marker,
            label: None,
            height: None,
            veil: false,
            threshold_label: None,
            from_ms: None,
            to_ms: None,
        };
        let many = |count| Err(UiValidationError::TooManyItems { id: 1, count });
        let not_finite = Err(UiValidationError::NotFinite { id: 1 });
        for (kind, expected) in [
            (chart(MAX_UI_ITEMS, 1.0), Ok(())),
            (chart(over, 1.0), many(over)),
            (pips(u32::MAX), many(u32::MAX as usize)),
            (chart(1, f64::NAN), not_finite.clone()),
            (bar(f64::INFINITY, None), not_finite.clone()),
            (bar(0.5, Some(f64::NAN)), not_finite),
        ] {
            let frame = tree(vec![put(1, "", kind)]);
            assert_eq!(validate_frame(&frame), expected, "{frame:?}");
        }
    }

    #[test]
    fn a_recipe_stays_within_its_layers_and_points() {
        use UiValidationError as E;
        let dot = || {
            layer(DrawOp::Circle {
                x: 0.5,
                y: 0.5,
                r: 0.1,
            })
        };
        let flakes = |count| {
            layer(DrawOp::Particles {
                count,
                seed: 1,
                r: 0.01,
                dx: 0.0,
                dy: 0.1,
            })
        };
        for (layers, expected) in [
            (vec![], Ok(())),
            (vec![dot(); MAX_DRAW_LAYERS], Ok(())),
            (
                vec![dot(); MAX_DRAW_LAYERS + 1],
                Err(E::TooManyLayers {
                    count: MAX_DRAW_LAYERS + 1,
                }),
            ),
            (vec![path(MAX_DRAW_POINTS)], Ok(())),
            (
                vec![path(MAX_DRAW_POINTS + 1)],
                Err(E::TooManyPoints {
                    count: MAX_DRAW_POINTS + 1,
                }),
            ),
            // All layers share the budget, and what is generated counts too.
            (
                vec![path(MAX_DRAW_POINTS), dot()],
                Err(E::TooManyPoints {
                    count: MAX_DRAW_POINTS + 1,
                }),
            ),
            (
                vec![flakes(u32::MAX)],
                Err(E::TooManyPoints {
                    count: u32::MAX as usize,
                }),
            ),
        ] {
            assert_eq!(validate_draw_recipe(&recipe(layers)), expected);
        }
        // A frame's own drawings are held to the same.
        let draw = UiNodeKind::Draw {
            recipe: recipe(vec![path(MAX_DRAW_POINTS + 1)]),
            aspect: 1.0,
            progress: 0.0,
            label: None,
            on_press: None,
        };
        assert!(validate_frame(&tree(vec![put(1, "", draw)])).is_err());
    }

    #[test]
    fn a_layer_that_cannot_be_drawn_is_named() {
        let animated = |count: usize, source: AnimSource| DrawLayer {
            anims: vec![anim(source); count],
            ..path(2)
        };
        let faint = DrawLayer {
            alpha: f64::NAN,
            ..path(2)
        };
        let dots = layer(DrawOp::DotGrid {
            columns: 0,
            r: 0.1,
            pitch_dp: None,
        });
        let gradient = |radial, center, radius, from, to| {
            let stop = |at| DrawStop {
                at,
                color: DrawColor::Primary,
                alpha: 1.0,
            };
            layer(DrawOp::Gradient {
                stops: vec![stop(0.0), stop(1.0)],
                angle: 0.0,
                radial,
                center,
                radius,
                from,
                to,
            })
        };
        let at = Some(DrawPoint { x: -24.0, y: 0.5 });
        let pitched = |pitch| {
            layer(DrawOp::Lines {
                count: 8,
                angle: 0.0,
                pitch_dp: Some(pitch),
            })
        };
        let dashed = |op| DrawLayer {
            dash: DrawDash::Dashed,
            ..layer(op)
        };
        let disc = || DrawOp::Circle {
            x: -16.0,
            y: 16.0,
            r: 4.0,
        };
        for good in [
            gradient(true, at, Some(0.5), None, None),
            gradient(false, None, None, at, at),
            pitched(12.0),
            dashed(DrawOp::Lines {
                count: 3,
                angle: 0.0,
                pitch_dp: None,
            }),
            DrawLayer {
                stroke: Some(DrawStroke::Thin),
                unit: DrawUnit::Dp,
                ..dashed(disc())
            },
        ] {
            assert_eq!(
                validate_draw_recipe(&recipe(vec![good.clone()])),
                Ok(()),
                "{good:?}"
            );
        }
        let good = animated(MAX_DRAW_ANIMS, AnimSource::Time { period_ms: 1 });
        for (bad, why) in [
            (faint, "a number is not finite"),
            (dots, "a dot grid needs a column"),
            (
                layer(DrawOp::Gradient {
                    stops: Vec::new(),
                    angle: 0.0,
                    radial: false,
                    center: None,
                    radius: None,
                    from: None,
                    to: None,
                }),
                "a gradient needs two stops",
            ),
            (
                gradient(true, at, Some(0.0), None, None),
                "a gradient's radius must be more than 0",
            ),
            (
                gradient(false, None, None, at, None),
                "a gradient needs both ends or neither",
            ),
            (
                gradient(true, None, None, at, at),
                "a radial gradient has a centre, not ends",
            ),
            (
                gradient(false, at, None, None, None),
                "only a radial gradient has a centre and radius",
            ),
            (pitched(0.0), "a pitch must be more than 0"),
            (pitched(f64::INFINITY), "a number is not finite"),
            (dashed(disc()), "a dash needs a line or a stroke"),
            (
                animated(1, AnimSource::Time { period_ms: 0 }),
                "an animation has no period",
            ),
            (
                animated(MAX_DRAW_ANIMS + 1, AnimSource::Press),
                "too many animations",
            ),
        ] {
            assert_eq!(
                validate_draw_recipe(&recipe(vec![good.clone(), bad])),
                Err(UiValidationError::BadLayer { layer: 1, why })
            );
        }
    }

    #[test]
    fn known_icons_are_sorted_and_named_by_nodes() {
        assert!(KNOWN_ICONS.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(is_known_icon("book-open") && !is_known_icon("check-circle"));
        let kinds = every_kind();
        let icons: Vec<&str> = kinds.iter().flat_map(UiNodeKind::icons).collect();
        assert!(icons.iter().all(|icon| is_known_icon(icon)), "{icons:?}");
        assert!(icons.contains(&"chart-column"));
    }
}
