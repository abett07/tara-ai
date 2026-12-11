# Muse reference and Stillroom comparison

The user supplied an authenticated clean-room capture under `target/muse-reference/20261211-133719/`.
The source screenshots and capture JSON contain account content and stay under the ignored
`target/` directory. This note uses dimensions and style values from the capture.
The Stillroom renders contain mock data and original artwork and labels.

## Layout at matching viewport sizes

Reference dimensions come from the capture's layout records and the visible screenshot
boundaries. Stillroom dimensions come from the Rune element trees. Widths are in logical
pixels or points at 1× scale. Dividers can account for a one-point gap between panes.

| Viewport | Muse | Stillroom |
| --- | --- | --- |
| 1440 × 900 | 72-wide navigation rail, 240-wide history, 768-wide chat, 360-wide details | 72-wide rail, 240-wide history, 765-wide chat, 360-wide activity, three one-point dividers |
| 1024 × 900 | 72-wide rail, 240-wide history, 352-wide chat, 360-wide details | 72-wide rail, 240-wide history, 349-wide chat, 360-wide activity, three one-point dividers |
| 390 × 900 | Full-width chat with a 52-high bottom navigation bar | Full-width chat with a 52-high bottom navigation bar and separate history and activity views |

At desktop sizes both interfaces use a searchable conversation list, a scrolling transcript,
a bottom composer, and a separate activity surface. The 1440 and 1024 captures put the
reference composer near y=826. Stillroom starts it at y=826. On the phone the compose row
starts at y=773 in Stillroom and approximately y=776 in the reference.

## Theme and remaining differences

- The capture reports `#fcfcfc` surfaces, `#e9eaeb` incoming bubbles, and `#b8dbfe`
  outgoing bubbles. Stillroom uses `#f9fafc` as its light background seed, `#edf0f4`
  and `#c4e0f7` as its bubble tokens, 20-point bubble corners, and a 29-point composer
  corner radius. Chat text is 16 points with a 23-point line height, based on the
  recurring 16 CSS pixel text measurement.
- The reference uses its product typeface and iconography. Stillroom uses Rune's bundled
  typography, labeled controls, and an original monogram. Its header stays in the layout
  above the transcript, while the reference floats controls over the scroll area.
- Stillroom's sample history, assistant replies, and activity timeline have different lengths.
  That changes text wrapping, scroll position, and the visible whitespace. The native
  controls cover chat, search, pane switching, and theme selection. The reference also
  shows call, invite, connected account, and message actions. Stillroom's settings, rename,
  delete confirmation, loading, and error states are original screens or states. They were
  verified locally without navigating the reference service.
- The evidence covers one light-theme authenticated state. Stillroom's dark theme is an
  original companion theme. The exact viewport breakpoint and other Muse states were outside
  the supplied evidence.

Rune outputs are available for [1440](stillroom/chat-1440.png), [1024](stillroom/chat-1024.png), and
[390](stillroom/chat-390.png), with a JSON element tree next to each PNG.

## Direct takeover verification (2026-12-11)

The current corrected app was rendered at 1440, 1024 and 390 pixels; the latest live desktop was inspected. Native workspace destinations for tasks, ideas, collections and search were opened through Rune Inspector, with screenshots in target/takeover-live. All ten Rust tests passed, including message actions, text draft import, local workspace controls, SQLite restart and local provider tests. The current design retains differences in fonts, avatar, icons, chat content and activity density. Complete reference feature parity remains unverified; see feature-matrix.md.
