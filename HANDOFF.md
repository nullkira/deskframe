# Deskframe handoff

The requested product is a native Windows desktop editor for real application windows. The source workspace contains `crates/desktop` and `crates/geometry`. Desktop entry points include `main.rs` for launch and diagnostic modes, `app.rs` for native message dispatch and editing lifecycle, `platform.rs` for HWND operations, `overlay.rs` for layered drawing, and `editor.rs` for interaction transactions. `panel.rs` hosts egui. `config.rs` contains versioned JSON and atomic writes. The pure geometry crate contains independently testable snapping and arrangement operations.

[DAILY-RESULTS.md](DAILY-RESULTS.md) records current checks, exit codes, benchmarks, and open acceptance cases. The daily update adds pointer coalescing, worker-backed geometry, compact Properties, arrangement and preset previews, and history for group and preset metadata. The release was compiled and tested on a single Windows 10 x64 display. Windows 11, mixed scaling, 4K, and the complete hands-on acceptance matrix remain open.

The FPS update supersedes the fixed repaint timer. [FPS-RESULTS.md](FPS-RESULTS.md) records paced submission on the 60 Hz test host. Validate Auto and a capped setting on a physical high-refresh monitor to assess presentation at rates above 60 Hz.

Version 0.7 adds cached grid and ruler layers, dirty rectangle updates, panel transitions, and immediate release of the size clipboard hotkeys on exiting edit mode. [SMOOTH-RESULTS.md](SMOOTH-RESULTS.md) records the matched benchmark, tested shortcut transitions, and remaining display and input checks.

The next verifiable check is to run the portable executable on two displays with different scale factors and a negative desktop origin. Open Explorer, a stable Edge or Chrome session, Notepad, VS Code and a media app. Move an editable window across the display boundary, compare the DWM frame to the physical selection handles, verify numeric alignment and press Esc before testing normal mouse and keyboard input in the same window. Run the scenario table in [TEST_PLAN.md](TEST_PLAN.md) for the remaining application coverage.
