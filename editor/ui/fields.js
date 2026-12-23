import { tried } from "./core.js";

// What can be set on each element. The defaults are those of docs/configuration.md.
//
// A section has a title and fields, or a `list` of entries that each have the same fields.
// `for` keeps it to some contents of a block; `closed` folds it at first.
//
// The texts are in English here, and translated where they are shown.

const number = (key, label, or, min, max, more = {}) => ({ path: [key].flat(), label, type: "number", or, min, max, ...more });
const choice = (key, label, or, options) => ({ path: [key].flat(), label, type: "choice", or, options });
const flag = (key, label, or) => ({ path: [key].flat(), label, type: "flag", or });
/** Only shows at times: the eye puts it on what `as` colors. */
const seen = (as, field) => ({ ...field, as });
const text = (key, label, or = "", more = {}) => ({ path: [key].flat(), label, type: "text", or, ...more });
const paint = (key, label, or = null, more = {}) => ({ path: [key].flat(), label, type: "paint", or, ...more });
/** Only a plain color works there. */
const color = (key, label, or = null) => paint(key, label, or, { plain: true });
const amount = (key, label, hint = "None") => ({ path: [key].flat(), label, type: "amount", or: null, hint });
const size = (key, label, or, suggest = ["auto"]) => ({ path: [key].flat(), label, type: "size", or, suggest });

const corners = (or, key = "radius") => number(key, "Corners", or, 0, 60, { sides: "corners" });
const padding = (or) => number("padding", "Inner space", or, 0, 80);
const box = (key, label, or) => number(key, label, or, 0, 80, { sides: "box" });
const FONT = (size, weight, at = "font") => [
  { path: [at, "family"], label: "Font", type: "text", or: "Segoe UI", fonts: true },
  number([at, "size"], "Size", size, 6, 120),
  number([at, "weight"], "Weight", weight, 100, 900, { step: 50 }),
];
const PLACE = (position) => [
  { path: ["monitors"], label: "Displays", type: "monitors", or: "primary" },
  { path: ["position"], label: "Position", type: "position", or: position },
  number("margin", "From edges", 12, 0, 200),
  { path: ["offset"], label: "Moved by", type: "offset", or: [0, 0] },
];
const BORDER = [paint("border", "Border"), number("border_width", "Border width", 1, 0, 20)];
const SHADOW = {
  title: "Shadow", closed: true,
  fields: [
    { path: ["shadow"], label: "Shadow", type: "toggle", on: { color: "#00000066", blur: 16, y: 4 } },
    { ...color(["shadow", "color"], "Color", "#00000066"), inside: ["shadow"] },
    number(["shadow", "blur"], "Blur", 16, 0, 80, { inside: ["shadow"] }),
    number(["shadow", "x"], "Right", 0, -60, 60, { inside: ["shadow"] }),
    number(["shadow", "y"], "Down", 0, -60, 60, { inside: ["shadow"] }),
    number(["shadow", "spread"], "Spread", 0, -30, 60, { inside: ["shadow"] }),
  ],
};
const EASINGS = ["ease-out-cubic", "ease-out-quad", "ease-in-cubic", "ease-in-out", "linear"];
const animation = (duration, at = "animation") => [
  number([at, "duration"], "Duration, ms", duration, 0, 2000, { step: 10 }),
  choice([at, "easing"], "Easing", "ease-out-cubic", Object.fromEntries(EASINGS.map((name) => [name, name]))),
];
const ENTRANCE = { title: "Entrance", closed: true, plays: true, fields: animation(250), note: "How it slides in when WindUp starts. 0 turns it off." };
const ACTIONS = ["taskmgr", "ms-settings:sound", "volume:mute", "volume:+5", "volume:-5", "media:play-pause", "media:next", "media:previous", "media:+10", "media:-10"];
const CLICKS = {
  title: "Clicks", closed: true,
  fields: [["on_click", "Click"], ["on_right_click", "Right click"], ["on_middle_click", "Middle click"], ["on_scroll_up", "Wheel up"], ["on_scroll_down", "Wheel down"]]
    .map(([key, label]) => text(key, label, "", { hint: "Nothing", suggest: ACTIONS })),
  note: "A program, a file, a link, or an action such as volume:mute or media:play-pause.",
};
const USE = { title: "Style", styles: true, fields: [{ path: ["use"], label: "Uses", type: "styles" }], note: "Its values apply wherever nothing else is set here. Styles are in the Look tab." };
const WORDS = {
  title: "How values are written", closed: true,
  fields: [number("decimals", "Decimals", 1, 0, 3), number("max_length", "Longest name", 24, 4, 100), choice("units", "Speeds in", "bytes", { bytes: "Bytes", bits: "Bits" }), number("max_rate", "Full speed", 100, 1, 2000)],
};

