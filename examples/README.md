# Example configs

Six complete configs to try, or to take pieces from. The [configuration guide](../docs/configuration.md)
explains every key.

## Trying one

Copy it to your config folder, then start WindUp with it. From the root of the repository:

```powershell
Copy-Item examples\glass.toml "$env:USERPROFILE\.config\windup\"
.\target\release\windup.exe --config "$env:USERPROFILE\.config\windup\glass.toml"
```

Keep it in that folder: WindUp saves your pinned applications next to the config it uses. To make it
your config for good, name it `windup.toml`.

- **Nothing covers your windows.** The clock, the music and the readings sit in the strip the bar
  keeps, so maximized windows stop before them. Notifications are the only exception.
- **Click a reading** to open the Task Manager, or the sound or network settings.
- **The Windows taskbar is hidden** until you stop WindUp with `Ctrl+C`.
- **Each monitor has its bar and clock.** The other monitors only list their own windows.
- **These configs do not change your wallpaper.** Those of the screenshots are in
  [`wallpapers`](wallpapers); add [`[[wallpapers]]`](../docs/configuration.md#wallpapers) to set one.

They share the same shortcuts, at the end of each file:

| Shortcut | Effect |
|---|---|
| `Win+1` to `Win+4` | Shows a workspace |
| `Win+Shift+1` to `Win+Shift+4` | Sends the window to a workspace |
| `Win+Alt+Left`, `Win+Alt+Right` | Places the window on half of the screen |
| `Win+Alt+Up`, `Win+Alt+Down` | Fills the screen, or centers the window |
| `Win+Alt+B` | Hides the bar, or brings it back |

## Paper

Light and quiet, with a serif clock. Config: [`paper.toml`](paper.toml)

![Paper](screenshots/paper.png)

## Terminal

One status line in green phosphor, with a fixed-width font. Config: [`terminal.toml`](terminal.toml)

![Terminal](screenshots/terminal.png)

## Glass

A dock of large icons between tiles of smoked glass. Config: [`glass.toml`](glass.toml)

![Glass](screenshots/glass.png)

## Brutalist

Flat colors, thick outlines and hard shadows. Blocks turn red under load. Config: [`brutalist.toml`](brutalist.toml)

![Brutalist](screenshots/brutalist.png)

## Botanic

Greens, cream and terracotta, with leaf shapes and gauges that grow like stems. Config: [`botanic.toml`](botanic.toml)

![Botanic](screenshots/botanic.png)

## HUD

Open arcs, with alert colors when the processor or the memory is busy. Config: [`hud.toml`](hud.toml)

![HUD](screenshots/hud.png)
