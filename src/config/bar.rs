//! The `[bar]` section: a strip along one edge of the screen, made of modules placed in three
//! slots. The bar sets the look shared by every module (colors, font, radius, padding); each
//! module's own section can override any of it.

use serde::Deserialize;

use super::Monitors;
use super::clock::{AnimationConfig, FontConfig};
use super::validate::{
    hex_color, non_negative, optional_font_weight, optional_hex_color, optional_non_negative,
    optional_positive, optional_span, positive, sides, width,
};
use super::{Edge, EdgeAlign, Sides, Span, Width};
use crate::model::Monitor;
use crate::render::{Color, Corners, Easing, Paint, Shadow};

/// What can be placed in the bar's `left`, `center` and `right` lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModuleKind {
    Tasks,
    Workspaces,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BarConfig {
    /// The monitors that get a bar: every one unless told otherwise.
    pub monitors: Monitors,
    /// `[[bar.override]]`, read apart by `load`: each needs the keys of `[bar]`.
    #[serde(skip)]
    pub overrides: Vec<BarOverride>,
    pub edge: Edge,
    /// DIPs, a share of the room the margins leave, or `auto`: as wide as the modules.
    #[serde(deserialize_with = "width")]
    pub width: Width,
    /// With an `auto` width: the narrowest the bar gets. Left out: no limit.
    #[serde(deserialize_with = "optional_span")]
    pub min_width: Option<Span>,
    /// With an `auto` width: the widest the bar gets. Left out: the room the margins leave.
    #[serde(deserialize_with = "optional_span")]
    pub max_width: Option<Span>,
    /// Where a bar narrower than the room the margins leave sits.
    pub align: EdgeAlign,
    /// Milliseconds an `auto` bar takes to grow or shrink to its modules. 0: at once.
    pub resize: u64,
    /// Maximized windows stop before the bar instead of going under it. Not with `autohide`.
    pub reserve: bool,
    pub autohide: AutohideConfig,
    #[serde(deserialize_with = "positive")]
    pub height: f32,
    /// Between the bar and the screen edges: 0 makes it flush, more makes it float. Of top
    /// and bottom, the side of `edge` is between the bar and the screen; the other one is the
    /// gap left to maximized windows with `reserve`.
    #[serde(deserialize_with = "sides")]
    pub margin: Sides,
    pub radius: Corners,
    /// Around the bar, over the windows: it catches clicks as the bar does.
    pub shadow: Option<Shadow>,
    pub background: Paint,
    /// 0 draws no border.
    #[serde(deserialize_with = "non_negative")]
    pub border_width: f32,
    pub border_color: Paint,
    /// Between the bar's edges and its modules.
    #[serde(deserialize_with = "sides")]
    pub padding: Sides,
    /// Between two modules of the same slot.
    #[serde(deserialize_with = "non_negative")]
    pub spacing: f32,
    /// The text and indicator color of every module.
    #[serde(deserialize_with = "hex_color")]
    pub foreground: Color,
    /// The font of every module.
    pub font: FontConfig,
    pub left: Vec<ModuleKind>,
    pub center: Vec<ModuleKind>,
    pub right: Vec<ModuleKind>,
    pub tasks: TasksConfig,
    pub workspaces: WorkspacesModuleConfig,
    pub menu: MenuConfig,
    pub tooltip: TooltipConfig,
    pub animation: AnimationConfig,
}

impl Default for BarConfig {
    fn default() -> Self {
        Self {
            monitors: Monitors::all(),
            overrides: Vec::new(),
            edge: Edge::Bottom,
            width: Width::Span(Span::Percent(100.0)),
            min_width: None,
            max_width: None,
            align: EdgeAlign::Center,
            resize: 200,
            reserve: false,
            autohide: AutohideConfig::default(),
            height: 48.0,
            margin: Sides::all(0.0),
            radius: 0.0.into(),
            shadow: None,
            background: Color::rgba(0x1e, 0x1e, 0x2e, 0.85).into(),
            border_width: 0.0,
            border_color: Color::rgba(0xff, 0xff, 0xff, 0.1).into(),
            padding: Sides::all(4.0),
            spacing: 6.0,
            foreground: Color::rgba(0xcd, 0xd6, 0xf4, 1.0),
            font: FontConfig {
                family: "Segoe UI".into(),
                size: 13.0,
                weight: 400,
            },
            left: Vec::new(),
            center: vec![ModuleKind::Tasks],
            right: Vec::new(),
            tasks: TasksConfig::default(),
            workspaces: WorkspacesModuleConfig::default(),
            menu: MenuConfig::default(),
            tooltip: TooltipConfig::default(),
            animation: AnimationConfig::default(),
        }
    }
}

