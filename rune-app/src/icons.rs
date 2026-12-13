//! Crisp 24x24 Lucide SVG vector icons & M3 Expressive scalloped polygon badges rendered on GPU.

use std::f32::consts::TAU;

use rune::{Color, El, FillRule, LineCap, Shape, canvas, el};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Calendar,
    ClipboardCheck,
    ClipboardList,
    LayoutGrid,
    BookOpen,
    FlaskConical,
    Award,
    FileText,
    User,
    Globe,
    Utensils,
    DoorOpen,
    Fingerprint,
    Sparkles,
    ChevronRight,
    ChevronDown,
    ArrowLeft,
    Bell,
    CalendarMinus,
    Settings,
    Sun,
    Moon,
    Ban,
    Info,
    Check,
    X,
    Plus,
    Minus,
    GraduationCap,
    Clock,
    Layers,
    Coffee,
    CircleCheck,
    MapPin,
    Hash,
    Undo2,
    Columns3,
    ListTodo,
    CalendarDays,
    CalendarX,
    Flame,
    Calculator,
    List,
    History,
    Hourglass,
    Luggage,
    LogIn,
    LogOut,
    ScanFace,
    ArrowRight,
    RefreshCw,
    Trash2,
    Search,
    Files,
    BookOpenCheck,
    ChevronUp,
    ChevronLeft,
    Wrench,
    BellRing,
    CalendarCheck,
    CalendarRange,
    CircleUser,
    Download,
    Share2,
    Shapes,
    MessageSquare,
    MessageCircle,
    BedDouble,
    Unplug,
    Palette,
    FileSpreadsheet,
    School,
    BadgeCheck,
    CircleDot,
    Zap,
    TriangleAlert,
    TrendingUp,
    TrendingDown,
    Target,
    Pencil,
    RotateCcw,
    Sunrise,
    Sunset,
    Soup,
    Moon2,
    BookOpenText,
    FingerprintPattern,
    ChartColumn,
    CalendarClock,
    Cookie,
    UserCheck,
    SquareActivity,
    Camera,
    Copy,
    Mail,
    MailCheck,
    Phone,
    Bed,
    Users,
    Lock,
    Eye,
    EyeOff,
    FilePlus,
    Wifi,
    Terminal,
    Server,
    Send,
    KeyRound,
    PartyPopper,
    Forward,
    ShieldCheck,
    CloudDownload,
    Leaf,
    Snowflake,
    ExternalLink,
    House,
    EllipsisVertical,
    ShieldX,
    CalendarOff,
    CloudOff,
}

