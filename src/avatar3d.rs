//! Bounded CPU mesh renderer for our bundled, original GLB pack.
//! Not an arbitrary GLTF loader. All geometry is compiled-in; no filesystem or network IO.
use serde_json::Value;
use std::sync::OnceLock;
pub const NAMES: [&str; 10] = [
    "Pebble", "Cloud", "Bean", "Star", "Droplet", "Cube", "Triangle", "Frog", "Heart", "Maya",
];
pub const IDS: [&str; 10] = [
    "char_pebble_01",
    "char_cloud_01",
    "char_bean_01",
    "char_star_01",
    "char_droplet_01",
    "char_cube_01",
    "char_triangle_01",
    "char_frog_01",
    "char_heart_01",
    "char_maya_01",
];
const ASSETS: [&[u8]; 10] = [
    include_bytes!("../assets/avatars/pebble.glb"),
    include_bytes!("../assets/avatars/cloud.glb"),
    include_bytes!("../assets/avatars/bean.glb"),
    include_bytes!("../assets/avatars/star.glb"),
    include_bytes!("../assets/avatars/droplet.glb"),
    include_bytes!("../assets/avatars/cube.glb"),
    include_bytes!("../assets/avatars/triangle.glb"),
    include_bytes!("../assets/avatars/frog.glb"),
    include_bytes!("../assets/avatars/heart.glb"),
    include_bytes!("../assets/avatars/maya.glb"),
];
/// Provisional v1 visible presets (owner art approval pending), in picker
/// order: Cloud, Bean, Frog, Star, Maya. Existing IDs stay valid; hidden
/// legacy shapes keep rendering/restoring but are not newly selectable.
pub const MAYA: usize = 9;
pub const V1_PRESETS: [usize; 5] = [1, 2, 7, 3, MAYA];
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
    pub const fn maya() -> Self {
        Self {
            shape: MAYA,
            color: 6,
        }
    }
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
            // Preserve the pre-Maya assignment order for newly created side agents.
            // Maya is opt-in for them, and the primary has its own default.
            shape: [1, 2, 7, 3][id % 4],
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
}
type V = [f32; 3];
struct Part {
    vertices: Vec<V>,
    normals: Vec<V>,
    indices: Vec<u16>,
    morph: Vec<Vec<V>>,
    body: bool,
    material_name: String,
    color: V,
    vertex_colors: Option<Vec<V>>,
}
struct Clip {
    times: Vec<f32>,
    weights: Vec<f32>,
    rotations: Vec<f32>,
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
            let vertex_colors = p["attributes"]["COLOR_0"]
                .as_u64()
                .map(|id| vecs(id as usize));
            assert!(
                vertex_colors
                    .as_ref()
                    .is_none_or(|c| c.len() == vertices.len())
            );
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
            Part {
                vertices,
                normals,
                indices,
                morph,
                body: material["name"] == "body",
                material_name: material["name"].as_str().unwrap_or("").to_owned(),
                color,
                vertex_colors,
            }
        })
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
            let samplers = &a["samplers"];
            let times = floats(number(&samplers[0]["input"]));
            let weights = floats(number(&samplers[0]["output"]));
            let rotations = floats(number(&samplers[1]["output"]));
            assert!(times.len() >= 2 && times.windows(2).all(|w| w[0] < w[1]));
            assert_eq!(weights.len(), times.len() * 3);
            assert_eq!(rotations.len(), times.len() * 4);
            Clip {
                times,
                weights,
                rotations,
            }
        })
        .collect();
    Model { parts, clips }
}
fn models() -> &'static [Model] {
    static M: OnceLock<Vec<Model>> = OnceLock::new();
    M.get_or_init(|| ASSETS.iter().map(|a| parse(a)).collect())
}
fn maya_model(studio: bool) -> &'static Model {
    static STUDIO: OnceLock<Model> = OnceLock::new();
    if studio {
        STUDIO.get_or_init(|| parse(include_bytes!("../assets/avatars/maya-studio.glb")))
    } else {
        &models()[MAYA]
    }
}