/// `[[bar.override]]`: another bar for some monitors.
#[derive(Debug, Clone, PartialEq)]
pub struct BarOverride {
    pub monitors: Monitors,
    /// Complete: `[bar]` with the keys of the override in place of its own.
    pub bar: BarConfig,
}

impl BarConfig {
    /// The bar of `monitor`, the `number`th from the left, if it gets one. The last override
    /// about a monitor wins.
    pub fn on(&self, number: usize, monitor: &Monitor) -> Option<&BarConfig> {
        if !self.monitors.include(number, monitor) {
            return None;
        }
        let last = self
            .overrides
            .iter()
            .rfind(|o| o.monitors.include(number, monitor));
        Some(last.map_or(self, |o| &o.bar))
    }

    /// The bar of `[bar]` and those of its overrides, whether a monitor has them or not.
    pub fn variants(&self) -> impl Iterator<Item = &BarConfig> {
        std::iter::once(self).chain(self.overrides.iter().map(|o| &o.bar))
    }

    /// Whether room is kept for the bar along the edge.
    pub fn reserves(&self) -> bool {
        self.reserve && self.autohide.mode == HideMode::Never
    }

    /// The DIPs `reserve` keeps along the edge: the bar, the margin between it and the edge,
    /// and the margin on its other side.
    pub fn reserved(&self) -> f32 {
        self.height + self.margin.top + self.margin.bottom
    }
}

/// When the bar puts itself away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HideMode {
    Never,
    /// Whenever the pointer is not over it.
    Always,
    /// When a window reaches into it, and the pointer is not over it.
    Overlap,
}

/// `[bar.autohide]`: the bar slides away past its edge and comes back when wanted.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AutohideConfig {
    pub mode: HideMode,
    /// The pointer pushed against the bar's screen edge brings it back.
    pub edge: bool,
    /// DIPs left on screen once it is away, to see where it is.
    #[serde(deserialize_with = "non_negative")]
    pub peek: f32,
    /// Milliseconds the pointer rests at the edge before the bar comes out.
    pub show_delay: u64,
    /// Milliseconds after the pointer left the bar before it goes away.
    pub hide_delay: u64,
    pub animation: AnimationConfig,
}

impl Default for AutohideConfig {
    fn default() -> Self {
        Self {
            mode: HideMode::Never,
            edge: true,
            peek: 0.0,
            show_delay: 150,
            hide_delay: 600,
            animation: AnimationConfig {
                duration: 200,
                easing: Easing::EaseOutCubic,
            },
        }
    }
}

/// A font where each key left out is the bar's.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FontOverride {
    pub family: Option<String>,
    #[serde(deserialize_with = "optional_positive")]
    pub size: Option<f32>,
    #[serde(deserialize_with = "optional_font_weight")]
    pub weight: Option<u16>,
}

/// The look every module shares. Each key left out is the bar's (`radius`, `padding`) or
/// none at all (`background`: the module draws no background of its own).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StyleOverride {
    pub background: Option<Paint>,
    pub foreground: Option<Color>,
    pub radius: Option<Corners>,
    pub padding: Option<f32>,
    pub font: FontOverride,
}