fn svg_paths(icon: Icon) -> &'static [&'static str] {
    match icon {
        Icon::Calendar => &[
            "M8 2v4",
            "M16 2v4",
            "M3 10h18",
            "M5 4h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Z",
        ],
        Icon::ClipboardCheck => &[
            "M9 2h6a1 1 0 0 1 1 1v2a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1Z",
            "M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2",
            "m9 14 2 2 4-4",
        ],
        Icon::ClipboardList => &[
            "M9 2h6a1 1 0 0 1 1 1v2a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1Z",
            "M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2",
            "M12 11h4",
            "M12 16h4",
            "M8 11h.01",
            "M8 16h.01",
        ],
        Icon::LayoutGrid => &[
            "M4 3h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1Z",
            "M15 3h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-5a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1Z",
            "M15 14h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-5a1 1 0 0 1-1-1v-5a1 1 0 0 1 1-1Z",
            "M4 14h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-5a1 1 0 0 1 1-1Z",
        ],
        Icon::BookOpen => &[
            "M12 7v14",
            "M3 18a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h5a4 4 0 0 1 4 4 4 4 0 0 1 4-4h5a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1h-6a3 3 0 0 0-3 3 3 3 0 0 0-3-3Z",
        ],
        Icon::FlaskConical => &[
            "M10 2v7.527a2 2 0 0 1-.211.896L4.72 20.55a1 1 0 0 0 .9 1.45h12.76a1 1 0 0 0 .9-1.45l-5.069-10.127A2 2 0 0 1 14 9.527V2",
            "M8.5 2h7",
            "M7 16h10",
        ],
        Icon::Award => &[
            "M12 14a6 6 0 1 0 0-12 6 6 0 0 0 0 12Z",
            "M15.477 12.89 17 22l-5-3-5 3 1.523-9.11",
        ],
        Icon::FileText => &[
            "M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z",
            "M14 2v4a2 2 0 0 0 2 2h4",
            "M10 9H8",
            "M16 13H8",
            "M16 17H8",
        ],
        Icon::User => &[
            "M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2",
            "M12 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8Z",
        ],
        Icon::Globe => &[
            "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20Z",
            "M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20",
            "M2 12h20",
        ],
        Icon::Utensils => &[
            "M3 2v7c0 1.1.9 2 2 2h4a2 2 0 0 0 2-2V2",
            "M7 2v20",
            "M21 15V2a5 5 0 0 0-5 5v6c0 1.1.9 2 2 2h3Zm0 0v7",
        ],
        Icon::DoorOpen => &[
            "M13 4h3a2 2 0 0 1 2 2v14",
            "M2 20h3",
            "M13 20h9",
            "M10 12v.01",
            "M13 4.562v16.157a1 1 0 0 1-1.242.97L5 20V5.562a2 2 0 0 1 1.515-1.94l4-1A2 2 0 0 1 13 4.561Z",
        ],
        Icon::Fingerprint => &[
            "M12 10a2 2 0 0 0-2 2c0 1.02-.1 2.51-.26 4",
            "M14 13.12c0 2.38 0 6.38-1 8.88",
            "M17.29 21.02c.12-.6.43-2.3.5-3.02",
            "M2 12a10 10 0 0 1 18-6",
            "M2 16h.01",
            "M21.8 16c.2-2 .131-5.354 0-6",
            "M5 19.5C5.5 18 6 15 6 12a6 6 0 0 1 .34-2",
            "M8.65 22c.21-.66.45-1.32.57-2",
            "M9 6.8a6 6 0 0 1 9 5.2v2",
        ],
        Icon::Sparkles => &[
            "M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z",
        ],
        Icon::ChevronRight => &["m9 18 6-6-6-6"],
        Icon::ChevronDown => &["m6 9 6 6 6-6"],
        Icon::ArrowLeft => &["m12 19-7-7 7-7", "M19 12H5"],
        Icon::Bell => &[
            "M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9",
            "M10.3 21a1.94 1.94 0 0 0 3.4 0",
        ],
        Icon::CalendarMinus => &[
            "M16 19h6",
            "M16 2v4",
            "M21 15V6a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h8.5",
            "M3 10h18",
            "M8 2v4",
        ],
        Icon::Settings => &[
            "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z",
            "M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z",
        ],
        Icon::Sun => &[
            "M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8Z",
            "M12 2v2",
            "M12 20v2",
            "m4.93 4.93 1.41 1.41",
            "m17.66 17.66 1.41 1.41",
            "M2 12h2",
            "M20 12h2",
            "m6.34 17.66-1.41 1.41",
            "m19.07 4.93-1.41 1.41",
        ],
        Icon::Moon => &["M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"],
        Icon::Ban => &[
            "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20Z",
            "m4.9 4.9 14.2 14.2",
        ],
        Icon::Info => &[
            "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20Z",
            "M12 16v-4",
            "M12 8h.01",
        ],
        Icon::Check => &["M20 6 9 17l-5-5"],
        Icon::X => &["M18 6 6 18", "m6 6 12 12"],
        Icon::Plus => &["M5 12h14", "M12 5v14"],
        Icon::Minus => &["M5 12h14"],
        Icon::GraduationCap => &[
            "M21.42 10.922a1 1 0 0 0-.019-1.838L12.83 5.18a2 2 0 0 0-1.66 0L2.6 9.08a1 1 0 0 0 0 1.832l8.57 3.908a2 2 0 0 0 1.66 0z",
            "M22 10v6",
            "M6 12.5V16a6 3 0 0 0 12 0v-3.5",
        ],
        Icon::Clock => &["M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20Z", "M12 6v6l4 2"],
        Icon::Layers => &[
            "m12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z",
            "m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65",
            "m22 12.65-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65",
        ],
        Icon::Coffee => &[
            "M10 2v2",
            "M14 2v2",
            "M16 8a1 1 0 0 1 1 1v8a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4V9a1 1 0 0 1 1-1h14a4 4 0 1 1 0 8h-1",
            "M6 2v2",
        ],
        Icon::CircleCheck => &[
            "M2.0 12.0a10.0 10.0 0 1 0 20.0 0a10.0 10.0 0 1 0 -20.0 0Z",
            "m9 12 2 2 4-4",
        ],
        Icon::MapPin => &[
            "M20 10c0 4.993-5.539 10.193-7.399 11.799a1 1 0 0 1-1.202 0C9.539 20.193 4 14.993 4 10a8 8 0 0 1 16 0",
            "M9.0 10.0a3.0 3.0 0 1 0 6.0 0a3.0 3.0 0 1 0 -6.0 0Z",
        ],
        Icon::Hash => &["M4 9L20 9", "M4 15L20 15", "M10 3L8 21", "M16 3L14 21"],
        Icon::Undo2 => &[
            "M9 14 4 9l5-5",
            "M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11",
        ],
        Icon::Columns3 => &[
            "M5.0 3.0h14.0a2.0 2.0 0 0 1 2.0 2.0v14.0a2.0 2.0 0 0 1 -2.0 2.0h-14.0a2.0 2.0 0 0 1 -2.0 -2.0v-14.0a2.0 2.0 0 0 1 2.0 -2.0Z",
            "M9 3v18",
            "M15 3v18",
        ],
        Icon::ListTodo => &[
            "M13 5h8",
            "M13 12h8",
            "M13 19h8",
            "m3 17 2 2 4-4",
            "M4.0 4.0h4.0a1.0 1.0 0 0 1 1.0 1.0v4.0a1.0 1.0 0 0 1 -1.0 1.0h-4.0a1.0 1.0 0 0 1 -1.0 -1.0v-4.0a1.0 1.0 0 0 1 1.0 -1.0Z",
        ],
        Icon::CalendarDays => &[
            "M8 2v4",
            "M16 2v4",
            "M5.0 4.0h14.0a2.0 2.0 0 0 1 2.0 2.0v14.0a2.0 2.0 0 0 1 -2.0 2.0h-14.0a2.0 2.0 0 0 1 -2.0 -2.0v-14.0a2.0 2.0 0 0 1 2.0 -2.0Z",
            "M3 10h18",
            "M8 14h.01",
            "M12 14h.01",
            "M16 14h.01",
            "M8 18h.01",
            "M12 18h.01",
            "M16 18h.01",
        ],
        Icon::CalendarX => &[
            "M8 2v4",
            "M16 2v4",
            "M5.0 4.0h14.0a2.0 2.0 0 0 1 2.0 2.0v14.0a2.0 2.0 0 0 1 -2.0 2.0h-14.0a2.0 2.0 0 0 1 -2.0 -2.0v-14.0a2.0 2.0 0 0 1 2.0 -2.0Z",
            "M3 10h18",
            "m14 14-4 4",
            "m10 14 4 4",
        ],
        Icon::Flame => &[
            "M12 3q1 4 4 6.5t3 5.5a1 1 0 0 1-14 0 5 5 0 0 1 1-3 1 1 0 0 0 5 0c0-2-1.5-3-1.5-5q0-2 2.5-4",
        ],
        Icon::Calculator => &[
            "M6.0 2.0h12.0a2.0 2.0 0 0 1 2.0 2.0v16.0a2.0 2.0 0 0 1 -2.0 2.0h-12.0a2.0 2.0 0 0 1 -2.0 -2.0v-16.0a2.0 2.0 0 0 1 2.0 -2.0Z",
            "M8 6L16 6",
            "M16 14L16 18",
            "M16 10h.01",
            "M12 10h.01",
            "M8 10h.01",
            "M12 14h.01",
            "M8 14h.01",
            "M12 18h.01",
            "M8 18h.01",
        ],
        Icon::List => &[
            "M3 5h.01",
            "M3 12h.01",
            "M3 19h.01",
            "M8 5h13",
            "M8 12h13",
            "M8 19h13",
        ],
        Icon::History => &[
            "M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8",
            "M3 3v5h5",
            "M12 7v5l4 2",
        ],
        Icon::Hourglass => &[
            "M5 22h14",
            "M5 2h14",
            "M17 22v-4.172a2 2 0 0 0-.586-1.414L12 12l-4.414 4.414A2 2 0 0 0 7 17.828V22",
            "M7 2v4.172a2 2 0 0 0 .586 1.414L12 12l4.414-4.414A2 2 0 0 0 17 6.172V2",
        ],
        Icon::Luggage => &[
            "M6 20a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2",
            "M8 18V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v14",
            "M10 20h4",
            "M14.0 20.0a2.0 2.0 0 1 0 4.0 0a2.0 2.0 0 1 0 -4.0 0Z",
            "M6.0 20.0a2.0 2.0 0 1 0 4.0 0a2.0 2.0 0 1 0 -4.0 0Z",
        ],
        Icon::LogIn => &[
            "m10 17 5-5-5-5",
            "M15 12H3",
            "M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4",
        ],
        Icon::LogOut => &[
            "m16 17 5-5-5-5",
            "M21 12H9",
            "M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4",
        ],
        Icon::ScanFace => &[
            "M3 7V5a2 2 0 0 1 2-2h2",
            "M17 3h2a2 2 0 0 1 2 2v2",
            "M21 17v2a2 2 0 0 1-2 2h-2",
            "M7 21H5a2 2 0 0 1-2-2v-2",
            "M8 14s1.5 2 4 2 4-2 4-2",
            "M9 9h.01",
            "M15 9h.01",
        ],
        Icon::ArrowRight => &["M5 12h14", "m12 5 7 7-7 7"],
        Icon::RefreshCw => &[
            "M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8",
            "M21 3v5h-5",
            "M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16",
            "M8 16H3v5",
        ],
        Icon::Trash2 => &[
            "M10 11v6",
            "M14 11v6",
            "M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6",
            "M3 6h18",
            "M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2",
        ],
        Icon::Search => &[
            "m21 21-4.34-4.34",
            "M3.0 11.0a8.0 8.0 0 1 0 16.0 0a8.0 8.0 0 1 0 -16.0 0Z",
        ],
        Icon::Files => &[
            "M15 2h-4a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h8a2 2 0 0 0 2-2V8",
            "M16.706 2.706A2.4 2.4 0 0 0 15 2v5a1 1 0 0 0 1 1h5a2.4 2.4 0 0 0-.706-1.706z",
            "M5 7a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h8a2 2 0 0 0 1.732-1",
        ],
        Icon::BookOpenCheck => &[
            "M12 21V7",
            "m16 12 2 2 4-4",
            "M22 6V4a1 1 0 0 0-1-1h-5a4 4 0 0 0-4 4 4 4 0 0 0-4-4H3a1 1 0 0 0-1 1v13a1 1 0 0 0 1 1h6a3 3 0 0 1 3 3 3 3 0 0 1 3-3h6a1 1 0 0 0 1-1v-1.3",
        ],
        Icon::ChevronUp => &["m18 15-6-6-6 6"],
        Icon::ChevronLeft => &["m15 18-6-6 6-6"],
        Icon::Wrench => &[
            "M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.106-3.105c.32-.322.863-.22.983.218a6 6 0 0 1-8.259 7.057l-7.91 7.91a1 1 0 0 1-2.999-3l7.91-7.91a6 6 0 0 1 7.057-8.259c.438.12.54.662.219.984z",
        ],
        Icon::BellRing => &[
            "M10.268 21a2 2 0 0 0 3.464 0",
            "M22 8c0-2.3-.8-4.3-2-6",
            "M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326",
            "M4 2C2.8 3.7 2 5.7 2 8",
        ],
        Icon::CalendarCheck => &[
            "M8 2v4",
            "M16 2v4",
            "M5.0 4.0h14.0a2.0 2.0 0 0 1 2.0 2.0v14.0a2.0 2.0 0 0 1 -2.0 2.0h-14.0a2.0 2.0 0 0 1 -2.0 -2.0v-14.0a2.0 2.0 0 0 1 2.0 -2.0Z",
            "M3 10h18",
            "m9 16 2 2 4-4",
        ],
        Icon::CalendarRange => &[
            "M5.0 4.0h14.0a2.0 2.0 0 0 1 2.0 2.0v14.0a2.0 2.0 0 0 1 -2.0 2.0h-14.0a2.0 2.0 0 0 1 -2.0 -2.0v-14.0a2.0 2.0 0 0 1 2.0 -2.0Z",
            "M16 2v4",
            "M3 10h18",
            "M8 2v4",
            "M17 14h-6",
            "M13 18H7",
            "M7 14h.01",
            "M17 18h.01",
        ],
        Icon::CircleUser => &[
            "M2.0 12.0a10.0 10.0 0 1 0 20.0 0a10.0 10.0 0 1 0 -20.0 0Z",
            "M9.0 10.0a3.0 3.0 0 1 0 6.0 0a3.0 3.0 0 1 0 -6.0 0Z",
            "M7 20.662V19a2 2 0 0 1 2-2h6a2 2 0 0 1 2 2v1.662",
        ],
        Icon::Download => &[
            "M12 15V3",
            "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4",
            "m7 10 5 5 5-5",
        ],
        Icon::Share2 => &[
            "M15.0 5.0a3.0 3.0 0 1 0 6.0 0a3.0 3.0 0 1 0 -6.0 0Z",
            "M3.0 12.0a3.0 3.0 0 1 0 6.0 0a3.0 3.0 0 1 0 -6.0 0Z",
            "M15.0 19.0a3.0 3.0 0 1 0 6.0 0a3.0 3.0 0 1 0 -6.0 0Z",
            "M8.59 13.51L15.42 17.49",
            "M15.41 6.51L8.59 10.49",
        ],
        Icon::Shapes => &[
            "M8.3 10a.7.7 0 0 1-.626-1.079L11.4 3a.7.7 0 0 1 1.198-.043L16.3 8.9a.7.7 0 0 1-.572 1.1Z",
            "M4.0 14.0h5.0a1.0 1.0 0 0 1 1.0 1.0v5.0a1.0 1.0 0 0 1 -1.0 1.0h-5.0a1.0 1.0 0 0 1 -1.0 -1.0v-5.0a1.0 1.0 0 0 1 1.0 -1.0Z",
            "M14.0 17.5a3.5 3.5 0 1 0 7.0 0a3.5 3.5 0 1 0 -7.0 0Z",
        ],
        Icon::MessageSquare => &[
            "M22 17a2 2 0 0 1-2 2H6.828a2 2 0 0 0-1.414.586l-2.202 2.202A.71.71 0 0 1 2 21.286V5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2z",
        ],
        Icon::Unplug => &[
            "m19 5 3-3",
            "m2 22 3-3",
            "M6.3 20.3a2.4 2.4 0 0 0 3.4 0L12 18l-6-6-2.3 2.3a2.4 2.4 0 0 0 0 3.4Z",
            "M7.5 13.5 10 11",
            "M10.5 16.5 13 14",
            "m12 6 6 6 2.3-2.3a2.4 2.4 0 0 0 0-3.4l-2.6-2.6a2.4 2.4 0 0 0-3.4 0Z",
        ],
        Icon::Palette => &[
            "M12 22a1 1 0 0 1 0-20 10 9 0 0 1 10 9 5 5 0 0 1-5 5h-2.25a1.75 1.75 0 0 0-1.4 2.8l.3.4a1.75 1.75 0 0 1-1.4 2.8z",
            "M13.0 6.5a0.5 0.5 0 1 0 1.0 0a0.5 0.5 0 1 0 -1.0 0Z",
            "M17.0 10.5a0.5 0.5 0 1 0 1.0 0a0.5 0.5 0 1 0 -1.0 0Z",
            "M6.0 12.5a0.5 0.5 0 1 0 1.0 0a0.5 0.5 0 1 0 -1.0 0Z",
            "M8.0 7.5a0.5 0.5 0 1 0 1.0 0a0.5 0.5 0 1 0 -1.0 0Z",
        ],
        Icon::FileSpreadsheet => &[
            "M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z",
            "M14 2v5a1 1 0 0 0 1 1h5",
            "M8 13h2",
            "M14 13h2",
            "M8 17h2",
            "M14 17h2",
        ],
        Icon::School => &[
            "M14 21v-3a2 2 0 0 0-4 0v3",
            "M18 4.933V21",
            "m4 6 7.106-3.79a2 2 0 0 1 1.788 0L20 6",
            "m6 11-3.52 2.147a1 1 0 0 0-.48.854V19a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-5a1 1 0 0 0-.48-.853L18 11",
            "M6 4.933V21",
            "M10.0 9.0a2.0 2.0 0 1 0 4.0 0a2.0 2.0 0 1 0 -4.0 0Z",
        ],
        Icon::BadgeCheck => &[
            "M3.85 8.62a4 4 0 0 1 4.78-4.77 4 4 0 0 1 6.74 0 4 4 0 0 1 4.78 4.78 4 4 0 0 1 0 6.74 4 4 0 0 1-4.77 4.78 4 4 0 0 1-6.75 0 4 4 0 0 1-4.78-4.77 4 4 0 0 1 0-6.76Z",
            "m9 12 2 2 4-4",
        ],
        Icon::CircleDot => &[
            "M2.0 12.0a10.0 10.0 0 1 0 20.0 0a10.0 10.0 0 1 0 -20.0 0Z",
            "M11.0 12.0a1.0 1.0 0 1 0 2.0 0a1.0 1.0 0 1 0 -2.0 0Z",
        ],
        Icon::Zap => &[
            "M4 14a1 1 0 0 1-.78-1.63l9.9-10.2a.5.5 0 0 1 .86.46l-1.92 6.02A1 1 0 0 0 13 10h7a1 1 0 0 1 .78 1.63l-9.9 10.2a.5.5 0 0 1-.86-.46l1.92-6.02A1 1 0 0 0 11 14z",
        ],
        Icon::TriangleAlert => &[
            "m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3",
            "M12 9v4",
            "M12 17h.01",
        ],
        Icon::TrendingUp => &["M16 7h6v6", "m22 7-8.5 8.5-5-5L2 17"],
        Icon::TrendingDown => &["M16 17h6v-6", "m22 17-8.5-8.5-5 5L2 7"],
        Icon::Target => &[
            "M2.0 12.0a10.0 10.0 0 1 0 20.0 0a10.0 10.0 0 1 0 -20.0 0Z",
            "M6.0 12.0a6.0 6.0 0 1 0 12.0 0a6.0 6.0 0 1 0 -12.0 0Z",
            "M10.0 12.0a2.0 2.0 0 1 0 4.0 0a2.0 2.0 0 1 0 -4.0 0Z",
        ],
        Icon::Pencil => &[
            "M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z",
            "m15 5 4 4",
        ],
        Icon::RotateCcw => &[
            "M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8",
            "M3 3v5h5",
        ],
        Icon::Sunrise => &[
            "M12 2v8",
            "m4.93 10.93 1.41 1.41",
            "M2 18h2",
            "M20 18h2",
            "m19.07 10.93-1.41 1.41",
            "M22 22H2",
            "m8 6 4-4 4 4",
            "M16 18a4 4 0 0 0-8 0",
        ],
        Icon::Sunset => &[
            "M12 10V2",
            "m4.93 10.93 1.41 1.41",
            "M2 18h2",
            "M20 18h2",
            "m19.07 10.93-1.41 1.41",
            "M22 22H2",
            "m16 6-4 4-4-4",
            "M16 18a4 4 0 0 0-8 0",
        ],
        Icon::Soup => &[
            "M12 21a9 9 0 0 0 9-9H3a9 9 0 0 0 9 9Z",
            "M7 21h10",
            "M19.5 12 22 6",
            "M16.25 3c.27.1.8.53.75 1.36-.06.83-.93 1.2-1 2.02-.05.78.34 1.24.73 1.62",
            "M11.25 3c.27.1.8.53.74 1.36-.05.83-.93 1.2-.98 2.02-.06.78.33 1.24.72 1.62",
            "M6.25 3c.27.1.8.53.75 1.36-.06.83-.93 1.2-1 2.02-.05.78.34 1.24.74 1.62",
        ],
        Icon::Moon2 => &[
            "M18 5h4",
            "M20 3v4",
            "M20.985 12.486a9 9 0 1 1-9.473-9.472c.405-.022.617.46.402.803a6 6 0 0 0 8.268 8.268c.344-.215.825-.004.803.401",
        ],
        Icon::BookOpenText => &[
            "M12 7v14",
            "M16 12h2",
            "M16 8h2",
            "M3 18a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h5a4 4 0 0 1 4 4 4 4 0 0 1 4-4h5a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1h-6a3 3 0 0 0-3 3 3 3 0 0 0-3-3z",
            "M6 12h2",
            "M6 8h2",
        ],
        Icon::FingerprintPattern => &[
            "M12 10a2 2 0 0 0-2 2c0 1.02-.1 2.51-.26 4",
            "M14 13.12c0 2.38 0 6.38-1 8.88",
            "M17.29 21.02c.12-.6.43-2.3.5-3.02",
            "M2 12a10 10 0 0 1 18-6",
            "M2 16h.01",
            "M21.8 16c.2-2 .131-5.354 0-6",
            "M5 19.5C5.5 18 6 15 6 12a6 6 0 0 1 .34-2",
            "M8.65 22c.21-.66.45-1.32.57-2",
            "M9 6.8a6 6 0 0 1 9 5.2v2",
        ],
        Icon::ChartColumn => &[
            "M3 3v16a2 2 0 0 0 2 2h16",
            "M18 17V9",
            "M13 17V5",
            "M8 17v-3",
        ],
        Icon::CalendarClock => &[
            "M16 14v2.2l1.6 1",
            "M16 2v4",
            "M21 7.5V6a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h3.5",
            "M3 10h5",
            "M8 2v4",
            "M10.0 16.0a6.0 6.0 0 1 0 12.0 0a6.0 6.0 0 1 0 -12.0 0Z",
        ],
        Icon::Cookie => &[
            "M12 2a10 10 0 1 0 10 10 4 4 0 0 1-5-5 4 4 0 0 1-5-5",
            "M8.5 8.5v.01",
            "M16 15.5v.01",
            "M12 12v.01",
            "M11 17v.01",
            "M7 14v.01",
        ],
        Icon::UserCheck => &[
            "m16 11 2 2 4-4",
            "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2",
            "M5.0 7.0a4.0 4.0 0 1 0 8.0 0a4.0 4.0 0 1 0 -8.0 0Z",
        ],
        Icon::SquareActivity => &[
            "M5.0 3.0h14.0a2.0 2.0 0 0 1 2.0 2.0v14.0a2.0 2.0 0 0 1 -2.0 2.0h-14.0a2.0 2.0 0 0 1 -2.0 -2.0v-14.0a2.0 2.0 0 0 1 2.0 -2.0Z",
            "M17 12h-2l-2 5-2-10-2 5H7",
        ],
        Icon::Camera => &[
            "M14.5 4h-5L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-3l-2.5-3z",
            "M12 16a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z",
        ],
        Icon::Copy => &[
            "M10 8h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H10a2 2 0 0 1-2-2V10a2 2 0 0 1 2-2Z",
            "M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2",
        ],
        Icon::Mail => &[
            "M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Z",
            "m22 7-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 7",
        ],
        Icon::MailCheck => &[
            "M22 13V6a2 2 0 0 0-2-2H4a2 2 0 0 0-2 2v12c0 1.1.9 2 2 2h8",
            "m22 7-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 7",
            "m16 19 2 2 4-4",
        ],
        Icon::Phone => &[
            "M22 16.92v3a2 2 0 0 1-2.18 2 19.79 19.79 0 0 1-8.63-3.07 19.5 19.5 0 0 1-6-6 19.79 19.79 0 0 1-3.07-8.67A2 2 0 0 1 4.11 2h3a2 2 0 0 1 2 1.72 12.84 12.84 0 0 0 .7 2.81 2 2 0 0 1-.45 2.11L8.09 9.91a16 16 0 0 0 6 6l1.27-1.27a2 2 0 0 1 2.11-.45 12.84 12.84 0 0 0 2.81.7A2 2 0 0 1 22 16.92z",
        ],
        Icon::Bed => &["M2 4v16", "M2 8h18a2 2 0 0 1 2 2v10", "M2 17h20", "M6 8v9"],
        Icon::MessageCircle => &[
            "M2.992 16.342a2 2 0 0 1 .094 1.167l-1.065 3.29a1 1 0 0 0 1.236 1.168l3.413-.998a2 2 0 0 1 1.099.092 10 10 0 1 0-4.777-4.719",
        ],
        Icon::BedDouble => &[
            "M2 20v-8a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v8",
            "M4 10V6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v4",
            "M12 4v6",
            "M2 18h20",
        ],
        Icon::Users => &[
            "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2",
            "M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8Z",
            "M22 21v-2a4 4 0 0 0-3-3.87",
            "M16 3.13a4 4 0 0 1 0 7.75",
        ],
        Icon::Lock => &[
            "M5 11h14a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2Z",
            "M7 11V7a5 5 0 0 1 10 0v4",
        ],
        Icon::Eye => &[
            "M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0",
            "M12 12m-3 0a3 3 0 1 0 6 0a3 3 0 1 0-6 0",
        ],
        Icon::EyeOff => &[
            "M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 2.49",
            "M14.084 14.158a3 3 0 0 1-4.242-4.242",
            "M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143",
            "m2 2 20 20",
        ],
        Icon::FilePlus => &[
            "M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z",
            "M14 2v4a2 2 0 0 0 2 2h4",
            "M9 15h6",
            "M12 18v-6",
        ],
        Icon::Wifi => &[
            "M12 20h.01",
            "M2 8.82a15 15 0 0 1 20 0",
            "M5 12.859a10 10 0 0 1 14 0",
            "M8.5 16.429a5 5 0 0 1 7 0",
        ],
        Icon::Terminal => &["m4 17 6-6-6-6", "M12 19h8"],
        Icon::Server => &[
            "M2 4a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V4Z",
            "M2 16a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-4Z",
            "M6 6h.01",
            "M6 18h.01",
        ],
        Icon::Send => &[
            "M14.536 21.686a.5.5 0 0 0 .937-.024l6.5-19a.496.496 0 0 0-.635-.635l-19 6.5a.5.5 0 0 0-.024.937l7.93 3.18a2 2 0 0 1 1.112 1.11z",
            "m21.854 2.147-10.94 10.939",
        ],
        Icon::KeyRound => &[
            "M2.586 17.414A2 2 0 0 0 2 18.828V21a1 1 0 0 0 1 1h3a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h1a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h.172a2 2 0 0 0 1.414-.586l.814-.814a6.5 6.5 0 1 0-4-4z",
            "M16.5 7.5h.01",
        ],
        Icon::PartyPopper => &[
            "M5.8 11.3 2 22l10.7-3.79",
            "M4 3h.01",
            "M22 8h.01",
            "M15 2h.01",
            "M22 20h.01",
            "m22 2-2.24.75a2.9 2.9 0 0 0-1.96 3.12c.1.86-.57 1.63-1.45 1.63h-.38c-.86 0-1.6.6-1.76 1.44L14 10",
            "m22 13-.82-.33c-.86-.34-1.82.2-1.98 1.11c-.11.7-.72 1.22-1.43 1.22H17",
            "m11 2 .33.82c.34.86-.2 1.82-1.11 1.98C9.52 4.9 9 5.52 9 6.23V7",
            "M11 13c1.93 1.93 2.83 4.17 2 5-.83.83-3.07-.07-5-2-1.93-1.93-2.83-4.17-2-5 .83-.83 3.07.07 5 2Z",
        ],
        Icon::Forward => &["m15 17 5-5-5-5", "M4 18v-2a4 4 0 0 1 4-4h12"],
        Icon::ShieldCheck => &[
            "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z",
            "m9 12 2 2 4-4",
        ],
        Icon::ShieldX => &[
            "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z",
            "m14.5 9.5-5 5",
            "m9.5 9.5 5 5",
        ],
        Icon::CalendarOff => &[
            "M4.2 4.2A2 2 0 0 0 3 6v14a2 2 0 0 0 2 2h14a2 2 0 0 0 1.82-1.18",
            "M21 15.5V6a2 2 0 0 0-2-2H9.5",
            "M16 2v4",
            "M3 10h7",
            "M21 10h-5.5",
            "m2 2 20 20",
        ],
        Icon::CloudOff => &[
            "m2 2 20 20",
            "M5.782 5.782A7 7 0 0 0 9 19h8.5a4.5 4.5 0 0 0 1.307-.193",
            "M21.532 16.5A4.5 4.5 0 0 0 17.5 10h-1.79A7.008 7.008 0 0 0 10 5.07",
        ],
        Icon::CloudDownload => &[
            "M12 13v8l-4-4",
            "m12 21 4-4",
            "M4.393 15.269A7 7 0 1 1 15.71 8h1.79a4.5 4.5 0 0 1 2.436 8.284",
        ],
        Icon::Leaf => &[
            "M11 20A7 7 0 0 1 9.8 6.1C15.5 5 17 4.48 19 2c1 2 2 4.18 2 8 0 5.5-4.78 10-10 10Z",
            "M2 21c0-3 1.85-5.36 5.08-6C9.5 14.52 12 13 13 12",
        ],
        Icon::Snowflake => &[
            "m10 20-1.25-2.5L6 18",
            "m10 4-1.25 2.5L6 6",
            "m14 20 1.25-2.5L18 18",
            "m14 4 1.25 2.5L18 6",
            "m17 21-3-6h-4",
            "m17 3-3 6 1.5 3",
            "M2 12h6.5L10 9",
            "m20 10-1.5 2 1.5 2",
            "M22 12h-6.5L14 15",
            "m4 10 1.5 2L4 14",
            "m7 21 3-6-1.5-3",
            "m7 3 3 6h4",
        ],
        Icon::ExternalLink => &[
            "M15 3h6v6",
            "M10 14 21 3",
            "M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6",
        ],
        Icon::House => &[
            "M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8",
            "M3 10a2 2 0 0 1 .709-1.528l7-5.999a2 2 0 0 1 2.582 0l7 5.999A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
        ],
        Icon::EllipsisVertical => &[
            "M12 5.5a1 1 0 1 0 0-1 1 1 0 0 0 0 1Z",
            "M12 12.5a1 1 0 1 0 0-1 1 1 0 0 0 0 1Z",
            "M12 19.5a1 1 0 1 0 0-1 1 1 0 0 0 0 1Z",
        ],
    }
}

