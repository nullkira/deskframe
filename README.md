# Deskframe

Current release **0.7 - Smooth UI**. The Cargo and CLI version is `0.7.0`. See [CHANGELOG.md](CHANGELOG.md) for the release history and naming convention.

Deskframe arranges real Windows application windows on the desktop. It uses a native Win32 editing overlay, physical-pixel geometry, and an egui control panel. The portable release requires no installation, administrator account, or network connection.

## Start

Extract the release ZIP to a writable folder and run `deskframe.exe`. Press **Ctrl + Alt + Space** to enter editing mode, right-click a window to open **Properties**, and press **Esc** to restore normal input. Use the tray icon or **Ctrl + Alt + F10** for the full control panel. **Ctrl + Alt + Shift + F12** is the emergency exit shortcut.

See [Usage.md](Usage.md) for gestures, animation and FPS settings, [SMOOTH-RESULTS.md](SMOOTH-RESULTS.md) for release testing, and [ARCHITECTURE.md](ARCHITECTURE.md) for native integration.

## Build for x64

Open an x64 Visual Studio Developer PowerShell with the Desktop development with C++ workload and Windows SDK. The release was built with Rust stable 1.100.1, MSVC 14.44.35207, and Windows SDK 10.0.26100.0.

```powershell
cargo fmt --all --check
cargo check --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --release --locked
```

The executable is at `target\release\deskframe.exe`. Cargo uses the committed lockfile. Dependencies include windows-sys 0.61.2 and eframe/egui 0.34.3.

## Runtime data

Settings and saved layouts use `%LOCALAPPDATA%\Deskframe\config.json`. Start with `Deskframe-portable.cmd` to keep settings alongside the executable. Layout import and export use a standalone versioned JSON file.

## Limitations

- Restored, visible, readable top-level windows are the editable set. The application reports fixed-size windows, terminated processes, access failures, and geometry clamped by the destination application. Windows minimizes and maximizes these windows through its normal controls.
- Layout restoration matches executable path and window class, using the exact title to disambiguate multiple matches. Windows without a readable executable path and ambiguous matches can be skipped.
- Window constraints and DPI transitions can limit arrangements. The application reads back actual HWND geometry after every operation. Visual overlay rendering uses GDI and layered composition, and performance depends on display resolution and target applications.
- The prototype deliberately reserves the edit work area for click selection and empty-space marquee while editing. The outer taskbar area remains available when Windows reports it outside the monitor work area.
- The release has a portable ZIP and an optional per-user PowerShell installation script. It is unsigned.