const LEVELS = ["cpu", "memory", "disk.C", "network", "wifi", "volume", "battery", "media", "time"];
const NUMBERS = [...LEVELS, "time.hour", "bluetooth.connected", "network.down"];
const STATES = ["hover", "volume.muted", "media.playing", "media.paused", "media.idle", "battery.plugged", "battery.saver", "wifi.disconnected", "bluetooth.off", "lock-keys.caps"];

const COLOR = (or) => ({ path: ["background"], label: "Color", type: "swatches", or });

export const KINDS = {
  cpu: ["Processor", "memory"], memory: ["Memory", "memory_alt"], disk: ["Disk", "storage"],
  network: ["Network speed", "swap_vert"], connection: ["Connection", "language"], wifi: ["Wi-Fi", "wifi"],
  volume: ["Volume", "volume_up"], bluetooth: ["Bluetooth", "bluetooth"], battery: ["Battery", "battery_full"],
  keyboard: ["Keyboard", "keyboard"], "lock-keys": ["Lock keys", "lock"], media: ["Media", "play_arrow"],
  time: ["Time", "schedule"],
};

/** What a text can hold, by reading. A card writes `{cpu.usage}`, a widget of that kind `{usage}`. */
export const READINGS = {
  cpu: ["usage"], memory: ["percent", "used", "total", "free"], disk: ["percent", "used", "total", "free", "letter"],
  network: ["down", "up"], connection: ["name", "type", "access"], wifi: ["ssid", "signal"], volume: ["level", "device"],
  bluetooth: ["state", "connected", "paired", "devices"], battery: ["percent", "source"], keyboard: ["lang", "language"],
  "lock-keys": ["caps", "num", "scroll"], media: ["title", "artist", "album", "app", "status"],
  time: ["hour", "minute", "second", "hour12", "period", "weekday", "day", "month", "month_name", "year"],
};

export const CONTENTS = { text: "Text", image: "Picture", gauge: "Gauge", ring: "Ring", group: "Group of blocks", shape: "Plain shape" };

