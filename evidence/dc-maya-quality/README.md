# Maya quality and native GPU proof

Owner scope: visual quality, idle animation, native GPU only; voice and lip-sync explicitly deferred.

- Compact and studio use ICT LOD2/LOD1 respectively. All hair, eye, skin and garment components are real geometry. Raycast-fitted brows, adjusted eye depth, scalp cap, hand-authored curved locks, skin vertex tint and warm/cool lighting.
- Compact: 1,576,084 bytes, 31,418 vertices, 33,796 triangles, 6,000 face triangles.
- Studio: 2,271,424 bytes, 40,242 vertices, 43,796 triangles, 16,000 face triangles. Current CPU app chooses studio for backing buffers >=192 px.
- CPU renderer test harness: 4/4 passed, including both LODs and packed GPU vertex contract. Current native chat still uses CPU path.
- Offscreen wgpu 30.0.2 proof shares actual GLB geometry and material colors, with static vertex/index buffers, GPU-side morphs, depth test and circular crop. No per-frame mesh upload, only uniform updates. No voice, only idle head motion/blink/smile. Shader and Rust probe included.
- Tested on NVIDIA GeForce RTX 4050 Laptop GPU (Vulkan). 60 completed offscreen frames each, compact median .090 ms/p95 .096 ms; studio median .086 ms/p95 .161 ms as reported by probe wall-clock loop. Not GPU timestamp metrics or end-to-end app FPS. Actual 256px readback images included.
- Existing full app build and Rune GPU compositor integration NOT_RUN. No production deployment. Visual result is still stylized and does not match photorealistic references. No claim of final art quality.
- Renderer build reused existing cached rlibs to avoid a full dependency build; no added dependencies to app.