/// Declares a module's section: the style keys every module accepts, then its own keys with
/// their default value. Written once here so that all modules accept the same style keys.
macro_rules! module_config {
    (
        $(#[$meta:meta])*
        $name:ident {
            $(
                $(#[$field_meta:meta])*
                $field:ident: $ty:ty = $default:expr,
            )*
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct $name {
            /// Behind the whole module. Left out: none.
            pub background: Option<Paint>,
            #[serde(deserialize_with = "optional_hex_color")]
            pub foreground: Option<Color>,
            pub radius: Option<Corners>,
            /// Between the module's background and its content, left and right.
            #[serde(deserialize_with = "optional_non_negative")]
            pub padding: Option<f32>,
            pub font: FontOverride,
            $(
                $(#[$field_meta])*
                pub $field: $ty,
            )*
        }

        impl Default for $name {
            fn default() -> Self {
                Self {
                    background: None,
                    foreground: None,
                    radius: None,
                    padding: None,
                    font: FontOverride::default(),
                    $($field: $default,)*
                }
            }
        }

        impl $name {
            pub fn style(&self) -> StyleOverride {
                StyleOverride {
                    background: self.background,
                    foreground: self.foreground,
                    radius: self.radius,
                    padding: self.padding,
                    font: self.font.clone(),
                }
            }
        }
    };
}

/// How the buttons of running applications are marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Indicator {
    /// A short line under the icon, longer for the window that has the focus (as Windows does).
    Line,
    Dot,
    None,
}

/// What an application with several windows open looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MultiWindow {
    /// One button for all its windows.
    Stack,
    /// One button per window, side by side: a click opens that exact window.
    Chain,
}

/// The windows a bar lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskWindows {
    /// Those on the monitor of the bar.
    Monitor,
    /// Those of every monitor.
    All,
}

/// What a click on a stack of several windows does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StackClick {
    /// Brings its windows forward one after the other.
    Cycle,
    /// Lists its windows to pick one.
    List,
}

/// The words of the menu. Its first item, which opens a new window, is the application's name,
/// as on Windows.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MenuLabels {
    pub pin: String,
    pub unpin: String,
    pub close: String,
    pub close_all: String,
}

impl Default for MenuLabels {
    fn default() -> Self {
        Self {
            pin: "Pin to the bar".into(),
            unpin: "Unpin from the bar".into(),
            close: "Close window".into(),
            close_all: "Close all windows".into(),
        }
    }
}

