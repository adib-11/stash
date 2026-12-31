# Stash visual guide

Keep the library calm around the saved content. Put color in a small set of
collection covers. Give search, save and open a predictable place.

| Synthetic desktop library | Wide (1340 px) | Narrow (740 px) |
| --- | --- | --- |
| Light | [Cream canvas](style/stash-light-1340.png) | [Collapsed sidebar](style/stash-light-740.png) |
| Dark | [Plum canvas](style/stash-dark-1340.png) | [Collapsed sidebar](style/stash-dark-740.png) |

## Color

Use the same tokens for the site, share sheets, image previews and mobile library.
The ratios below are WCAG relative luminance contrast against the solid panel.

| Role | Light | Dark |
| --- | --- | --- |
| Canvas | `#FFF5EC` | `#191518` |
| Panel | `#FFFFFF` | `#282125` |
| Text | `#171516` (18.18:1) | `#FFF8F2` (14.96:1) |
| Secondary text | `#655C60` (6.46:1) | `#C9BCC2` (8.58:1) |
| Keyboard focus | `#AC3600` | `#FF986A` |

Keep covers consistent in both themes. Ink on coral `#F75C46` measures
5.69:1, ink on butter `#FFDA85` measures 13.52:1 and white on plum
`#391D2D` measures 15.13:1. Use the same foreground for the count.
Reserve burnt orange `#B83908` with white (5.79:1) for emphasis.
Use text and icons together for queued, delivered and failed captures.

## Layout and type

- Use locally bundled DM Sans on desktop and the web. On mobile use the platform
  sans serif and respect text scaling. Use a 15 px regular body, 13–14 px
  metadata, 16–20 px semibold titles, 20 px bold collection names and a
  32 px bold page title. Scale the hierarchy together on mobile.
- Use 6–10 px within controls, 14 px between covers, 18–24 px between sections
  and 12–30 px inside panels as space allows. Use fine borders and a faint
  shadow for floating controls. Round panels and dialogs by 26 px, covers
  by 20 px, thumbnails by 14 px and secondary buttons by 12 px.
  Reserve pill buttons for primary actions.
- Anchor names and counts at top left. Reserve the bottom 72 px for a
  cropped illustration with highlights and soft shadows. Expose full
  names to assistive technology. Scroll the shelf horizontally on small
  screens. Remove it during search to put the matches first.
- Keep previews square in lists. Give the title more weight than the domain.
  On desktop, place favorite, open and more actions at the right edge.
  Use 19 px Lucide outline icons with 1.65 strokes and name every button.
  In native share sheets use a rounded preview, compact collection picker
  and one primary Save action. Respect platform touch target sizes.

## Interaction checks

Use a 2 px visible keyboard outline. Keep transitions to 160 ms for controls
and 250 ms for previews. Disable them when reduced motion is requested.
Keep keyboard focus on the triggering control when dismissing a dialog and
preserve undo messages during refresh.

Run `npm run build`, then `python3 tests/launcher.py`,
`python3 tests/launcher.py webkit` and `python3 tests/accessibility.py`.
Check the two themes, empty and populated states, 200% zoom, long collection
names and keyboard navigation with synthetic data. Check the contrast of any
new combinations separately.
