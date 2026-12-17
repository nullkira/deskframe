# Verification results

Windows 10 22H2, build 19045, x64. One physical-coordinate work area at 1920 × 1080, with tested Win32 windows reporting 120 DPI. Rust stable 1.100.1, MSVC 14.44.35207, Windows SDK 10.0.26100.0.

| Check | Exit | Result |
|---|---:|---|
| `cargo fmt --all --check` | 0 | Formatting passed |
| `cargo check --offline --locked --workspace` | 0 | Workspace type-checked |
| `cargo clippy --offline --locked --workspace --all-targets -- -D warnings` | 0 | No Rust or Clippy diagnostics |
| `cargo test --offline --locked --workspace` | 0 | Five geometry tests passed |
| `cargo build --release --offline --locked` | 0 | x64 release executable, 6,925,824 bytes |
| `deskframe.exe --bench` | 0 | Native fixture frames, overlay checks and frame timings passed |
| `deskframe.exe --validate-notepad` | 0 | Three Notepad windows matched the requested geometry |
| `Measure-Deskframe.ps1 -Executable .\deskframe.exe -IdleSeconds 10` | 0 | Idle process inspection completed |

Build commands that resolve crates used `--config ..\..\work\registry.toml` in this checkout. This temporary sparse-registry bridge used Python TLS after the host's Cargo TLS backend rejected the connection. Cargo produced a host cache bookkeeping warning alongside successful checks. The release and project have no dependency on the bridge.

## Native integration

| Scenario | Observed |
|---|---|
| A — dimensions | Three newly launched Notepad HWNDs measured exactly 420 × 350 px. |
| B — smart alignment | A drag in a native fixture moved its visible right edge exactly to the neighboring fixture's visible left edge. The manual review of the guide during physical input is pending. |
| C — spacing | Notepad DWM X spans were 40–460, 476–896, and 912–1332. Each gap was 16 px. |
| D — group movement | Two native fixtures each moved 59 px right and 43 px down in one gesture. |
| E — precision | Fixture X, Y, width and height round-tripped exactly. Notepad accepted the complete four-coordinate batch. The panel opened with its own HWND, and closing it kept the tray process alive. |
| F — normal input | The overlay neither activated itself nor survived exit. A Windows Media Player test sent mouse messages to the actual overlay HWND and moved the application from (200, 108, 1720, 964) to (249, 143, 1769, 999). The overlay then disappeared while the application remained open. Physical keyboard and pointer acceptance is pending. |
| G — mixed DPI | One display available. Mixed-DPI transitions and hot-plug acceptance are pending. |
| H — fixed size | Resizing a fixed-size Win32 fixture returned its explicit limitation. |
| I — undo/redo | Undo and redo restored actual fixture coordinates after a multiple-window spacing operation. |
| J — performance | Release samples below. |

Edge was discovered as a real resizable HWND. Its isolated test window closed during the drag and the engine reported it unavailable. File Explorer did not expose the dedicated test folder as an eligible window in this session. Visual Studio Code was absent from PATH and the usual installation locations. The editor logged a Ctrl + Shift + Z registration conflict during the overlay-driven application tests. Ctrl + Y is also available for redo.

## Properties right-click update

The updated release passed `deskframe.exe --validate` with exit code 0. An isolated interactive-desktop test sent Win32 right-button messages over two actual Notepad windows. It opened the visible Properties panel and reopened the same panel HWND after it had been hidden. The smoke build used alternate global hotkeys to avoid the running Deskframe release. The packaged application's hotkey assignments match the usage guide.

## Ungroup update

The release passed `deskframe.exe --validate` with exit code 0. The regression dissolved a group, reduced its selection to one window, and verified from actual Win32 frame coordinates that dragging that window left its former group member in place. Formatting, Clippy with warnings denied, and all five geometry tests passed.

## Performance

Measurements below are from the build before the Properties right-click shortcut was added.

| Measure | Result |
|---|---:|
| Controller process launch to readiness log, 10 ms sampling | 256.5 ms |
| Fixture startup plus discovery | 39.06 ms |
| Idle CPU over 10.015 s | 0.000 ms sampled process CPU |
| Idle working set | 6.71 MiB |
| Idle private memory | 1.57 MiB |
| Overlay render and submission, 120 samples | p50 5.626 ms, p95 8.942 ms, maximum 11.543 ms |

The overlay timing measures a full 1920 × 1080 layered-bitmap render and submission on an active work area, including the selection and an additional outline. It excludes DWM scanout, physical input latency, reload of target applications, and 4K or mixed-DPI displays. Startup was a wall-clock observation, including process start and readiness sampling. The installer script passed PowerShell parsing and was left uninstalled on this host.

Executable SHA-256 `F3A24202FD76F48AA583726C020ABB4CAADCCDDF3F21E6BC71A23BF97E0C41E6`.
