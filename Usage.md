# Using Deskframe

## Arrange the desktop

1. Open the applications you want to arrange and restore maximized windows.
2. Press **Ctrl + Alt + Space**. Click an application to select it or drag from empty work area to enclose several windows. A short click selects one window or group. A drag from an existing multiselection moves that selection together.
3. Drag the selection body to move it. Drag any of its eight handles to resize. The default preview commits at release. Enable live updates in Settings to apply geometry during the drag.
4. Right-click a window to open compact **Properties** near the pointer, or choose **Full controls** for alignment, distribution, gaps and Tidy Up. Compact fields use **Enter** or **Apply** to commit. **Esc** discards the draft. Gap, distribution, Tidy Up and preset restore show proposed positions before **Apply**.
5. Press **Esc** while idle to exit. During a drag, the first **Esc** cancels the gesture. Your windows remain in their last verified positions.

A group is logical. Click a member to select it as a unit. Apply the position or size lock with the group selected to lock its members. Ctrl-click changes individual membership in the current selection. Save the desktop in **Layouts**, assign an optional digit shortcut, or export it to a JSON path.

**Ungroup** removes the group and clears its multi-selection. If the group was the entire selection, one member stays selected so you can drag it independently right away.

Enable rulers to create a vertical guide from the top ruler or a horizontal guide from the left ruler. Drag an existing marker by its ruler intersection. Ctrl-click the marker to remove it. Settings expose guide locking, visibility, snapping, grid and safe-area margins.

## Shortcuts

| Shortcut | Action |
|---|---|
| Ctrl + Alt + Space | Toggle desktop editing, configurable |
| Esc | Cancel the active draft or gesture. When idle, end editing |
| Ctrl + Alt + Shift + F12 | Emergency exit from editing. If already idle, quit Deskframe |
| Ctrl + Alt + F10 | Show control panel |
| Right-click a window | Open compact Properties for that window or its current selection during editing |
| Shift-click | Add or remove a window or logical group |
| Ctrl-click | Add or remove an individual window |
| Ctrl + A | Select all eligible windows during editing |
| Ctrl + C | Copy the first selected window's size to the Windows clipboard |
| Ctrl + V | Apply the clipboard size to the selection while preserving each window's position |
| Shift + resize | Preserve aspect ratio |
| Alt + resize | Resize around the center |
| Space during drag | Temporarily pause snapping |
| Ctrl + Z | Undo the last recorded geometry operation |
| Ctrl + Shift + Z or Ctrl + Y | Redo it |
| Ctrl + Alt + 1–9 | Preview and confirm the assigned layout |

Windows that impose minimum sizes, maximum sizes, or custom layout rules can return a different frame. Check the status in the properties panel after a command.

## Overlay frame rate

Open **Settings → Overlay FPS limit** and choose **Auto · display refresh** or enter a custom limit. Click **Apply settings**. Auto uses the reported refresh rate of the display under the drag. A custom limit is capped at that display's refresh rate.

The main panel shows **Start editing** or **Exit editing**. On the **Windows** tab, select a window to get quick access to Properties, or select two or more to use Match size and the 16 px gap action. Right-click in edit mode opens compact Properties with focus on X. Use Tab for Y, Width, and Height, Enter to apply, or Esc to cancel.

**Settings → Animations** controls the panel opening transition and overlay accents. These effects also follow the Windows animation preference. A successful copy or paste shows a size confirmation for about one second.

Deskframe registers the size clipboard shortcuts while the desktop editing overlay is on. When you exit edit mode, Ctrl+C and Ctrl+V apply to the foreground application as usual, even while Deskframe is still in the tray.
