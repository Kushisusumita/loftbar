//! The icon set: 24-unit stroke icons, stored as SVG path data.

use serde::{Deserialize, Serialize};

/// Side of the square every icon is drawn in.
pub const VIEW_BOX: f32 = 24.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Icon {
    // Folder icons: the ones a folder can be given.
    #[default]
    Dir,
    Pad,
    Work,
    Img,
    Play,
    Code,
    Book,
    Note,
    Down,
    Doc,
    Globe,
    Chat,
    Star,
    Heart,
    Home,
    User,
    Users,
    Camera,
    Film,
    Mic,
    Headphones,
    Disc,
    Mail,
    Send,
    Inbox,
    Bell,
    Cloud,
    Wifi,
    Link,
    Lock,
    Key,
    Shield,
    Wrench,
    Cpu,
    Monitor,
    Phone,
    Server,
    Database,
    Terminal,
    Save,
    Table,
    Chart,
    Archive,
    Package,
    Layers,
    Grid,
    Bookmark,
    Tag,
    Flag,
    Pin,
    Map,
    Calendar,
    Clock,
    Cart,
    Card,
    Wallet,
    Gift,
    Trophy,
    Crown,
    Dice,
    Smile,
    Coffee,
    Palette,
    Bulb,
    Zap,
    Flame,
    Leaf,
    Sun,
    Moon,
    Cap,
    Flask,
    Health,
    Dumbbell,
    File,
    Files,
    Clipboard,
    FolderOpen,
    Zip,
    Slides,
    Notebook,
    Pencil,
    Printer,
    Calculator,
    Paperclip,
    Scissors,
    Ruler,
    BookOpen,
    News,
    Feather,
    Tv,
    Speaker,
    Radio,
    Video,
    Queue,
    Megaphone,
    Laptop,
    Tablet,
    Keyboard,
    Mouse,
    Plug,
    Battery,
    Drive,
    Router,
    Watch,
    Joystick,
    Webcam,
    Branch,
    Bug,
    Robot,
    Share,
    CloudDown,
    Feed,
    Barcode,
    Call,
    Hammer,
    Magnet,
    Umbrella,
    Bag,
    Backpack,
    Glasses,
    Shirt,
    Gem,
    Anchor,
    Compass,
    Hourglass,
    Alarm,
    Timer,
    Target,
    Medal,
    Like,
    Eye,
    Search,
    Lifebuoy,
    Help,
    Ticket,
    Blocks,
    Wand,
    Ghost,
    Tree,
    Sprout,
    Mountain,
    Drop,
    Snow,
    Rain,
    Sparkles,
    Paw,
    Car,
    Truck,
    Bike,
    Plane,
    Boat,
    Rocket,
    Navigate,
    Building,
    Shop,
    Bank,
    Factory,
    Tent,
    Bed,
    Door,
    Utensils,
    Pizza,
    Cake,
    Apple,
    Glass,
    IceCream,
    Bottle,
    Ball,
    Pawn,
    Cards,
    Percent,
    Coin,
    Safe,
    Receipt,
    Scales,
    Circle,
    Square,
    Triangle,
    Hash,
    Infinity,
    Done,
    Power,
    Unlock,
    Alert,
    Atom,
    Thermometer,
    Pulse,
    // Interface glyphs.
    Tune,
    Wide,
    Pen,
    Move,
    Bin,
    NewDir,
    Left,
    Right,
    Up,
    DownArrow,
    Plus,
    Minus,
    Text,
    Hide,
    Close,
    More,
    Check,
    List,
    Exit,
    Grip,
    Refresh,
    Info,
    Upload,
    Lang,
    Undo,
    External,
    Loader,
    GitHub,
    Sort,
    /// A screen with a bar along its top: where the panel is.
    Dock,
    /// A pill: the shape of the panel.
    Pill,
    /// A disc, half of it hatched: how much shows through.
    Opacity,
    /// Tiles of unlike heights in two columns: pictures laid as a wall.
    Mosaic,
    /// Three upright panes side by side: a folder beside what is in it.
    Columns,
    /// A table: lines under a line of titles.
    Rows,
    /// A list: names in two columns, a mark before each.
    Names,
    /// Two sheets, one behind the other: a copy.
    Copy,
}