pub fn lucide(icon: Icon, size: f32, color: Color) -> El {
    lucide_stroke(icon, size, 2.0, color)
}

pub fn lucide_stroke(icon: Icon, size: f32, stroke: f32, color: Color) -> El {
    let mut shape = Shape::new();
    for d in svg_paths(icon) {
        shape = shape.stroke_svg(d, stroke, LineCap::Round, color);
    }
    canvas(shape.view_box(24.0, 24.0)).size(size, size)
}

/// Active/filled variant of a bottom-nav tab icon matching `shell/src/vitapmate/NavIcons.kt`
/// (`FilledCalendarDays`, `FilledUserCheck`, `FilledLayoutGrid`, `FilledChartColumn`,
/// `FilledGraduationCap`, `FilledBookOpen`, `FilledCalendarClock`, and `autoFilledIcon`).
pub fn nav_icon_filled(tab_id: &str, fallback: Icon, size: f32, color: Color) -> El {
    let key = if tab_id == "mess_or_exams" && fallback == Icon::CalendarClock {
        "exams"
    } else {
        tab_id
    };
    let shape = match key {
        "timetable" | "calendar" => Shape::new()
            .stroke_svg("M8 2V5.5", 2.2, LineCap::Round, color)
            .stroke_svg("M16 2V5.5", 2.2, LineCap::Round, color)
            .fill_svg(
                "M5 4H19A2.2 2.2 0 0 1 21.2 6.2V9.1H2.8V6.2A2.2 2.2 0 0 1 5 4Z",
                color,
            )
            .fill_svg_with(
                "M2.8 10.6H21.2V19.8A2.2 2.2 0 0 1 19 22H5A2.2 2.2 0 0 1 2.8 19.8Z \
                 M8.95 14.3A1.15 1.15 0 1 0 6.65 14.3A1.15 1.15 0 1 0 8.95 14.3Z \
                 M13.15 14.3A1.15 1.15 0 1 0 10.85 14.3A1.15 1.15 0 1 0 13.15 14.3Z \
                 M17.35 14.3A1.15 1.15 0 1 0 15.05 14.3A1.15 1.15 0 1 0 17.35 14.3Z \
                 M8.95 18.2A1.15 1.15 0 1 0 6.65 18.2A1.15 1.15 0 1 0 8.95 18.2Z \
                 M13.15 18.2A1.15 1.15 0 1 0 10.85 18.2A1.15 1.15 0 1 0 13.15 18.2Z \
                 M17.35 18.2A1.15 1.15 0 1 0 15.05 18.2A1.15 1.15 0 1 0 17.35 18.2Z",
                FillRule::EvenOdd,
                color,
            ),
        "attendance" => Shape::new()
            .fill_svg("M13.3 7A4.3 4.3 0 1 0 4.7 7A4.3 4.3 0 1 0 13.3 7Z", color)
            .fill_svg(
                "M2 20.2V19A4.2 4.2 0 0 1 6.2 14.8H11.8A4.2 4.2 0 0 1 16 19V20.2A1.2 1.2 0 0 1 14.8 21.4H3.2A1.2 1.2 0 0 1 2 20.2Z",
                color,
            )
            .stroke_svg("M16 11.2L18.2 13.4L22.2 9.2", 2.5, LineCap::Round, color),
        "more" => Shape::new()
            .fill_svg(
                "M4.6 2.6H8.4A2 2 0 0 1 10.4 4.6V8.4A2 2 0 0 1 8.4 10.4H4.6A2 2 0 0 1 2.6 8.4V4.6A2 2 0 0 1 4.6 2.6Z \
                 M15.6 2.6H19.4A2 2 0 0 1 21.4 4.6V8.4A2 2 0 0 1 19.4 10.4H15.6A2 2 0 0 1 13.6 8.4V4.6A2 2 0 0 1 15.6 2.6Z \
                 M15.6 13.6H19.4A2 2 0 0 1 21.4 15.6V19.4A2 2 0 0 1 19.4 21.4H15.6A2 2 0 0 1 13.6 19.4V15.6A2 2 0 0 1 15.6 13.6Z \
                 M4.6 13.6H8.4A2 2 0 0 1 10.4 15.6V19.4A2 2 0 0 1 8.4 21.4H4.6A2 2 0 0 1 2.6 19.4V15.6A2 2 0 0 1 4.6 13.6Z",
                color,
            ),
        "marks" => Shape::new()
            .stroke_svg("M3 3V19A2 2 0 0 0 5 21H21", 2.2, LineCap::Round, color)
            .fill_svg(
                "M8.3 12.2H9.3A1.1 1.1 0 0 1 10.4 13.3V17.3A1.1 1.1 0 0 1 9.3 18.4H8.3A1.1 1.1 0 0 1 7.2 17.3V13.3A1.1 1.1 0 0 1 8.3 12.2Z \
                 M13.3 6.2H14.3A1.1 1.1 0 0 1 15.4 7.3V17.3A1.1 1.1 0 0 1 14.3 18.4H13.3A1.1 1.1 0 0 1 12.2 17.3V7.3A1.1 1.1 0 0 1 13.3 6.2Z \
                 M18.3 9.5H19.3A1.1 1.1 0 0 1 20.4 10.6V17.3A1.1 1.1 0 0 1 19.3 18.4H18.3A1.1 1.1 0 0 1 17.2 17.3V10.6A1.1 1.1 0 0 1 18.3 9.5Z",
                color,
            ),
        "grades" => Shape::new()
            .fill_svg(
                "M12 3.6L22.2 8.8A0.8 0.8 0 0 1 22.2 10.2L12 15.4L1.8 10.2A0.8 0.8 0 0 1 1.8 8.8Z",
                color,
            )
            .fill_svg(
                "M6 13.6L12 16.7L18 13.6V17.5C18 19.3 15.3 20.6 12 20.6C8.7 20.6 6 19.3 6 17.5Z",
                color,
            )
            .stroke_svg("M22 10V16.5", 2.1, LineCap::Round, color),
        "coursepage" => Shape::new()
            .fill_svg(
                "M2.4 4.2H7.8A3.6 3.6 0 0 1 11.3 7.8V20.4A2.8 2.8 0 0 0 8.6 18.2H2.4A0.8 0.8 0 0 1 1.6 17.4V5A0.8 0.8 0 0 1 2.4 4.2Z",
                color,
            )
            .fill_svg(
                "M21.6 4.2H16.2A3.6 3.6 0 0 0 12.7 7.8V20.4A2.8 2.8 0 0 1 15.4 18.2H21.6A0.8 0.8 0 0 0 22.4 17.4V5A0.8 0.8 0 0 0 21.6 4.2Z",
                color,
            ),
        "exams" => Shape::new()
            .stroke_svg("M8 2V5.5", 2.2, LineCap::Round, color)
            .stroke_svg("M16 2V5.5", 2.2, LineCap::Round, color)
            .fill_svg(
                "M5 4H19A2.2 2.2 0 0 1 21.2 6.2V9H2.8V6.2A2.2 2.2 0 0 1 5 4Z",
                color,
            )
            .fill_svg(
                "M2.8 10.5H12A6.8 6.8 0 0 0 9.6 21.8H5A2.2 2.2 0 0 1 2.8 19.6Z",
                color,
            )
            .fill_svg_with(
                "M22.0 16.4A5.6 5.6 0 1 0 10.8 16.4A5.6 5.6 0 1 0 22.0 16.4Z \
                 M16.4 13.3H16.4A0.8 0.8 0 0 1 17.2 14.1V16.4A0.8 0.8 0 0 1 16.4 17.2H16.4A0.8 0.8 0 0 1 15.6 16.4V14.1A0.8 0.8 0 0 1 16.4 13.3Z \
                 M16.4 15.6H18.4A0.8 0.8 0 0 1 19.2 16.4V16.4A0.8 0.8 0 0 1 18.4 17.2H16.4A0.8 0.8 0 0 1 15.6 16.4V16.4A0.8 0.8 0 0 1 16.4 15.6Z",
                FillRule::EvenOdd,
                color,
            ),
        _ => {
            let mut s = Shape::new();
            let duotone = color.alpha(color.a * 0.34);
            for d in svg_paths(fallback) {
                if d.contains('Z') || d.contains('z') {
                    s = s.fill_svg(d, duotone);
                }
                s = s.stroke_svg(d, 2.5, LineCap::Round, color);
            }
            s
        }
    };
    canvas(shape.view_box(24.0, 24.0)).size(size, size)
}

