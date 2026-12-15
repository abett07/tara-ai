//! Integrated Three.js + WebGPU avatar surface (owner go-ahead 2026-12-14).
//!
//! The native app has no webview, so the avatar studio card opens the
//! bundled avatar page in the system browser. Everything it needs is
//! compiled into the binary — the page, `avatar-threejs.js`, the vendored
//! three@0.187.0 build, and the avatar GLBs — and served from an exact
//! allowlist on a loopback-only ephemeral port. No CDN, no filesystem or
//! network fetch at runtime, no directory traversal by construction: only
//! the paths in [`ASSETS`] exist. The page itself labels the renderer it
//! actually got (WebGPU, WebGL fallback, or 2D fallback); the native CPU
//! GLB renderer (`avatar3d`) remains the in-app preview and fallback.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::time::Duration;

struct Asset {
    path: &'static str,
    content_type: &'static str,
    bytes: &'static [u8],
}

const HTML: &str = "text/html; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";
const GLB: &str = "model/gltf-binary";
const BIN: &str = "application/octet-stream";
const JSON: &str = "application/json; charset=utf-8";
const PNG: &str = "image/png";
const TEXT: &str = "text/plain; charset=utf-8";

const ASSETS: &[Asset] = &[
    Asset {
        path: "/assets/avatar-web/index.html",
        content_type: HTML,
        bytes: include_bytes!("../assets/avatar-web/index.html"),
    },
    Asset {
        path: "/prototypes/avatar-webgpu/avatar-threejs.js",
        content_type: JS,
        bytes: include_bytes!("../prototypes/avatar-webgpu/avatar-threejs.js"),
    },
    Asset {
        path: "/prototypes/avatar-webgpu/avatar-materials.js",
        content_type: JS,
        bytes: include_bytes!("../prototypes/avatar-webgpu/avatar-materials.js"),
    },
    Asset {
        path: "/prototypes/avatar-webgpu/frame-budget.js",
        content_type: JS,
        bytes: include_bytes!("../prototypes/avatar-webgpu/frame-budget.js"),
    },
    Asset {
        path: "/prototypes/avatar-webgpu/gpu-tier.js",
        content_type: JS,
        bytes: include_bytes!("../prototypes/avatar-webgpu/gpu-tier.js"),
    },
    Asset {
        path: "/prototypes/avatar-webgpu/vendor/three/build/three.module.js",
        content_type: JS,
        bytes: include_bytes!("../prototypes/avatar-webgpu/vendor/three/build/three.module.js"),
    },
    Asset {
        path: "/prototypes/avatar-webgpu/vendor/three/build/three.webgpu.js",
        content_type: JS,
        bytes: include_bytes!("../prototypes/avatar-webgpu/vendor/three/build/three.webgpu.js"),
    },
    Asset {
        path: "/prototypes/avatar-webgpu/vendor/three/build/three.tsl.js",
        content_type: JS,
        bytes: include_bytes!("../prototypes/avatar-webgpu/vendor/three/build/three.tsl.js"),
    },
    Asset {
        path: "/prototypes/avatar-webgpu/vendor/three/build/three.core.js",
        content_type: JS,
        bytes: include_bytes!("../prototypes/avatar-webgpu/vendor/three/build/three.core.js"),
    },
    Asset {
        path: "/prototypes/avatar-webgpu/vendor/three/examples/jsm/loaders/GLTFLoader.js",
        content_type: JS,
        bytes: include_bytes!(
            "../prototypes/avatar-webgpu/vendor/three/examples/jsm/loaders/GLTFLoader.js"
        ),
    },
    Asset {
        path: "/prototypes/avatar-webgpu/vendor/three/examples/jsm/utils/BufferGeometryUtils.js",
        content_type: JS,
        bytes: include_bytes!(
            "../prototypes/avatar-webgpu/vendor/three/examples/jsm/utils/BufferGeometryUtils.js"
        ),
    },
    Asset {
        path: "/prototypes/avatar-webgpu/vendor/three/examples/jsm/utils/SkeletonUtils.js",
        content_type: JS,
        bytes: include_bytes!(
            "../prototypes/avatar-webgpu/vendor/three/examples/jsm/utils/SkeletonUtils.js"
        ),
    },
    Asset {
        path: "/prototypes/avatar-webgpu/vendor/three/LICENSE",
        content_type: "text/plain; charset=utf-8",
        bytes: include_bytes!("../prototypes/avatar-webgpu/vendor/three/LICENSE"),
    },
    Asset {
        path: "/assets/avatars/bean.glb",
        content_type: GLB,
        bytes: include_bytes!("../assets/avatars/bean.glb"),
    },
    Asset {
        path: "/assets/avatars/cloud.glb",
        content_type: GLB,
        bytes: include_bytes!("../assets/avatars/cloud.glb"),
    },
    Asset {
        path: "/assets/avatars/cube.glb",
        content_type: GLB,
        bytes: include_bytes!("../assets/avatars/cube.glb"),
    },
    Asset {
        path: "/assets/avatars/droplet.glb",
        content_type: GLB,
        bytes: include_bytes!("../assets/avatars/droplet.glb"),
    },
    Asset {
        path: "/assets/avatars/frog.glb",
        content_type: GLB,
        bytes: include_bytes!("../assets/avatars/frog.glb"),
    },
    Asset {
        path: "/assets/avatars/heart.glb",
        content_type: GLB,
        bytes: include_bytes!("../assets/avatars/heart.glb"),
    },
    Asset {
        path: "/assets/avatars/pebble.glb",
        content_type: GLB,
        bytes: include_bytes!("../assets/avatars/pebble.glb"),
    },
    Asset {
        path: "/assets/avatars/star.glb",
        content_type: GLB,
        bytes: include_bytes!("../assets/avatars/star.glb"),
    },
    Asset {
        path: "/assets/avatars/triangle.glb",
        content_type: GLB,
        bytes: include_bytes!("../assets/avatars/triangle.glb"),
    },
    // MAYA human bust (SWARM2-1800 Task5): ICT-FaceKit buffers + TSL assets.
    // Same exact-match allowlist; vendored three entries above are reused.
    Asset {
        path: "/assets/avatar-human/index.html",
        content_type: HTML,
        bytes: include_bytes!("../assets/avatar-human/index.html"),
    },
    Asset {
        path: "/assets/avatar-human/README.md",
        content_type: TEXT,
        bytes: include_bytes!("../assets/avatar-human/README.md"),
    },
    Asset {
        path: "/assets/avatar-human/agent3/agent3-tsl.js",
        content_type: JS,
        bytes: include_bytes!("../assets/avatar-human/agent3/agent3-tsl.js"),
    },
    Asset {
        path: "/assets/avatar-human/agent3/agent3-fix-geometry.js",
        content_type: JS,
        bytes: include_bytes!("../assets/avatar-human/agent3/agent3-fix-geometry.js"),
    },
    Asset {
        path: "/assets/avatar-human/agent3/agent3-assets.js",
        content_type: JS,
        bytes: include_bytes!("../assets/avatar-human/agent3/agent3-assets.js"),
    },
    Asset {
        path: "/assets/avatar-human/agent3/avatar-materials.js",
        content_type: JS,
        bytes: include_bytes!("../assets/avatar-human/agent3/avatar-materials.js"),
    },
    Asset {
        path: "/assets/avatar-human/agent3/skin-lut.png",
        content_type: PNG,
        bytes: include_bytes!("../assets/avatar-human/agent3/skin-lut.png"),
    },
    Asset {
        path: "/assets/avatar-human/agent4/sparse-morphs.js",
        content_type: JS,
        bytes: include_bytes!("../assets/avatar-human/agent4/sparse-morphs.js"),
    },
    Asset {
        path: "/assets/avatar-human/ict/manifest.json",
        content_type: JSON,
        bytes: include_bytes!("../assets/avatar-human/ict/manifest.json"),
    },
    Asset {
        path: "/assets/avatar-human/ict/THIRD_PARTY_LICENSES.md",
        content_type: TEXT,
        bytes: include_bytes!("../assets/avatar-human/ict/THIRD_PARTY_LICENSES.md"),
    },
    Asset {
        path: "/assets/avatar-human/ict/lod0.vertices.bin",
        content_type: BIN,
        bytes: include_bytes!("../assets/avatar-human/ict/lod0.vertices.bin"),
    },
    Asset {
        path: "/assets/avatar-human/ict/lod0.indices.bin",
        content_type: BIN,
        bytes: include_bytes!("../assets/avatar-human/ict/lod0.indices.bin"),
    },
    Asset {
        path: "/assets/avatar-human/ict/lod0.morphIndex.bin",
        content_type: BIN,
        bytes: include_bytes!("../assets/avatar-human/ict/lod0.morphIndex.bin"),
    },
    Asset {
        path: "/assets/avatar-human/ict/lod0.morphDelta.bin",
        content_type: BIN,
        bytes: include_bytes!("../assets/avatar-human/ict/lod0.morphDelta.bin"),
    },
    Asset {
        path: "/assets/avatar-human/ict/lod0.morphRanges.json",
        content_type: JSON,
        bytes: include_bytes!("../assets/avatar-human/ict/lod0.morphRanges.json"),
    },
    Asset {
        path: "/assets/avatar-human/ict/lod1.vertices.bin",
        content_type: BIN,
        bytes: include_bytes!("../assets/avatar-human/ict/lod1.vertices.bin"),
    },
    Asset {
        path: "/assets/avatar-human/ict/lod1.indices.bin",
        content_type: BIN,
        bytes: include_bytes!("../assets/avatar-human/ict/lod1.indices.bin"),
    },
    Asset {
        path: "/assets/avatar-human/ict/lod1.morphIndex.bin",
        content_type: BIN,
        bytes: include_bytes!("../assets/avatar-human/ict/lod1.morphIndex.bin"),
    },
    Asset {
        path: "/assets/avatar-human/ict/lod1.morphDelta.bin",
        content_type: BIN,
        bytes: include_bytes!("../assets/avatar-human/ict/lod1.morphDelta.bin"),
    },
    Asset {
        path: "/assets/avatar-human/ict/lod1.morphRanges.json",
        content_type: JSON,
        bytes: include_bytes!("../assets/avatar-human/ict/lod1.morphRanges.json"),
    },
    Asset {
        path: "/assets/avatar-human/ict/lod2.vertices.bin",
        content_type: BIN,
        bytes: include_bytes!("../assets/avatar-human/ict/lod2.vertices.bin"),
    },
    Asset {
        path: "/assets/avatar-human/ict/lod2.indices.bin",
        content_type: BIN,
        bytes: include_bytes!("../assets/avatar-human/ict/lod2.indices.bin"),
    },
    Asset {
        path: "/assets/avatar-human/ict/lod2.morphIndex.bin",
        content_type: BIN,
        bytes: include_bytes!("../assets/avatar-human/ict/lod2.morphIndex.bin"),
    },
    Asset {
        path: "/assets/avatar-human/ict/lod2.morphDelta.bin",
        content_type: BIN,
        bytes: include_bytes!("../assets/avatar-human/ict/lod2.morphDelta.bin"),
    },
    Asset {
        path: "/assets/avatar-human/ict/lod2.morphRanges.json",
        content_type: JSON,
        bytes: include_bytes!("../assets/avatar-human/ict/lod2.morphRanges.json"),
    },
];

