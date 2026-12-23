# PowerMonitor

PowerMonitor is an ultra-lightweight, single-file portable hardware and game telemetry dashboard for Windows 10 and 11, written in Rust with native Win32 and Direct2D rendering.

It is designed to stay open on a second monitor (including vertical 1080x1920 displays) or as a compact floating HUD over borderless windowed games while using minimal CPU and memory.

## Features

- **Minimal native footprint**: Pure Rust + Win32 + Direct2D/DirectWrite with zero WebView or heavy runtime frameworks. Repaints once per second on timer ticks or user interaction.
- **Portrait-first responsive layout**: Automatically adapts between vertical monitors (1080x1920) and landscape screens with a clean dark UI and tabular figures.
- **Compact floating mode**: One-click switch to a draggable, always-on-top mini HUD showing live CPU, GPU, RAM, background waste, and the lowest peripheral battery.
- **Real-time hardware telemetry**:
  - CPU usage percentage, boost clock (PDH + `CallNtPowerInformation`), and model name.
  - Full NVIDIA GPU metrics via runtime `nvml.dll` loading (usage, temperature, fan RPM and %, core and memory clocks, VRAM, power draw, and per-process GPU usage/VRAM).
  - DXGI + PDH fallback for non-NVIDIA GPUs.
  - RAM usage and total capacity.
  - Optional CPU temperature and motherboard/case fan RPMs when HWiNFO64 (Shared Memory) or LibreHardwareMonitor / OpenHardwareMonitor (WMI, including PawnIO-backed builds) is running.
- **Game detection and resource split**: Automatically detects the active game (3D GPU context, fullscreen/borderless window, known library paths, and Alt+Tab stickiness) with a manual process picker override. Separates CPU, GPU, and RAM between your game and background processes, with a safe two-click terminate button that protects critical Windows processes.
- **Game Boost optimizer**: Opens a safe preview popup that groups removable background clutter (pre-selected) separately from browsers and voice apps (unchecked by default). Also supports optional temporary game priority boost, background RAM working-set trim, and High performance power plan switching, restoring priorities and power plan automatically when the game or app exits.
- **In-memory session summary**: Tracks rolling 60-second sparklines plus averages, peaks, and top background offenders for the current or last game session without writing continuous logs to disk.
- **Peripheral battery monitor**: Powered by [`batterydock-core`](https://github.com/jorjanion/BatteryDock) to display wireless headsets, mice, keyboards, and controllers directly inside the dashboard with configurable low-battery Windows notifications (default 20%).
- **Bilingual UI (EN/ES)**: Automatically matches your Windows language with a one-click toggle in the header.

## Portable design and optional CPU sensors

`PowerMonitor.exe` runs without installation or forced administrator prompts. Windows does not expose desktop CPU package temperatures or Super I/O motherboard fan RPMs to unprivileged processes directly, so PowerMonitor checks for CPU temperature providers in this order:

1. Native **PawnIO** support (when `PawnIO` is installed on Windows, embedding the official signed `AMDFamily17.bin` and `IntelMSR.bin` modules from `namazso/PawnIO.Modules`). If PowerMonitor is running without admin rights, the CPU card displays a one-click `Enable °C` pill to relaunch elevated.
2. HWiNFO64 with Shared Memory enabled (`Global\HWiNFO_SENS_SM2`)
3. LibreHardwareMonitor or OpenHardwareMonitor with WMI enabled (including PawnIO-backed builds)
4. ACPI thermal zones (`MSAcpi_ThermalZoneTemperature`)

When none of them is active, GPU temperature, GPU fans, clocks, power draw, CPU usage/clocks, RAM, process analysis, and peripheral batteries continue working normally.

## Building from source

Requires Rust (stable MSVC toolchain on Windows):

```powershell
cargo build --release
```

The standalone executable is written to `target\release\PowerMonitor.exe`.

To run unit tests and lints:

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
```

## Automated BatteryDock sync

`PowerMonitor` pins `batterydock-core` from `jorjanion/BatteryDock`. The workflow in `.github/workflows/sync-batterydock.yml` listens for `repository_dispatch` events from `BatteryDock` (plus a daily scheduled fallback), runs `cargo check`, `cargo test`, and `cargo clippy --all-targets -- -D warnings`, and commits updates directly to `main`.

## License

MIT License. See [LICENSE](LICENSE).