/// Material 3 Expressive scalloped polygon badge shapes (`Cookie9Sided`, `Cookie7Sided`, `Sunny`,
/// `Burst`, `Clover4Leaf`) rendered as crisp smooth GPU vector polygons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeShape {
    Cookie9,
    Cookie7,
    Cookie6,
    Cookie4,
    Sunny,
    Burst,
    Clover4,
    Circle,
}

pub fn scalloped_shape(kind: BadgeShape, size: f32, fill: Color) -> Shape {
    let cx = size * 0.5;
    let cy = size * 0.5;
    let (lobes, amp, phase): (f32, f32, f32) = match kind {
        BadgeShape::Cookie9 => (9.0, 0.085, 0.0),
        BadgeShape::Cookie7 => (7.0, 0.095, -std::f32::consts::FRAC_PI_2),
        BadgeShape::Cookie6 => (6.0, 0.1, 0.0),
        BadgeShape::Cookie4 => (4.0, 0.105, 0.0),
        BadgeShape::Sunny => (8.0, 0.085, 0.0),
        BadgeShape::Burst => (12.0, 0.135, 0.0),
        BadgeShape::Clover4 => (4.0, 0.17, std::f32::consts::FRAC_PI_4),
        BadgeShape::Circle => (0.0, 0.0, 0.0),
    };
    let steps = 128usize;
    let r_base = (size * 0.48) / (1.0 + amp);
    let mut pts = Vec::with_capacity(steps);
    for i in 0..steps {
        let theta = (i as f32 / steps as f32) * TAU;
        let r = if lobes > 0.0 {
            r_base * (1.0 + amp * (lobes * (theta + phase)).cos())
        } else {
            size * 0.48
        };
        pts.push([cx + r * theta.cos(), cy + r * theta.sin()]);
    }
    Shape::new().fill(pts, fill).view_box(size, size)
}

