# Agent 5/5 — Premium UI + Quality Settings / DRS HUD (2026-12-14)

## CONTRACT CONFIRMATION (Abett lock 17:29 + ICT approval 17:33 + audit 17:48)
Nenu CONTRACT.md full ga chadivanu, confirm chestunna. Violation = direct reject, merge cheyanu.
- **Rule 1:** No Potato Head math mesh. ICT-FaceKit (MIT, Copyright (c) 2020 USC Institute for
  Creative Technologies, notice ships with data) / MakeHuman CC0 buffers matrame. FLAME skip.
  Na UI lo character data embed cheyaledu; stage lo unna test mesh character kaadu, label chesanu.
  Agent 2 rejected-potato GLBs vaadaledu, proof ga present cheyanu.
- **Rule 2:** Eyes/hair/outfit Agent 3 owner. Bald/clay character na deliverable lo ledu;
  reference character image target direction matrame, working canvas lo test mesh honest label.
- **Rule 3:** ONE shared buffer contract (48B stride, u32 index, sparse morphIndex+morphDelta,
  52 range table, weights f32[52], active u32[32], caps Low 8/Mid 16/High 32). Na sliders
  ARKit-52 names (mouthSmileLeft/Right, jawOpen, eyeBlinkLeft/Right) + tier caps UI lo chupistunnayi.
  Normal/tangent morph deltas v1 lo levu — shader recompute, explicit note.
- **Rule 4:** Three.js WebGPURenderer primary + WebGL2 fallback (Agent 1 log proof, audit PASS).
  Na screenshot path WebGL2, label chesanu. **Rust + wgpu NATIVE desktop path plan lone undi,
  silent drop ledu, WASM ki marchatledu.** DRS 3D canvas matrame, glass UI 100% native crisp.
- **Rule 5:** Proof = front + 3/4 + wireframe, real adapter/FPS/draws/tris/heap log,
  tier switch + Smile/Talk/Blink sliders working. Concept numbers (120 FPS etc.) measured ga
  ekkada present cheyaledu. Perf panel real measured values matrame.
- **ICT approval:** text-only OBJ route, V1 bust/head+shoulders stage. Na stage bust framing ki
  ready; ICT buffers Agent 2 nunchi ragane test mesh swap avthundi.
- **Audit 17:48:** Agent 1 PASS, Agent 3 HOLD (3 fixes), next Agent 2 buffers/QEM + Agent 5
  UI/DRS HUD (ee report), Abett laptop cold reboot NVIDIA reset kosam, final RTX 4050 + AMD 660M
  integrated proof tarvatha.

