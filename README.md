<p align="center">
  <img src="assets/logo.png" alt="WindUp logo" width="220">
</p>

<h1 align="center">WindUp</h1>

<p align="center">
  A desktop interface for Windows 11 that you design yourself, from one TOML file.
</p>

WindUp draws its own interface on top of Windows: a bar, cards, widgets, a clock and
notifications. It can also hide the Windows taskbar, add workspaces to each monitor, and bind
keyboard shortcuts to window actions. Nothing appears unless your config asks for it.

## Examples

Six complete configs to try, or to take pieces from. Click a picture to see it in full size, or a
name to read its config. The [examples guide](examples/README.md) explains how to run them.

<table>
  <tr>
    <td align="center" width="50%">
      <a href="examples/screenshots/paper.png"><img src="examples/screenshots/paper.png" alt="Paper: light and quiet, with a serif clock"></a><br>
      <a href="examples/paper.toml"><b>Paper</b></a>
    </td>
    <td align="center" width="50%">
      <a href="examples/screenshots/terminal.png"><img src="examples/screenshots/terminal.png" alt="Terminal: one status line in green phosphor, with a fixed-width font"></a><br>
      <a href="examples/terminal.toml"><b>Terminal</b></a>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <a href="examples/screenshots/glass.png"><img src="examples/screenshots/glass.png" alt="Glass: a dock of large icons between tiles of smoked glass"></a><br>
      <a href="examples/glass.toml"><b>Glass</b></a>
    </td>
    <td align="center" width="50%">
      <a href="examples/screenshots/brutalist.png"><img src="examples/screenshots/brutalist.png" alt="Brutalist: flat colors, thick outlines and hard shadows"></a><br>
      <a href="examples/brutalist.toml"><b>Brutalist</b></a>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <a href="examples/screenshots/botanic.png"><img src="examples/screenshots/botanic.png" alt="Botanic: greens, cream and terracotta, with leaf shapes"></a><br>
      <a href="examples/botanic.toml"><b>Botanic</b></a>
    </td>
    <td align="center" width="50%">
      <a href="examples/screenshots/hud.png"><img src="examples/screenshots/hud.png" alt="HUD: open arcs, with alert colors under load"></a><br>
      <a href="examples/hud.toml"><b>HUD</b></a>
    </td>
  </tr>
</table>

## Features

- **Bar**: pinned applications, open windows and workspaces. It can float, fit its content,
  hide itself, and look different on each monitor.
- **Cards**: free layouts of text, pictures, gauges and rings that show live readings and react
  to the pointer or to the state of the system.
- **Widgets**: ready-made cards for the processor, memory, disks, network, Wi-Fi, volume,
  Bluetooth, battery, media, keyboard and time.
- **Workspaces**: numbered workspaces on each monitor, with animated switching and special
  workspaces that open on top of the others.
- **Launcher**: press `Win+A`, type part of a name and open the application.
- **Shortcuts**: move, resize and place windows, switch workspaces, toggle the bar, or turn off
  Windows shortcuts you do not want.
- **Notifications**: application notifications drawn in your own style.
- **Theming**: variables, reusable styles, gradients, shadows and a radius for each corner.
- **Several monitors**: choose where each element goes. The layout follows monitors as they are
  plugged in, unplugged or rescaled.

WindUp changes no Windows setting. When you stop it, the taskbar and every window it hid come
back.

## Getting started

WindUp is in early development and has no packaged release yet, so you build it from source.

You need:

