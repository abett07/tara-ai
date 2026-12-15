# Woman_01 clean-room avatar
New branch from 3001521; old five-agent avatar implementations, assets and experiments were not modified or used by the new textured pipeline.
- Original user-uploaded FBX and texture ZIP were processed in the conversation's compute environment, not on this laptop.
- Exported 35,000 and 100,000 triangle bust GLBs, three embedded textures (base color, normal, packed metallic/roughness), two-joint head/neck blend and subtle idle turn; no facial morph rig or voice.
- Native Rust/wgpu textured renderer and Rune same-device texture compositor wired into the primary Star slot. Asset loads only if the compact GLB is installed. Uses 256px GPU texture, static buffers and one motion uniform per frame. Existing other characters remain unchanged.
- Full app Rust metadata/type-check passed against cached dependency libraries. Synthetic GLB textured triangle GPU parse, draw and Rune compositing smoke passed on Radeon 660M/Vulkan. It is not a Woman_01 render or full app executable test.
- Actual Woman_01 exported model offline previews validated separately; source model still stylized, not AAA photorealism. Facial deformation rig, final visuals, real-device avatar integration and full app FPS remain unverified.
- Install user-private Maya_runtime_assets.zip using scripts/install-maya-assets.py; no model copies added to Git. Keep creator's licensing restrictions.
