# Frontend reference pass — 2026-12-11

Input: the user's 13 screenshot ZIP (phone Chrome captures; earlier 1440/1024/390 clean-room captures also inform responsive chat). The ZIP remains in the conversation, and private screenshot contents were not imported into source or starter exports. Source-derived structure:

| Reference suffix | Visible surface | Native implementation |
|---|---|---|
| 144246 | Chat + Activity timeline | Chat, grouped activity, profile |
| 144254 | Approvals history | Approvals tab, synthetic local entries |
| 144258 | Identity, Soul/Memory cards | Identity tab, editable name, local preview cards |
| 144303 | Inbox empty state | Inbox tab, setup dialog |
| 144313 | Grouped chat history overlay | Desktop history and narrow drawer |
| 144321 | Search overlay, recents | Search popup, actual local message search |
| 144328 | Feed prompt, stories, likes and discussion | Feed screen, prompt edit and local demo cards |
| 144331 | Categorized ideas | Ideas screen, local save and discuss |
| 144334 | Goals and categories | Goals screen, category dialog, local goal list |
| 144342 | Spaces, file types, recent previews | Library navigation, create/select spaces, document preview cards |
| 144348 | Artifact detail | Native document preview, synthetic content |
| 144402 | Collapsed chat and application menu | Chat header and utility menu |
| 144410 | Avatar editing menu | Anchored avatar popover, local image chooser, editable name, voice setup and avatar export/reset |

The user's preferred blue-tinted dark mode deliberately differs from the ZIP's nearly neutral charcoal background (#181818 sampled). Current tokens: canvas #17202d, incoming #252e3d, outgoing #0878eb, composer #303b4b, accent #168bff. Light palette remains unchanged except primary actions use blue. The reference capture names Optimistic AI as its font; native system sans remains a substitute, not an identical font.

Avatar imports use local PNG/JPEG/WebP, bounded decode, center crop to 256x256, and SQLite local profile data; no image is transmitted. New screenshot content is synthetic, including original native avatar artwork and feed/document preview artwork. Exact imagery, fonts, spacing and all unobserved states are not established as pixel-identical. Real content generation, approvals, messaging, calls, email, identity/memory services and artifact generation remain deferred.

Validation: use `--theme dark|light` with `--scene feed|ideas|goals|spaces|artifact|avatar-menu|inbox|history` for headless renders. The theme CLI override is now explicit, so dark snapshots actually use the dark palette.
