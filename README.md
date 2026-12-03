# OxiTaskBar

A replacement taskbar for Windows 11, written in Rust. It is fast and
highly customizable, with a detailed panel behind every widget.

![The bar](docs/screenshots/bar.png)

<p align="center">
  <img src="docs/screenshots/weather.png" alt="Weather panel" height="420">
  <img src="docs/screenshots/calendar.png" alt="Calendar panel" height="420">
  <img src="docs/screenshots/desktops.png" alt="Virtual desktop grid" height="420">
</p>

<p align="center">
  <img src="docs/screenshots/cpu.png" alt="Processor panel" height="460">
  <img src="docs/screenshots/memory.png" alt="Memory panel" height="460">
  <img src="docs/screenshots/gpu.png" alt="Graphics card panel" height="460">
</p>

<p align="center">
  <img src="docs/screenshots/widgets.png" alt="All the widgets that can be added" height="520">
  <img src="docs/screenshots/settings.png" alt="Bar settings" height="520">
</p>

## Features

- **Island bar** on the left, center and right. Widgets and pinned apps are moved by plain drag and
  drop, with no edit mode. Themes, accent colour, opacity, blur and corners can all be adjusted.
- **One bar per screen**: each secondary screen gets its own bar, showing only the apps open on that
  screen. By default it has a single center island. A right click adds a left or right island, and
  widgets can then be dragged between islands. The main bar only shows the apps of its own screen.
- **Apps and windows**: pinning, previews on hover, jump lists, launcher (Alt+Space).
- **Full notification area**: the apps' real icons, with their clicks and menus. Right-click `^` to
  choose which icons are shown.
- **Widgets with options**: right-click a widget, then “Show”, to choose what it displays.
  - Processor: load, frequency, temperature, cores, graph, active process.
  - Memory, graphics card (load, temperature, VRAM, fan, power), disks.
  - Wi-Fi (signal strength in dBm, band, channel, standard), Ethernet, network traffic, latency, IP.
  - Sound (output choice, microphone, per-app mixer), Bluetooth (device batteries).
  - Apps: per-app monitor, Task Manager style.
  - Clipboard: history (text and images) in a bar panel. It is kept in memory only, never written to
    disk, and skips content that apps exclude (passwords…).
  - Devices: USB drives, free space, open, safe eject, alert when plugged in.
  - Sun (sunrise, sunset, sun path, day length), time progress (day, week, month, year).
  - Stopwatch with laps, notes (a scratchpad saved to `notes.txt`), 20-20-20 break reminder.
  - neofetch-style system info card (OS, kernel, processor, graphics card, screen…).
  - Weather, clock, world clock, moon, crypto, timer, and many shortcuts.
- **3×3 virtual desktop grid**, as on Linux:
  - the main desktop is in the center;
  - Ctrl+Win+arrows (or Ctrl+Alt+arrows) move through the grid, with an on-screen marker;
  - switching is direct, without going through the desktops in between;
  - names stay in sync with Win+Tab.
- **Light on resources**: about 0.1 % CPU and 60 MB of memory at idle (`OXITASKBAR_PROF=1` gives a
  breakdown per section). Measurements only run for the widgets on display.

## Building

From Linux or WSL, cross-compiling:

```sh
cargo install cargo-zigbuild        # also needs zig
rustup target add x86_64-pc-windows-gnu
cargo zigbuild --release --target x86_64-pc-windows-gnu
```

On Windows, `cargo build --release` should also work. This path is not tested.

## Usage

Run `oxitaskbar.exe`. The configuration is saved to `bar.json`, next to the executable.

| Option | Effect |
|---|---|
| `--replace` | hides the Windows taskbar (it comes back on exit) |
| `--restore` | shows the Windows taskbar again |
| `--edit` | starts in customize mode |
| `--no-tray` | does not take over the notification area |
| `--shot <panel> <file.png> [theme] [style] [seconds]` | off-screen render, for tests |

## External services

These services are only called while the matching widget is shown:

| Service | Use |
|---|---|
| [Open-Meteo](https://open-meteo.com) | weather, air quality, city search |
| ipwho.is | approximate location from the IP address, if no city is chosen |
| BigDataCloud | town name, for the Windows location |
| api.ipify.org | public IP address, in the network panel |
| CoinGecko | crypto widget |
| Frankfurter | dollar/euro conversion in the launcher |
| 1.1.1.1 (ICMP ping) | latency |

The “Claude quotas” widget reads a local dashboard at `http://localhost:8080`. That dashboard is not
included here. To start it automatically, put its command in `bar.json`, under
`"opts": { "dashboard_cmd": ["program", "argument", …] }`. Without it, nothing is launched.

## Technical notes

- Virtual desktops use an undocumented internal Explorer interface. It is only used for desktop names,
  and only when its identifier matches a known Windows version. Everything else uses public APIs.
- Ctrl+Win+arrows goes through a keyboard hook, which can be turned off in the Desktops widget menu.
- The calendar shows French public holidays.

## License

GPL-3.0 or later: see [LICENSE](LICENSE). Any modified version that is distributed must stay under
the same license.
