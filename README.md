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

## Features

- **Bar**: pinned applications, open windows and workspaces. It can float, fit its content,
  hide itself, and look different on each monitor.
- **Cards**: free layouts of text, pictures, gauges and rings that show live readings and react
  to the pointer or to the state of the system.
- **Widgets**: ready-made cards for the processor, memory, disks, network, Wi-Fi, volume,
  Bluetooth, battery, media, keyboard and time.
- **Workspaces**: numbered workspaces on each monitor, with animated switching and special
  workspaces that open on top of the others.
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

Press `Ctrl+C` in the terminal to stop it. WindUp reads its config when it starts, so restart it
to see your changes.

## Configuration

The [configuration guide](docs/configuration.md) covers every section and key, with examples.

## Command line

| Option | Effect |
|---|---|
| `--config <path>` | Uses another config file. |
| `--watch-events` | Logs every event WindUp receives from Windows. The log includes the keys you press and the titles of your windows, so check it before you share it. |

Set the `RUST_LOG` environment variable to `debug` for more detailed logs.

## Development

```powershell
cargo test
cargo clippy --all-targets
cargo fmt
```

| Folder | Contents |
|---|---|
| `src/config` | Reads and checks the TOML file |
| `src/sources` | Turns what happens in Windows into events |
| `src/model` | Events, state and window logic, without any Windows API |
| `src/components` | The bar, cards, widgets, clock and notifications |
| `src/render` | Drawing, with Direct2D and DirectComposition |
| `src/platform` | Windows, monitors, the taskbar and other system calls |

## Contributing

Pull requests are welcome. Read the [contributing guide](CONTRIBUTING.md) first: it covers commits,
tests and what to put in a pull request.

## License

WindUp is available under the [MIT License](LICENSE).