pub const CHARACTERS: [&str; 9] = [
    "bean", "cloud", "cube", "droplet", "frog", "heart", "pebble", "star", "triangle",
];
pub const POSES: [&str; 4] = ["idle", "talking", "happy", "thinking"];
pub const HUMAN_MODES: [&str; 3] = ["widget", "widget-mobile", "studio"];
pub const HUMAN_STATES: [&str; 3] = ["connected", "talking", "thinking"];
pub const HUMAN_TIERS: [&str; 3] = ["low", "mid", "high"];

fn asset_for_path(path: &str) -> Option<&'static Asset> {
    ASSETS.iter().find(|asset| asset.path == path)
}

/// URL of the bundled avatar page for a character/pose. Maya and any
/// unknown value route to the MAYA human page (the default); an
/// explicit blob character keeps its blob page. Caller state can
/// never inject into the URL.
pub fn avatar_url(port: u16, character: &str, pose: &str) -> String {
    if !CHARACTERS.contains(&character) {
        return human_url(port, "widget", "connected", "low");
    }
    let pose = if POSES.contains(&pose) { pose } else { "idle" };
    format!(
        "http://127.0.0.1:{port}/assets/avatar-web/index.html?character={character}&pose={pose}"
    )
}

/// URL of the MAYA human bust page. Compact circular widget is the primary
/// layout; studio is the secondary customize/proof modal. Unknown values
/// fall back to widget/connected/low, so caller state cannot inject.
pub fn human_url(port: u16, mode: &str, state: &str, tier: &str) -> String {
    let mode = if HUMAN_MODES.contains(&mode) { mode } else { "widget" };
    let state = if HUMAN_STATES.contains(&state) {
        state
    } else {
        "connected"
    };
    let tier = if HUMAN_TIERS.contains(&tier) { tier } else { "low" };
    format!(
        "http://127.0.0.1:{port}/assets/avatar-human/index.html?mode={mode}&state={state}&tier={tier}"
    )
}