/// A scalloped Material 3 Expressive shape container with centered overlay content.
pub fn expressive_badge(kind: BadgeShape, size: f32, fill: Color, content: El) -> El {
    el().size(size, size)
        .center()
        .child(
            canvas(scalloped_shape(kind, size, fill))
                .size(size, size)
                .absolute(0.0, 0.0),
        )
        .child(content)
}

/// A small vertical line / dot canvas for the Timetable timeline node (Done / Now / Next / Later).
const NOW_PING_WGSL: &str = r#"
fn out_linear(rgb: vec3<f32>, alpha: f32) -> vec4<f32> {
    let a = clamp(alpha, 0.0, 1.0);
    if (u_rune.srgb_blend != 0u) {
        return vec4<f32>(rune_linear_to_srgb(rgb) * a, a);
    }
    return vec4<f32>(rgb * a, a);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let accent = vec4<f32>(rune_param(0u), rune_param(1u), rune_param(2u), rune_param(3u));
    let on_accent = vec4<f32>(rune_param(4u), rune_param(5u), rune_param(6u), rune_param(7u));
    let surface = vec4<f32>(rune_param(8u), rune_param(9u), rune_param(10u), rune_param(11u));
    let node_r = max(rune_param(12u), 5.0);

    let pos = (in.uv - vec2<f32>(0.5)) * u_rune.size;
    let d = length(pos);
    let aa = 1.25 / max(u_rune.scale, 1.0);

    // Matches `ClassItem.kt`: 1800ms EaseOutQuint repeating halo ping.
    let ping_raw = fract(max(u_rune.time, 0.0) / 1.8);
    let inv = 1.0 - ping_raw;
    let ping = 1.0 - inv * inv * inv * inv * inv;

    var rgb = vec3<f32>(0.0);
    var a = 0.0;

    // 1. Expanding outer halo ping
    let halo_r = node_r + 3.0 + ping * 6.0;
    let halo_a = (1.0 - smoothstep(-aa, aa, d - halo_r)) * accent.a * 0.35 * (1.0 - ping);
    if (halo_a > 0.0001) {
        rgb = accent.rgb;
        a = halo_a;
    }

    // 2. Surface cut-out behind core
    let surf_a = (1.0 - smoothstep(-aa, aa, d - (node_r + 3.0))) * surface.a;
    if (surf_a > 0.0001) {
        let na = surf_a + a * (1.0 - surf_a);
        rgb = (surface.rgb * surf_a + rgb * a * (1.0 - surf_a)) / max(na, 0.0001);
        a = na;
    }

    // 3. Soft accent ring
    let ring_a = (1.0 - smoothstep(-aa, aa, d - (node_r + 3.0))) * accent.a * 0.28;
    if (ring_a > 0.0001) {
        let na = ring_a + a * (1.0 - ring_a);
        rgb = (accent.rgb * ring_a + rgb * a * (1.0 - ring_a)) / max(na, 0.0001);
        a = na;
    }

    // 4. Solid accent core
    let core_a = (1.0 - smoothstep(-aa, aa, d - node_r)) * accent.a;
    if (core_a > 0.0001) {
        let na = core_a + a * (1.0 - core_a);
        rgb = (accent.rgb * core_a + rgb * a * (1.0 - core_a)) / max(na, 0.0001);
        a = na;
    }

    // 5. Inner onAccent center dot (3dp radius)
    let dot_a = (1.0 - smoothstep(-aa, aa, d - 3.0)) * on_accent.a;
    if (dot_a > 0.0001) {
        let na = dot_a + a * (1.0 - dot_a);
        rgb = (on_accent.rgb * dot_a + rgb * a * (1.0 - dot_a)) / max(na, 0.0001);
        a = na;
    }

    return out_linear(rgb, a);
}
"#;