const INSIDE = [
  { title: "Text", for: ["text"], fields: [text("text", "Text", "", { readings: true }), choice("text_align", "Align", "left", ["left", "center", "right"])] },
  { title: "Picture", for: ["image"], fields: [{ path: ["image"], label: "File", type: "picture", or: "", suggest: ["media.cover"] }, choice("fit", "Fit", "cover", ["cover", "contain", "stretch"])], note: "media.cover is the cover of the current track." },
  {
    title: "Gauge", for: ["gauge"],
    fields: [text("gauge", "Follows", "", { suggest: NUMBERS }), number("max", "Full at", 100, 1, 1000), paint("fill", "Filled", "#89b4fa"), paint("track", "Empty", "#ffffff26"), flag("vertical", "Upwards", false), flag("drag", "Can be dragged", false)],
    note: "Dragging works for volume and media.",
  },
  {
    title: "Ring", for: ["ring"],
    fields: [text("ring", "Follows", "", { suggest: NUMBERS }), number("max", "Full at", 100, 1, 1000), paint("fill", "Filled", "#89b4fa"), paint("track", "Empty", "#ffffff26"), number("thickness", "Thickness", 6, 1, 40), number("start", "Starts at", 0, -180, 360), number("sweep", "Goes on for", 360, 10, 360)],
    note: "In degrees, clockwise from the top.",
  },
  {
    title: "Blocks", for: ["group", "shape"], blocks: true,
    fields: [
      choice("layout", "Layout", "row", ["row", "column", "stack"]), number("gap", "Gap", 0, 0, 80),
      choice("justify", "Along", "start", ["start", "center", "end", "between"]), choice("align", "Across", "center", ["start", "center", "end"]),
    ],
  },
];
const WHEN = {
  title: "Conditions", closed: true, list: ["when"], holds: (path, index) => [
    // One that always holds: the processor is never below 0.
    ...["is", "below"].map((key) => [[...path, index, key], undefined]), [[...path, index, "value"], "cpu"], [[...path, index, "from"], -1],
  ], name: "Condition", add: "Add a condition", remove: "Remove condition {number}", entry: { is: "hover" },
  fields: [
    text("is", "While", "", { hint: "Any time", suggest: STATES }), text("value", "Value of", "", { hint: "None", suggest: NUMBERS }), amount("from", "From"), amount("below", "Below"),
    flag("visible", "Shown", true), text("text", "Text", "", { hint: "Same" }), paint("background", "Background"), paint("foreground", "Text color"), paint("border", "Border"), paint("fill", "Filled"),
  ],
  note: "Each one changes the look while it holds. The last one wins.",
};
const LOOK = [paint("background", "Background"), paint("foreground", "Text"), corners(0), box("padding", "Inner space", 0), ...BORDER];

const BAR_LOOK = [paint("background", "Background", "#1e1e2ed9"), color("foreground", "Text", "#cdd6f4"), corners(0), box("padding", "Inner space", 4), paint("border_color", "Border", "#ffffff1a"), number("border_width", "Border width", 0, 0, 20)];
const POPUP = (at) => [color([at, "foreground"], "Text"), paint([at, "background"], "Background", "#1e1e2ef5"), number([at, "radius"], "Corners", 8, 0, 40), paint([at, "border_color"], "Border", "#ffffff1a"), number([at, "border_width"], "Border width", 1, 0, 10), color([at, "shadow"], "Shadow", "#00000059"), number([at, "gap"], "Distance", 8, 0, 40)];