static SERVER_PORT: Mutex<Option<u16>> = Mutex::new(None);

fn ensure_server() -> Result<u16, String> {
    let mut guard = SERVER_PORT
        .lock()
        .map_err(|_| "Avatar server state is unavailable.".to_string())?;
    if let Some(port) = *guard {
        return Ok(port);
    }
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|_| "Could not start the local avatar server.".to_string())?;
    let port = listener
        .local_addr()
        .map_err(|_| "Could not start the local avatar server.".to_string())?
        .port();
    spawn_server(listener);
    *guard = Some(port);
    Ok(port)
}

fn spawn_server(listener: TcpListener) {
    std::thread::Builder::new()
        .name("tara-avatar-web".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                std::thread::spawn(move || handle(stream));
            }
        })
        .ok();
}

fn handle(mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let mut buf = [0u8; 8192];
    let Ok(n) = stream.read(&mut buf) else { return };
    let request = String::from_utf8_lossy(&buf[..n]);
    let mut parts = request.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let path = target.split('?').next().unwrap_or("");
    let asset = if method == "GET" {
        asset_for_path(path)
    } else {
        None
    };
    let response = match asset {
        Some(asset) => format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
             Connection: close\r\n\r\n",
            asset.content_type,
            asset.bytes.len()
        ),
        None => "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\n\
                 Content-Length: 9\r\nConnection: close\r\n\r\nnot found"
            .to_string(),
    };
    if stream.write_all(response.as_bytes()).is_ok()
        && let Some(asset) = asset
    {
        let _ = stream.write_all(asset.bytes);
    }
    let _ = stream.flush();
}

