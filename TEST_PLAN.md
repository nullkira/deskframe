# Test plan

Gate each milestone with cargo fmt --check, cargo check, cargo clippy, cargo test and cargo build --release. Run pure geometry tests separately from real HWND tests. Record the Windows build, the actual target applications, monitor layout and scale factors, expected rectangles and observed DWM rectangles.

| Scenario | Evidence required |
|---|---|
| A | Two compatible applications report identical visible frame dimensions |
| B | A purple guide appears and the moved window's actual edges or centers align |
| C | Three actual windows have two 16 px gaps |
| D | Group translation preserves pairwise offsets |
| E | DWM frames match entered X, Y, width and height |
| F | Mouse and keyboard reach the former targets after editing ends |
| G | Repeat across negative origins and mixed DPI, including monitor reconfiguration |
| H | Fixed-size application reports a limitation and remains responsive |
| I | Undo and redo restore the recorded visible rectangles |
| J | Release startup time, idle CPU, working set and editing frame times |
