//! Bounded CPU mesh renderer for our bundled, original GLB pack.
//! Not an arbitrary GLTF loader. All geometry is compiled-in; no filesystem or network IO.
//!
//! Animation contract (Agent4, 2026-12-14): clips `idle` (3.6s eased
//! bob/sway/blink), `talking` (0.9s syllable mouth pulses), `happy` (1.2s
//! hop/squash/smile) and `thinking` (2.8s tilt/gaze), morph order
//! blink/mouthOpen/smile. The generator (scripts/build-avatar-pack.py)
//! samples eased analytic curves densely into LINEAR keys across weights,
//! root rotation/translation/scale and eye-gaze translation channels; this
//! sampler plays all of them. Pose switches crossfade over
//! [`CROSSFADE_MS`] via [`render_transition`]; reduced motion holds
//! [`Pose::frozen_time`] via [`render_frozen`]. The same constants live in
//! prototypes/avatar-webgpu/avatar-animations.js for the Three.js path.
use serde_json::Value;
use std::sync::OnceLock;
pub const NAMES: [&str; 9] = [
    "Pebble", "Cloud", "Bean", "Star", "Droplet", "Cube", "Triangle", "Frog", "Heart",
];
pub const IDS: [&str; 9] = [
    "char_pebble_01",
    "char_cloud_01",
    "char_bean_01",
    "char_star_01",
    "char_droplet_01",
    "char_cube_01",
    "char_triangle_01",
    "char_frog_01",
    "char_heart_01",
];
const ASSETS: [&[u8]; 9] = [
    include_bytes!("../assets/avatars/pebble.glb"),
    include_bytes!("../assets/avatars/cloud.glb"),
    include_bytes!("../assets/avatars/bean.glb"),
    include_bytes!("../assets/avatars/star.glb"),
    include_bytes!("../assets/avatars/droplet.glb"),
    include_bytes!("../assets/avatars/cube.glb"),
    include_bytes!("../assets/avatars/triangle.glb"),
    include_bytes!("../assets/avatars/frog.glb"),
    include_bytes!("../assets/avatars/heart.glb"),
];
/// Provisional v1 visible presets (owner art approval pending), in picker
/// order: Cloud, Bean, Frog, Star. All nine IDs above stay valid; hidden
/// legacy shapes keep rendering/restoring but are not newly selectable.
pub const V1_PRESETS: [usize; 4] = [1, 2, 7, 3];
pub fn is_v1_preset(shape: usize) -> bool {
    V1_PRESETS.contains(&shape)
}
/// Next v1 preset after `shape`; a legacy shape moves to the first preset.
pub fn next_v1_preset(shape: usize) -> usize {
    match V1_PRESETS.iter().position(|preset| *preset == shape) {
        Some(position) => V1_PRESETS[(position + 1) % V1_PRESETS.len()],
        None => V1_PRESETS[0],
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub shape: usize,
    pub color: usize,
}
impl Default for Selection {
    fn default() -> Self {
        Self { shape: 1, color: 0 }
    }
}
impl Selection {
    pub fn from_id(id: &str, color: usize) -> Option<Self> {
        Some(Self {
            shape: IDS.iter().position(|s| *s == id)?,
            color: color.min(crate::profile::COLORS.len() - 1),
        })
    }
    pub fn id(self) -> &'static str {
        IDS[self.shape.min(IDS.len() - 1)]
    }
    pub fn is_v1_preset(self) -> bool {
        is_v1_preset(self.shape)
    }
    /// Default character for a newly created agent. New agents only ever
    /// start on a visible v1 preset; hidden legacy shapes remain valid
    /// solely when restored from a saved selection.
    pub fn default_for_agent(id: usize) -> Self {
        Self {
            shape: V1_PRESETS[id % V1_PRESETS.len()],
            color: (id + 2) % crate::profile::COLORS.len(),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pose {
    #[default]
    Idle,
    Talking,
    Happy,
    Thinking,
}
impl Pose {
    pub const ALL: [Self; 4] = [Self::Idle, Self::Talking, Self::Happy, Self::Thinking];
    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Talking => "talking",
            Self::Happy => "happy",
            Self::Thinking => "thinking",
        }
    }
    /// Authored loop duration of the bundled clip, in seconds.
    pub fn duration(self) -> f32 {
        match self {
            Self::Idle => 3.6,
            Self::Talking => 0.9,
            Self::Happy => 1.2,
            Self::Thinking => 2.8,
        }
    }
    /// Reduced-motion freeze frame: a representative still per pose
    /// (idle mid-breath, talking syllable peak, happy hop apex,
    /// thinking full tilt/gaze).
    pub fn frozen_time(self) -> f32 {
        match self {
            Self::Idle => 0.9,
            Self::Talking => 0.09,
            Self::Happy => 0.3,
            Self::Thinking => 1.26,
        }
    }
}
/// Pose-to-pose crossfade window, shared with the Three.js prototype.
pub const CROSSFADE_MS: u64 = 280;
/// Eased (smoothstep) crossfade weight for `elapsed_ms` since the switch.
pub fn crossfade_weight(elapsed_ms: u64) -> f32 {
    let t = (elapsed_ms as f32 / CROSSFADE_MS as f32).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
type V = [f32; 3];
struct Part {
    vertices: Vec<V>,
    normals: Vec<V>,
    indices: Vec<u16>,
    morph: Vec<Vec<V>>,
    body: bool,
    /// Eye/glint part: receives the clip gaze offset.
    eye: bool,
    color: V,
}
struct Clip {
    times: Vec<f32>,
    weights: Vec<f32>,
    rotations: Vec<f32>,
    translations: Vec<f32>,
    scales: Vec<f32>,
    gazes: Vec<f32>,
}
struct Model {
    parts: Vec<Part>,
    clips: Vec<Clip>,
}
fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
fn number(v: &Value) -> usize {
    v.as_u64().expect("bundled GLB integer") as usize
}
fn parse(data: &[u8]) -> Model {
    assert_eq!(&data[..4], b"glTF");
    assert_eq!(u32_at(data, 4), 2);
    assert_eq!(u32_at(data, 8) as usize, data.len());
    let n = u32_at(data, 12) as usize;
    assert_eq!(&data[16..20], b"JSON");
    let json: Value = serde_json::from_slice(&data[20..20 + n]).expect("bundled GLB JSON");
    let bin = &data[28 + n..];
    assert_eq!(&data[24 + n..28 + n], b"BIN\0");
    let accessor = |id: usize, component: usize| -> (&[u8], usize) {
        let a = &json["accessors"][id];
        assert_eq!(number(&a["componentType"]), component);
        let v = &json["bufferViews"][number(&a["bufferView"])];
        let off = number(&v["byteOffset"]);
        let len = number(&v["byteLength"]);
        (&bin[off..off + len], number(&a["count"]))
    };
    let floats = |id: usize| -> Vec<f32> {
        let (b, _) = accessor(id, 5126);
        b.as_chunks::<4>()
            .0
            .iter()
            .map(|v| f32::from_le_bytes(*v))
            .collect()
    };
    let vecs = |id: usize| -> Vec<V> {
        floats(id)
            .as_chunks::<3>()
            .0
            .iter()
            .map(|v| [v[0], v[1], v[2]])
            .collect()
    };
    let parts = json["meshes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|mesh| {
            let p = &mesh["primitives"][0];
            let vertices = vecs(number(&p["attributes"]["POSITION"]));
            let normals = vecs(number(&p["attributes"]["NORMAL"]));
            let (indices, _) = accessor(number(&p["indices"]), 5123);
            let indices: Vec<u16> = indices
                .as_chunks::<2>()
                .0
                .iter()
                .map(|v| u16::from_le_bytes(*v))
                .collect();
            let morph: Vec<Vec<V>> = p["targets"].as_array().map_or_else(Vec::new, |ts| {
                ts.iter().map(|t| vecs(number(&t["POSITION"]))).collect()
            });
            let material = &json["materials"][number(&p["material"])];
            let rgb = material["pbrMetallicRoughness"]["baseColorFactor"]
                .as_array()
                .unwrap();
            let color = [
                rgb[0].as_f64().unwrap() as f32,
                rgb[1].as_f64().unwrap() as f32,
                rgb[2].as_f64().unwrap() as f32,
            ];
            assert_eq!(vertices.len(), normals.len());
            assert!(indices.iter().all(|i| (*i as usize) < vertices.len()));
            assert!(
                morph.is_empty()
                    || morph.len() == 3 && morph.iter().all(|m| m.len() == vertices.len())
            );
            let mesh_name = mesh["name"].as_str().unwrap_or("");
            Part {
                vertices,
                normals,
                indices,
                morph,
                body: material["name"] == "body",
                eye: mesh_name.starts_with("eye_") || mesh_name.starts_with("glint_"),
                color,
            }
        })
        .collect();
    let node_names: Vec<&str> = json["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["name"].as_str().unwrap_or(""))
        .collect();
    let clips = Pose::ALL
        .iter()
        .map(|pose| {
            let a = json["animations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|a| a["name"] == pose.name())
                .unwrap();
            let samplers = a["samplers"].as_array().unwrap();
            // Resolve channels by target node/path instead of assuming
            // sampler order: weights, root TRS, and eye gaze translation.
            let mut times = Vec::new();
            let mut weights = Vec::new();
            let mut rotations = Vec::new();
            let mut translations = Vec::new();
            let mut scales = Vec::new();
            let mut gazes = Vec::new();
            for channel in a["channels"].as_array().unwrap() {
                let sampler = &samplers[number(&channel["sampler"])];
                let node = node_names[number(&channel["target"]["node"])];
                let path = channel["target"]["path"].as_str().unwrap_or("");
                if times.is_empty() {
                    times = floats(number(&sampler["input"]));
                }
                let output = floats(number(&sampler["output"]));
                match (node, path) {
                    (_, "weights") if weights.is_empty() => weights = output,
                    ("root", "rotation") => rotations = output,
                    ("root", "translation") => translations = output,
                    ("root", "scale") => scales = output,
                    (eye, "translation") if eye.starts_with("eye_") && gazes.is_empty() => {
                        gazes = output
                    }
                    _ => {}
                }
            }
            assert!(times.len() >= 2 && times.windows(2).all(|w| w[0] < w[1]));
            assert!(
                (times.last().unwrap() - pose.duration()).abs() < 0.001,
                "{} clip duration {} != contract {}",
                pose.name(),
                times.last().unwrap(),
                pose.duration()
            );
            assert_eq!(weights.len(), times.len() * 3);
            assert_eq!(rotations.len(), times.len() * 4);
            assert_eq!(translations.len(), times.len() * 3);
            assert_eq!(scales.len(), times.len() * 3);
            assert_eq!(gazes.len(), times.len() * 3);
            Clip {
                times,
                weights,
                rotations,
                translations,
                scales,
                gazes,
            }
        })
        .collect();
    Model { parts, clips }
}
fn models() -> &'static [Model] {
    static M: OnceLock<Vec<Model>> = OnceLock::new();
    M.get_or_init(|| ASSETS.iter().map(|a| parse(a)).collect())
}
/// One sampled animation frame: morph weights plus root transform and
/// eye-gaze offset, all interpolated from the clip's eased keys.
#[derive(Clone, Copy)]
struct Sample {
    weights: V,
    rotation: [f32; 4],
    translation: V,
    scale: V,
    gaze: V,
}
fn sample(clip: &Clip, time: f32) -> Sample {
    let t = time.rem_euclid(*clip.times.last().unwrap());
    let i = clip
        .times
        .partition_point(|x| *x <= t)
        .saturating_sub(1)
        .min(clip.times.len() - 2);
    let f = (t - clip.times[i]) / (clip.times[i + 1] - clip.times[i]);
    let mix = |a: f32, b: f32| a + (b - a) * f;
    let vec3 = |data: &[f32]| -> V {
        std::array::from_fn(|j| mix(data[i * 3 + j], data[(i + 1) * 3 + j]))
    };
    // Dense keys make nlerp indistinguishable from slerp here.
    let mut rotation: [f32; 4] =
        std::array::from_fn(|j| mix(clip.rotations[i * 4 + j], clip.rotations[(i + 1) * 4 + j]));
    let length = rotation.iter().map(|v| v * v).sum::<f32>().sqrt();
    if length > 0. {
        rotation.iter_mut().for_each(|v| *v /= length);
    }
    Sample {
        weights: vec3(&clip.weights),
        rotation,
        translation: vec3(&clip.translations),
        scale: vec3(&clip.scales),
        gaze: vec3(&clip.gazes),
    }
}
fn blend(a: Sample, b: Sample, weight: f32) -> Sample {
    if weight <= 0. {
        return a;
    }
    if weight >= 1. {
        return b;
    }
    let mix = |x: f32, y: f32| x + (y - x) * weight;
    let vec3 = |x: V, y: V| -> V { std::array::from_fn(|j| mix(x[j], y[j])) };
    // Shortest-path nlerp for the crossfade rotation.
    let sign = if a
        .rotation
        .iter()
        .zip(b.rotation)
        .map(|(x, y)| x * y)
        .sum::<f32>()
        < 0.
    {
        -1.
    } else {
        1.
    };
    let mut rotation: [f32; 4] = std::array::from_fn(|j| mix(a.rotation[j], sign * b.rotation[j]));
    let length = rotation.iter().map(|v| v * v).sum::<f32>().sqrt();
    if length > 0. {
        rotation.iter_mut().for_each(|v| *v /= length);
    }
    Sample {
        weights: vec3(a.weights, b.weights),
        rotation,
        translation: vec3(a.translation, b.translation),
        scale: vec3(a.scale, b.scale),
        gaze: vec3(a.gaze, b.gaze),
    }
}
fn rotate_quat(v: V, q: [f32; 4]) -> V {
    // v + 2 * cross(q.xyz, cross(q.xyz, v) + q.w * v)
    let u = [q[0], q[1], q[2]];
    let cross = |a: V, b: V| -> V {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let inner = cross(u, v);
    let inner = [
        inner[0] + q[3] * v[0],
        inner[1] + q[3] * v[1],
        inner[2] + q[3] * v[2],
    ];
    let outer = cross(u, inner);
    [
        v[0] + 2. * outer[0],
        v[1] + 2. * outer[1],
        v[2] + 2. * outer[2],
    ]
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[derive(Clone, Copy)]
struct Screen {
    x: f32,
    y: f32,
    z: f32,
    rgb: V,
}
fn edge(a: Screen, b: Screen, x: f32, y: f32) -> f32 {
    (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x)
}
pub fn render(selection: Selection, pose: Pose, time: f32, size: u32) -> Vec<u8> {
    let model = &models()[selection.shape.min(NAMES.len() - 1)];
    render_sample(selection, sample(&model.clips[pose as usize], time), size)
}
/// Crossfade render for a pose switch `elapsed_ms` ago: blends the two
/// clips' sampled frames with the eased [`CROSSFADE_MS`] weight. At or
/// past the window this is exactly `render(selection, to, to_time, size)`.
pub fn render_transition(
    selection: Selection,
    from: Pose,
    to: Pose,
    from_time: f32,
    to_time: f32,
    elapsed_ms: u64,
    size: u32,
) -> Vec<u8> {
    let model = &models()[selection.shape.min(NAMES.len() - 1)];
    let frame = blend(
        sample(&model.clips[from as usize], from_time),
        sample(&model.clips[to as usize], to_time),
        crossfade_weight(elapsed_ms),
    );
    render_sample(selection, frame, size)
}
/// Reduced-motion still: the pose's representative frozen frame.
pub fn render_frozen(selection: Selection, pose: Pose, size: u32) -> Vec<u8> {
    render(selection, pose, pose.frozen_time(), size)
}
fn render_sample(selection: Selection, frame: Sample, size: u32) -> Vec<u8> {
    let size = size.clamp(32, 256) as usize;
    let mut rgba = vec![0; size * size * 4];
    let mut depth = vec![f32::NEG_INFINITY; size * size];
    let model = &models()[selection.shape.min(NAMES.len() - 1)];
    let scale = size as f32 * 0.42;
    let center = size as f32 * 0.5;
    let color = crate::profile::COLORS[selection.color.min(crate::profile::COLORS.len() - 1)]
        .map(|v| v as f32 / 255.);
    for part in &model.parts {
        let base = if part.body { color } else { part.color };
        let vertices: Vec<Screen> = part
            .vertices
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mut v = *p;
                for (j, delta) in part.morph.iter().enumerate() {
                    for (axis, value) in v.iter_mut().enumerate() {
                        *value += delta[i][axis] * frame.weights[j];
                    }
                }
                if part.eye {
                    for axis in 0..3 {
                        v[axis] += frame.gaze[axis];
                    }
                }
                for axis in 0..3 {
                    v[axis] *= frame.scale[axis];
                }
                let rotated = rotate_quat(v, frame.rotation);
                let v = [
                    rotated[0] + frame.translation[0],
                    rotated[1] + frame.translation[1],
                    rotated[2] + frame.translation[2],
                ];
                let scaled_normal = [
                    part.normals[i][0] * frame.scale[0],
                    part.normals[i][1] * frame.scale[1],
                    part.normals[i][2] * frame.scale[2],
                ];
                let normal = rotate_quat(scaled_normal, frame.rotation);
                let normal_length = dot(normal, normal).sqrt().max(0.0001);
                let normal = normal.map(|value| value / normal_length);
                let diffuse = dot(normal, [-0.42, 0.63, 0.65]).max(0.);
                let rim = (1. - normal[2].abs()).powi(2) * 0.10;
                let spec =
                    dot(normal, [-0.23, 0.31, 0.92])
                        .max(0.)
                        .powi(if part.body { 28 } else { 45 })
                        * if part.body { 0.13 } else { 0.40 };
                let rgb = base
                    .map(|c| ((c * (0.46 + 0.64 * diffuse + rim) + spec) * 255.).clamp(0., 255.));
                Screen {
                    x: center + v[0] * scale,
                    y: center - v[1] * scale,
                    z: v[2],
                    rgb,
                }
            })
            .collect();
        for tri in part.indices.as_chunks::<3>().0 {
            let (a, b, c) = (
                vertices[tri[0] as usize],
                vertices[tri[1] as usize],
                vertices[tri[2] as usize],
            );
            let area = edge(a, b, c.x, c.y);
            if area.abs() < 0.0001 {
                continue;
            }
            let lo_x = a.x.min(b.x).min(c.x).floor().max(0.) as usize;
            let hi_x = a.x.max(b.x).max(c.x).ceil().min((size - 1) as f32) as usize;
            let lo_y = a.y.min(b.y).min(c.y).floor().max(0.) as usize;
            let hi_y = a.y.max(b.y).max(c.y).ceil().min((size - 1) as f32) as usize;
            if lo_x > hi_x || lo_y > hi_y {
                continue;
            }
            for y in lo_y..=hi_y {
                for x in lo_x..=hi_x {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let w0 = edge(b, c, px, py) / area;
                    let w1 = edge(c, a, px, py) / area;
                    let w2 = 1. - w0 - w1;
                    if w0 < 0. || w1 < 0. || w2 < 0. {
                        continue;
                    }
                    let z = a.z * w0 + b.z * w1 + c.z * w2;
                    let index = y * size + x;
                    if z <= depth[index] {
                        continue;
                    }
                    depth[index] = z;
                    for k in 0..3 {
                        rgba[index * 4 + k] = (a.rgb[k] * w0 + b.rgb[k] * w1 + c.rgb[k] * w2) as u8;
                    }
                    rgba[index * 4 + 3] = 255;
                }
            }
        }
    }
    rgba
}
pub fn still(selection: Selection) -> Vec<u8> {
    render_frozen(selection, Pose::Idle, crate::profile::SIZE)
}
pub fn thumbnails() -> &'static [rune::Pixels] {
    static THUMBS: OnceLock<Vec<rune::Pixels>> = OnceLock::new();
    THUMBS.get_or_init(|| {
        NAMES
            .iter()
            .enumerate()
            .map(|(shape, _)| {
                let size = 128;
                let bytes = render(
                    Selection {
                        shape,
                        color: (shape + 1) % crate::profile::COLORS.len(),
                    },
                    Pose::Idle,
                    Pose::Idle.frozen_time(),
                    size,
                );
                rune::Pixels::from_rgba(size, size, bytes)
            })
            .collect()
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_geometry_and_animation_contract() {
        for (i, model) in models().iter().enumerate() {
            assert!(ASSETS[i].len() < 2 * 1024 * 1024);
            assert!(model.parts.len() >= 7);
            assert!(model.parts.iter().all(|p| !p.indices.is_empty()));
            let s = Selection { shape: i, color: 2 };
            let a = render(s, Pose::Idle, 0., 128);
            let b = render(s, Pose::Idle, 1.68, 128);
            let c = render(s, Pose::Talking, 0.43, 128);
            assert_ne!(a, b);
            assert_ne!(a, c);
            assert!(a.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
            assert_eq!(a[3], 0);
            assert_eq!(Selection::from_id(s.id(), 2), Some(s));
        }
        assert_eq!(thumbnails().len(), 9);
    }
    #[test]
    fn v1_presets_are_cloud_bean_frog_star_and_legacy_ids_stay_valid() {
        let names: Vec<&str> = V1_PRESETS.iter().map(|shape| NAMES[*shape]).collect();
        assert_eq!(names, ["Cloud", "Bean", "Frog", "Star"]);
        assert!(Selection::default().is_v1_preset());
        assert_eq!(NAMES[Selection::default().shape], "Cloud");
        // Every saved ID, including hidden legacy Heart, still resolves.
        for (shape, id) in IDS.iter().enumerate() {
            assert_eq!(
                Selection::from_id(id, 0).map(|selection| selection.shape),
                Some(shape)
            );
        }
        let heart = Selection::from_id("char_heart_01", 2).unwrap();
        assert!(!heart.is_v1_preset());
        // Variation cycling never lands outside the v1 set.
        let mut shape = heart.shape;
        for _ in 0..8 {
            shape = next_v1_preset(shape);
            assert!(is_v1_preset(shape));
        }
        assert_eq!(next_v1_preset(heart.shape), V1_PRESETS[0]);
    }

    #[test]
    fn new_agent_defaults_select_only_v1_presets_across_ids() {
        // New agents must never default to a hidden legacy shape, for any id.
        let mut seen = std::collections::BTreeSet::new();
        for id in 0..64usize {
            let selection = Selection::default_for_agent(id);
            assert!(
                selection.is_v1_preset(),
                "agent id {id} defaulted to hidden shape {}",
                NAMES[selection.shape]
            );
            assert!(selection.color < crate::profile::COLORS.len());
            seen.insert(selection.shape);
        }
        // Defaults still vary across agents: all four presets are used.
        assert_eq!(seen.len(), V1_PRESETS.len());
        // Restoring a saved legacy selection is unchanged by the default rule.
        let heart = Selection::from_id("char_heart_01", 2).unwrap();
        assert_eq!(heart.shape, 8);
        assert_eq!(heart.id(), "char_heart_01");
    }
    #[test]
    fn eased_clip_contract_timings_and_motion() {
        // Every bundled character carries the same clip contract.
        for model in models() {
            for pose in Pose::ALL {
                let clip = &model.clips[pose as usize];
                assert!((clip.times.last().unwrap() - pose.duration()).abs() < 0.001);
                assert!(clip.times.len() >= 31, "{} keys", pose.name());
                // Seamless loop: last key equals first key.
                for j in 0..3 {
                    assert!(
                        (clip.weights[j] - clip.weights[clip.weights.len() - 3 + j]).abs() < 1e-6
                    );
                }
            }
        }
        let model = &models()[1]; // Cloud
        let at = |pose: Pose, time: f32| sample(&model.clips[pose as usize], time);
        // Idle: bob peaks near 0.9s, blink closes near 2.66s, mouth shut.
        assert!(at(Pose::Idle, 0.9).translation[1] > 0.025);
        assert!(at(Pose::Idle, 2.66).weights[0] > 0.7);
        assert!(at(Pose::Idle, 0.9).weights[0] < 0.05);
        assert!(at(Pose::Idle, 0.9).weights[1] < 0.05);
        // Talking: syllable mouth peaks with dips between, inside 0.9s.
        assert!(at(Pose::Talking, 0.09).weights[1] > 0.8);
        assert!(at(Pose::Talking, 0.20).weights[1] < 0.25);
        assert!(at(Pose::Talking, 0.49).weights[1] > 0.65);
        // Happy: squash on landing (t=0), hop + stretch + smile at apex.
        assert!(at(Pose::Happy, 0.).scale[1] < 0.9);
        let apex = at(Pose::Happy, Pose::Happy.frozen_time());
        assert!(apex.translation[1] > 0.15 && apex.scale[1] > 1.05);
        assert!(apex.weights[2] > 0.8);
        // Thinking: tilt (roll/yaw quaternion) plus up-side gaze held.
        let think = at(Pose::Thinking, Pose::Thinking.frozen_time());
        assert!(think.gaze[0] > 0.04 && think.gaze[1] > 0.025);
        assert!(think.rotation[1].abs() > 0.1 && think.rotation[2].abs() > 0.05);
        assert!(at(Pose::Thinking, 0.).gaze[0].abs() < 0.001);
    }
    #[test]
    fn crossfade_280ms_and_reduced_motion_freeze() {
        assert_eq!(CROSSFADE_MS, 280);
        assert_eq!(crossfade_weight(0), 0.);
        assert_eq!(crossfade_weight(140), 0.5);
        assert_eq!(crossfade_weight(280), 1.);
        assert_eq!(crossfade_weight(10_000), 1.);
        let s = Selection { shape: 1, color: 2 };
        let from = render(s, Pose::Idle, 0.9, 128);
        let to = render(s, Pose::Happy, 0.3, 128);
        assert_eq!(
            render_transition(s, Pose::Idle, Pose::Happy, 0.9, 0.3, 0, 128),
            from
        );
        assert_eq!(
            render_transition(s, Pose::Idle, Pose::Happy, 0.9, 0.3, 280, 128),
            to
        );
        let mid = render_transition(s, Pose::Idle, Pose::Happy, 0.9, 0.3, 140, 128);
        assert_ne!(mid, from);
        assert_ne!(mid, to);
        // Frozen stills are deterministic and pose-distinct.
        let stills: Vec<Vec<u8>> = Pose::ALL
            .iter()
            .map(|pose| render_frozen(s, *pose, 128))
            .collect();
        for (i, a) in stills.iter().enumerate() {
            assert_eq!(*a, render_frozen(s, Pose::ALL[i], 128));
            for b in &stills[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }
}