/// Open the integrated Three.js avatar page for the studio's current
/// character and pose in the system browser.
pub fn open(character: &str, pose: &str) -> Result<(), String> {
    let port = ensure_server()?;
    open_url(avatar_url(port, character, pose))
}

/// Open the MAYA human bust page (widget by default) in the system browser.
/// Native wgpu in-app rendering remains the daily-chat path; this is the
/// browser proof surface on the same loopback allowlist.
pub fn open_human(mode: &str, state: &str, tier: &str) -> Result<(), String> {
    let port = ensure_server()?;
    open_url(human_url(port, mode, state, tier))
}

fn open_url(url: String) -> Result<(), String> {
    // Same desktop-environment allowlist as the ChatGPT browser opener:
    // xdg-open gets display/session variables only, nothing inherited blindly.
    const ALLOWED: &[&str] = &[
        "HOME",
        "USER",
        "LOGNAME",
        "PATH",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "XDG_RUNTIME_DIR",
        "XDG_SESSION_TYPE",
        "XDG_CURRENT_DESKTOP",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_DATA_DIRS",
        "DBUS_SESSION_BUS_ADDRESS",
    ];
    std::process::Command::new("xdg-open")
        .env_clear()
        .envs(
            std::env::vars_os()
                .filter(|(key, _)| key.to_str().is_some_and(|key| ALLOWED.contains(&key))),
        )
        .arg(&url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|_| "Could not open the Three.js avatar page in your browser.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn embedded_assets_cover_page_renderer_vendor_and_glbs() {
        let page = asset_for_path("/assets/avatar-web/index.html").unwrap();
        let page = String::from_utf8_lossy(page.bytes);
        assert!(page.contains("Three.js"));
        assert!(page.contains("WebGL fallback"));
        let renderer = asset_for_path("/prototypes/avatar-webgpu/avatar-threejs.js").unwrap();
        let renderer = String::from_utf8_lossy(renderer.bytes);
        assert!(renderer.contains("WebGPURenderer"));
        assert!(renderer.contains("applyAvatarMaterialsAndLighting"));
        assert!(renderer.contains("detectGpuTier"));
        let gpu_tier = asset_for_path("/prototypes/avatar-webgpu/gpu-tier.js").unwrap();
        let gpu_tier = String::from_utf8_lossy(gpu_tier.bytes);
        // Blank-name RTX adapters classify by vendor/architecture.
        assert!(gpu_tier.contains("lovelace"));
        assert!(gpu_tier.contains("classifyAdapter"));
        assert!(!renderer.contains("HemisphereLight"));
        assert!(!renderer.contains("DirectionalLight"));
        let materials = asset_for_path("/prototypes/avatar-webgpu/avatar-materials.js").unwrap();
        let materials = String::from_utf8_lossy(materials.bytes);
        assert!(materials.contains("ACESFilmicToneMapping"));
        assert!(materials.contains("PCFSoftShadowMap"));
        assert!(materials.contains("MeshPhysicalMaterial"));
        assert!(materials.contains("#F4F7FB")); // Cloud pearl
        assert!(materials.contains("#7FB069")); // Bean sage
        for name in CHARACTERS {
            let glb = asset_for_path(&format!("/assets/avatars/{name}.glb")).unwrap();
            assert_eq!(&glb.bytes[..4], b"glTF", "{name} GLB magic");
            assert_eq!(glb.content_type, GLB);
        }
        for path in [
            "/prototypes/avatar-webgpu/vendor/three/build/three.module.js",
            "/prototypes/avatar-webgpu/vendor/three/build/three.webgpu.js",
            "/prototypes/avatar-webgpu/vendor/three/build/three.tsl.js",
            "/prototypes/avatar-webgpu/vendor/three/build/three.core.js",
            "/prototypes/avatar-webgpu/vendor/three/examples/jsm/loaders/GLTFLoader.js",
            "/prototypes/avatar-webgpu/frame-budget.js",
        ] {
            assert!(asset_for_path(path).unwrap().bytes.len() > 1000, "{path}");
        }
    }

    #[test]
    fn embedded_human_assets_cover_maya_bust() {
        let page = asset_for_path("/assets/avatar-human/index.html").unwrap();
        let page = String::from_utf8_lossy(page.bytes);
        assert!(page.contains("MAYA"));
        assert!(page.contains("rendererBadge"));
        assert!(page.contains("three-webgl-fallback"));
        for path in [
            "/assets/avatar-human/agent3/agent3-tsl.js",
            "/assets/avatar-human/agent3/agent3-fix-geometry.js",
            "/assets/avatar-human/agent4/sparse-morphs.js",
            "/assets/avatar-human/ict/manifest.json",
            "/assets/avatar-human/ict/THIRD_PARTY_LICENSES.md",
        ] {
            assert!(asset_for_path(path).unwrap().bytes.len() > 1000, "{path}");
        }
        for lod in 0..3 {
            let verts = asset_for_path(&format!("/assets/avatar-human/ict/lod{lod}.vertices.bin"))
                .unwrap();
            assert_eq!(verts.bytes.len() % 48, 0, "lod{lod} 48B stride");
            assert_eq!(verts.content_type, BIN);
            let ranges =
                asset_for_path(&format!("/assets/avatar-human/ict/lod{lod}.morphRanges.json"))
                    .unwrap();
            assert_eq!(ranges.content_type, JSON);
        }
        assert_eq!(
            asset_for_path("/assets/avatar-human/agent3/skin-lut.png")
                .unwrap()
                .content_type,
            PNG
        );
    }

    #[test]
    fn human_url_sanitizes_mode_state_tier() {
        assert_eq!(
            human_url(1234, "widget", "talking", "low"),
            "http://127.0.0.1:1234/assets/avatar-human/index.html?mode=widget&state=talking&tier=low"
        );
        assert_eq!(
            human_url(1234, "studio&state=evil", "../../etc", "ultra"),
            "http://127.0.0.1:1234/assets/avatar-human/index.html?mode=widget&state=connected&tier=low"
        );
    }

    #[test]
    fn only_allowlisted_paths_exist() {
        for path in [
            "/",
            "/assets/avatars/../avatar-web/index.html",
            "/assets/avatars/bean.glb/extra",
            "/prototypes/avatar-webgpu/avatar-style.js",
            "/etc/passwd",
            "/assets/avatar-web/",
            "/assets/avatar-human/ict/../index.html",
            "/assets/avatar-human/ict/lod9.vertices.bin",
            "",
        ] {
            assert!(asset_for_path(path).is_none(), "{path}");
        }
    }

    #[test]
    fn avatar_url_sanitizes_character_and_pose() {
        assert_eq!(
            avatar_url(1234, "bean", "happy"),
            "http://127.0.0.1:1234/assets/avatar-web/index.html?character=bean&pose=happy"
        );
        // Unknown/Maya route to the MAYA human page, never to Cloud.
        for character in ["bean&pose=evil", "maya", ""] {
            assert_eq!(
                avatar_url(1234, character, "../../etc"),
                "http://127.0.0.1:1234/assets/avatar-human/index.html?mode=widget&state=connected&tier=low"
            );
        }
        // Explicit saved blob characters keep their blob page.
        assert_eq!(
            avatar_url(1234, "cloud", "idle"),
            "http://127.0.0.1:1234/assets/avatar-web/index.html?character=cloud&pose=idle"
        );
    }

    #[test]
    fn loopback_server_serves_page_glb_and_404() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        spawn_server(listener);
        let get = |path: &str| -> String {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            stream
                .write_all(format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").as_bytes())
                .unwrap();
            let mut out = Vec::new();
            stream.read_to_end(&mut out).unwrap();
            String::from_utf8_lossy(&out).into_owned()
        };
        let page = get("/assets/avatar-web/index.html?character=bean&pose=idle");
        assert!(page.starts_with("HTTP/1.1 200 OK"), "{page:.80}");
        assert!(page.contains("text/html"));
        let glb = get("/assets/avatars/cloud.glb");
        assert!(glb.starts_with("HTTP/1.1 200 OK"));
        assert!(glb.contains("model/gltf-binary"));
        let missing = get("/assets/avatars/nope.glb");
        assert!(missing.starts_with("HTTP/1.1 404"), "{missing:.80}");
    }
}
