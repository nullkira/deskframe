# Deskframe changelog

## 0.7 - Smooth UI

- The Windows tab offers quick actions for the current selection. The edit button shows whether editing is active.
- Compact Properties opens with a short transition and puts keyboard focus in the first field. Selection and snap accents briefly fade, and size clipboard actions show a temporary confirmation.
- Animations follow the Windows preference and can be switched off in Settings.
- Overlay rendering reuses per-monitor grid and ruler pixels and submits just the changed area when supported.
- Exiting edit mode releases the size clipboard shortcuts immediately, including when Deskframe stays in the tray.

## 0.6 - Size Clipboard

- Ctrl+C copies the first selected window's width and height. Ctrl+V applies compatible dimensions to the selected windows and supports undo.

## 0.5 - Frame Pacing

- Overlay pacing follows the display refresh rate or an optional FPS limit.
- The control panel shows the release label. `deskframe.exe --version` prints the Cargo version and update name.

## Earlier builds

| Build label | Main changes |
|---|---|
| Daily | Gesture threshold, worker-backed geometry, compact Properties, and layout previews |
| Ungroup Fix | Independent movement after ungrouping |
| Right Click | Properties opens from the desktop overlay |
| 0.1.0 | Initial release |

## Release naming

For each update, bump the workspace version and lockfile, update `RELEASE_NAME` in the desktop entry point, and add a changelog entry. Use `<version> - <update name>` for the release folder and `Deskframe <version> - <update name>` as the artifact filename prefix. Omit the patch component from the display label when it is zero. Keep the full three-part version in Cargo and `--version`.