/// Packed vertex contract for the native wgpu renderer: position, normal,
/// tinted color, material kind, and three local morph deltas (76B stride).
pub fn maya_gpu_mesh(studio: bool) -> (Vec<f32>, Vec<u32>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for part in &maya_model(studio).parts {
        let offset = (vertices.len() / 19) as u32;
        let kind = if part.material_name == "skin" {
            1.
        } else if part.material_name.starts_with("hair") {
            2.
        } else {
            0.
        };
        for (i, pos) in part.vertices.iter().enumerate() {
            vertices.extend(pos);
            vertices.extend(part.normals[i]);
            let tint = part.vertex_colors.as_ref().map_or([1.; 3], |c| c[i]);
            vertices.extend((0..3).map(|k| part.color[k] * tint[k]));
            vertices.push(kind);
            for j in 0..3 {
                vertices.extend(part.morph.get(j).map_or([0.; 3], |m| m[i]));
            }
        }
        indices.extend(part.indices.iter().map(|i| offset + *i as u32));
    }
    (vertices, indices)
}
fn sample(clip: &Clip, time: f32) -> (V, f32) {
    let t = time.rem_euclid(*clip.times.last().unwrap());
    let i = clip
        .times
        .partition_point(|x| *x <= t)
        .saturating_sub(1)
        .min(clip.times.len() - 2);
    let f = (t - clip.times[i]) / (clip.times[i + 1] - clip.times[i]);
    let mix = |a: f32, b: f32| a + (b - a) * f;
    let w = std::array::from_fn(|j| mix(clip.weights[i * 3 + j], clip.weights[(i + 1) * 3 + j]));
    let y = mix(clip.rotations[i * 4 + 1], clip.rotations[(i + 1) * 4 + 1]);
    let z = mix(clip.rotations[i * 4 + 3], clip.rotations[(i + 1) * 4 + 3]);
    (w, 2. * y.atan2(z))
}
fn rotate(v: V, s: f32, c: f32) -> V {
    [c * v[0] + s * v[2], v[1], -s * v[0] + c * v[2]]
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
    let size = size.clamp(32, 256) as usize;
    let mut rgba = vec![0; size * size * 4];
    let mut depth = vec![f32::NEG_INFINITY; size * size];
    let model = if selection.shape == MAYA {
        maya_model(size >= 192)
    } else {
        &models()[selection.shape.min(NAMES.len() - 1)]
    };
    let (weights, yaw) = sample(&model.clips[pose as usize], time);
    let (sin, cos) = yaw.sin_cos();
    let scale = size as f32 * 0.42;
    let center = size as f32 * 0.5;
    let bob = (time * std::f32::consts::TAU / 4.).sin() * 0.025;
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
                        *value += delta[i][axis] * weights[j];
                    }
                }
                let v = rotate(v, sin, cos);
                let normal = rotate(part.normals[i], sin, cos);
                let diffuse = dot(normal, [-0.42, 0.63, 0.65]).max(0.);
                let rim = (1. - normal[2].abs()).powi(2) * 0.10;
                let spec =
                    dot(normal, [-0.23, 0.31, 0.92])
                        .max(0.)
                        .powi(if part.body { 28 } else { 45 })
                        * if selection.shape == MAYA {
                            0.08
                        } else if part.body {
                            0.13
                        } else {
                            0.40
                        };
                let tint = part
                    .vertex_colors
                    .as_ref()
                    .map_or([1.0; 3], |colors| colors[i]);
                let rgb = std::array::from_fn(|k| {
                    let value = if selection.shape == MAYA {
                        let key = dot(normal, [-0.42, 0.55, 0.72]).max(0.);
                        let fill = dot(normal, [0.60, 0.18, 0.78]).max(0.);
                        let skin = part.material_name == "skin";
                        let hair = part.material_name.starts_with("hair");
                        let wrap = if skin {
                            (dot(normal, [-0.42, 0.55, 0.72]) + 0.28).max(0.) / 1.28
                        } else {
                            key
                        };
                        let edge = (1. - normal[2].abs()).powi(3);
                        let ambient = if hair { 0.66 } else { 0.45 };
                        let lit = base[k] * tint[k] * (ambient + 0.55 * wrap + 0.19 * fill);
                        let cool = [0.07, 0.025, 0.13][k] * edge;
                        let shine = if hair {
                            dot(normal, [-0.20, 0.65, 0.73]).max(0.).powi(14) * 0.10
                        } else {
                            spec * 0.45
                        };
                        lit + cool
                            + shine
                            + if skin {
                                [0.035, 0.005, 0.0][k] * (1. - key)
                            } else {
                                0.
                            }
                    } else {
                        base[k] * tint[k] * (0.46 + 0.64 * diffuse + rim) + spec
                    };
                    (value * 255.).clamp(0., 255.)
                });
                Screen {
                    x: center + v[0] * scale,
                    y: center - (v[1] + bob) * scale,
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
                    if selection.shape == MAYA
                        && ((px - center).powi(2) + (py - center).powi(2)) > center.powi(2)
                    {
                        continue;
                    }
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
    render(selection, Pose::Idle, 0., crate::profile::SIZE)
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
                    0.,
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
    fn maya_lods_and_gpu_vertex_contract() {
        for studio in [false, true] {
            let (v, i) = maya_gpu_mesh(studio);
            assert_eq!(v.len() % 19, 0);
            assert_eq!(i.len() % 3, 0);
            assert!(v.iter().all(|x| x.is_finite()));
            assert!(i.iter().all(|x| (*x as usize) < v.len() / 19));
            assert!(v.chunks_exact(19).any(|x| x[10..].iter().any(|m| *m != 0.)));
        }
        assert!(maya_gpu_mesh(true).1.len() > maya_gpu_mesh(false).1.len());
        let a = render(Selection::maya(), Pose::Idle, 0., 224);
        assert_eq!(a.len(), 224 * 224 * 4);
        assert!(a.chunks_exact(4).any(|p| p[3] == 255));
    }
    #[test]
    fn bundled_geometry_and_animation_contract() {
        for (i, model) in models().iter().enumerate() {
            assert!(ASSETS[i].len() < 3 * 1024 * 1024);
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
        assert_eq!(thumbnails().len(), NAMES.len());
    }
    #[test]
    fn v1_presets_include_maya_and_legacy_ids_stay_valid() {
        let names: Vec<&str> = V1_PRESETS.iter().map(|shape| NAMES[*shape]).collect();
        assert_eq!(names, ["Cloud", "Bean", "Frog", "Star", "Maya"]);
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
        // Side-agent defaults retain their original four-character distribution.
        assert_eq!(seen, [1, 2, 3, 7].into_iter().collect());
        // Restoring a saved legacy selection is unchanged by the default rule.
        let heart = Selection::from_id("char_heart_01", 2).unwrap();
        assert_eq!(heart.shape, 8);
        assert_eq!(heart.id(), "char_heart_01");
    }
}