impl Icon {
    /// Every icon a folder can wear, in the order the picker shows them.
    pub const FOLDER: [Icon; 187] = [
        Icon::Dir,
        Icon::Pad,
        Icon::Work,
        Icon::Img,
        Icon::Play,
        Icon::Code,
        Icon::Book,
        Icon::Note,
        Icon::Down,
        Icon::Doc,
        Icon::Globe,
        Icon::Chat,
        Icon::Star,
        Icon::Heart,
        Icon::Home,
        Icon::User,
        Icon::Users,
        Icon::Camera,
        Icon::Film,
        Icon::Mic,
        Icon::Headphones,
        Icon::Disc,
        Icon::Mail,
        Icon::Send,
        Icon::Inbox,
        Icon::Bell,
        Icon::Cloud,
        Icon::Wifi,
        Icon::Link,
        Icon::Lock,
        Icon::Key,
        Icon::Shield,
        Icon::Wrench,
        Icon::Cpu,
        Icon::Monitor,
        Icon::Phone,
        Icon::Server,
        Icon::Database,
        Icon::Terminal,
        Icon::Save,
        Icon::Table,
        Icon::Chart,
        Icon::Archive,
        Icon::Package,
        Icon::Layers,
        Icon::Grid,
        Icon::Bookmark,
        Icon::Tag,
        Icon::Flag,
        Icon::Pin,
        Icon::Map,
        Icon::Calendar,
        Icon::Clock,
        Icon::Cart,
        Icon::Card,
        Icon::Wallet,
        Icon::Gift,
        Icon::Trophy,
        Icon::Crown,
        Icon::Dice,
        Icon::Smile,
        Icon::Coffee,
        Icon::Palette,
        Icon::Bulb,
        Icon::Zap,
        Icon::Flame,
        Icon::Leaf,
        Icon::Sun,
        Icon::Moon,
        Icon::Cap,
        Icon::Flask,
        Icon::Health,
        Icon::Dumbbell,
        Icon::File,
        Icon::Files,
        Icon::Clipboard,
        Icon::FolderOpen,
        Icon::Zip,
        Icon::Slides,
        Icon::Notebook,
        Icon::Pencil,
        Icon::Printer,
        Icon::Calculator,
        Icon::Paperclip,
        Icon::Scissors,
        Icon::Ruler,
        Icon::BookOpen,
        Icon::News,
        Icon::Feather,
        Icon::Tv,
        Icon::Speaker,
        Icon::Radio,
        Icon::Video,
        Icon::Queue,
        Icon::Megaphone,
        Icon::Laptop,
        Icon::Tablet,
        Icon::Keyboard,
        Icon::Mouse,
        Icon::Plug,
        Icon::Battery,
        Icon::Drive,
        Icon::Router,
        Icon::Watch,
        Icon::Joystick,
        Icon::Webcam,
        Icon::Branch,
        Icon::Bug,
        Icon::Robot,
        Icon::Share,
        Icon::CloudDown,
        Icon::Feed,
        Icon::Barcode,
        Icon::Call,
        Icon::Hammer,
        Icon::Magnet,
        Icon::Umbrella,
        Icon::Bag,
        Icon::Backpack,
        Icon::Glasses,
        Icon::Shirt,
        Icon::Gem,
        Icon::Anchor,
        Icon::Compass,
        Icon::Hourglass,
        Icon::Alarm,
        Icon::Timer,
        Icon::Target,
        Icon::Medal,
        Icon::Like,
        Icon::Eye,
        Icon::Search,
        Icon::Lifebuoy,
        Icon::Help,
        Icon::Ticket,
        Icon::Blocks,
        Icon::Wand,
        Icon::Ghost,
        Icon::Tree,
        Icon::Sprout,
        Icon::Mountain,
        Icon::Drop,
        Icon::Snow,
        Icon::Rain,
        Icon::Sparkles,
        Icon::Paw,
        Icon::Car,
        Icon::Truck,
        Icon::Bike,
        Icon::Plane,
        Icon::Boat,
        Icon::Rocket,
        Icon::Navigate,
        Icon::Building,
        Icon::Shop,
        Icon::Bank,
        Icon::Factory,
        Icon::Tent,
        Icon::Bed,
        Icon::Door,
        Icon::Utensils,
        Icon::Pizza,
        Icon::Cake,
        Icon::Apple,
        Icon::Glass,
        Icon::IceCream,
        Icon::Bottle,
        Icon::Ball,
        Icon::Pawn,
        Icon::Cards,
        Icon::Percent,
        Icon::Coin,
        Icon::Safe,
        Icon::Receipt,
        Icon::Scales,
        Icon::Circle,
        Icon::Square,
        Icon::Triangle,
        Icon::Hash,
        Icon::Infinity,
        Icon::Done,
        Icon::Power,
        Icon::Unlock,
        Icon::Alert,
        Icon::Atom,
        Icon::Thermometer,
        Icon::Pulse,
    ];

    /// Icons the interface draws itself with.
    pub const GLYPHS: [Icon; 37] = [
        Icon::Tune,
        Icon::Wide,
        Icon::Pen,
        Icon::Move,
        Icon::Bin,
        Icon::NewDir,
        Icon::Left,
        Icon::Right,
        Icon::Up,
        Icon::DownArrow,
        Icon::Plus,
        Icon::Minus,
        Icon::Text,
        Icon::Hide,
        Icon::Close,
        Icon::More,
        Icon::Check,
        Icon::List,
        Icon::Exit,
        Icon::Grip,
        Icon::Refresh,
        Icon::Info,
        Icon::Upload,
        Icon::Lang,
        Icon::Undo,
        Icon::External,
        Icon::Loader,
        Icon::GitHub,
        Icon::Sort,
        Icon::Dock,
        Icon::Pill,
        Icon::Opacity,
        Icon::Mosaic,
        Icon::Columns,
        Icon::Rows,
        Icon::Names,
        Icon::Copy,
    ];

    /// The variant declared last.
    #[cfg(test)]
    const LAST: Icon = Icon::Copy;

