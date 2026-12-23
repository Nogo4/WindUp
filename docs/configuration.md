# Configuring WindUp

WindUp is configured by a single [TOML](https://toml.io) file. This guide starts with the ideas
shared by the whole file, then covers each section.

- [The config file](#the-config-file)
- [Values](#values): sizes, colors, gradients, corners, shadows, fonts, animations
- [Themes](#themes): `[vars]` and `[styles]`
- [Monitors and position](#monitors-and-position)
- [Bar](#bar): `[bar]`
- [Widgets](#widgets): `[[widgets]]`
- [Readings](#readings): the data widgets and cards can show
- [Cards](#cards): `[[cards]]`
- [Clock](#clock): `[clock]`
- [Notifications](#notifications): `[notifications]`
- [Launcher](#launcher): `[launcher]`
- [Workspaces](#workspaces): `[workspaces]`
- [Wallpapers](#wallpapers): `[[wallpapers]]`
- [Shortcuts](#shortcuts): `[[binds]]` and `[shortcuts]`
- [Windows behavior](#windows-behavior): `[hide]` and `[windows]`
- [Troubleshooting](#troubleshooting)

## The config file

WindUp reads `%USERPROFILE%\.config\windup\windup.toml`. To use another file:

```powershell
windup --config C:\path\to\other.toml
```

- **Nothing is shown by default.** An element exists only if its section is in the file. An empty
  `[bar]` is enough to get a bar with its default look.
- **Every key is optional** unless this guide says otherwise.
- **Changes apply at the next start.** Stop WindUp with `Ctrl+C` or `windup --stop`, and
  start it again. The [editor](../README.md#editor) does it for you.
- **Mistakes are reported in the terminal**, or in `%LOCALAPPDATA%\windup\windup.log` when the
  editor started WindUp, with their line for most of them. The rest of the
  file still works: a section with a mistake falls back to its default values, and a `[[binds]]`,
  `[[widgets]]`, `[[cards]]`, `[[wallpapers]]` or `[[bar.override]]` entry with a mistake is left
  out. If the file is not valid TOML, nothing in it is used.

In TOML, `[name]` is a section that appears once, and `[[name]]` is an entry you can repeat.

## Values

### Sizes

Sizes are in pixels at 100% scale. WindUp scales them for each monitor, so `40` looks the same
size on a 100% and a 150% display. Some keys also accept `"auto"` (fit the content) or a
percentage such as `"60%"`; this guide says which.

`margin` and `padding` in `[bar]`, and `padding` in cards, take one number for all sides, or a
table where the sides left out are 0:

```toml
[bar]
margin = { top = 8, left = 12, right = 12 }
padding = 4
```

### Colors and gradients

A color is `"#rrggbb"`, or `"#rrggbbaa"` with an opacity.

Keys marked *paint* in this guide accept a color or a gradient. Keys marked *color* accept only a
color.

```toml
[clock]
background = { gradient = ["#1e1e2e", "#313244"], angle = 45 }
foreground = { gradient = ["#89b4fa", { color = "#cba6f7", at = 30 }, "#f5c2e7"] }
border = { gradient = ["#89b4fa", "#89b4fa00"], shape = "radial" }
```

| Key | Default | Meaning |
|---|---|---|
| `gradient` | required | 2 to 8 colors. Use `{ color = "…", at = 30 }` to choose where a color sits, in percent. Otherwise colors are spread evenly. |
| `angle` | `90` | Direction in degrees: `0` goes up, `90` goes right. Linear gradients only. |
| `shape` | `"linear"` | `"linear"` or `"radial"` (from the center outwards). |

### Corners

`radius` takes one number, or a table where the corners left out are square:

```toml
[clock]
radius = { top_left = 20, bottom_right = 20 }
```

### Shadows

```toml
[clock]
shadow = { color = "#00000080", blur = 20, y = 6 }
```

| Key | Default | Meaning |
|---|---|---|
| `color` | `"#00000066"` | Color |
| `blur` | `16` | How soft the edge is |
| `x`, `y` | `0` | Offset to the right and down |
| `spread` | `0` | Grows the shadow, or shrinks it if negative |

### Fonts

```toml
[clock]
font = { family = "Cascadia Code", size = 18, weight = 700 }
```

`family` is any installed font, `size` is above 0, and `weight` goes from 1 to 999 (400 is
regular, 700 is bold).

Icons are characters of an icon font. Windows 11 includes *Segoe Fluent Icons*; Microsoft
publishes [the list of its icons](https://learn.microsoft.com/windows/apps/design/style/segoe-fluent-icons-font).
Write them with their code, such as `"\uE713"`.

### Animations

```toml
[clock]
animation = { duration = 400, easing = "ease-in-out" }
```

`duration` is in milliseconds; `0` turns the animation off. `easing` is `"linear"`,
`"ease-in-cubic"`, `"ease-out-quad"`, `"ease-out-cubic"` or `"ease-in-out"`. Unless stated
otherwise, `animation` is how the element slides in when it appears: 250 ms with
`"ease-out-cubic"`.

### Click actions

`on_click`, `on_right_click` and `on_middle_click` open a program, a file, a folder or a link, as
the Run dialog would, but without command-line arguments: `"taskmgr"`, `"C:\\Users"`,
`"https://example.com"`, `"ms-settings:sound"`.

`on_scroll_up` and `on_scroll_down` do the same for each notch of the mouse wheel.

All of them can also control the sound and the media player:

| Action | Effect |
|---|---|
| `"volume:mute"` | Mutes, or brings the sound back |
| `"volume:+5"`, `"volume:-5"` | Changes the volume by that many percent |
| `"volume:50"` | Sets the volume, from 0 to 100 |
| `"media:play-pause"` | Pauses, or plays again |
| `"media:next"`, `"media:previous"` | Changes track |
| `"media:stop"` | Stops |
| `"media:+10"`, `"media:-10"` | Moves in the track by that many seconds |

The volume is that of the default output device. The media player is the one Windows shows first in
its media panel; some players ignore some of these actions.

These actions work in any widget or card. A volume widget that reacts to the wheel, a click and a
drag of its [gauge](#gauge):

```toml
[[widgets]]
kind = "volume"
gauge = { height = 6, drag = true }
on_click = "volume:mute"
on_scroll_up = "volume:+5"
on_scroll_down = "volume:-5"
```

## Themes

### Variables

`[vars]` names values that you can use anywhere with `"$name"`. A variable can hold any value: a
color, a gradient, a number, a font. Variables can use other variables.

```toml
[vars]
night = "#1e1e2e"
blue = "#89b4fa"
pink = "#f5c2e7"
sunset = { gradient = ["$blue", "$pink"], angle = 45 }
corner = 14

[clock]
background = "$night/80"
foreground = "$sunset"
radius = "$corner"
```

- `"$night/80"` is the color at 80% opacity. It works on plain colors, not on gradients.
- A variable replaces a whole value; it cannot be part of a longer text.
- Names start with a letter and contain letters, digits, `-` and `_`.
- To write a text that starts with `$`, double it: `"$$name"`.

### Styles

`[styles.<name>]` is a group of keys that any table can bring in with `use`:

```toml
[styles.glass]
background = "#1e1e2ecc"
border = "#ffffff20"
radius = 16
font = { family = "Bahnschrift" }

[styles.big]
font = { size = 28 }

[clock]
use = ["glass", "big"]
radius = 8
```

A table's own keys win over its styles, and the last style named wins over the ones before it.
Tables such as `font` are combined key by key. Styles can use other styles. A style may only set
keys that the table using it accepts.

## Monitors and position

### `monitors`

The bar, clock, notifications, widgets, cards and wallpapers all accept `monitors`:

| Value | Monitors |
|---|---|
| `"all"` or `[]` | Every monitor |
| `"primary"` | The main display of the Windows settings |
| `"others"` | Every monitor but the primary one |
| `1`, `2`, … | By number, from left to right |
| `'\\.\DISPLAY2'` | By device name (single quotes keep the backslashes as they are) |
| `["primary", 3]` | Any of these |

The bar and the wallpapers are on every monitor by default, and everything else on the primary one.
WindUp logs the number and name of each monitor when it starts.

### `position`, `margin` and `offset`

The clock, notifications, widgets and cards sit at a `position`: `"top-left"`, `"top-center"`,
`"top-right"`, `"bottom-left"`, `"bottom-center"` or `"bottom-right"`. `margin` is the distance to
the screen edges.

`offset = [x, y]` moves them right and down from there, or left and up with negative numbers.
Elements do not push each other away, so use it to place several of them in the same corner:

```toml
[[widgets]]
kind = "cpu"
position = "top-right"

[[widgets]]
kind = "memory"
position = "top-right"
offset = [0, 50]
```

## Bar

```toml
[bar]
edge = "bottom"
width = "auto"
margin = 8
radius = 16
left = ["workspaces"]
center = ["tasks"]

[workspaces]
```

### `[bar]`

| Key | Default | Meaning |
|---|---|---|
| `monitors` | `"all"` | [Monitors](#monitors) that get a bar |
| `edge` | `"bottom"` | `"top"` or `"bottom"` |
| `left`, `center`, `right` | `center = ["tasks"]` | Modules in each part of the bar: `"tasks"` and `"workspaces"` |
| `height` | `48` | Height |
| `width` | `"100%"` | A number, a percentage, or `"auto"` to fit the modules |
| `min_width`, `max_width` | none | Limits of an `"auto"` width: a number or a percentage |
| `align` | `"center"` | Where a narrower bar sits: `"start"`, `"center"` or `"end"` |
| `resize` | `200` | Milliseconds an `"auto"` bar takes to change width |
| `reserve` | `false` | Maximized windows stop at the bar instead of going under it. Ignored with autohide. |
| `margin` | `0` | Space around the bar. Above 0, the bar floats. |
| `padding` | `4` | Space between the edges of the bar and its modules |
| `spacing` | `6` | Space between two modules |
| `radius` | `0` | [Corners](#corners) |
| `background` | `"#1e1e2ed9"` | Paint |
| `border_width` | `0` | Border thickness |
| `border_color` | `"#ffffff1a"` | Paint |
| `shadow` | none | [Shadow](#shadows) |
| `foreground` | `"#cdd6f4"` | Color of the text and indicators |
| `font` | Segoe UI, 13, 400 | [Font](#fonts) |
| `animation` | 250 ms | [Animation](#animations) |

### `[bar.autohide]`

| Key | Default | Meaning |
|---|---|---|
| `mode` | `"never"` | `"never"`, `"always"` (away unless the pointer is over it) or `"overlap"` (away when a window covers it) |
| `edge` | `true` | Pushing the pointer against the screen edge brings the bar back |
| `peek` | `0` | How much of the bar stays visible once away |
| `show_delay` | `150` | Milliseconds the pointer stays at the edge before the bar returns |
| `hide_delay` | `600` | Milliseconds before the bar leaves after the pointer does |
| `animation` | 200 ms | [Animation](#animations) of the slide |

### `[bar.tasks]`

Shows pinned applications and open windows.

| Action | Effect |
|---|---|
| Click | Starts the application, brings its window forward, or minimizes it if it is already in front |
| `Shift`+click or middle click | Opens a new window |
| `Ctrl`+click | Goes through the windows of the application |
| Right click | Opens the menu: pin, unpin, close |
| Drag a pinned application | Changes the order |

| Key | Default | Meaning |
|---|---|---|
| `pinned` | `true` | Show pinned applications |
| `windows` | `"monitor"` | `"monitor"` lists the windows on the monitor of the bar, `"all"` lists every window |
| `multi_window` | `"stack"` | `"stack"` gives an application one button, `"chain"` gives each window its own |
| `stack_click` | `"cycle"` | Clicking a stack goes through its windows (`"cycle"`) or lists them (`"list"`) |
| `icon_size` | `24` | Icon size |
| `button_padding` | `8` | Space around each icon |
| `button_radius` | `6` | [Corners](#corners) of the buttons |
| `gap` | `4` | Space between two buttons |
| `titles` | `false` | Show window titles next to the icons |
| `title_width` | `140` | Longest title before it is cut |
| `indicator` | `"line"` | Mark of running applications: `"line"`, `"dot"` or `"none"` |
| `indicator_color` | the foreground | Color |
| `active` | `"#ffffff24"` | Paint behind the focused window |
| `hover` | `"#ffffff14"` | Paint under the pointer |
| `pressed` | `"#ffffff0d"` | Paint while the button is held |
| `attention` | `"#f38ba873"` | Paint behind a window that asks for attention |
| `slide` | `180` | Milliseconds buttons take to move into place |
| `labels` | English | Texts of the menu: `pin`, `unpin`, `close`, `close_all` |

The pins are saved in `pins.toml`, next to the config file. WindUp creates it from the pins of
the Windows taskbar, and never changes those. Edit it by hand only while WindUp is stopped.

### `[bar.workspaces]`

Shows one button per workspace of the monitor. It needs a [`[workspaces]`](#workspaces) section.

| Key | Default | Meaning |
|---|---|---|
| `labels` | numbers | Texts to show instead: `["I", "II", "III"]` |
| `button_width` | `28` | Width of a button |
| `button_radius` | `6` | [Corners](#corners) of the buttons |
| `gap` | `4` | Space between two buttons |
| `active` | `"#ffffff2e"` | Paint behind the workspace shown on the focused monitor |
| `shown` | `"#ffffff12"` | Paint behind the workspace shown on another monitor |
| `urgent` | `"#f38ba873"` | Paint behind a hidden workspace where a window asks for attention |
| `hover` | `"#ffffff1a"` | Paint under the pointer |

### Keys shared by both modules

`[bar.tasks]` and `[bar.workspaces]` also accept `background` (paint, none by default),
`foreground` (color), `radius`, `padding` (left and right, `6` by default) and `font`. Without
them, a module follows the look of the bar.

### `[bar.menu]` and `[bar.tooltip]`

The menu of a button, and the name shown when the pointer rests on it. Both accept:

| Key | Default | Meaning |
|---|---|---|
| `background` | `"#1e1e2ef5"` | Paint |
| `foreground` | the bar's | Color |
| `radius` | `8` | One number for all corners |
| `border_width` | `1` | Border thickness |
| `border_color` | `"#ffffff1a"` | Paint |
| `shadow` | `"#00000059"` | Color only, not a table |
| `gap` | `8` | Distance to the button |
| `font` | the bar's | [Font](#fonts) |
| `animation` | 120 ms | [Animation](#animations) |

| Only in `[bar.menu]` | Default | Meaning |
|---|---|---|
| `padding` | `6` | Space around the items |
| `item_height` | `32` | Height of an item |
| `item_padding` | `10` | Space left and right inside an item |
| `item_radius` | `6` | One number for all corners |
| `hover` | `"#ffffff14"` | Paint behind the selected item |
| `separator` | `"#ffffff14"` | Color of the lines between groups |
| `icon_size` | `16` | Icon size; `0` hides the icons |
| `min_width`, `max_width` | `200`, `360` | Limits of the width |

| Only in `[bar.tooltip]` | Default | Meaning |
|---|---|---|
| `enabled` | `true` | Show tooltips |
| `delay` | `400` | Milliseconds before a tooltip shows |
| `height` | `28` | Height |
| `padding` | `10` | Space left and right of the text |
| `max_width` | `320` | Longest text before it is cut |

### `[[bar.override]]`

Gives some monitors a different bar. Write only what changes; the rest comes from `[bar]`.
`monitors` is required. If several overrides cover a monitor, the last one wins.

```toml
[bar]
height = 46
center = ["tasks"]

[[bar.override]]
monitors = "others"
height = 36

[bar.override.tasks]
pinned = false
icon_size = 18
```

## Widgets

A widget is a small card that shows one [reading](#readings), with an optional icon and gauge.

```toml
[[widgets]]
kind = "volume"
position = "bottom-right"
icon = "\uE767"
format = "{level}%"
on_click = "ms-settings:sound"
gauge = { fill = "#89b4fa" }

[widgets.states.muted]
icon = "\uE74F"
format = "Muted"
foreground = "#6c7086"
```

| Key | Default | Meaning |
|---|---|---|
| `kind` | `"cpu"` | The [reading](#readings) to show |
| `format` | depends on `kind` | The text. `{field}` is replaced by a value; write `{{` and `}}` for braces. |
| `icon` | none | Character drawn before the text with `icon_font` |
| `monitors`, `position`, `margin`, `offset` | primary, `"top-right"`, `12`, `[0, 0]` | [Where it is](#monitors-and-position) |
| `width`, `height` | `"auto"` | A number or `"auto"` |
| `padding` | `10` | Space around the content |
| `spacing` | `8` | Space between the icon and the text |
| `align` | `"center"` | `"left"`, `"center"` or `"right"` |
| `radius` | `10` | [Corners](#corners) |
| `background` | `"#1e1e2e99"` | Paint |
| `foreground` | `"#ffffff"` | Paint of the text |
| `icon_color` | the foreground | Paint |
| `border` | none | Paint |
| `border_width` | `1` | Border thickness |
| `shadow` | none | [Shadow](#shadows) |
| `hover_background` | none | Paint under the pointer. Needs a click action. |
| `on_click`, `on_right_click`, `on_middle_click`, `on_scroll_up`, `on_scroll_down` | none | [Click actions](#click-actions) |
| `font` | Segoe UI, 15, 600 | [Font](#fonts) |
| `icon_font` | Segoe Fluent Icons, 15, 600 | [Font](#fonts) |
| `animation` | 250 ms | [Animation](#animations) |
| `drive` | `"C"` | Drive letter, for `disk` |

Widgets also accept the [keys that change how readings are written](#how-readings-are-written).

### Gauge

`[widgets.gauge]` adds a bar under the text. It follows the percentage of the reading.

| Key | Default | Meaning |
|---|---|---|
| `height` | `4` | Thickness |
| `gap` | `6` | Distance to the text |
| `radius` | `2` | [Corners](#corners) |
| `track` | `"#ffffff26"` | Paint of the empty part |
| `fill` | `"#89b4fa"` | Paint of the filled part |
| `drag` | `false` | Lets the mouse move the gauge, for `volume` (sets the volume) and `media` (moves in the track) |

### Levels and states

A widget can change its look with its reading:

- `[[widgets.levels]]` applies from a percentage on, given by `from`. The highest level reached
  wins.
- `[widgets.states.<state>]` applies while a [state](#readings) holds. States win over levels.
  If several hold, the first one listed for the reading wins.

Both accept `format`, `icon`, `background`, `foreground`, `icon_color`, `border`, `border_width`
and `fill` (the gauge). Keys left out keep the value of the widget.

```toml
[[widgets]]
kind = "cpu"
gauge = {}

[[widgets.levels]]
from = 70
fill = "#f9e2af"

[[widgets.levels]]
from = 90
fill = "#f38ba8"
foreground = "#f38ba8"

[widgets.states.unavailable]
format = "CPU …"
```

## Readings

These are the values for `kind` in widgets. In cards, write the name of the reading first:
`{usage}` in a `cpu` widget is `{cpu.usage}` in a card.

| Reading | Fields | States | Percentage |
|---|---|---|---|
| `cpu` | `usage` | | Usage |
| `memory` | `percent`, `used`, `total`, `free` | | Used |
| `disk` | `letter`, `percent`, `used`, `total`, `free` | | Used |
| `network` | `down`, `up` | | Download speed, compared to `max_rate` |
| `connection` | `name`, `type`, `access` | `disconnected`, `local`, `limited` | 100 with Internet access, otherwise 0 |
| `wifi` | `ssid`, `signal` | `disconnected` | Signal |
| `volume` | `level`, `device` | `no-device`, `muted` | Level |
| `bluetooth` | `state`, `connected`, `paired`, `devices` | `absent`, `off`, `connected` | 100 when on, otherwise 0 |
| `battery` | `percent`, `source` | `saver`, `plugged` | Charge |
| `keyboard` | `language` (such as `en-US`), `lang` (such as `EN`) | | |
| `lock-keys` | `caps`, `num`, `scroll` | `caps`, `num`, `scroll` | |
| `media` | `title`, `artist`, `album`, `app`, `status` | `idle`, `playing`, `paused`, `stopped` | Position in the track, updated when the player reports it |
| `time` | `hour`, `hour12`, `period`, `minute`, `second`, `weekday`, `day`, `month`, `month_name`, `year` | | Part of the day that has passed |

Every reading also has the state `unavailable`: there is no value yet, or nothing to read, such
as a battery on a desktop PC. Memory and disk sizes are in GiB.

### How readings are written

These keys go in a widget or a card:

| Key | Default | Meaning |
|---|---|---|
| `decimals` | `1` | Digits after the point, for sizes and speeds |
| `max_length` | `24` | Longest name, in characters, before it is cut |
| `units` | `"bytes"` | Network speeds in `"bytes"` (KB/s, MB/s) or `"bits"` (Kb/s, Mb/s) |
| `max_rate` | `100` | Download speed that counts as 100%, in MB/s, or Mb/s with `"bits"` |
| `labels` | English | Your own words for those WindUp shows |

`labels` can rename these words, as long as the widget or card uses the reading they belong to:

| Reading | Words |
|---|---|
| `connection` | `ethernet`, `wifi`, `cellular`, `other`, `internet`, `limited`, `local` |
| `bluetooth` | `on`, `off`, `absent` |
| `battery` | `ac`, `battery`, `ups` |
| `lock-keys` | `on`, `off` |
| `media` | `playing`, `paused`, `changing`, `stopped` |
| `time` | `am`, `pm`, `monday` to `sunday`, `january` to `december` |

```toml
[[widgets]]
kind = "bluetooth"
format = "Bluetooth: {state}"
labels = { on = "ready", off = "asleep" }
```

## Cards

A card is a box of blocks that you arrange freely. Each block shows one thing, and can contain
other blocks through `children`.

```toml
[[cards]]
name = "system"
position = "top-right"
padding = 18
gap = 16
background = "#1e1e2ee6"
radius = 20
on_click = "taskmgr"
when = [{ is = "hover", border = "#89b4fa" }]

# A ring with an icon in its center.
[[cards.children]]
layout = "stack"
children = [
    { ring = "cpu", width = 72, height = 72, thickness = 8, when = [{ value = "cpu", from = 90, fill = "#f38ba8" }] },
    { text = "\uE9D9", font = { family = "Segoe Fluent Icons", size = 20, weight = 400 } },
]

[[cards.children]]
layout = "column"
align = "start"
gap = 6
children = [
    { text = "{cpu.usage}%", font = { size = 22 } },
    { text = "{memory.used} of {memory.total} GiB", foreground = "#a6adc8", font = { size = 12, weight = 400 } },
    { gauge = "memory", width = "fill" },
]
```

### What a block shows

Use at most one of these. A block without any is a plain shape or an empty space.

| Key | Shows |
|---|---|
| `text` | Text with fields: `"{cpu.usage}%"`, `"{disk.D.free} GiB"` |
| `image` | A picture file, from the folder of the config if the path is relative, or `"media.cover"` for the cover of the current track |
| `gauge` | A straight gauge that follows a number |
| `ring` | A round gauge that follows a number |
| `children` | Other blocks |

A gauge or ring follows the percentage of a reading (`"cpu"`, `"disk.D"`) or a field that is a
number (`"time.second"`). For a disk, add the letter of the drive; without one, it is C.

### Keys of every block

| Key | Default | Meaning |
|---|---|---|
| `width`, `height` | `"auto"` | A number, `"auto"`, or `"fill"` to take the free space (not for the card itself) |
| `padding` | `0` | Space inside the block |
| `background` | none | Paint |
| `radius` | `0` | [Corners](#corners) |
| `border` | none | Paint |
| `border_width` | `1` | Border thickness |
| `shadow` | none | [Shadow](#shadows) |
| `foreground` | from the block around it | Paint of the text |
| `font` | from the block around it | [Font](#fonts). Segoe UI, 15, 600 at first. |
| `on_click`, `on_right_click`, `on_middle_click`, `on_scroll_up`, `on_scroll_down` | none | [Click actions](#click-actions) |
| `when` | none | [Conditions](#conditions) |

| For blocks with `children` | Default | Meaning |
|---|---|---|
| `layout` | `"row"` | `"row"`, `"column"`, or `"stack"` (on top of each other, the first at the back) |
| `gap` | `0` | Space between the blocks |
| `justify` | `"start"` | Along the row or column: `"start"`, `"center"`, `"end"` or `"between"`. In a stack, left to right, `"center"` by default and without `"between"`. |
| `align` | `"center"` | Across the row or column, or top to bottom in a stack: `"start"`, `"center"` or `"end"` |

| For the other blocks | Default | Meaning |
|---|---|---|
| `text_align` | `"left"` | Text: `"left"`, `"center"` or `"right"` |
| `fit` | `"cover"` | Picture: `"cover"`, `"contain"` or `"stretch"` |
| `max` | `100` | Gauge and ring: value that fills them |
| `track` | `"#ffffff26"` | Gauge and ring: paint of the empty part |
| `fill` | `"#89b4fa"` | Gauge and ring: paint of the filled part |
| `vertical` | `false` | Gauge: fills upwards |
| `drag` | `false` | Gauge of `volume` or `media`: the mouse can move it |
| `thickness` | `6` | Ring: thickness of the line |
| `start` | `0` | Ring: where it starts, in degrees clockwise from the top |
| `sweep` | `360` | Ring: how far it goes, in degrees |

### Keys of the card itself

A `[[cards]]` entry accepts the keys above, plus `name` (used in the logs), `monitors`,
`position` (`"top-left"` by default), `margin` (`12`), `offset`, `animation`, and the
[keys that change how readings are written](#how-readings-are-written).

### Buttons

A block with a [click action](#click-actions) is a button. This card controls the media player:

```toml
[[cards]]
name = "player"
position = "bottom-right"
layout = "column"
padding = 14
gap = 10
background = "#1e1e2ee6"
radius = 16

[[cards.children]]
text = "{media.title}"

[[cards.children]]
gauge = "media"
width = "fill"
height = 6
radius = 3
drag = true

[[cards.children]]
gap = 18
font = { family = "Segoe Fluent Icons", size = 18, weight = 400 }
children = [
    { text = "\uE892", on_click = "media:previous", when = [{ is = "hover", foreground = "#89b4fa" }] },
    { text = "\uE768", on_click = "media:play-pause", when = [{ is = "media.playing", text = "\uE769" }, { is = "hover", foreground = "#89b4fa" }] },
    { text = "\uE893", on_click = "media:next", when = [{ is = "hover", foreground = "#89b4fa" }] },
]
```

### Conditions

`when` is a list of changes that apply while a condition holds. If several hold, the last one in
the list wins.

| Key | Condition |
|---|---|
| `is` | `"hover"` (the pointer is over the block), or a [state](#readings) such as `"volume.muted"` |
| `value` with `from`, `below` or both | A number is at least `from`, and less than `below` |

An entry with both `is` and `value` needs both to hold. An entry can change `visible`, `text`,
`background`, `foreground`, `border`, `border_width`, `shadow`, `track` and `fill`. A block with
`visible = false` disappears but keeps its place.

```toml
[[cards]]
name = "greeting"
position = "top-center"
padding = 16
background = "#1e1e2ecc"
radius = 14
text = "Good evening"
when = [
    { value = "time.hour", from = 5, below = 12, text = "Good morning" },
    { value = "time.hour", from = 12, below = 18, text = "Good afternoon" },
]
```

## Clock

A simple clock. For a date or a richer layout, use a `time` widget or a card.

```toml
[clock]
format = "%H:%M"
position = "top-center"
```

| Key | Default | Meaning |
|---|---|---|
| `format` | `"%H:%M:%S"` | `%H` hours, `%M` minutes, `%S` seconds, `%%` a percent sign |
| `monitors`, `position`, `margin`, `offset` | primary, `"top-center"`, `12`, `[0, 0]` | [Where it is](#monitors-and-position) |
| `width` | `"auto"` | A number or `"auto"` |
| `height` | `40` | A number or `"auto"` |
| `padding` | `24` | Space around the time, for `"auto"` sizes |
| `radius` | `10` | [Corners](#corners) |
| `background` | `"#1e1e2e99"` | Paint |
| `foreground` | `"#ffffff"` | Paint |
| `border`, `border_width` | none, `1` | Paint and thickness |
| `shadow` | none | [Shadow](#shadows) |
| `font` | Segoe UI, 15, 600 | [Font](#fonts) |
| `animation` | 250 ms | [Animation](#animations) |

## Notifications

Shows the notifications of your applications.

```toml
[notifications]
position = "bottom-right"
duration = 8
```

Windows must let applications read your notifications: check **Settings > Privacy & security >
Notifications**. The notifications of Windows itself still appear; to see only those of WindUp,
turn on Do not disturb in Windows.

| Key | Default | Meaning |
|---|---|---|
| `monitors`, `position`, `margin`, `offset` | primary, `"top-right"`, `12`, `[0, 0]` | [Where they are](#monitors-and-position) |
| `duration` | `5` | Seconds on screen; `0` keeps a notification until you dismiss it in Windows |
| `max` | `3` | How many are shown at once |
| `width` | `"auto"` | A number, or `"auto"` for 360 |
| `height` | `"auto"` | A number, or `"auto"` for the room `max` notifications need |
| `gap` | `8` | Space between two notifications |
| `padding` | `12` | Space around the text |
| `radius` | `10` | [Corners](#corners) |
| `background` | `"#1e1e2ed9"` | Paint |
| `foreground` | `"#ffffff"` | Color |
| `border`, `border_width` | none, `1` | Paint and thickness |
| `shadow` | none | [Shadow](#shadows) |
| `font` | Segoe UI, 14, 600 | [Font](#fonts). The weight is that of the title. |

## Launcher

A search box over your installed applications, opened with `Win+A`:

```toml
[launcher]
keys = "Win+A"
```

Type part of a name and press `Enter`. The initials work too (`vsc` for Visual Studio Code), and
accents do not matter. `Up`, `Down`, `PageUp`, `PageDown` and the wheel move through the list,
`Ctrl+Backspace` erases a word. `Escape`, a click elsewhere or the shortcut again closes it. It
opens on the monitor you are working on.

While WindUp runs, the shortcut no longer reaches Windows, which opens its quick settings with
`Win+A`. The Windows key alone still opens the Start menu.

| Key | Default | Meaning |
|---|---|---|
| `keys` | `"Win+A"` | The [shortcut](#writing-shortcuts) that opens and closes it |
| `placeholder` | `"Search apps"` | Shown while nothing is typed |
| `width` | `560` | Width |
| `top` | `"22%"` | Distance to the top of the monitor: a number or a percentage |
| `rows` | `8` | The most applications in sight at once |
| `padding` | `8` | Space around the search box and the list |
| `input_height` | `48` | Height of the search box |
| `item_height` | `44` | Height of an application |
| `item_padding` | `12` | Space left and right inside an application |
| `item_radius` | `8` | [Corners](#corners) of the selected application |
| `hover` | `"#ffffff1a"` | Paint behind the selected application |
| `icon_size` | `24` | Icon size; `0` hides the icons |
| `radius` | `14` | [Corners](#corners) |
| `background` | `"#1e1e2ef5"` | Paint |
| `foreground` | `"#ffffff"` | Color |
| `border`, `border_width` | `"#ffffff1a"`, `1` | Paint and thickness |
| `shadow` | soft and dark | [Shadow](#shadows) |
| `font` | Segoe UI, 15, 400 | [Font](#fonts) |
| `animation` | 120 ms | [Animation](#animations) |

## Workspaces

Each monitor has its own workspaces, numbered from 1, and shows one at a time. Switching on one
monitor leaves the others alone. A workspace exists while it has windows or is shown.

They are separate from the virtual desktops of Windows, and exist only if the `[workspaces]`
section is in the file. Use [shortcuts](#shortcuts) or the
[bar module](#barworkspaces) to switch.

```toml
[workspaces]
back_and_forth = true

[workspaces.animation]
style = "slide"
duration = 250

[[workspaces.rule]]
workspace = 1
persistent = true

[[workspaces.rule]]
workspace = 4
monitor = 2
persistent = true
```

| Key | Default | Meaning |
|---|---|---|
| `back_and_forth` | `false` | Asking for the workspace already shown goes back to the previous one |
| `warp_cursor` | `false` | Moves the pointer to the monitor that gets the focus |

| `[workspaces.animation]` | Default | Meaning |
|---|---|---|
| `style` | `"slide"` | `"slide"`, `"slide-vertical"`, `"fade"` or `"none"` |
| `special` | `"slide-vertical"` | The same, for special workspaces |
| `duration` | `250` | Milliseconds; `0` switches at once |
| `easing` | `"ease-out-cubic"` | See [animations](#animations) |

| `[[workspaces.rule]]` | Default | Meaning |
|---|---|---|
| `workspace` | required | Number of the workspace |
| `monitor` | `"all"` | [Monitors](#monitors) the rule applies to |
| `persistent` | `false` | Keeps the workspace even when it is empty |

A **special workspace** opens on top of the current one and stays there until you close it, which
suits a terminal or a music player. You can have several, each with its own name.

## Wallpapers

Each `[[wallpapers]]` entry puts a picture on some monitors:

```toml
[[wallpapers]]
file = "wallpapers/forest.png"

[[wallpapers]]
file = "wallpapers/city.png"
monitors = 2
```

| Key | Default | Meaning |
|---|---|---|
| `file` | required | The picture. A relative path starts from the folder of the config file. |
| `monitors` | `"all"` | See [`monitors`](#monitors). When several entries name the same monitor, the last one wins. |

A monitor that no entry names keeps its Windows wallpaper. How pictures fill the screen (fill, fit,
stretch…) is the choice made in the Windows settings, which is the same for every monitor.

WindUp puts your previous wallpapers back when it stops, except on a monitor whose wallpaper you
changed in the meantime. A Windows slideshow or Spotlight comes back as a still picture: turn it on
again in the Windows settings.

## Shortcuts

### `[[binds]]`

A bind runs one or more actions when you press a shortcut:

```toml
[workspaces]

[[binds]]
keys = "Win+1"
action = "workspace"
workspace = 1

[[binds]]
keys = "Win+Alt+Left"
action = "place"
x = 0
y = 0
width = "50%"
height = "100%"

[[binds]]
keys = "Win+Alt+C"
actions = [
    { action = "resize", to = ["60%", "70%"] },
    { action = "move", to = ["20%", "15%"] },
]
```

| Action | Keys | Effect |
|---|---|---|
| `move` | `to = [x, y]` or `by = [x, y]` | Moves the focused window |
| `resize` | `to = [width, height]` or `by = [width, height]` | Resizes the focused window |
| `place` | `x`, `y`, `width`, `height` | Moves and resizes the focused window |
| `workspace` | `workspace` | Shows a workspace |
| `move-to-workspace` | `workspace` | Sends the focused window to a workspace and follows it |
| `move-to-workspace-silent` | `workspace` | Sends the focused window to a workspace and stays |
| `toggle-special` | `name` (optional) | Opens or closes a special workspace |
| `toggle-bar` | | Hides every bar, or brings them back |

Positions and sizes are numbers, or percentages of the monitor without the space reserved by bars.

`workspace` is one of:

| Value | Workspace |
|---|---|
| `3` | By number |
| `"+1"`, `"-1"` | The next or previous one that exists on the monitor |
| `"previous"` | The one shown before |
| `"special"`, `"special:music"` | The unnamed special workspace, or a named one |

### Writing shortcuts

A shortcut is one or more of `Ctrl`, `Alt`, `Shift` and `Win`, then one key, joined by `+`. Case
does not matter. The modifiers must match exactly: `Win+Tab` does not react to `Win+Shift+Tab`.

The keys are:

- `A` to `Z`, `0` to `9`, `F1` to `F24`, `Num0` to `Num9`
- `Left`, `Right`, `Up`, `Down`, `Home`, `End`, `PageUp`, `PageDown`
- `Tab`, `Enter`, `Escape`, `Space`, `Backspace`, `Insert`, `Delete`, `PrintScreen`, `Menu`
- `CapsLock`, `NumLock`, `ScrollLock`
- `VolumeMute`, `VolumeDown`, `VolumeUp`, `MediaNext`, `MediaPrevious`, `MediaPlayPause`

### `[shortcuts]`

A shortcut used by a bind no longer reaches Windows or your applications. To turn one off without
giving it an action, list it in `disable`:

```toml
[shortcuts]
disable = ["Win+Tab", "Win+W"]
```

Windows keeps `Ctrl+Alt+Delete` and `Win+L` for itself, whatever the config says.

## Windows behavior

```toml
[hide]
taskbar = true

[windows]
open = "maximized"
```

| Key | Default | Meaning |
|---|---|---|
| `taskbar` in `[hide]` | `false` | Hides the Windows taskbar while WindUp runs |
| `open` in `[windows]` | `"normal"` | `"maximized"` maximizes each new window once, when it opens. Windows that cannot be maximized or that start minimized are left alone. |

## Troubleshooting

**Nothing appears.** Check the terminal: WindUp logs the config file it reads and each mistake it
finds. A missing file or invalid TOML gives an empty desktop.

**"WindUp is already running".** Only one WindUp can run at a time. Stop the other one first.

**Windows are missing after WindUp was killed.** Start WindUp again: it shows the windows it had
hidden. Always stop it with `Ctrl+C` or `windup --stop` when you can.

**The Windows taskbar is missing after WindUp was killed.** Start WindUp and stop it with
`Ctrl+C`, or restart *Windows Explorer* from the Task Manager.

**A wallpaper stays after WindUp was killed.** Start WindUp again and stop it with `Ctrl+C`: it
remembers the previous one.

**A wallpaper does not change.** The terminal says why. WindUp leaves a wallpaper alone when its
original file no longer exists, since it could not put it back.

**A window does not move with a bind.** Windows may refuse to let WindUp move the window of an
application that runs as administrator.

**You need more details.** Run WindUp with debug logs:

```powershell
$env:RUST_LOG = "debug"
windup
```
