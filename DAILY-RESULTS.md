# Deskframe Daily Update

Verified on Windows 10 x64, build 19045, with one 1920 × 1080 monitor. The tested application frames reported 120 DPI.

## Build and tests

| Command | Exit | Coverage |
|---|---:|---|
| `cargo fmt --all --check` | 0 | Source formatting |
| `cargo check --offline --locked --workspace` | 0 | Workspace compilation |
| `cargo clippy --offline --locked --workspace --all-targets -- -D warnings` | 0 | Workspace and tests |
| `cargo test --offline --locked --workspace` | 0 | Five geometry tests |
| `cargo build --release --offline --locked` | 0 | Production executable |
| `deskframe.exe --bench` | 0 | Real Win32 fixtures and release-render timing |
| `deskframe.exe --validate-notepad` | 0 | Three actual Notepad windows |

The host used Cargo source replacement from its cached, temporary registry bridge. The delivered workspace uses the standard registry and committed lockfile.

## Native verification

- A 3 DIP move selected a single member without moving either window. The worker committed a larger gesture and restored verified geometry on undo and on live gesture cancellation.
- The 16 px spacing preview kept the native frames in place until Apply. Actual gaps matched the request. Three Notepad windows also reached 420 × 350 px with two 16 px gaps.
- Fixture tests read back snapped edges, matched sizes, fixed-size limitations, and hit-tested all eight handles. Group and Ungroup metadata round-tripped through undo. A preset with an unavailable monitor and an ambiguous window required a mapping choice. Applying it moved the mapped window and undo restored geometry and grouping metadata.
- An isolated Win32 UI probe sent synthetic pointer messages to the overlay. Right-click on two separate Notepad windows repositioned and reopened the same compact Properties panel. A synthetic drag moved the actual Windows Media Player window by 47 × 36 px. An idle Escape notification removed the overlay. The probe used alternate hotkeys because the previous Deskframe was running.

## Performance

| Measure | Results |
|---|---:|
| Render and submit at 1080p, 120 release samples | p50 3.815 ms, p95 4.862 ms, max 6.530 ms |
| Render through the DWM synchronization barrier, 30 release samples | p50 15.994 ms, p95 19.065 ms, max 29.941 ms |
| Idle working set and private memory | 6.82 MiB and 1.63 MiB |
| Idle process CPU over 10.002 s | 0.000 ms sampled |
| Launch to readiness marker, one observation | 430.9 ms |

The idle and startup samples used a release compiled with alternate hotkeys only. The existing Deskframe instance kept its normal registrations. The DWM barrier benchmark measures render and compositor synchronization. Full physical mouse-to-display latency and 4K performance are still unmeasured. The renderer remains Win32 layered GDI.

## Open acceptance checks

Physical mouse and keyboard acceptance, Windows 11, Explorer/Edge/VS Code workflow coverage, 4K, mixed DPI, physical monitor disconnect, fullscreen transitions, and an application that stalls or closes during an in-flight geometry request still need dedicated runs. Synthetic fixture and UI results are recorded above separately from those cases.

Executable SHA-256 `E81BD36DF635F02EC7C7656DD0E3D7D84A356179CF5EE8A327772ECF5BA54019`.
