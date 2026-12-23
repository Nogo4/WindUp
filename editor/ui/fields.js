// What can be set on each element. The defaults are those of docs/configuration.md.

const FONTS = (size, weight, at = ["font"]) => [
  { path: [...at, "family"], label: "Font", type: "text", or: "Segoe UI" },
  { path: [...at, "size"], label: "Text size", type: "number", or: size, min: 6, max: 80 },
  { path: [...at, "weight"], label: "Weight", type: "number", or: weight, min: 100, max: 900, step: 100 },
];
const PLACE = (monitors, position) => [
  { path: ["monitors"], label: "Displays", type: "monitors", or: monitors },
  { path: ["position"], label: "Position", type: "position", or: position },
  { path: ["margin"], label: "From edges", type: "number", or: 12, min: 0, max: 100 },
];
const OFFSET = { path: ["offset"], label: "Moved by", type: "offset", or: [0, 0] };
const SIZE = (width, height) => [
  { path: ["width"], label: "Width", type: "size", or: width },
  { path: ["height"], label: "Height", type: "size", or: height },
];
const RADIUS = (or) => ({ path: ["radius"], label: "Corners", type: "number", or, min: 0, max: 40 });
const PADDING = (or) => ({ path: ["padding"], label: "Inner space", type: "number", or, min: 0, max: 60 });
const PAINT = (key, label, or) => ({ path: [key], label, type: "paint", or });
const BORDER = [
  PAINT("border", "Border", null),
  { path: ["border_width"], label: "Border width", type: "number", or: 1, min: 0, max: 10 },
];
const SHADOW = { path: ["shadow"], label: "Shadow", type: "shadow", or: null };
const CLICKS = {
  title: "Clicks",
  fields: [
    { path: ["on_click"], label: "Click", type: "text", or: "", hint: "taskmgr" },
    { path: ["on_right_click"], label: "Right click", type: "text", or: "", hint: "ms-settings:sound" },
    { path: ["on_scroll_up"], label: "Wheel up", type: "text", or: "", hint: "volume:+5" },
    { path: ["on_scroll_down"], label: "Wheel down", type: "text", or: "", hint: "volume:-5" },
  ],
  note: "A program, a file, a link, or an action such as volume:mute or media:play-pause.",
};
const choice = (path, label, or, options) => ({ path, label, type: "choice", or, options });
const flag = (path, label, or) => ({ path, label, type: "flag", or });
const number = (path, label, or, min, max, step) => ({ path, label, type: "number", or, min, max, step });

const COLOR = (or) => ({ path: ["background"], label: "Color", type: "swatches", or });

export const KINDS = {
  cpu: ["Processor", "memory"], memory: ["Memory", "memory_alt"], disk: ["Disk", "storage"],
  network: ["Network speed", "swap_vert"], connection: ["Connection", "language"], wifi: ["Wi-Fi", "wifi"],
  volume: ["Volume", "volume_up"], bluetooth: ["Bluetooth", "bluetooth"], battery: ["Battery", "battery_full"],
  keyboard: ["Keyboard", "keyboard"], "lock-keys": ["Lock keys", "lock"], media: ["Media", "play_arrow"],
  time: ["Time", "schedule"],
};

