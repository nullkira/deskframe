# Deskframe FPS update

The overlay now uses a one-shot waitable timer and schedules frames from monitor refresh and the optional user FPS limit. The previous path rounded every repaint request to a fixed 15 ms Win32 message timer and waited again after each request. The new path preserves frame timing through short scheduling delays and resumes at a normal interval after a late wake. The display mode is read from Windows, and grid dots are painted directly into the overlay bitmap. [Windows timer API](https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-createwaitabletimerexw) · [Windows display settings API](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-enumdisplaysettingsw)

## Verification

- `cargo fmt --all --check`, `cargo check --offline --locked --workspace`, `cargo clippy --offline --locked --workspace --all-targets -- -D warnings`, `cargo test --offline --locked --workspace`, `cargo build --release --offline --locked`, and `deskframe.exe --bench` exited with code 0. Six Rust tests passed.
- Win32 regressions verified snap, exact 16 px gaps, resize handle hit testing, group and preset undo, live drag cancellation, and overlay removal.
- An isolated UI smoke build used alternate hotkeys while the prior release was running. With the grid enabled and a 30 FPS limit, a burst of mouse messages moved Windows Media Player from (550, 110) to (597, 146) and Esc removed the overlay. The UI smoke for a requested 120 FPS limit on the 60 Hz display passed on retry after the first attempt timed out waiting for movement.

## Release measurements

Windows 10 x64, 1920 × 1080 at a reported 60 Hz. The paced benchmark uses the production timer and renders to an actual overlay HWND.

| Timer target | Average submissions per second | Median interval | p95 interval |
|---|---:|---:|---:|
| 30 FPS | 29.99 | 33.12 ms | 34.04 ms |
| 60 FPS | 59.95 | 16.99 ms | 17.14 ms |
| 120 FPS diagnostic | 115.73 | 8.17 ms | 9.84 ms |
| 120 FPS diagnostic with grid | 114.57 | 8.13 ms | 11.53 ms |

Render and submission took p95 10.16 ms in a separate 120-sample run. Render through the DWM synchronization barrier took p95 17.08 ms in a separate 30-sample run. The 120 FPS diagnostics exercise software submission on the 60 Hz test host. Physical presentation above 60 Hz and mixed-refresh displays remain unverified.

The executable used for these frame pacing measurements predates the version label. Its SHA-256 is `A73467BF4C22E21BB25C1267AAB9706EB5FBCD76C9FDE17F1BBB07485DF4D1F7`.