/// Declares a popup's section: the keys of the box every popup is drawn in, then its own keys
/// with their default value.
macro_rules! popup_config {
    (
        $(#[$meta:meta])*
        $name:ident {
            $(
                $(#[$field_meta:meta])*
                $field:ident: $ty:ty = $default:expr,
            )*
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct $name {
            pub background: Paint,
            /// Left out: the bar's.
            #[serde(deserialize_with = "optional_hex_color")]
            pub foreground: Option<Color>,
            #[serde(deserialize_with = "non_negative")]
            pub radius: f32,
            /// 0 draws no border.
            #[serde(deserialize_with = "non_negative")]
            pub border_width: f32,
            pub border_color: Paint,
            /// Under the popup, fading out around it. Fully transparent: none.
            #[serde(deserialize_with = "hex_color")]
            pub shadow: Color,
            /// Between the popup and the button it belongs to.
            #[serde(deserialize_with = "non_negative")]
            pub gap: f32,
            /// Each key left out is the bar's.
            pub font: FontOverride,
            /// A short slide away from the bar when it opens.
            pub animation: AnimationConfig,
            $(
                $(#[$field_meta])*
                pub $field: $ty,
            )*
        }

        impl Default for $name {
            fn default() -> Self {
                Self {
                    background: Color::rgba(0x1e, 0x1e, 0x2e, 0.96).into(),
                    foreground: None,
                    radius: 8.0,
                    border_width: 1.0,
                    border_color: Color::rgba(0xff, 0xff, 0xff, 0.1).into(),
                    shadow: Color::rgba(0, 0, 0, 0.35),
                    gap: 8.0,
                    font: FontOverride::default(),
                    animation: AnimationConfig {
                        duration: 120,
                        easing: Easing::EaseOutCubic,
                    },
                    $($field: $default,)*
                }
            }
        }
    };
}

popup_config! {
    /// `[bar.menu]`: the menu of a button (right click, or a click on a stack in `list` mode).
    MenuConfig {
        /// Between the menu's edge and its items.
        #[serde(deserialize_with = "non_negative")]
        padding: f32 = 6.0,
        #[serde(deserialize_with = "positive")]
        item_height: f32 = 32.0,
        /// Left and right, inside an item.
        #[serde(deserialize_with = "non_negative")]
        item_padding: f32 = 10.0,
        #[serde(deserialize_with = "non_negative")]
        item_radius: f32 = 6.0,
        /// Behind the item under the pointer or chosen with the arrow keys.
        hover: Paint = Color::rgba(0xff, 0xff, 0xff, 0.08).into(),
        /// The line between groups of items. Fully transparent: none.
        #[serde(deserialize_with = "hex_color")]
        separator: Color = Color::rgba(0xff, 0xff, 0xff, 0.08),
        /// 0 shows no icons.
        #[serde(deserialize_with = "non_negative")]
        icon_size: f32 = 16.0,
        #[serde(deserialize_with = "non_negative")]
        min_width: f32 = 200.0,
        /// Longer labels are cut.
        #[serde(deserialize_with = "positive")]
        max_width: f32 = 360.0,
    }
}

popup_config! {
    /// `[bar.tooltip]`: the name shown when the pointer rests on a button.
    TooltipConfig {
        enabled: bool = true,
        /// Milliseconds the pointer must rest on a button. Once a tooltip shows, moving to
        /// another button shows its own at once.
        delay: u64 = 400,
        #[serde(deserialize_with = "positive")]
        height: f32 = 28.0,
        /// Left and right, around the text.
        #[serde(deserialize_with = "non_negative")]
        padding: f32 = 10.0,
        #[serde(deserialize_with = "positive")]
        max_width: f32 = 320.0,
    }
}

module_config! {
    /// `[bar.workspaces]`: one button per existing workspace (needs `[workspaces]`).
    WorkspacesModuleConfig {
        #[serde(deserialize_with = "positive")]
        button_width: f32 = 28.0,
        /// Between two buttons.
        #[serde(deserialize_with = "non_negative")]
        gap: f32 = 4.0,
        button_radius: Corners = 6.0.into(),
        /// Behind the workspace shown on the focused monitor.
        active: Paint = Color::rgba(0xff, 0xff, 0xff, 0.18).into(),
        /// Behind a workspace shown on another monitor.
        shown: Paint = Color::rgba(0xff, 0xff, 0xff, 0.07).into(),
        /// Behind a hidden workspace where a window asked for attention.
        urgent: Paint = Color::rgba(0xf3, 0x8b, 0xa8, 0.45).into(),
        /// Behind the button under the pointer.
        hover: Paint = Color::rgba(0xff, 0xff, 0xff, 0.1).into(),
        /// Text of each workspace instead of its number: the first is workspace 1's.
        labels: Vec<String> = Vec::new(),
    }
}

module_config! {
    /// `[bar.tasks]`: the pinned applications and the open windows.
    TasksConfig {
        /// Show the pinned applications, even when they do not run.
        pinned: bool = true,
        windows: TaskWindows = TaskWindows::Monitor,
        multi_window: MultiWindow = MultiWindow::Stack,
        stack_click: StackClick = StackClick::Cycle,
        /// The side of a program icon.
        #[serde(deserialize_with = "positive")]
        icon_size: f32 = 24.0,
        /// Around each icon, inside its button.
        #[serde(deserialize_with = "non_negative")]
        button_padding: f32 = 8.0,
        /// Between two buttons.
        #[serde(deserialize_with = "non_negative")]
        gap: f32 = 4.0,
        button_radius: Corners = 6.0.into(),
        /// Behind the button of the window that has the focus.
        active: Paint = Color::rgba(0xff, 0xff, 0xff, 0.14).into(),
        /// Behind the button under the pointer.
        hover: Paint = Color::rgba(0xff, 0xff, 0xff, 0.08).into(),
        /// Behind the button held down.
        pressed: Paint = Color::rgba(0xff, 0xff, 0xff, 0.05).into(),
        /// Behind the button of a window asking for attention, until it gets the focus.
        attention: Paint = Color::rgba(0xf3, 0x8b, 0xa8, 0.45).into(),
        indicator: Indicator = Indicator::Line,
        /// Left out: the foreground, faded for windows that do not have the focus.
        #[serde(deserialize_with = "optional_hex_color")]
        indicator_color: Option<Color> = None,
        /// The window title next to the icon.
        titles: bool = false,
        /// The widest a title gets before it is cut.
        #[serde(deserialize_with = "positive")]
        title_width: f32 = 140.0,
        /// Milliseconds buttons take to glide to their place (a pin making room for another, a
        /// window opening or closing). 0: they jump.
        slide: u64 = 180,
        labels: MenuLabels = MenuLabels::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load::parse;

    fn bar(text: &str) -> BarConfig {
        let loaded = parse(text);
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        loaded.config.bar.expect("bar section")
    }

    #[test]
    fn empty_section_uses_defaults() {
        assert_eq!(bar("[bar]"), BarConfig::default());
    }

    fn monitor(primary: bool) -> Monitor {
        let bounds = crate::model::PixelRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        Monitor {
            name: String::new(),
            bounds,
            work_area: bounds,
            dpi: 96,
            primary,
        }
    }

    #[test]
    fn an_override_changes_the_bar_of_its_monitors() {
        let b = bar(r##"
            [vars]
            thin = 28

            [styles.quiet]
            radius = 3
            background = "#000000"

            [bar]
            height = 46
            radius = 23
            spacing = 14
            left = ["workspaces"]

            [bar.tasks]
            icon_size = 22
            gap = 1

            [[bar.override]]
            monitors = "others"
            use = "quiet"
            height = "$thin"
            left = []

            [bar.override.tasks]
            windows = "all"
            gap = 9

            [[bar.override]]
            monitors = 3
            edge = "top"
            "##);
        assert_eq!(b.on(1, &monitor(true)), Some(&b));
        let second = b.on(2, &monitor(false)).unwrap();
        assert_eq!((second.height, second.spacing), (28.0, 14.0));
        assert_eq!(second.radius, 3.0.into());
        assert_eq!(second.background, Color::rgba(0, 0, 0, 1.0));
        assert!(second.left.is_empty());
        // Inside the sub-tables too.
        assert_eq!((second.tasks.icon_size, second.tasks.gap), (22.0, 9.0));
        assert_eq!(second.tasks.windows, TaskWindows::All);
        // The last one wins, and starts from `[bar]` rather than from the one before.
        let third = b.on(3, &monitor(false)).unwrap();
        assert_eq!((third.edge, third.height), (Edge::Top, 46.0));
    }

    #[test]
    fn an_override_does_not_add_a_bar() {
        let b = bar(
            "[bar]\nmonitors = \"primary\"\n[[bar.override]]\nmonitors = \"all\"\nheight = 30\n",
        );
        assert_eq!(b.on(1, &monitor(true)).unwrap().height, 30.0);
        assert_eq!(b.on(2, &monitor(false)), None);
    }

    #[test]
    fn mistakes_in_an_override_are_reported_once_and_spare_the_bar() {
        let read = |text: &str| {
            let loaded = parse(text);
            (loaded.config.bar.unwrap(), loaded.errors)
        };
        let (b, errors) = read("[bar]\nheight = 30\n[[bar.override]]\nmonitors = 2\nheigth = 20\n");
        assert_eq!((b.height, b.overrides.len()), (30.0, 0));
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("line 5") && errors[0].contains("heigth"));
        let (b, errors) = read("[bar]\nheight = 30\n[[bar.override]]\nheight = 20\n");
        assert_eq!(b.height, 30.0);
        assert!(errors[0].contains("line 3") && errors[0].contains("needs `monitors`"));
        // The mistake is in `[bar]`: the override has it too.
        let (_, errors) = read("[bar]\nheight = -1\n[[bar.override]]\nmonitors = 2\n");
        assert_eq!(errors.len(), 1, "{errors:?}");
    }

    #[test]
    fn reads_the_bar_keys() {
        let b = bar(r##"
            [bar]
            edge = "top"
            height = 36
            margin = 8
            radius = 12
            background = "#000000"
            border_width = 1
            left = ["tasks"]
            center = []
            "##);
        assert_eq!(b.edge, Edge::Top);
        assert_eq!(
            (b.height, b.margin, b.radius),
            (36.0, Sides::all(8.0), 12.0.into())
        );
        assert_eq!(b.background, Color::rgba(0, 0, 0, 1.0));
        assert_eq!(b.border_width, 1.0);
        assert_eq!(b.left, [ModuleKind::Tasks]);
        assert!(b.center.is_empty());
    }

    #[test]
    fn width_is_a_number_or_a_share() {
        assert_eq!(
            bar("[bar]\nwidth = 900").width,
            Width::Span(Span::Fixed(900.0))
        );
        let b = bar("[bar]\nwidth = \"60%\"\nalign = \"end\"");
        assert_eq!(
            (b.width, b.align),
            (Width::Span(Span::Percent(60.0)), EdgeAlign::End)
        );
        let b = bar("[bar]\nwidth = \"auto\"\nmin_width = 200\nmax_width = \"90%\"");
        assert_eq!(b.width, Width::Auto);
        assert_eq!(
            (b.min_width, b.max_width),
            (Some(Span::Fixed(200.0)), Some(Span::Percent(90.0)))
        );
    }

    #[test]
    fn reserves_the_bar_and_both_its_margins() {
        let b =
            bar("[bar]\nreserve = true\nheight = 40\nmargin = { bottom = 8, top = 4, left = 50 }");
        assert!(b.reserve);
        assert_eq!(b.reserved(), 52.0);
    }

    #[test]
    fn reads_the_autohide_keys() {
        let b = bar(r##"
            [bar.autohide]
            mode = "overlap"
            edge = false
            peek = 3
            hide_delay = 1000
            "##);
        let autohide = &b.autohide;
        assert_eq!(autohide.mode, HideMode::Overlap);
        assert!(!autohide.edge);
        assert_eq!((autohide.peek, autohide.hide_delay), (3.0, 1000));
        assert_eq!(autohide.show_delay, AutohideConfig::default().show_delay);
    }

    #[test]
    fn sides_are_a_number_or_a_table() {
        let b = bar(r##"
            [bar]
            margin = { bottom = 8, left = 12 }
            padding = 2
            "##);
        assert_eq!(
            b.margin,
            Sides {
                top: 0.0,
                bottom: 8.0,
                left: 12.0,
                right: 0.0
            }
        );
        assert_eq!(b.padding, Sides::all(2.0));
    }

    #[test]
    fn reads_the_tasks_keys() {
        let b = bar(r##"
            [bar.tasks]
            background = "#ff0000"
            radius = 4
            pinned = false
            multi_window = "chain"
            stack_click = "list"
            indicator = "dot"

            [bar.tasks.font]
            size = 11

            [bar.tasks.labels]
            pin = "Épingler"
            "##);
        let tasks = &b.tasks;
        let style = tasks.style();
        assert_eq!(style.background, Some(Color::rgba(0xff, 0, 0, 1.0).into()));
        assert_eq!((style.radius, style.padding), (Some(4.0.into()), None));
        assert_eq!((style.font.size, style.font.family), (Some(11.0), None));
        assert!(!tasks.pinned);
        assert_eq!(tasks.multi_window, MultiWindow::Chain);
        assert_eq!(tasks.stack_click, StackClick::List);
        assert_eq!(tasks.indicator, Indicator::Dot);
        assert_eq!(tasks.labels.pin, "Épingler");
        assert_eq!(tasks.labels.unpin, MenuLabels::default().unpin);
    }

    #[test]
    fn bad_values_fall_back_to_defaults() {
        for text in [
            "[bar]\nheight = 0",
            "[bar]\nedge = \"left\"",
            "[bar]\nmargin = -2",
            "[bar]\nmargin = { left = -2 }",
            "[bar]\nmargin = { middle = 2 }",
            "[bar]\npadding = \"wide\"",
            "[bar]\nwidth = 0",
            "[bar]\nwidth = \"0%\"",
            "[bar]\nwidth = \"120%\"",
            "[bar]\nwidth = \"wide\"",
            "[bar]\nalign = \"left\"",
            "[bar]\nmin_width = \"auto\"",
            "[bar.autohide]\nmode = \"sometimes\"",
            "[bar.autohide]\npeek = -1",
            "[bar]\nmax_width = -1",
            "[bar]\nright = [\"clock\"]",
            "[bar.tasks]\nradius = -1",
            "[bar.tasks]\nmulti_window = \"pile\"",
        ] {
            let loaded = parse(text);
            assert_eq!(loaded.errors.len(), 1, "{text}");
            assert_eq!(loaded.config.bar, Some(BarConfig::default()), "{text}");
        }
    }
}
