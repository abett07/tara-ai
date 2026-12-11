# Stillroom / Muse feature inventory and evidence

Evidence: authenticated clean-room 1440, 1024 and 390 px screenshots and capture.json, 20261211-133719. Additional passive menu state capture: states-20261211-143417, with controls labeled Settings, Side chat options, and More thread actions (two instances). The capture reported no structural changes for these four clicks; their menu contents and resulting workflows are unverified. Raw evidence is private under target/muse-reference and is excluded from exports. This table distinguishes observed controls from inferred/local implementations, not a claim of full parity.

| Area | Muse evidence | Stillroom implementation and verification |
|---|---|---|
| Responsive layout | 3 viewports; desktop rail/history/chat/details, mobile bottom navigation | Native Rune layout; latest render generated at all three sizes; live desktop visually inspected |
| Palette and typography | Captured canvas, bubbles, text; compact controls | Sampled palette, 15/22 text, rich spans; original icons/typeface differ |
| Main chat and side chats | Visible grouped chat list | Clickable named local main chat, local side chats; create, rename, confirmed delete; native interaction tests pass |
| Channels | Visible channel row | Independent local conversation, not an external channel connection; native interaction test |
| Global search | Search field and rail affordance | Title/message content search with clickable results; native interaction test |
| Ideas, tasks, collections, notes | Visible outline rail icons, destination semantics not verified | Original local workspaces, add/remove items, task completion, persistent SQLite; task and restart tests; 10/10 latest Rust tests pass |
| Message actions | Reaction/reply/ellipsis and copy glyphs; More thread actions captured | Persistent reaction, quote into draft, copy, save to collections, create task; native test covers reaction/menu/save/reply |
| Composer | Plus, message input, mic affordance | Send, streaming, stop, retry, native text-file chooser; UTF-8 text <=64 KiB appended to draft with explicit send; draft import test, OS picker not exercised |
| AI | Chat transcript visible | Configurable OpenAI-compatible streaming and offline mock; loopback provider tests, real remote inference unverified |
| Activity/details | Profile, status, segmented tabs and grouped timeline | Native detail pane and selectable tabs; synthetic fixture timeline, not a real Muse activity backend |
| Memory and automation | No verified destination or workflow | Saved local workspace entries and messages; no automatic retrieval/memory engine, scheduled jobs or remote automation |
| Voice, calls, invites | Visible controls | Setup required; no call, voice or invite service connected |
| Integrations | Visible channel and utility icon affordances | No real external account connection, synchronization or messaging |
| Settings | Captured Settings control, no verified menu change | Local preferences/provider configuration; theme selectable; tested save/validation |
| Additional screens | Not yet captured reliably | Unverified; no equivalence claim |
| Boilerplate | Not applicable | Explicit allowlist export; reusable Rust modules, native gallery, pinned dependencies |
