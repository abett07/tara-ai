# T.A.R.A. Avatar — Reference Lock (Abett, 2026-12-14)

28 concept sheets in `reference/` (Meta Muse style). These are TARGET direction, NOT proof of a working build. Never present concept-sheet numbers (120 FPS, 3.6GB VRAM, ~76K tris) as measured. Measured numbers only, from actual runs.

## Character lock (default preset)
Adult female, messy dark-brown top bun + loose strands, freckles, brown/amber eyes, neon-purple hoop earrings, black cropped hoodie/jacket with purple emissive piping, black crop top, baggy black cargo pants (straps/buckles), fingerless gloves, chunky sneakers with purple LED sole, backpack, choker/necklace. Variants seen: orange/tan tactical, sci-fi goggles, casual hoodie, professional, fantasy elf, cyberpunk. Bean/egg/Cloud/Frog/Star blob shapes REJECTED by Abett.

## Expressions / animation targets
Neutral, smile/laugh, talk (lip-sync, mid-syllable), surprised, thinking/thoughtful, wink, blink, attentive listening. Keyframes: idle breathing, head tilt/engagement, explaining gesture, confident 3/4 turn. 52 ARKit-style blendshapes as the morph vocabulary.

## UI target
Dark glassmorphism, neon purple. Left sidebar: Avatar / Expression / Voice / Appearance / Hair / Environment / Motion / Mesh (Procedural) / Settings. Perf panel (FPS, GPU %, VRAM, pipeline), expression grid, appearance tabs, voice waveform, "Talk to your Muse..." bar. Calm, clean, not overwhelming.

## Stack direction
Rust + Rune app; wgpu+Vulkan native; Three.js + WebGPU web preview with WebGL2 fallback; procedural/parametric mesh (no GLB dependency as the goal); PBR + SSS skin, dual-layer eyes, hair cards/strands, cloth + emissive neon, GGX metal; adaptive LOD.

## Honest engineering constraints
- Photoreal face/hair/cargo folds from pure math primitives in real time is not practical. Route: parametric statistical basis (FLAME / ICT-FaceKit style identity+expression deltas embedded as compact buffers) + subdivision LOD + hair cards + dedicated shaders. LICENSE CHECK REQUIRED before embedding any basis model data; zero paid generation stands.
- Sparse blendshapes: face/neck verts only (~3-6K), active weights >0.005 only (typically 4-8), GPU compute or vertex-shader fetch; CPU SIMD fallback for WebGL2/low-end.
- Quality tiers day-1 (real users lack RTX 4050):
  - Tier 0 Low/iGPU (Intel UHD, Vega, mobile): 30-60 FPS, LOD2 ~8-15K tris, pre-integrated skin LUT (256x256, NdotL x curvature, 1 fetch), single-layer eyes, helmet hair + minimal cards, tonemap only, dynamic render scale 0.65-0.8x, VRAM <400MB, 512-1K textures.
  - Tier 1 Mid (Iris Xe, GTX 1650, M1, 680M/780M): 60 FPS, LOD1 ~30-50K, LUT + micro-normal, dual-layer eyes fake catchlight, medium hair cards, FXAA + quarter-res bloom, scale 0.85-1.0x, ~1.2GB, 1-2K textures.
  - Tier 2 High (RTX 4050+): 90-120 FPS target, LOD0 ~100-120K, screen-space SSS + dual specular, refractive cornea + parallax iris, dense strands Kajiya-Kay, TAA + half-res Kawase bloom + DoF, native scale, ~3.5GB, 2-4K BC7.
- Auto GPU tier detection at startup (adapter name/device type/limits) + manual Auto/Low/Medium/High in Settings.
- Dynamic Resolution Scaling: UI native res crisp; 3D viewport offscreen target scales by EMA frame time (target 16.6ms @60), step down 0.05 / recover 0.02.
- Backend cascade: wgpu Vulkan -> DX12 -> Metal -> GL; Three.js WebGPU -> WebGL2.
- Low-end lighting: L2 Spherical Harmonics (9 vec3) baked studio env, no shadow maps.
- RTX 4050 frame budget is a TARGET to measure against (~8.3ms @120FPS), not a claim.

## Decision (2026-12-14)
Both starter lanes in parallel, already assigned: Agent1 Three.js WebGPU/WebGL2-fallback + tier detection proof; Agent2 parametric character/GLB + LOD + basis-license check; Agent3 skin LUT vs SSSS + materials; Agent4 sparse blendshape animation states; Agent5 premium UI + quality settings/DRS HUD. Screenshots + logs are the only accepted proof. Mediocre rejected.

## Addendum (2026-12-14, 3 more sheets, 31 total)
- Character lineup (4 presets): 01 MAYA (techwear/purple, the default lock above), 02 KABIR (cyberpunk/cyan, South Asian male, leather jacket), 03 LIN (utility/violet, East Asian female, short bob), 04 MARCUS (tactical/amber, Black male, hoodie). Shared techwear language, per-character accent color.
- Viseme chart: REST / AA / EE / OO / F-V / M-B; smile ramp neutral->slight->open->warm grin->laughter->full joy; blink start->full blink->eye open, surprise, thoughtful, head tilt.
- LOD visual: Low LOD2 12K tris LUT dynamic 720p ~380MB; Mid LOD1 45K PBR+micro-normal 1080p ~1.2GB; High LOD0 120K SSSS+dual specular strands 1080p-4K ~3.5GB. Targets, not measurements.

## Widget reference sheets (2026-12-14 18:08 CST)
reference/widget-states-mobile.jpg + widget-desktop-chat.jpg. Target direction only, numbers on sheets not proof.
States: Idle/Connected green glow ring; Talking purple ring + waveform overlay in circle; Thinking purple ring, gaze up; Happy purple ring, big smile. Mobile: circular avatar centered in header, name T.A.R.A. Maya + Live dot below, chat bubbles, Talk bar.
Desktop: chat center, right companion rail: large circular avatar with purple-green gradient progress ring, name + Connected, icon tab row (avatar/voice/mesh/settings), Voice & Audio Feed waveform, Expression States chips (Neutral/Smile/Talk/Surprised/Thinking/Blink), Customize Studio button, performance footer (measured values only in real build).