- Windows 11
- [Rust](https://rustup.rs) 1.88 or later, with the MSVC build tools

**1. Get the code and build it**

```powershell
git clone https://github.com/Nogo4/WindUp.git
cd WindUp
cargo build --release
```

**2. Write a config**

Create `%USERPROFILE%\.config\windup\windup.toml` with something small to start from:

```toml
[vars]
night = "#1e1e2e"
text = "#cdd6f4"
blue = "#89b4fa"
pink = "#f5c2e7"

[bar]
edge = "top"
width = "auto"
margin = 8
radius = 16
background = "$night/90"
foreground = "$text"
center = ["tasks"]

[[widgets]]
kind = "time"
position = "bottom-right"
background = "$night/90"
foreground = { gradient = ["$blue", "$pink"] }
font = { size = 32 }

[[widgets]]
kind = "cpu"
position = "bottom-left"
background = "$night/90"
on_click = "taskmgr"
gauge = { fill = "$blue" }
```

**3. Run it**

```powershell
.\target\release\windup.exe
```

Press `Ctrl+C` in the terminal to stop it, or run `windup --stop` from anywhere. WindUp reads its
config when it starts, so restart it to see your changes.

## Editor

```powershell
.\target\release\windup-editor.exe
```

The editor shows your desktop as the config makes it, with made-up readings, and changes the file
for you. Your comments, variables and styles stay in place.

- Click an element, in the list or in the picture, to change how it looks. Drag it to move it, or its
  handles to resize it. It lines up with what is around it; hold Alt to place it freely.
- Click a card a second time to reach the blocks inside. The list shows them too: drag them there to
  reorder them or to move them to another card.
- The **+** adds widgets, cards, blocks and the other elements.
- Rest the pointer on a color, a font or another choice to see it in the picture before you pick it. The
  eye next to a setting shows what only appears at times, such as the look under the pointer.
- The arrow keys move the selected element in the picture (Shift goes faster), Ctrl+D duplicates it
  and Delete removes it.
- The **Look** tab holds the colors and styles that the elements share.
- The **File** tab holds the whole file, for what has no button yet, such as shortcuts and workspaces.
- **Apply** saves the file and restarts WindUp. The file it replaces is kept in `backups`, next to
  the config.
- The globe in the title bar changes the language of the editor: English or French. At first it is that of
  Windows. Mistakes in the config are still told in English. To add a language, see
  [`editor/ui/i18n.js`](editor/ui/i18n.js).
- It can also start, stop and restart WindUp, whose messages then go to
  `%LOCALAPPDATA%\windup\windup.log`.
- **Start with Windows**, under these buttons, starts WindUp when you log in, with the config that is open.
  It changes at once, without **Apply**. Task Manager lists it as `WindUp`.

Keep `windup.exe` and `windup-editor.exe` in the same folder. The editor accepts `--config <path>`
too, and `--start` to start WindUp without opening.

## Configuration

The [configuration guide](docs/configuration.md) covers every section and key, with examples.

## Command line

| Option | Effect |
|---|---|
| `--config <path>` | Uses another config file. |
| `--stop` | Stops the WindUp that is running, and waits until everything is back in place. |
| `--watch-events` | Logs every event WindUp receives from Windows. The log includes the keys you press and the titles of your windows, so check it before you share it. |

Set the `RUST_LOG` environment variable to `debug` for more detailed logs.

## Development

```powershell
cargo test
cargo clippy --all-targets
cargo fmt --all
```

To build the installer, get [Inno Setup](https://jrsoftware.org/isinfo.php) 6.6 or later, then run the script:

```powershell
winget install JRSoftware.InnoSetup
powershell -ExecutionPolicy Bypass -File installer\build.ps1
```

It writes `target\installer\WindUp-Setup-<version>.exe`, which installs WindUp and its editor for the current
user, without administrator rights. The version is the one in `editor/Cargo.toml`. Updating or uninstalling
stops WindUp first, and leaves your config alone. Uninstalling also removes WindUp from what starts with
Windows.

| Folder | Contents |
|---|---|
| `src/config` | Reads and checks the TOML file |
| `src/sources` | Turns what happens in Windows into events |
| `src/model` | Events, state and window logic, without any Windows API |
| `src/components` | The bar, cards, widgets, clock and notifications |
| `src/render` | Drawing, with Direct2D and DirectComposition |
| `src/platform` | Windows, monitors, the taskbar and other system calls |
| `src/preview.rs` | Draws a config into pictures, for the editor |
| `editor` | The editor: a small program (`src`) around a web page (`ui`) |
| `installer` | The installer of both programs |

## Contributing

Pull requests are welcome. Read the [contributing guide](CONTRIBUTING.md) first: it covers commits,
tests and what to put in a pull request.

## License

WindUp is available under the [MIT License](LICENSE). The editor includes two fonts with their own licenses, in
`editor/ui/fonts`: Hanken Grotesk (SIL Open Font License) and Material Symbols (Apache 2.0).
