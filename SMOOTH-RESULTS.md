# Deskframe 0.7 - Smooth UI

## Verification

- The locked release build, format check, Clippy with warnings denied, seven Rust tests, and the native Win32 regression passed. The incremental repaint test checked that old selection marks were replaced by the cached grid and that the ruler stayed intact. The host accepted dirty layered updates.
- An isolated Windows desktop used a probe build with alternate startup hotkeys so Deskframe 0.6 could stay running. With animations enabled and disabled, right-click opened compact Properties over both Notepad test windows, a synthetic pointer drag moved Windows Media Player by 47 × 36 px, and the overlay logged zero redraws over a settled 500 ms idle interval.
- The same probe verified availability of both Ctrl+C and Ctrl+V through Win32 hotkey registration. They were available before edit mode, occupied by Deskframe during edit mode, and available again after either Escape or the edit toggle. These checks exercised the input path without changing the user's clipboard contents.

## Benchmark method

On Windows 10 at 1920 × 1080 and 60 FPS, the benchmark moves the same selection outline, eight handles, guide line and size label. Each run discards 10 warm-up frames, measures 75 submitted frames and counts frame starts delayed more than 20.833 ms. The baseline was built from 0.6 with the same benchmark scene added, using its full repaint implementation. The 0.7 release uses its normal cached background and dirty region upload. These measurements cover software rendering and submit, with physical scanout and mixed-refresh monitor behavior still unmeasured.

| Scenario | 0.6 p95 runs | 0.7 p95 runs | Median of runs | Late frames |
|---|---|---|---|---|
| Grid, ruler and guide | 7.743, 6.555, 3.901 ms | 1.470, 1.671, 6.243 ms | 6.555 → 1.671 ms (74.5% lower) | 0/225 on both |
| Guide without grid or ruler | 5.245, 7.435, 3.731 ms | 1.247, 1.002, 0.989 ms | 5.245 → 1.002 ms (80.9% lower) | 0/225 on both |

Production executable SHA-256 `E4BCD8C0106063E20AA9A48D99D9226882338DF8E31F23D51B927FF12CDBB6FF`.

## Coverage still open

Physical pointer and keyboard trials, visual review of both themes on hardware, and mixed-DPI or high-refresh monitor trials remain open. The available workstation exposed one 1080p monitor.