## Audit — current avatar screen mediocre points (evidence-based)
Sources: native screenshots `frontend6-parity-1703/dark-1440-avatar-studio.png` +
`dark-390-avatar-studio.png`, code `avatar5-ui-premium-1655/src/ui/dialogs.rs`
(`avatar_studio`, max_w 580 card, 200px preview), `theme.rs` (page #181818, layer_01 #232323,
layer_02 #303030, accent #168bff), Three.js page screenshots (bean/cloud after-idle).
1. Avatar flat #181818 void lo float avthundi; preview gradient layer_02→layer_01 kanipinchadu,
   stage/glow/grounding ledu. 1440 width lo content 640 max, ~400px dead black each side,
   hero kevalam 200px.
2. State controls: idle selected dark-grey rect, migathaavi bare text floating, container ledu,
   lowercase labels vs Title-Case tabs inconsistent, selected contrast weak.
3. Tabs Characters/Variation/Custom: selected pill card kante konchem lighter matrame,
   Reset tab tho same weight, segmented track ledu.
4. Color picker: flat matte circles, names levu, selected double-ring cramped, check ledu,
   hairline dividers sandwich.
5. Character cards: thumbnail card kante chinna, empty space ekkuva, "Selected" two-line valla
   Cloud label Bean kante taller/misaligned, harsh bright-blue border, flat #303030 fill, tiny names.
6. Typography hierarchy weak: "Avatar" 21px vs name 25px, "Live 3D" tiny muted,
   "Characters" label tab name repeat, section label system ledu.
7. Pause preview bare text, Done okkate saturated blue pill, close X low contrast.
8. 1440 lo Frog/Star bottom cut, scroll fade/hint ledu.
9. Three.js page: debug status text user ki kanipistundi, "WebGL fallback" badge,
   text-only character pills, no tabs/color picker. Bean/Cloud shapes Abett reject chesadu.

## Design decisions (reference lock + addendum)
- Dark glassmorphism neon purple, calm/clean/premium, overwhelming kaadu (ADHD-friendly:
  okka hero, okka rail, clear hierarchy).
- Left sidebar: Avatar/Expression/Voice/Appearance/Hair/Environment/Motion/Mesh (Procedural)/
  Settings; quality chip kindha (Auto · tier · DRS).
- Center V1 bust stage hero: reference character direction (messy bun, black hoodie purple
  piping, neon hoops) mockup lo; working app lo live canvas + Front/3-4/Wireframe bar +
  Idle/Talking/Happy/Thinking segmented + Talk to your Muse bar.
- Character picker 4 presets accent cards: 01 MAYA purple, 02 KABIR cyan, 03 LIN violet,
  04 MARCUS amber — click chesthe accent + stage name change (working app).
- Right rail: Quality tier segmented Auto/Low/Mid/High (working), Performance measured live,
  Expression grid (neutral/smile/talk/surprised/thinking/blink) mockup lo, Expression sliders
  Smile/Talk/Blink (working app), Appearance tabs Face/Hair/Outfit/Acc/Body + swatches,
  voice waveform.
- Settings screen: Quality Auto/Low/Medium/High toggle, detected GPU tier display
  (RTX 4050 example detection label tho — live value adapter query nunchi), render scale/DRS
  indicator 1.00× slider 0.65–1.00, DRS toggle, EMA 16.6ms note, tier cards Low/Mid/High,
  backend cascade note. Tier budgets targets, claims kaavu.

## Working UI proof (app/index.html, Three.js r187 vendored, no CDN)
State URL params + same handlers as clicks/sliders. CDP headless Brave on laptop,
1440×900, measured 2026-12-14 ~17:41 CST. **Adapter: AMD Radeon 660M (RADV) iGPU —
RTX 4050 kaadu.** NVIDIA forcing pre-reboot fail (GPU-requires-reset + profile singleton);
final RTX proof reboot tarvatha (STATE-CHECKPOINT.md). FPS headless iGPU + glass blur tho
real measured, concept number kaadu.

| State | FPS (EMA) | Draws | Tris | Heap | Canvas px |
|---|---|---|---|---|---|
| Front, High | 34 (29.8ms) | 2 | 13,440 | 7.6 MB | 778×672 |
| 3/4, High | 30 (33.0ms) | 2 | 13,440 | 9.4 MB | 778×672 |
| Wireframe, High | 25 (40.5ms) | 2 | 3,072 | 11.7 MB | 778×672 |
| Sliders Smile90/Talk70/Blink85 | 33 (30.1ms) | 2 | 13,440 | 12.2 MB | 778×672 |
| Low tier, Kabir, Smile40 | 24 (41.6ms) | 2 | 13,440 | 12.7 MB | 505×436 (0.65×) |
| Mid tier, Lin, 3/4, Talk55 | 35 (28.6ms) | 2 | 13,440 | 16.9 MB | 661×571 (0.85×) |

DRS proof: canvas backing store matrame scale avthundi (778→661→505 width),
CSS/UI 1440×900 native crisp anni states lo. Sliders test mesh ni deform chestunnayi
(screenshot lo visible) + weights readout mouthSmileL/R 0.90 · jawOpen 0.70 · eyeBlinkL/R 0.85.
**Honest limit:** test mesh character kaadu; ICT bust buffers + Agent 4 sparse morphs +
Agent 3 eyes/hair/outfit ragane ade UI lo real character proof ivvali. Aa varaku
character-quality claim cheyanu.

## Verify checklist
- [x] Sidebar 9 items, Avatar/Settings active states — after-main/after-settings screenshots
- [x] Character stage reference direction, Bean/Cloud ledu — after-main
- [x] 4 presets Maya/Kabir/Lin/Marcus accent cards — after-main + proof-tier-low (Kabir cyan)
- [x] Expression grid 6 — after-main; sliders Smile/Talk/Blink working — proof-sliders
- [x] Appearance tabs Face/Hair/Outfit/Acc/Body + swatches — after-main
- [x] Voice waveform + Talk to your Muse bar — after-main
- [x] Perf panel real measured matrame, fake 120FPS ledu — proof-*.png + proof-log.txt
- [x] Tier switch Auto/Low/Mid/High working + morph caps 8/16/32 — proof-tier-low/mid
- [x] DRS canvas matrame, UI native crisp — canvas px table paina
- [x] Settings Quality toggle + detected tier + render scale/DRS — after-settings
- [x] Front + 3/4 + wireframe toggle — proof-front/three-quarter/wireframe
- [x] Before/after side-by-side — before-after-side-by-side.png
- [ ] RTX 4050 adapter proof — laptop cold reboot tarvatha (checkpoint)
- [ ] Real ICT bust character in stage — Agent 2 buffers + Agent 3 assets tarvatha
- [ ] Native Rune UI port — mockup/app HTML; Rune dialogs.rs port merge decision tarvatha

## Files
Workspace `~/workspace/avatar-5agents/agent5/`: REPORT.md, STATE-CHECKPOINT.md,
before-native-1440.png, before-native-390.png, after-main.png, after-settings.png,
before-after-side-by-side.png, proof-front.png, proof-three-quarter.png, proof-wireframe.png,
proof-sliders.png, proof-tier-low.png, proof-tier-mid.png, proof-*.proof.txt, proof-log.txt,
mockup-main.html, mockup-settings.html, app/index.html, app/vendor/ (three r187),
build_mockup.py, build_app.py, cdp_shots.mjs.
Laptop evidence: `/run/media/gypsy/frr/tara-build/evidence/avatar-threejs-integrate/screenshots/agent5-ui/`
(mockups, after-*.png, proof-*.png/.proof.txt, proof-log.txt, app/).
No repo files changed, no commit/push/merge, zero paid generation. Disk frr 33G free at start.

## Resume 2026-12-14 17:53–18:05 CST — reboot + RTX proof + ICT stage + widget pivot
- Laptop cold reboot done; SSH back 17:53, `nvidia-smi -L` = NVIDIA GeForce RTX 4050 Laptop GPU,
  31.23°C, 8/6141 MiB, driver 620.73.04 — GPU-requires-reset CLEARED (measured).
- frr disk (`nvme1n1p1`, label frr) did NOT auto-mount after reboot; udisksctl via SSH denied
  (polkit, no tty). Proof ran from `~/agent5-ui-proof/` on laptop instead; evidence copy to
  `screenshots/agent5-ui/` pending Abett GUI-mounting frr. Root disk 13G free — no heavy writes.
- **ICT stage swap done:** studio stage test mesh replaced with Agent 2 ICT contract buffers
  (`app/ict/`, LOD per tier: Low=lod2 12,618v/6,000t, Mid=lod1 21,442v/16,000t, High=lod0
  28,911v/52,220t). Sliders drive real sparse morphs (mouthSmileL/R 44/45, jawOpen 24,
  eyeBlinkL/R 8/9); sliders shot shows jaw open + blink + smile deformation on real topology.
  Bald head = Agent 3 eyes/hair/outfit not yet attached; character-quality claim still not made.
- **Tier0 blur-off fix:** `body.tier-low` kills backdrop-filter on glass/chip/states/preset/viewbar,
  crisp `rgba(16,18,26,0.92)` + 1px border cards. Same fix in widget.
- **iGPU correction:** pre-reboot iGPU is Radeon **680M** (coordinator correction; earlier log
  strings read 660M — treat 660M label in the table above as superseded).

### RTX 4050 measured (headless Brave CDP, clean profile, NVIDIA ICD, 1440×900, ~17:58 CST)
Adapter verbatim: `ANGLE (NVIDIA, Vulkan 1.4.357 (NVIDIA NVIDIA GeForce RTX 4050 Laptop GPU (0x000028A1)), NVIDIA)`, three r187 WebGL2 screenshot path.

| State | Mesh | FPS (EMA) | Draws | Tris | Heap | Canvas px |
|---|---|---|---|---|---|---|
| Front, High | ict-lod0 | 39 (25.4ms) | 2 | 55,292 | 13.4 MB | 778×672 |
| 3/4, High | ict-lod0 | 42 (23.8ms) | 2 | 55,292 | 21.6 MB | 778×672 |
| Wireframe, High | ict-lod0 | 41 (24.4ms) | 2 | 3,072 | 26.8 MB | 778×672 |
| Sliders Smile90/Talk70/Blink85 | ict-lod0 | 42 (23.9ms) | 2 | 55,292 | 35.6 MB | 778×672 |
| Low tier, Kabir, Smile40, blur OFF | ict-lod2 | **60 (16.7ms)** | 2 | 9,072 | 39.6 MB | 505×436 (0.65×) |
| Mid tier, Lin, 3/4, Talk55 | ict-lod1 | 40 (25.2ms) | 2 | 19,072 | 39.3 MB | 661×571 (0.85×) |

Honest note: High/Mid ~40 FPS headless is compositor/blur-bound (glass backdrop-filter over
1440×900), not mesh-bound (Low blur-off + 0.65× DRS = 60 FPS). Files: `rtx-proof-*.png/.proof.txt`,
`rtx-proof-log.txt`.

### UX pivot — compact circular companion widget (`app/widget.html`)
Studio is now secondary (Open Avatar Studio button); primary = circular live widget in chat layout.
ICT LOD2 (6,000 tris), tight head framing, glow ring, live dot, name + status, Tier0 blur-off.
Measured on RTX 4050, clean Brave profile:
| Layout | Widget CSS | Backing | Status | FPS | Draws | Tris | Heap |
|---|---|---|---|---|---|---|---|
| Desktop right rail | 140px | 280×280 | Talking | 60 (16.7ms) | 1 | 6,000 | 16.4 MB |
| Desktop right rail | 140px | 280×280 | Thinking | 60 (16.7ms) | 1 | 6,000 | 18.4 MB |
| Mobile header pill 390×844 | 80px | 160×160 | Talking | 60 (16.7ms) | 1 | 6,000 | 20.4 MB |
Files: `widget-desktop-140.png`, `widget-desktop-thinking.png`, `widget-mobile-80.png`,
`widget-*.proof.txt`, `widget-proof-log.txt`, `widget-mobile-proof-log.txt`, `widget_shots.mjs`.
Native Rust+Rune+wgpu in-app widget remains the prioritized daily-chat path; this HTML widget is
the layout/proof reference, not a silent replacement. No commit/push/merge.
