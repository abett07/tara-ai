# Maya native chat integration — first pass

Base: c552792 (existing Maya ICT widget/studio integration). Local isolated worktree; no deployment or production profile database modified.

- Reused the checked-in ICT LOD2 face data, native morph inputs, and existing Agent 3 geometry for hair, hoodie, brows and jewelry. Generated a local GLB with the existing native renderer's mesh contract; no reference image used as the runtime avatar.
- GLB: 1,336,636 bytes; 10 parts, 22,732 triangles total, including 6,000 face triangles; 3 native morph channels (blink, jaw, smile).
- Added the Maya preset to native rendering, profile picker, and shared chat avatar fallback; primary agent defaults to Maya and a primary saved Star is replaced on load. Side-agent defaults and saved selections are preserved. The primary's Star selection will migrate on future loads as well.
- Existing WebGPU/WebGL studio path is opened for Maya; it is not the same as an integrated native GPU renderer.
- The existing native CPU frame budget is retained. The full visual target, audio lip sync, full-body rig, dynamic native GPU LOD and live app UI verification remain outstanding.

## Verification
- Scoped rustc renderer harness against the real avatar3d.rs with a stub Rune Pixels type: 3/3 tests passed, including selection IDs, presets and bundled geometry/animation.
- Existing browser avatar-human tests: 4/4 passed.
- Four actual 128x128 native CPU render PNGs in this folder. Probe recorded about 5.6 ms for warmed renders, 12.4 ms first render on this laptop; not end-to-end app FPS measurements.
- Added a storage-level primary/side agent migration regression test; not run with the full app.
- Full Rust app build, storage test, desktop/mobile UI smoke and voice integration NOT_RUN; avoid contending with existing build agents.
- Native visual result is stylized and lower fidelity than the reference. No claim of photorealistic likeness.