pub fn now_ping_spec() -> &'static rune::ShaderSpec {
    static SPEC: std::sync::OnceLock<rune::ShaderSpec> = std::sync::OnceLock::new();
    SPEC.get_or_init(|| rune::ShaderSpec::new(NOW_PING_WGSL))
}

pub fn timeline_node(
    state: TimelineNodeState,
    size: f32,
    accent: Color,
    on_accent: Color,
    surface: Color,
    outline: Color,
) -> El {
    let r = size * 0.5;
    if state == TimelineNodeState::Now {
        // Render expanding EaseOutQuint halo ping without growing the layout box.
        let halo_box = size + 20.0;
        let pad = (halo_box - size) * 0.5;
        return el().size(size, size).child(
            el().absolute(-pad, -pad)
                .size(halo_box, halo_box)
                .inert()
                .shader(
                    rune::ElementShader::new(now_ping_spec())
                        .with_clock()
                        .uniform_color(accent)
                        .uniform_color(on_accent)
                        .uniform_color(surface)
                        .uniform_f32(r),
                ),
        );
    }
    let mut shape = Shape::new();
    match state {
        TimelineNodeState::Done => {
            shape = shape.fill(circle_pts(r, r, r, 32), accent);
            // crisp check inside
            shape = shape
                .line(
                    [r * 0.56, r * 1.02],
                    [r * 0.88, r * 1.32],
                    1.8,
                    LineCap::Round,
                    on_accent,
                )
                .line(
                    [r * 0.88, r * 1.32],
                    [r * 1.46, r * 0.68],
                    1.8,
                    LineCap::Round,
                    on_accent,
                );
        }
        TimelineNodeState::Now => {}
        TimelineNodeState::Next => {
            shape = shape
                .fill(circle_pts(r, r, r, 32), surface)
                .stroke(circle_pts(r, r, r - 1.5, 32), 2.2, accent)
                .fill(circle_pts(r, r, r * 0.34, 24), accent);
        }
        TimelineNodeState::Later => {
            shape = shape.fill(circle_pts(r, r, r, 32), surface).stroke(
                circle_pts(r, r, r - 1.5, 32),
                1.8,
                outline,
            );
        }
    }
    canvas(shape.view_box(size, size)).size(size, size)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimelineNodeState {
    Done,
    Now,
    Next,
    Later,
}

fn circle_pts(cx: f32, cy: f32, r: f32, n: usize) -> Vec<[f32; 2]> {
    (0..=n)
        .map(|i| {
            let a = (i as f32 / n as f32) * TAU;
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()
}