export const ELEMENTS = {
  bar: {
    label: "Bar", icon: "bottom_navigation",
    quick: () => [COLOR("#1e1e2ed9"), corners(0), number("height", "Height", 48, 20, 160), box("margin", "Margin", 0), number("spacing", "Spacing", 6, 0, 60)],
    sections: [
      USE,
      { title: "Place", fields: [
        { path: ["monitors"], label: "Displays", type: "monitors", or: "all" },
        choice("edge", "Edge", "bottom", ["top", "bottom"]), choice("align", "Align", "center", ["start", "center", "end"]),
        size("width", "Width", "100%", ["100%", "auto", "60%"]), number("height", "Height", 48, 20, 160), box("margin", "Margin", 0),
        flag("reserve", "Keep windows off it", false),
      ] },
      { title: "Contents", fields: [
        { path: [], label: "Apps", type: "module", module: "tasks" }, { path: [], label: "Workspaces", type: "module", module: "workspaces" },
        number("spacing", "Spacing", 6, 0, 60),
      ] },
      { title: "Look", fields: BAR_LOOK },
      SHADOW,
      { title: "Text", closed: true, fields: FONT(13, 400) },
      { title: "Hiding", closed: true, fields: [
        choice(["autohide", "mode"], "Hide it", "never", ["never", "overlap", "always"]), flag(["autohide", "edge"], "Back at the edge", true),
        number(["autohide", "peek"], "Left in sight", 0, 0, 40), number(["autohide", "show_delay"], "Back after, ms", 150, 0, 2000, { step: 10 }), number(["autohide", "hide_delay"], "Away after, ms", 600, 0, 3000, { step: 10 }),
      ] },
      { title: "Menu", closed: true, opens: "menu", fields: [...POPUP("menu"), number(["menu", "item_height"], "Row height", 32, 16, 80), number(["menu", "icon_size"], "Icon size", 16, 0, 48), paint(["menu", "hover"], "Selected", "#ffffff14")] },
      { title: "Tooltips", closed: true, opens: "tooltip", fields: [flag(["tooltip", "enabled"], "Shown", true), ...POPUP("tooltip"), number(["tooltip", "delay"], "After, ms", 400, 0, 2000, { step: 10 })] },
      ENTRANCE,
    ],
  },
  "bar.workspaces": {
    label: "Workspaces", icon: "grid_view",
    quick: () => [number("button_width", "Width", 28, 12, 100), corners(6, "button_radius"), number("gap", "Gap", 4, 0, 40), paint("active", "Current", "#ffffff2e")],
    sections: [
      { title: "Buttons", fields: [number("button_width", "Width", 28, 12, 100), corners(6, "button_radius"), number("gap", "Gap", 4, 0, 40), color("foreground", "Text")] },
      { title: "Colors", fields: [paint("active", "Current", "#ffffff2e"), seen("active", paint("shown", "On another display", "#ffffff12")), seen("active", paint("hover", "Under pointer", "#ffffff1a")), seen("active", paint("urgent", "Attention", "#f38ba873"))] },
      { title: "Text", closed: true, fields: FONT(13, 400) },
    ],
  },
  "bar.tasks": {
    label: "Apps", icon: "folder",
    quick: () => [number("icon_size", "Icon size", 24, 12, 96), number("button_padding", "Icon margin", 8, 0, 40), corners(6, "button_radius"), number("gap", "Gap", 4, 0, 40)],
    sections: [
      { title: "Buttons", fields: [
        number("icon_size", "Icon size", 24, 12, 96), number("button_padding", "Icon margin", 8, 0, 40), corners(6, "button_radius"), number("gap", "Gap", 4, 0, 40),
        flag("titles", "Window titles", false), number("title_width", "Longest title", 140, 40, 500), choice("indicator", "Running mark", "line", ["line", "dot", "none"]), color("indicator_color", "Mark"),
      ] },
      { title: "Colors", fields: [paint("active", "Current", "#ffffff24"), seen("active", paint("hover", "Under pointer", "#ffffff14")), seen("active", paint("pressed", "Held", "#ffffff0d")), seen("active", paint("attention", "Attention", "#f38ba873")), color("foreground", "Text")] },
      { title: "Windows", fields: [
        flag("pinned", "Pinned apps", true), choice("windows", "Listed", "monitor", { monitor: "This display", all: "All" }),
        choice("multi_window", "Same app", "stack", { stack: "One button", chain: "Each its own" }), choice("stack_click", "Its click", "cycle", { cycle: "Next one", list: "List" }), number("slide", "Slide, ms", 180, 0, 1000, { step: 10 }),
      ] },
      { title: "Text", closed: true, fields: FONT(13, 400) },
    ],
  },
  clock: {
    label: "Clock", icon: "schedule",
    quick: () => [COLOR("#1e1e2e99"), corners(10), number(["font", "size"], "Text size", 15, 8, 160), padding(24)],
    sections: [
      USE,
      { title: "Time", fields: [text("format", "Format", "%H:%M:%S")], note: "%H hours, %M minutes, %S seconds." },
      { title: "Place", fields: [...PLACE("top-center"), size("width", "Width", "auto"), size("height", "Height", 40)] },
      { title: "Look", fields: [paint("background", "Background", "#1e1e2e99"), paint("foreground", "Text", "#ffffff"), corners(10), padding(24), ...BORDER] },
      { title: "Text", fields: FONT(15, 600) }, SHADOW, ENTRANCE,
    ],
  },
  widgets: {
    icon: "widgets",
    quick: () => [COLOR("#1e1e2e99"), corners(10), number(["font", "size"], "Text size", 15, 8, 160), padding(10)],
    sections: [
      USE,
      { title: "Reading", fields: [
        choice("kind", "Shows", "cpu", Object.fromEntries(Object.entries(KINDS).map(([kind, [label]]) => [kind, label]))),
        text("format", "Text", "", { hint: "Usual text", readings: true }), text("icon", "Icon", "", { hint: "None", glyph: true }), text("drive", "Drive", "C"),
      ] },
      { title: "Place", fields: [...PLACE("top-right"), size("width", "Width", "auto"), size("height", "Height", "auto")] },
      { title: "Look", fields: [
        paint("background", "Background", "#1e1e2e99"), paint("foreground", "Text", "#ffffff"), paint("icon_color", "Icon"), seen("background", paint("hover_background", "Under pointer")), corners(10), padding(10),
        number("spacing", "Icon gap", 8, 0, 60), choice("align", "Align", "center", ["left", "center", "right"]), ...BORDER,
      ] },
      { title: "Gauge", closed: true, fields: [
        { path: ["gauge"], label: "Gauge", type: "toggle", on: {} },
        ...[number(["gauge", "height"], "Thickness", 4, 1, 40), number(["gauge", "gap"], "Gap", 6, 0, 40), { ...corners(2), path: ["gauge", "radius"] }, paint(["gauge", "fill"], "Filled", "#89b4fa"), paint(["gauge", "track"], "Empty", "#ffffff26"), flag(["gauge", "drag"], "Can be dragged", false)]
          .map((field) => ({ ...field, inside: ["gauge"] })),
      ] },
      { title: "Levels", closed: true, list: ["levels"], holds: (path, index) => [[path, [{ ...tried([...path, index]), from: 0 }]]], name: "Level", add: "Add a level", remove: "Remove level {number}", entry: { from: 80, foreground: "#f38ba8" }, fields: [number("from", "From, %", 0, 0, 100), paint("foreground", "Text"), paint("background", "Background"), paint("fill", "Gauge"), paint("border", "Border")], note: "The look from a percentage on. The highest one reached wins." },
      { title: "Text", fields: FONT(15, 600) }, { title: "Icon font", closed: true, fields: FONT(15, 600, "icon_font").map((field, index) => (index ? field : { ...field, or: "Segoe Fluent Icons" })) },
      SHADOW, CLICKS, WORDS, ENTRANCE,
    ],
  },
  cards: {
    icon: "speed",
    quick: (content) => [COLOR(null), corners(0), box("padding", "Inner space", 0), content === "group" ? number("gap", "Gap", 0, 0, 80) : number(["font", "size"], "Text size", 15, 8, 160)],
    sections: [
      { title: "Card", fields: [text("name", "Name"), { path: [], label: "Shows", type: "content" }] },
      ...INSIDE, USE,
      { title: "Place", fields: [...PLACE("top-left"), size("width", "Width", "auto"), size("height", "Height", "auto")] },
      { title: "Look", fields: LOOK },
      { title: "Text", fields: FONT(15, 600) }, SHADOW, CLICKS, WHEN, WORDS, ENTRANCE,
    ],
  },
  block: {
    quick: (content) => ({
      text: [text("text", "Text", "", { readings: true }), { ...COLOR(null), path: ["foreground"] }, number(["font", "size"], "Size", 15, 8, 160)],
      image: [corners(0), number("width", "Width", "auto", 8, 400), number("height", "Height", "auto", 8, 400)],
      gauge: [{ ...COLOR("#89b4fa"), path: ["fill"] }, number("width", "Width", "auto", 4, 400), number("height", "Height", "auto", 2, 100), corners(0)],
      ring: [{ ...COLOR("#89b4fa"), path: ["fill"] }, number("width", "Width", "auto", 8, 300), number("height", "Height", "auto", 8, 300), number("thickness", "Thickness", 6, 1, 40)],
      group: [COLOR(null), corners(0), box("padding", "Inner space", 0), number("gap", "Gap", 0, 0, 80)],
      shape: [COLOR(null), corners(0), number("width", "Width", "auto", 2, 400), number("height", "Height", "auto", 2, 400)],
    })[content],
    sections: [
      { title: "Block", fields: [{ path: [], label: "Shows", type: "content" }] },
      ...INSIDE, USE,
      { title: "Size", fields: [size("width", "Width", "auto", ["auto", "fill"]), size("height", "Height", "auto", ["auto", "fill"])], note: "fill takes the room the other blocks leave." },
      { title: "Look", fields: LOOK },
      { title: "Text style", for: ["text", "group"], fields: FONT(15, 600), note: "What is not set comes from the block around it." }, SHADOW, CLICKS, WHEN,
    ],
  },
  notifications: {
    label: "Notifications", icon: "notifications",
    quick: () => [COLOR("#1e1e2ed9"), corners(10), number(["font", "size"], "Text size", 14, 8, 60), number("duration", "Seconds", 5, 0, 30)],
    sections: [
      USE,
      { title: "Place", fields: [...PLACE("top-right"), size("width", "Width", "auto"), size("height", "Height", "auto")] },
      { title: "Behaviour", fields: [number("duration", "Seconds", 5, 0, 30), number("max", "At once", 3, 1, 10), number("gap", "Gap", 8, 0, 60)], note: "0 seconds keeps a notification until you dismiss it." },
      { title: "Look", fields: [paint("background", "Background", "#1e1e2ed9"), color("foreground", "Text", "#ffffff"), corners(10), padding(12), ...BORDER] },
      { title: "Text", fields: FONT(14, 600) }, SHADOW,
    ],
  },
  launcher: {
    label: "Launcher", icon: "search",
    sections: [
      USE,
      { title: "Opening", fields: [text("keys", "Shortcut", "Win+A"), text("placeholder", "Empty text", "Search apps")] },
      { title: "Size", fields: [
        number("width", "Width", 560, 200, 1600), size("top", "From the top", "22%", ["22%", "10%", "40%"]), number("rows", "Rows", 8, 1, 20), number("input_height", "Search height", 48, 24, 120),
        number("item_height", "Row height", 44, 20, 120), number("item_padding", "Row margin", 12, 0, 60), number("icon_size", "Icon size", 24, 0, 96), padding(8),
      ] },
      { title: "Look", fields: [
        paint("background", "Background", "#1e1e2ef5"), color("foreground", "Text", "#ffffff"), paint("hover", "Selected", "#ffffff1a"), corners(14), { ...corners(8, "item_radius"), label: "Row corners" },
        paint("border", "Border", "#ffffff1a"), BORDER[1],
      ] },
      { title: "Text", fields: FONT(15, 400) }, { title: "Opening slide", closed: true, plays: true, fields: animation(120) },
    ],
  },
  wallpaper: { label: "Wallpaper", icon: "image", sections: [] },
  behaviour: {
    label: "system|Windows", icon: "window",
    sections: [{ title: "Behaviour", fields: [
      flag(["hide", "taskbar"], "Hide the taskbar", false), choice(["windows", "open"], "New windows", "normal", { normal: "As usual", maximized: "Maximized" }),
    ], note: "Both only hold while WindUp runs." }],
  },
  vars: { label: "Colors and values", icon: "palette", sections: [] },
  styles: {
    icon: "style",
    note: "Only set what the elements that use it accept: a mistake shows above the preview.",
    sections: [
      { ...USE, note: "A style can start from others." },
      { title: "Look", fields: [...LOOK, paint("fill", "Filled"), paint("track", "Empty")] },
      { title: "Size", fields: [size("width", "Width", "", ["auto", "fill"]), size("height", "Height", "", ["auto", "fill"]), number("gap", "Gap", 0, 0, 80), number("thickness", "Thickness", 6, 1, 40)] },
      { title: "Text", fields: FONT(15, 600) }, SHADOW, CLICKS, ENTRANCE,
    ],
  },
};