    pub const fn path(self) -> &'static str {
        match self {
            Icon::Dir => "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
            Icon::Pad => {
                "M7 8h10a4 4 0 0 1 4 4v2.5a2.5 2.5 0 0 1-4.6 1.4L15.2 14H8.8l-1.2 1.9A2.5 2.5 0 0 1 3 14.5V12a4 4 0 0 1 4-4zM8 10.2v2.6M6.7 11.5h2.6M15.5 10.6h.01M17.3 12.4h.01"
            }
            Icon::Work => "M4 8h16v11H4zM9 8V5h6v3M4 13h16",
            Icon::Img => "M4 5h16v14H4zM4 16l4.5-4.5 3.5 3.5 2.5-2.5L20 18M15 9.5h.01",
            Icon::Play => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM10 8.5l5 3.5-5 3.5z",
            Icon::Code => "M8 8l-4 4 4 4M16 8l4 4-4 4M13.5 6l-3 12",
            Icon::Book => "M5 5a2 2 0 0 1 2-2h12v15H7a2 2 0 0 0-2 2zM5 20a2 2 0 0 0 2 2h12v-4",
            Icon::Note => "M9 18V6l10-2v12M9 18a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0zM19 16a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0z",
            Icon::Down => "M12 4v11M7 11l5 5 5-5M5 20h14",
            Icon::Doc => "M7 3h7l4 4v14H7zM14 3v4h4M10 12h5M10 16h5",
            Icon::Globe => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM3 12h18M12 3c2.6 2.8 2.6 15.2 0 18M12 3c-2.6 2.8-2.6 15.2 0 18",
            Icon::Chat => "M4 5h16v11H10l-4 4v-4H4z",
            Icon::Star => "M12 3l2.7 5.6 6.1.8-4.5 4.3 1.1 6.1L12 17l-5.4 2.8 1.1-6.1L3.2 9.4l6.1-.8z",
            Icon::Heart => "M12 20C5.5 15.5 3 12.5 3 9.2A4.7 4.7 0 0 1 12 7.3 4.7 4.7 0 0 1 21 9.2c0 3.3-2.5 6.3-9 10.8z",
            Icon::Home => "M4 11l8-7 8 7v9h-5v-6H9v6H4z",
            Icon::User => "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM5 20a7 7 0 0 1 14 0",
            Icon::Users => {
                "M9 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM3 20a6 6 0 0 1 12 0M16 4.3a3.5 3.5 0 0 1 0 6.4M17.5 14.3A6 6 0 0 1 21 20"
            }
            Icon::Camera => "M4 8h3l2-3h6l2 3h3v11H4zM12 16.5a3 3 0 1 0 0-6 3 3 0 0 0 0 6z",
            Icon::Film => "M4 5h16v14H4zM8 5v14M16 5v14M4 9.7h4M4 14.3h4M16 9.7h4M16 14.3h4",
            Icon::Mic => "M12 15a3 3 0 0 0 3-3V6a3 3 0 0 0-6 0v6a3 3 0 0 0 3 3zM6 11.5a6 6 0 0 0 12 0M12 17.5V21",
            Icon::Headphones => "M4 14v-2a8 8 0 0 1 16 0v2M4 14h3v6H5a1 1 0 0 1-1-1zM20 14h-3v6h2a1 1 0 0 0 1-1z",
            Icon::Disc => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 14.5a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5z",
            Icon::Mail => "M3 6h18v12H3zM3 7l9 6.5L21 7",
            Icon::Send => "M21 3L3 10.5l7.5 3L13.5 21zM10.5 13.5L21 3",
            Icon::Inbox => "M4 13.5l2.5-8h11l2.5 8v6H4zM4 13.5h4.5l1.5 2.5h4l1.5-2.5H20",
            Icon::Bell => "M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 2h-15zM10 20.5a2.2 2.2 0 0 0 4 0",
            Icon::Cloud => "M7 18a4.5 4.5 0 0 1-.6-8.96A6 6 0 0 1 18 10.5a3.8 3.8 0 0 1-.5 7.5z",
            Icon::Wifi => "M3.5 9.5a12 12 0 0 1 17 0M6.5 13a7.8 7.8 0 0 1 11 0M9.5 16.3a3.6 3.6 0 0 1 5 0M12 19.5h.01",
            Icon::Link => "M10 14a4.3 4.3 0 0 0 6 0l3-3a4.3 4.3 0 0 0-6-6l-1 1M14 10a4.3 4.3 0 0 0-6 0l-3 3a4.3 4.3 0 0 0 6 6l1-1",
            Icon::Lock => "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3M12 14.5v2",
            Icon::Key => "M8 19a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM10.8 12.2L20 3M16.5 6.5l2.5 2.5M14 9l2 2",
            Icon::Shield => "M12 3l7 2.5v5.6c0 4.3-2.8 7.7-7 9.4-4.2-1.7-7-5.1-7-9.4V5.5z",
            Icon::Wrench => "M15 4.5a4.5 4.5 0 0 0-5.6 5.6L4 15.5V20h4.5l5.4-5.4A4.5 4.5 0 0 0 19.5 9l-3 3-3.5-1-1-3.5z",
            Icon::Cpu => "M7 7h10v10H7zM10 10h4v4h-4zM10 3v4M14 3v4M10 17v4M14 17v4M3 10h4M3 14h4M17 10h4M17 14h4",
            Icon::Monitor => "M3 5h18v11H3zM9 20h6M12 16v4",
            Icon::Phone => "M8 3h8v18H8zM11 18h2",
            Icon::Server => "M4 5h16v6H4zM4 13h16v6H4zM7.5 8h.01M7.5 16h.01",
            Icon::Database => "M5 6.5a7 3.5 0 0 0 14 0 7 3.5 0 0 0-14 0zM5 6.5v11a7 3.5 0 0 0 14 0v-11M5 12a7 3.5 0 0 0 14 0",
            Icon::Terminal => "M4 5h16v14H4zM7.5 9.5l3 2.5-3 2.5M12.5 15h4",
            Icon::Save => "M5 4h11l3 3v13H5zM8.5 4v5h6V4M8 20v-6h8v6",
            Icon::Table => "M4 5h16v14H4zM4 10h16M4 14.5h16M10 5v14",
            Icon::Chart => "M4 4v16h16M8 16v-4M12.5 16V8M17 16v-6",
            Icon::Archive => "M3 5h18v4H3zM5 9v10h14V9M10 13h4",
            Icon::Package => "M12 3l8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9",
            Icon::Layers => "M12 3l9 5-9 5-9-5zM3 12.5l9 5 9-5M3 16.5l9 5 9-5",
            Icon::Grid => "M4 4h6.5v6.5H4zM13.5 4H20v6.5h-6.5zM4 13.5h6.5V20H4zM13.5 13.5H20V20h-6.5z",
            Icon::Bookmark => "M6 3h12v18l-6-4.5L6 21z",
            Icon::Tag => "M4 4h8l8.5 8.5-8 8L4 12zM8.5 8.5h.01",
            Icon::Flag => "M5 21V4M5 4.5h13l-2.5 4 2.5 4H5",
            Icon::Pin => "M12 21c-4.2-4.6-6.5-8-6.5-11a6.5 6.5 0 0 1 13 0c0 3-2.3 6.4-6.5 11zM12 12.5a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5z",
            Icon::Map => "M3 6.5l6-2.5 6 2.5 6-2.5v13.5l-6 2.5-6-2.5-6 2.5zM9 4v13.5M15 6.5V20",
            Icon::Calendar => "M4 6h16v14H4zM4 10.5h16M8.5 3.5v4M15.5 3.5v4",
            Icon::Clock => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7.5V12l3 2",
            Icon::Cart => "M3 4h2.5l2.3 11h10.4L20 7.5H6.3M9 20h.01M17 20h.01",
            Icon::Card => "M3 6h18v12H3zM3 10.5h18M7 14.5h3",
            Icon::Wallet => "M4 7.5h16v11H4zM4 7.5l11-3.5v3.5M16 13h.01",
            Icon::Gift => "M4 9h16v4H4zM5.5 13v7h13v-7M12 9v11M12 9C10.5 4 5.5 5 7.5 9M12 9c1.5-5 6.5-4 4.5 0",
            Icon::Trophy => "M8 4h8v5a4 4 0 0 1-8 0zM8 5.5H5a3 3 0 0 0 3 4M16 5.5h3a3 3 0 0 1-3 4M12 13v4M8.5 20h7M10 17h4",
            Icon::Crown => "M4 8l4 4 4-6.5 4 6.5 4-4-1.5 10h-13z",
            Icon::Dice => "M5 5h14v14H5zM9 9h.01M15 9h.01M12 12h.01M9 15h.01M15 15h.01",
            Icon::Smile => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM8.5 14a4.5 4.5 0 0 0 7 0M9 9.5h.01M15 9.5h.01",
            Icon::Coffee => "M5 9h11v6a4 4 0 0 1-4 4H9a4 4 0 0 1-4-4zM16 10h1.5a2.5 2.5 0 0 1 0 5H16M8 3v2.5M12 3v2.5",
            Icon::Palette => {
                "M12 3a9 9 0 1 0 0 18c1.4 0 2-1 1.4-2.2-.7-1.5.3-2.8 1.9-2.8H18a3 3 0 0 0 3-3c0-5.5-4-10-9-10zM7.5 12h.01M9.5 8h.01M14.5 7.5h.01"
            }
            Icon::Bulb => "M9 17.5h6M10 20.5h4M8.5 14.5A6 6 0 1 1 15.5 14.5c-.4.5-.5 1-.5 1.5v1.5H9V16c0-.5-.1-1-.5-1.5z",
            Icon::Zap => "M13 3L5 13.5h6L10.5 21 19 10h-6z",
            Icon::Flame => {
                "M12 21c-3.6 0-6-2.5-6-5.8 0-2.5 1.5-4.2 3-6 .3 1.6 1 2.5 2 3 0-3.5 1-6.5 3.5-9 .3 3.5 3.5 6.5 3.5 11.5 0 3.6-2.4 6.3-6 6.3z"
            }
            Icon::Leaf => "M5 19C5 10 10 5 20 4c0 10-5 15-13 15M5 19c3-5 6-8 10-10",
            Icon::Sun => {
                "M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4"
            }
            Icon::Moon => "M12 3a6.5 6.5 0 0 0 9 9 9 9 0 1 1-9-9z",
            Icon::Cap => "M2.5 9.5L12 5l9.5 4.5L12 14zM6.5 11.5V16c1.5 1.5 3.3 2.2 5.5 2.2c2.2 0 4-.7 5.5-2.2v-4.5",
            Icon::Flask => "M9.5 3h5M10.5 3v6L5 18.5A1.7 1.7 0 0 0 6.5 21h11a1.7 1.7 0 0 0 1.5-2.5L13.5 9V3M8 14.5h8",
            Icon::Health => "M9.5 4h5v5.5H20v5h-5.5V20h-5v-5.5H4v-5h5.5z",
            Icon::Dumbbell => "M4 9v6M7 6.5v11M17 6.5v11M20 9v6M7 12h10",
            Icon::File => "M7 3h7l4 4v14H7zM14 3v4h4",
            Icon::Files => "M9 7h8l3 3v11H9zM9 17H5V3h8l2 2",
            Icon::Clipboard => "M8 5H6v16h12V5h-2M9 3h6v4H9zM9.5 12h5M9.5 16h5",
            Icon::FolderOpen => "M3 18V7a2 2 0 0 1 2-2h4l2 2h7a2 2 0 0 1 2 2v1M3 18l2.5-7h16L19 18z",
            Icon::Zip => "M7 3h7l4 4v14H7zM11 3v2M11 7v2M11 11v2M11 15v3h2v-3",
            Icon::Slides => "M3 4h18v11H3zM12 15v3M8 21l4-3 4 3",
            Icon::Notebook => "M7 3h11v18H7zM4.5 7h3M4.5 12h3M4.5 17h3M11 8h4",
            Icon::Pencil => "M4 20l1-4L16.5 4.5l3 3L8 19zM14.5 6.5l3 3",
            Icon::Printer => "M7 8V3h10v5M7 17H4V9h16v8h-3M7 14h10v7H7z",
            Icon::Calculator => {
                "M6 3h12v18H6zM9 7h6M9 11.5h.01M12 11.5h.01M15 11.5h.01M9 14.5h.01M12 14.5h.01M15 14.5h.01M9 17.5h.01M12 17.5h.01M15 17.5h.01"
            }
            Icon::Paperclip => "M19 11.5l-7.5 7.5a4.3 4.3 0 0 1-6-6L13 5.5a2.9 2.9 0 0 1 4 4L9.5 17a1.5 1.5 0 0 1-2-2L14 8.5",
            Icon::Scissors => "M6 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM8.5 7.5L20 19M8.5 16.5L20 5",
            Icon::Ruler => "M3 16L16 3l5 5L8 21zM7.5 11.5l2 2M10.5 8.5l2 2M13.5 5.5l2 2",
            Icon::BookOpen => "M12 6.5C10 5 7.5 4.5 3 4.5v13c4.5 0 7 .5 9 2 2-1.5 4.5-2 9-2v-13c-4.5 0-7 .5-9 2zM12 6.5v13",
            Icon::News => "M4 5h13v14H6a2 2 0 0 1-2-2zM17 9h3v8a2 2 0 0 1-2 2M7.5 9h6M7.5 12.5h6M7.5 16h4",
            Icon::Feather => "M20 4c-7 0-12 4-13 11l-3 5M7 15h6.5c3-2 5-5.5 6.5-11M7 15l6-6",
            Icon::Tv => "M3 7h18v12H3zM8 3l4 4 4-4",
            Icon::Speaker => "M4 9.5h4l5-4v13l-5-4H4zM16.5 9a4.2 4.2 0 0 1 0 6M19 6.5a8 8 0 0 1 0 11",
            Icon::Radio => "M4 9h16v11H4zM6 9l11-5M8.5 17a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5zM14 13h3M14 16h3",
            Icon::Video => "M3 7h12v10H3zM15 10.5l6-3v9l-6-3",
            Icon::Queue => "M4 6h11M4 11h11M4 16h7M15 14.5v6l5-3z",
            Icon::Megaphone => "M4 10v4h3l8 4V6l-8 4zM18 9.5a4 4 0 0 1 0 5M7 14l1 5h2.5l-1-4.4",
            Icon::Laptop => "M5 5h14v10H5zM2.5 19h19",
            Icon::Tablet => "M6 3h12v18H6zM11 17.5h2",
            Icon::Keyboard => "M3 7h18v10H3zM7 10.5h.01M10.5 10.5h.01M14 10.5h.01M17.5 10.5h.01M8 14h8",
            Icon::Mouse => "M12 3a5 5 0 0 1 5 5v8a5 5 0 0 1-10 0V8a5 5 0 0 1 5-5zM12 7v3",
            Icon::Plug => "M9 3v5M15 3v5M6 8h12v3a6 6 0 0 1-12 0zM12 17v4",
            Icon::Battery => "M3 8h15v8H3zM21 10.5v3M6.5 11v2M9.5 11v2",
            Icon::Drive => "M4 14l2.5-9h11l2.5 9v5H4zM4 14h16M16.5 16.5h.01",
            Icon::Router => "M4 14h16v6H4zM7.5 17h.01M11 17h.01M17 14V9M14 6.5a4.2 4.2 0 0 1 6 0",
            Icon::Watch => "M12 17a5 5 0 1 0 0-10 5 5 0 0 0 0 10zM9 7.5l.7-4.5h4.6l.7 4.5M9 16.5l.7 4.5h4.6l.7-4.5M12 10v2l1.3 1",
            Icon::Joystick => "M12 13V7M12 7a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5zM5 21v-4a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v4zM8 18h.01",
            Icon::Webcam => "M12 15a6 6 0 1 0 0-12 6 6 0 0 0 0 12zM12 11a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM7 21h10M12 15v6",
            Icon::Branch => "M6 3v12M6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM18 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM18 9a9 9 0 0 1-9 9",
            Icon::Bug => {
                "M8 9a4 4 0 0 1 8 0v6a4 4 0 0 1-8 0zM9 5L7.5 3M15 5l1.5-2M8 12H4M20 12h-4M8 16l-3 2M16 16l3 2M8 9L5 7.5M16 9l3-1.5"
            }
            Icon::Robot => "M6 8h12v11H6zM12 8V4M12 4h.01M9.5 12.5v1.5M14.5 12.5v1.5M3 12v4M21 12v4M10 16.5h4",
            Icon::Share => {
                "M18 8a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM6 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM18 22a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM8.6 10.5l6.8-4M8.6 13.5l6.8 4"
            }
            Icon::CloudDown => "M7 17a4.5 4.5 0 0 1-.6-8.96A6 6 0 0 1 18 9.5a3.8 3.8 0 0 1 .5 7.4M12 12v8M9 17l3 3 3-3",
            Icon::Feed => "M5 19h.01M5 12a7 7 0 0 1 7 7M5 5a14 14 0 0 1 14 14",
            Icon::Barcode => "M4 6v12M7.5 6v12M10.5 6v12M14 6v12M17 6v12M20 6v12",
            Icon::Call => "M6 3h3l1.5 4.5-2 1.5a11 11 0 0 0 6.5 6.5l1.5-2 4.5 1.5v3a2 2 0 0 1-2 2A16 16 0 0 1 4 5a2 2 0 0 1 2-2z",
            Icon::Hammer => "M14 4l6 6-2.5 2.5-2-2L6 20l-2-2 9.5-9.5-2-2z",
            Icon::Magnet => "M5 4h5v8a2 2 0 0 0 4 0V4h5v8a7 7 0 0 1-14 0zM5 8h5M14 8h5",
            Icon::Umbrella => "M3 12a9 9 0 0 1 18 0zM12 12v7a2 2 0 0 1-4 0",
            Icon::Bag => "M5 8h14l1 13H4zM9 8V7a3 3 0 0 1 6 0v1",
            Icon::Backpack => "M7 9a5 5 0 0 1 10 0v11H7zM10 4.5V3h4v1.5M9.5 14h5v3h-5z",
            Icon::Glasses => {
                "M3 10l2-4M21 10l-2-4M7.5 17a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM16.5 17a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM11 13.5h2"
            }
            Icon::Shirt => "M8 3l-5 3 2 4 2-1v12h10V9l2 1 2-4-5-3a4 4 0 0 1-8 0z",
            Icon::Gem => "M6 4h12l3.5 5L12 21 2.5 9zM2.5 9h19M9 4l-1.5 5L12 21l4.5-12L15 4",
            Icon::Anchor => "M12 8a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5zM12 8v13M5 14a7 7 0 0 0 14 0M8.5 11.5h7",
            Icon::Compass => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM15.5 8.5l-2 5-5 2 2-5z",
            Icon::Hourglass => "M6 3h12M6 21h12M7 3c0 5 5 5 5 9c0 4-5 4-5 9M17 3c0 5-5 5-5 9c0 4 5 4 5 9",
            Icon::Alarm => "M12 20a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM12 9.5V13l2 1.5M5 4L3 6M19 4l2 2",
            Icon::Timer => "M12 21a8 8 0 1 0 0-16 8 8 0 0 0 0 16zM12 13V9M10 2.5h4",
            Icon::Target => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 17a5 5 0 1 0 0-10 5 5 0 0 0 0 10zM12 13a1 1 0 1 0 0-2 1 1 0 0 0 0 2z",
            Icon::Medal => "M12 14a5.5 5.5 0 1 0 0-11 5.5 5.5 0 0 0 0 11zM8.5 13L7 21l5-2.5 5 2.5-1.5-8",
            Icon::Like => "M7 10v10H4V10zM7 10l4-7a2.5 2.5 0 0 1 2.5 2.5V9H19a2 2 0 0 1 2 2.3l-1.2 7a2 2 0 0 1-2 1.7H7",
            Icon::Eye => "M2.5 12a10.5 10.5 0 0 1 19 0 10.5 10.5 0 0 1-19 0zM12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z",
            Icon::Search => "M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13zM15.2 15.2l5.3 5.3",
            Icon::Lifebuoy => {
                "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM5.6 5.6l3.6 3.6M14.8 14.8l3.6 3.6M5.6 18.4l3.6-3.6M14.8 9.2l3.6-3.6"
            }
            Icon::Help => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.7.3-1 .8-1 1.7M12 16.5h.01",
            Icon::Ticket => "M3 8a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v2a2 2 0 0 0 0 4v2a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-2a2 2 0 0 0 0-4zM14 6v12",
            Icon::Blocks => "M4 13h7v7H4zM13 13h7v7h-7zM8.5 4h7v7h-7z",
            Icon::Wand => "M5 19L16 8M14 6l4 4M18 3v3M16.5 4.5h3M6 5v2M5 6h2M19 15v2M18 16h2",
            Icon::Ghost => "M5 21V11a7 7 0 0 1 14 0v10l-2.3-2-2.4 2-2.3-2-2.3 2-2.4-2zM9.5 10.5h.01M14.5 10.5h.01",
            Icon::Tree => "M12 3l6 8h-3.5l4.5 6H5l4.5-6H6zM12 17v4",
            Icon::Sprout => "M12 21v-9M12 12c0-4-3-6-7-6 0 4 3 6 7 6zM12 15c0-3 2.5-5 6-5 0 3-2.5 5-6 5z",
            Icon::Mountain => "M3 19l6-11 4.5 8 2.5-4 5 7z",
            Icon::Drop => "M12 3.5c3.5 4.2 5.5 7.2 5.5 10a5.5 5.5 0 0 1-11 0c0-2.8 2-5.8 5.5-10z",
            Icon::Snow => "M12 3v18M4.2 7.5l15.6 9M4.2 16.5l15.6-9M9.5 4.5L12 7l2.5-2.5M9.5 19.5L12 17l2.5 2.5",
            Icon::Rain => "M7 15a4.5 4.5 0 0 1-.6-8.96A6 6 0 0 1 18 7.5a3.8 3.8 0 0 1-.5 7.5zM8 18l-1 3M12 18l-1 3M16 18l-1 3",
            Icon::Sparkles => {
                "M10 4l1.8 4.7 4.7 1.8-4.7 1.8L10 17l-1.8-4.7-4.7-1.8 4.7-1.8zM18 15l.9 2.1 2.1.9-2.1.9-.9 2.1-.9-2.1-2.1-.9 2.1-.9z"
            }
            Icon::Paw => "M12 21c-3 0-5-1.5-5-3.5 0-2.5 2.5-5 5-5c2.5 0 5 2.5 5 5 0 2-2 3.5-5 3.5zM6 11h.01M9.5 7h.01M14.5 7h.01M18 11h.01",
            Icon::Car => "M5 11l1.5-4.5h11L19 11M3 11h18v6H3zM6.5 17v2M17.5 17v2M7 14h.01M17 14h.01",
            Icon::Truck => "M2 6h11v10H2zM13 9h4l4 4v3h-8zM7 19a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM17 19a2 2 0 1 0 0-4 2 2 0 0 0 0 4z",
            Icon::Bike => {
                "M6 19a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM18 19a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM6 15.5l4-7h5l3 7M10 8.5l2.5 7M13 6h3"
            }
            Icon::Plane => "M10.5 13.5L3 11l1.5-2 7 1.5 5-5.5a2.2 2.2 0 0 1 3 3l-5.5 5 1.5 7-2 1.5z",
            Icon::Boat => "M3 15h18l-2.5 5h-13zM12 15V4l6 8h-6M12 4l-5 8h5",
            Icon::Rocket => {
                "M12 3c3 2.5 4.5 6 4.5 10v3h-9v-3C7.5 9 9 5.5 12 3zM7.5 14l-3 3v3l3-1.5M16.5 14l3 3v3l-3-1.5M12 10h.01M10.5 16v4M13.5 16v4"
            }
            Icon::Navigate => "M12 3l7 18-7-4-7 4z",
            Icon::Building => "M5 21V4h10v17M15 9h4v12M3 21h18M8 8h4M8 12h4M8 16h4",
            Icon::Shop => "M4 9l1.5-5h13L20 9M4 9v11h16V9M4 9a2.7 2.7 0 0 0 5.3 0 2.7 2.7 0 0 0 5.4 0 2.7 2.7 0 0 0 5.3 0M10 20v-6h4v6",
            Icon::Bank => "M3 9l9-5 9 5zM5 9v8M9.5 9v8M14.5 9v8M19 9v8M3 20h18M4 17h16",
            Icon::Factory => "M3 21V10l6 4v-4l6 4V5h6v16z",
            Icon::Tent => "M12 4L3 20h18zM12 4v16M9 20l3-5 3 5",
            Icon::Bed => "M3 6v14M3 16h18v4M21 16v-4a3 3 0 0 0-3-3h-7v7M7 13.5a1.8 1.8 0 1 0 0-3.6 1.8 1.8 0 0 0 0 3.6z",
            Icon::Door => "M6 21V3h12v18M3 21h18M14.5 12h.01",
            Icon::Utensils => "M6 3v6a2.5 2.5 0 0 0 5 0V3M8.5 11.5V21M16.5 21V3c-2 1.5-3 4.5-3 9h3",
            Icon::Pizza => "M12 3l8 17a18 18 0 0 1-16 0zM10 11h.01M13.5 15h.01M10.5 16.5h.01",
            Icon::Cake => "M4 21v-8h16v8zM7 13V9M12 13V9M17 13V9M7 6h.01M12 6h.01M17 6h.01M3 21h18",
            Icon::Apple => {
                "M12 7.5c-1.5-1-3-1.3-4.5-.5C5 8.3 4.5 11.5 5.5 15c.8 2.8 2.5 5 4 5 1 0 1.5-.5 2.5-.5 1 0 1.5.5 2.5.5 1.5 0 3.2-2.2 4-5 1-3.5.5-6.7-2-8-1.5-.8-3-.5-4.5.5zM12 7.5c0-2 1-3.5 2.5-4"
            }
            Icon::Glass => "M8 3h8l-.5 6a3.5 3.5 0 0 1-7 0zM12 12.5V21M8.5 21h7",
            Icon::IceCream => "M8 10a4 4 0 0 1 8 0zM7.5 10h9L12 21z",
            Icon::Bottle => "M10 3h4v4l2 3v11H8V10l2-3z",
            Icon::Ball => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM3 12h18M12 3v18M5.6 5.6a9 9 0 0 1 0 12.8M18.4 5.6a9 9 0 0 0 0 12.8",
            Icon::Pawn => "M12 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM9.5 9h5M10.5 9c0 4-2 6-3 9h9c-1-3-3-5-3-9M6 21h12v-3H6z",
            Icon::Cards => "M5 5h9v13H5zM14 7.5l5 1.3-3 11.2-4.5-1.2M9.5 9.5v4",
            Icon::Percent => "M19 5L5 19M7.5 10a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5zM16.5 19a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5z",
            Icon::Coin => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v10M14.5 9.5H11a1.75 1.75 0 0 0 0 3.5h2a1.75 1.75 0 0 1 0 3.5H9.5",
            Icon::Safe => "M4 4h16v15H4zM6 19v2M18 19v2M12 14.5a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM12 11.5h.01M17 9v5",
            Icon::Receipt => "M6 3h12v18l-2-1.5-2 1.5-2-1.5-2 1.5-2-1.5L6 21zM9 8h6M9 12h6",
            Icon::Scales => "M12 4v16M7 20h10M5 7h14M5 7l-2.5 6a2.5 2.5 0 0 0 5 0zM19 7l-2.5 6a2.5 2.5 0 0 0 5 0z",
            Icon::Circle => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z",
            Icon::Square => "M5 5h14v14H5z",
            Icon::Triangle => "M12 4l9 16H3z",
            Icon::Hash => "M9 4L7 20M17 4l-2 16M4.5 9h16M3.5 15h16",
            Icon::Infinity => {
                "M12 12c-2-3-3.5-4-5.5-4a4 4 0 0 0 0 8c2 0 3.5-1 5.5-4zM12 12c2 3 3.5 4 5.5 4a4 4 0 0 0 0-8c-2 0-3.5 1-5.5 4z"
            }
            Icon::Done => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM8 12.5l3 3 5-6",
            Icon::Power => "M12 3v9M7 6.5a7.5 7.5 0 1 0 10 0",
            Icon::Unlock => "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 6.8-1.2M12 14.5v2",
            Icon::Alert => "M12 4l9 16H3zM12 10v4.5M12 17.5h.01",
            Icon::Atom => {
                "M12 13a1 1 0 1 0 0-2 1 1 0 0 0 0 2zM3 12a9 3.5 0 0 0 18 0 9 3.5 0 0 0-18 0zM7.5 4.2a9.1 3.5 60 0 0 9 15.6 9.1 3.5 60 0 0-9-15.6zM16.5 4.2a9.1 3.5 -60 0 0-9 15.6 9.1 3.5 -60 0 0 9-15.6z"
            }
            Icon::Thermometer => "M10 4a2 2 0 0 1 4 0v9.5a4 4 0 1 1-4 0zM12 8v8",
            Icon::Pulse => "M3 12h4l2-5 4 10 2-5h6",
            Icon::Tune => "M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4",
            Icon::Wide => "M3 12h18M7 8l-4 4 4 4M17 8l4 4-4 4",
            Icon::Pen => "M4 20h4L19 9l-4-4L4 16zM13.5 6.5l4 4",
            Icon::Move => "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM9 13h6M12.5 10.5L15 13l-2.5 2.5",
            Icon::Bin => "M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13M10 11v6M14 11v6",
            Icon::NewDir => "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM12 11v5M9.5 13.5h5",
            Icon::Left => "M14 6l-6 6 6 6",
            Icon::Right => "M10 6l6 6-6 6",
            Icon::Up => "M6 14l6-6 6 6",
            Icon::DownArrow => "M6 10l6 6 6-6",
            Icon::Plus => "M12 5v14M5 12h14",
            Icon::Minus => "M5 12h14",
            Icon::Text => "M6 6h12M12 6v12M9.5 18h5",
            Icon::Hide => "M5 5h14M12 19V9M8 13l4-4 4 4",
            Icon::Close => "M6 6l12 12M18 6L6 18",
            Icon::More => "M6 12h.01M12 12h.01M18 12h.01",
            Icon::Check => "M5 12.5l4.5 4.5L19 7.5",
            Icon::List => "M4 7h12M4 12h12M4 17h7M15.5 15l2.5 2.5 2.5-2.5",
            Icon::Copy => "M9 9h10v11H9zM15 9V4.5H5V16h4",
            Icon::Names => {
                "M4 7h.01M7.5 7h4M4 12h.01M7.5 12h4M4 17h.01M7.5 17h4M14.5 7h.01M18 7h2.5M14.5 12h.01M18 12h2.5M14.5 17h.01M18 17h2.5"
            }
            Icon::Exit => "M10 4H5v16h5M15 8l4 4-4 4M19 12H9",
            Icon::Grip => "M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01",
            Icon::Refresh => "M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4.5v4h-4",
            Icon::Info => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 11v6M12 7.5h.01",
            Icon::Upload => "M12 16V5M7 9l5-5 5 5M5 20h14",
            Icon::Lang => "M4 6h9M8.5 4v2M11 6c-.7 3.6-3 6.5-6.5 8M6.5 9.5c1.2 2 3 3.6 5 4.5M12.5 20l4-9.5 4 9.5M14 16.5h5",
            Icon::Undo => "M8 6L3.5 10.5 8 15M3.5 10.5H15a5 5 0 0 1 0 10h-3",
            Icon::External => "M14 4h6v6M20 4l-9 9M18 13.5V19a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5.5",
            Icon::Loader => "M12 3a9 9 0 1 0 9 9",
            Icon::GitHub => {
                "M10 21v-3.2c-3.4-.4-5.5-2.6-5.5-6.3 0-1.3.4-2.4 1.1-3.3-.3-1.1-.2-2.3.2-3.4 1.2.1 2.3.6 3.2 1.4 2-.5 4-.5 6 0 .9-.8 2-1.3 3.2-1.4.4 1.1.5 2.3.2 3.4.7.9 1.1 2 1.1 3.3 0 3.7-2.1 5.9-5.5 6.3V21M10 18.5c-2.2.7-3.5-.2-4.5-2"
            }
            Icon::Sort => "M4 7h13M4 12h9M4 17h5M17 10v10M14 17l3 3 3-3",
            Icon::Dock => "M4 5h16v14H4zM4 9.5h16M7 7.2h.01M10 7.2h.01",
            Icon::Pill => "M8 8h8a4 4 0 0 1 0 8H8a4 4 0 0 1 0-8z",
            Icon::Opacity => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 3v18M12 7.5h7.8M12 12h9M12 16.5h7.8",
            Icon::Mosaic => "M4 4h6.5v9H4zM13.5 4H20v5h-6.5zM4 16h6.5v4H4zM13.5 12H20v8h-6.5z",
            Icon::Columns => "M4 4h16v16H4zM9.5 4v16M14.5 4v16",
            Icon::Rows => "M4 5h16v14H4zM4 9.5h16M4 14.5h16M10 9.5V19",
        }
    }

    /// The icon a folder gets when the user has not picked one: guessed from its name.
    pub fn for_folder_name(name: &str) -> Icon {
        const HINTS: &[(Icon, &[&str])] = &[
            (Icon::Pad, &["игр", "game", "ігр", "ойын", "spiel", "ゲーム", "游戏", "게임"]),
            (Icon::Monitor, &["рабочий стол", "desktop", "робочий стіл", "жұмыс үстел", "デスクトップ", "桌面", "바탕 화면"]),
            (Icon::Work, &["работ", "work", "office", "офис", "робот", "жұмыс", "arbeit", "仕事", "工作", "업무"]),
            (Icon::Film, &["видео", "video", "фильм", "movie", "кино", "відео", "бейне", "film", "ビデオ", "视频", "동영상"]),
            (
                Icon::Img,
                &["медиа", "media", "фото", "photo", "picture", "изображ", "картин", "зображ", "сурет", "bild", "ピクチャ", "图片", "사진"],
            ),
            (Icon::Play, &["лаунчер", "launcher", "прилож", "app", "програм", "бағдарлам", "アプリ", "应用", "앱"]),
            (Icon::Code, &["проект", "project", "code", "код", "dev", "repo", "src"]),
            (Icon::Book, &["учёб", "учеб", "study", "книг", "book", "курс", "навчан", "кітап", "buch"]),
            (Icon::Note, &["музык", "music", "audio", "аудио", "подкаст", "музик", "musik", "ミュージック", "音乐", "음악"]),
            (Icon::Down, &["загруз", "download", "завантаж", "жүкте", "ダウンロード", "下载", "다운로드"]),
            (Icon::Doc, &["документ", "document", "doc", "құжат", "dokument", "ドキュメント", "文档", "문서"]),
            (Icon::Archive, &["архив", "archive", "backup", "бэкап", "архів", "мұрағат", "archiv"]),
            (Icon::Cloud, &["облак", "cloud", "onedrive", "dropbox", "хмар", "бұлт"]),
            (Icon::Star, &["избран", "favorite", "favourite", "обран", "таңдаул", "favorit"]),
            (Icon::Plane, &["путешеств", "travel", "подорож", "reise", "旅行", "여행"]),
            (Icon::Wallet, &["финанс", "finance", "деньг", "money", "фінанс", "қаржы", "finanz"]),
            (Icon::Car, &["авто", "машин", "car"]),
            (Icon::Utensils, &["рецепт", "recipe", "кухн", "food"]),
            (Icon::Globe, &["web", "сайт", "интернет", "internet"]),
            (Icon::Chat, &["переписк", "chat", "чат", "mail", "почт", "пошт"]),
        ];
        let lower = name.to_lowercase();
        HINTS.iter().find(|(_, words)| words.iter().any(|w| lower.contains(w))).map_or(Icon::Dir, |(icon, _)| *icon)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svg::parse_path;

    fn all() -> impl Iterator<Item = Icon> {
        Icon::FOLDER.into_iter().chain(Icon::GLYPHS)
    }

    #[test]
    fn every_icon_is_valid_path_data_inside_the_view_box() {
        for icon in all() {
            let cmds = parse_path(icon.path()).unwrap_or_else(|e| panic!("{icon:?}: {e:?}"));
            assert!(!cmds.is_empty(), "{icon:?} is empty");
            for cmd in cmds {
                use crate::svg::PathCmd::*;
                let end = match cmd {
                    Move(p) | Line(p) | Cubic(_, _, p) | Arc { to: p, .. } => p,
                    Close => continue,
                };
                assert!((0.0..=VIEW_BOX).contains(&end.x) && (0.0..=VIEW_BOX).contains(&end.y), "{icon:?}: {end:?}");
            }
        }
    }

    #[test]
    fn no_icon_is_listed_twice_and_none_is_left_out() {
        let listed: std::collections::HashSet<Icon> = all().collect();
        assert_eq!(listed.len(), Icon::FOLDER.len() + Icon::GLYPHS.len());
        // The last variant's discriminant is the size of the enum less one.
        assert_eq!(listed.len(), Icon::LAST as usize + 1);
    }

    #[test]
    fn no_two_icons_are_the_same_drawing() {
        let drawings: std::collections::HashSet<&str> = all().map(Icon::path).collect();
        assert_eq!(drawings.len(), Icon::FOLDER.len() + Icon::GLYPHS.len());
    }

    #[test]
    fn there_is_a_wide_choice_of_folder_icons() {
        assert!(Icon::FOLDER.len() >= 180, "{}", Icon::FOLDER.len());
        assert_eq!(Icon::FOLDER[0], Icon::Dir, "the plain folder comes first");
    }

    #[test]
    fn folder_icons_are_guessed_from_the_name_in_several_languages() {
        assert_eq!(Icon::for_folder_name("Игры"), Icon::Pad);
        assert_eq!(Icon::for_folder_name("My Games"), Icon::Pad);
        assert_eq!(Icon::for_folder_name("Загрузки"), Icon::Down);
        assert_eq!(Icon::for_folder_name("Downloads"), Icon::Down);
        assert_eq!(Icon::for_folder_name("Музыка"), Icon::Note);
        assert_eq!(Icon::for_folder_name("Рабочий стол"), Icon::Monitor);
        assert_eq!(Icon::for_folder_name("ダウンロード"), Icon::Down);
        assert_eq!(Icon::for_folder_name("Bilder"), Icon::Img);
        assert_eq!(Icon::for_folder_name("Разное 2024"), Icon::Dir);
    }

    #[test]
    fn icons_round_trip_through_their_config_names() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct Holder {
            icon: Icon,
        }
        let text = toml::to_string(&Holder { icon: Icon::NewDir }).expect("serializes");
        assert_eq!(text.trim(), "icon = \"newdir\"");
        assert_eq!(toml::from_str::<Holder>("icon = \"pad\"").expect("parses"), Holder { icon: Icon::Pad });
    }
}