export const ELEMENTS = {
  bar: {
    label: "Bar", icon: "bottom_navigation",
    quick: [COLOR("#1e1e2ed9"), RADIUS(0), number(["height"], "Height", 48, 24, 120), number(["margin"], "Margin", 0, 0, 60)],
    sections: [
      { title: "Place", fields: [
        { path: ["monitors"], label: "Displays", type: "monitors", or: "all" },
        choice(["edge"], "Edge", "bottom", ["top", "bottom"]),
        { path: ["width"], label: "Width", type: "size", or: "100%" },
        number(["height"], "Height", 48, 24, 120),
        choice(["align"], "Align", "center", ["start", "center", "end"]),
        number(["margin"], "Margin", 0, 0, 60),
        flag(["reserve"], "Keep windows off it", false),
        choice(["autohide", "mode"], "Hide it", "never", ["never", "overlap", "always"]),
      ] },
      { title: "Contents", fields: [
        { path: [], label: "Apps", type: "module", module: "tasks" },
        { path: [], label: "Workspaces", type: "module", module: "workspaces" },
        number(["spacing"], "Spacing", 6, 0, 40), PADDING(4),
      ] },
      { title: "Look", fields: [
        PAINT("background", "Background", "#1e1e2ed9"), PAINT("foreground", "Text", "#cdd6f4"), RADIUS(0),
        PAINT("border_color", "Border", "#ffffff1a"), number(["border_width"], "Border width", 0, 0, 10), SHADOW,
      ] },
      { title: "Text", fields: FONTS(13, 400) },
    ],
  },
  "bar.workspaces": {
    label: "Workspaces", icon: "grid_view",
    sections: [{ title: "Buttons", fields: [
      number(["button_width"], "Width", 28, 12, 80), { ...RADIUS(6), path: ["button_radius"] }, number(["gap"], "Gap", 4, 0, 30),
      PAINT("active", "Current", "#ffffff2e"), PAINT("shown", "On another display", "#ffffff12"),
      PAINT("hover", "Under pointer", "#ffffff1a"), PAINT("urgent", "Attention", "#f38ba873"),
    ] }],
  },
  "bar.tasks": {
    label: "Apps", icon: "folder",
    sections: [
      { title: "Buttons", fields: [
        number(["icon_size"], "Icon size", 24, 12, 64), number(["button_padding"], "Icon margin", 8, 0, 30),
        { ...RADIUS(6), path: ["button_radius"] }, number(["gap"], "Gap", 4, 0, 30),
        flag(["titles"], "Window titles", false), choice(["indicator"], "Running mark", "line", ["line", "dot", "none"]),
        PAINT("active", "Current", "#ffffff24"), PAINT("hover", "Under pointer", "#ffffff14"), PAINT("attention", "Attention", "#f38ba873"),
      ] },
      { title: "Windows", fields: [
        flag(["pinned"], "Pinned apps", true),
        choice(["windows"], "Listed", "monitor", { monitor: "This display", all: "All" }),
        choice(["multi_window"], "Same app", "stack", { stack: "One button", chain: "Each its own" }),
        choice(["stack_click"], "Its click", "cycle", { cycle: "Next one", list: "List" }),
      ] },
    ],
  },
  clock: {
    label: "Clock", icon: "schedule",
    quick: [COLOR("#1e1e2e99"), RADIUS(10), number(["height"], "Height", 40, 20, 200), number(["font", "size"], "Text size", 15, 8, 80)],
    sections: [
      { title: "Time", fields: [{ path: ["format"], label: "Format", type: "text", or: "%H:%M:%S" }], note: "%H hours, %M minutes, %S seconds." },
      { title: "Place", fields: [...PLACE("primary", "top-center"), ...SIZE("auto", 40)] },
      { title: "Look", fields: [PAINT("background", "Background", "#1e1e2e99"), PAINT("foreground", "Text", "#ffffff"), RADIUS(10), PADDING(24), ...BORDER, SHADOW] },
      { title: "Text", fields: FONTS(15, 600) },
    ],
  },
  widgets: {
    icon: "widgets",
    quick: [COLOR("#1e1e2e99"), RADIUS(10), number(["font", "size"], "Text size", 15, 8, 80), number(["padding"], "Inner space", 10, 0, 60)],
    sections: [
      { title: "Reading", fields: [
        choice(["kind"], "Shows", "cpu", Object.fromEntries(Object.entries(KINDS).map(([kind, [label]]) => [kind, label]))),
        { path: ["format"], label: "Text", type: "text", or: "", hint: "Usual text" },
        { path: ["icon"], label: "Icon", type: "text", or: "", hint: "None", glyph: true },
      ] },
      { title: "Place", fields: [...PLACE("primary", "top-right"), OFFSET, ...SIZE("auto", "auto")] },
      { title: "Look", fields: [
        PAINT("background", "Background", "#1e1e2e99"), PAINT("foreground", "Text", "#ffffff"), PAINT("icon_color", "Icon", null), RADIUS(10), PADDING(10),
        number(["spacing"], "Icon gap", 8, 0, 40), ...BORDER, SHADOW,
      ] },
      { title: "Text", fields: FONTS(15, 600) },
      CLICKS,
    ],
  },
  cards: {
    icon: "speed",
    quick: [COLOR(null), RADIUS(0), number(["height"], "Height", "auto", 16, 300), number(["gap"], "Gap", 0, 0, 60)],
    sections: [
      { title: "Card", fields: [{ path: ["name"], label: "Name", type: "text", or: "" }], note: "What is inside the card is edited in the File tab for now." },
      { title: "Place", fields: [...PLACE("primary", "top-left"), OFFSET, ...SIZE("auto", "auto")] },
      { title: "Arrangement", fields: [
        choice(["layout"], "Layout", "row", ["row", "column", "stack"]), number(["gap"], "Gap", 0, 0, 60), PADDING(0),
        choice(["justify"], "Along", "start", ["start", "center", "end", "between"]), choice(["align"], "Across", "center", ["start", "center", "end"]),
      ] },
      { title: "Look", fields: [PAINT("background", "Background", null), PAINT("foreground", "Text", null), RADIUS(0), ...BORDER, SHADOW] },
      { title: "Text", fields: FONTS(15, 600) },
      CLICKS,
    ],
  },
  notifications: {
    label: "Notifications", icon: "notifications",
    quick: [COLOR("#1e1e2ed9"), RADIUS(10), number(["width"], "Width", 360, 200, 700), number(["duration"], "Seconds", 5, 0, 30)],
    sections: [
      { title: "Place", fields: [...PLACE("primary", "top-right"), ...SIZE("auto", "auto")] },
      { title: "Behaviour", fields: [number(["duration"], "Seconds", 5, 0, 30), number(["max"], "At once", 3, 1, 10), number(["gap"], "Gap", 8, 0, 40)], note: "0 second keeps a notification until you dismiss it." },
      { title: "Look", fields: [PAINT("background", "Background", "#1e1e2ed9"), PAINT("foreground", "Text", "#ffffff"), RADIUS(10), PADDING(12), ...BORDER, SHADOW] },
      { title: "Text", fields: FONTS(14, 600) },
    ],
  },
  launcher: {
    label: "Launcher", icon: "search",
    note: "The launcher is not in the preview: open it with its shortcut once applied.",
    sections: [
      { title: "Opening", fields: [{ path: ["keys"], label: "Shortcut", type: "text", or: "Win+A" }, { path: ["placeholder"], label: "Empty text", type: "text", or: "Search apps" }] },
      { title: "Size", fields: [
        number(["width"], "Width", 560, 200, 1200), { path: ["top"], label: "From the top", type: "size", or: "22%" }, number(["rows"], "Rows", 8, 1, 20),
        number(["item_height"], "Row height", 44, 20, 100), number(["icon_size"], "Icon size", 24, 0, 64), PADDING(8),
      ] },
      { title: "Look", fields: [
        PAINT("background", "Background", "#1e1e2ef5"), PAINT("foreground", "Text", "#ffffff"), PAINT("hover", "Selected", "#ffffff1a"), RADIUS(14),
        PAINT("border", "Border", "#ffffff1a"), BORDER[1],
      ] },
      { title: "Text", fields: FONTS(15, 400) },
    ],
  },
  wallpaper: { label: "Wallpaper", icon: "image", sections: [] },
  behaviour: {
    label: "Windows", icon: "window", root: true,
    sections: [{ title: "Behaviour", fields: [
      flag(["hide", "taskbar"], "Hide the taskbar", false),
      choice(["windows", "open"], "New windows", "normal", { normal: "As usual", maximized: "Maximized" }),
    ], note: "Both only hold while WindUp runs." }],
  },
};
