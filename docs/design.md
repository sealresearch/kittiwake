# Design

Kittiwake hangs from the top edge of the screen. Its tab is flat cobalt, rounded at the bottom, with top corners that curve outward into the screen edge like a browser tab turned upside down. Everything it draws on the screen is the same cobalt. Notes and panels are opaque white paper. There is no glass, blur or gradient.

## Colours

| Token | Value | Used for |
|---|---|---|
| Cobalt | `#2E5BFF` | The tab, ink, the agent's cursor, primary buttons |
| Paper | `#FFFFFF` | Notes, windows, panels |
| Ink | `#1B2550` | Text, the navy note |
| Mist | `#F1F4FB` | Hover and quiet surfaces |
| Line | `#E1E6F2` | Dividers, menu borders |
| Signal | `#FF6B2C` | Approvals only |

## Type

Bahnschrift for the tab and titles, Segoe UI for everything you read. Both come with Windows.

## On screen

| Element | Behaviour |
|---|---|
| Tab | Click to type, Enter to submit, Esc to tuck it away. Drag or flick it to the left, centre or right. It resizes to fit the words. |
| Tucked away | Hover the mark and it turns into a chevron; click to fold the tab into a small nub. It comes out for a command and goes back by itself. |
| Status | What you said so far, with three bars for how loud you are. Then "Thinking", "Working" or the current step, with a Stop button. |
| Cursor | A cobalt arrowhead with a white outline that flies to each place Ocellus clicks. |
| Notes | White, green, navy, or red on black. Text appears behind a pen dot that comes to rest on the edge. Hover to remove one. |
| Ink | Hand-drawn arrows, underlines, boxes and selection loops with a white outline, readable on dark and light apps. A circle leaves when the mouse gets there, or after 12 seconds. |
| Approval | Hangs under the tab: an orange dot, a title, one line of why, then "Not now" and the action. |
| Gull icon | Next to the clock. Click for settings; right-click for settings, memory and Quit Kittiwake. |

The tab is one shape whose width, height and contents move on springs, so it can change its mind halfway. See `src/motion.rs`.

Clicks pass through the overlay to the apps below, except on the tab, notes and panels.

## Artwork

The mark is a kittiwake in flight: two wings that meet in a dip, white on cobalt. It, the icons and the illustrations are original and generated in `src/assets.rs`. `assets/kittiwake.ico` is the same mark for Windows, made at 16 to 256 pixels.
