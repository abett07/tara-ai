//! Independent textured GLB avatar path. No previous ICT/hair/renderer dependencies.
use rune::{
    compose::{Compositor, DeviceKey, Frame},
    wgpu as w,
};
use serde_json::Value;
use std::{collections::HashMap, path::PathBuf, sync::OnceLock};
const SLOT: u32 = 0x4d415942;
fn path() -> PathBuf {
    std::env::var_os("TARA_MAYA_ASSET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from("/run/media/gypsy/frr/tara-build/maya-cleanroom/runtime-assets")
        })
        .join("Maya_compact.glb")
}
pub fn enabled() -> bool {
    static READY: OnceLock<bool> = OnceLock::new();
    *READY.get_or_init(|| path().is_file())
}
pub fn primary(s: &crate::app::State) -> bool {
    enabled()
        && s.active_bot_id() == 0
        && s.profile
            .character
            .is_some_and(|c| c.id() == "char_star_01")
}
pub fn widget(s: &crate::app::State, size: f32) -> rune::El {
    rune::el()
        .size(size, size)
        .radius(size / 2.)
        .a11y_hidden()
        .child(
            rune::el().size(size, size).radius(size / 2.).pixels_fit(
                s.profile
                    .pixels
                    .as_ref()
                    .unwrap_or_else(|| crate::profile::default_avatar()),
                rune::SurfaceFit::Fit,
            ),
        )
        .child(
            rune::el()
                .size(size, size)
                .radius(size / 2.)
                .absolute(0., 0.)
                .effect(SLOT)
                .effect_data(s.maya_runtime_frame()),
        )
}
fn bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|v| v.to_le_bytes()).collect()
}
fn u32at(b: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(p..p + 4)?.try_into().ok()?))
}
struct Model {
    vertex: Vec<f32>,
    index: Vec<u32>,
    images: Vec<image::RgbaImage>,
}
impl Model {
    fn read() -> Option<Self> {
        let b = std::fs::read(path()).ok()?;
        Self::parse(&b)
    }
    fn parse(b: &[u8]) -> Option<Self> {
        if b.get(..4)? != b"glTF" || u32at(b, 4)? != 2 || u32at(b, 8)? as usize != b.len() {
            return None;
        }
        let jlen = u32at(b, 12)? as usize;
        let doc: Value = serde_json::from_slice(b.get(20..20 + jlen)?).ok()?;
        let bin = b.get(28 + jlen..)?;
        let num = |v: &Value| v.as_u64().and_then(|n| usize::try_from(n).ok());
        let view = |i: usize| -> Option<&[u8]> {
            let v = doc["bufferViews"].get(i)?;
            let o = num(&v["byteOffset"]).unwrap_or(0);
            let n = num(&v["byteLength"])?;
            bin.get(o..o.checked_add(n)?)
        };
        let acc = |id: usize, kind: u64, width: usize| -> Option<(&[u8], usize)> {
            let a = doc["accessors"].get(id)?;
            if a["componentType"].as_u64()? != kind {
                return None;
            }
            let count = num(&a["count"])?;
            let off = num(&a["byteOffset"]).unwrap_or(0);
            let v = view(num(&a["bufferView"])?)?;
            Some((
                v.get(off..off.checked_add(count.checked_mul(width)?)?)?,
                count,
            ))
        };
        let p = &doc["meshes"][0]["primitives"][0];
        let a = &p["attributes"];
        let (pos, n) = acc(num(&a["POSITION"])?, 5126, 12)?;
        let (norm, nn) = acc(num(&a["NORMAL"])?, 5126, 12)?;
        let (uv, nu) = acc(num(&a["TEXCOORD_0"])?, 5126, 8)?;
        let (weights, nw) = acc(num(&a["WEIGHTS_0"])?, 5126, 16)?;
        if n != nn || n != nu || n != nw || n > 200000 {
            return None;
        }
        let f = |b: &[u8], i: usize| f32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let mut vertex = Vec::with_capacity(n * 9);
        for i in 0..n {
            for k in 0..3 {
                vertex.push(f(pos, i * 12 + k * 4));
            }
            for k in 0..3 {
                vertex.push(f(norm, i * 12 + k * 4));
            }
            for k in 0..2 {
                vertex.push(f(uv, i * 8 + k * 4));
            }
            vertex.push(f(weights, i * 16 + 4));
        }
        if vertex.iter().any(|v| !v.is_finite()) {
            return None;
        }
        let (ix, count) = acc(num(&p["indices"])?, 5125, 4)?;
        if count > 600000 || count % 3 != 0 {
            return None;
        }
        let index: Vec<_> = ix
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        if index.iter().any(|&i| i as usize >= n) {
            return None;
        }
        let mut images = Vec::new();
        for i in 0..3 {
            let img = doc["images"].get(i)?;
            let b = view(num(&img["bufferView"])?)?;
            let decoded = image::load_from_memory(b).ok()?.to_rgba8();
            if decoded.width() > 4096 || decoded.height() > 4096 {
                return None;
            }
            images.push(decoded);
        }
        Some(Self {
            vertex,
            index,
            images,
        })
    }
}
struct Engine {
    verts: w::Buffer,
    indices: w::Buffer,
    count: u32,
    uniform: w::Buffer,
    mesh: w::RenderPipeline,
    mesh_group: w::BindGroup,
    view: w::TextureView,
    depth: w::TextureView,
    paint_shader: w::ShaderModule,
    paint_layout: w::BindGroupLayout,
    paint_group: w::BindGroup,
    pipelines: HashMap<w::TextureFormat, w::RenderPipeline>,
}
impl Engine {
    fn new(d: &w::Device, q: &w::Queue, model: Model) -> Self {
        let buffer = |b: &[u8], usage| {
            let x = d.create_buffer(&w::BufferDescriptor {
                label: None,
                size: b.len() as u64,
                usage: usage | w::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            q.write_buffer(&x, 0, b);
            x
        };
        let verts = buffer(&bytes(&model.vertex), w::BufferUsages::VERTEX);
        let indices = buffer(
            &model
                .index
                .iter()
                .flat_map(|x| x.to_le_bytes())
                .collect::<Vec<_>>(),
            w::BufferUsages::INDEX,
        );
        let uniform = buffer(&[0; 16], w::BufferUsages::UNIFORM);
        let images: Vec<_> = model
            .images
            .iter()
            .enumerate()
            .map(|(i, img)| {
                let size = w::Extent3d {
                    width: img.width(),
                    height: img.height(),
                    depth_or_array_layers: 1,
                };
                let texture = d.create_texture(&w::TextureDescriptor {
                    label: None,
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: w::TextureDimension::D2,
                    format: if i == 0 {
                        w::TextureFormat::Rgba8UnormSrgb
                    } else {
                        w::TextureFormat::Rgba8Unorm
                    },
                    usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                q.write_texture(
                    w::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: 0,
                        origin: w::Origin3d::ZERO,
                        aspect: w::TextureAspect::All,
                    },
                    img.as_raw(),
                    w::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(img.width() * 4),
                        rows_per_image: Some(img.height()),
                    },
                    size,
                );
                texture.create_view(&Default::default())
            })
            .collect();
        let smp = d.create_sampler(&w::SamplerDescriptor {
            mag_filter: w::FilterMode::Linear,
            min_filter: w::FilterMode::Linear,
            ..Default::default()
        });
        let shader = d.create_shader_module(w::ShaderModuleDescriptor {
            label: Some("Independent textured Maya"),
            source: w::ShaderSource::Wgsl(include_str!("maya_woman.wgsl").into()),
        });
        let attrs = w::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2,3=>Float32];
        let mesh = d.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some("Maya material pass"),
            layout: None,
            vertex: w::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(w::VertexBufferLayout {
                    array_stride: 36,
                    step_mode: w::VertexStepMode::Vertex,
                    attributes: &attrs,
                })],
            },
            fragment: Some(w::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(w::ColorTargetState {
                    format: w::TextureFormat::Rgba8UnormSrgb,
                    blend: None,
                    write_mask: w::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: Some(w::DepthStencilState {
                format: w::TextureFormat::Depth24Plus,
                depth_write_enabled: Some(true),
                depth_compare: Some(w::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let mesh_group = d.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &mesh.get_bind_group_layout(0),
            entries: &[
                w::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                w::BindGroupEntry {
                    binding: 1,
                    resource: w::BindingResource::TextureView(&images[0]),
                },
                w::BindGroupEntry {
                    binding: 2,
                    resource: w::BindingResource::TextureView(&images[1]),
                },
                w::BindGroupEntry {
                    binding: 3,
                    resource: w::BindingResource::TextureView(&images[2]),
                },
                w::BindGroupEntry {
                    binding: 4,
                    resource: w::BindingResource::Sampler(&smp),
                },
            ],
        });
        let target = |format, usage| {
            d.create_texture(&w::TextureDescriptor {
                label: None,
                size: w::Extent3d {
                    width: 256,
                    height: 256,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
            .create_view(&Default::default())
        };
        let view = target(
            w::TextureFormat::Rgba8UnormSrgb,
            w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::TEXTURE_BINDING,
        );
        let depth = target(
            w::TextureFormat::Depth24Plus,
            w::TextureUsages::RENDER_ATTACHMENT,
        );
        let paint_shader = d.create_shader_module(w::ShaderModuleDescriptor {
            label: Some("Maya direct composite"),
            source: w::ShaderSource::Wgsl(include_str!("maya_woman_paint.wgsl").into()),
        });
        let paint_layout = d.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                w::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: w::ShaderStages::FRAGMENT,
                    ty: w::BindingType::Texture {
                        sample_type: w::TextureSampleType::Float { filterable: true },
                        view_dimension: w::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                w::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: w::ShaderStages::FRAGMENT,
                    ty: w::BindingType::Sampler(w::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let paint_group = d.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &paint_layout,
            entries: &[
                w::BindGroupEntry {
                    binding: 0,
                    resource: w::BindingResource::TextureView(&view),
                },
                w::BindGroupEntry {
                    binding: 1,
                    resource: w::BindingResource::Sampler(&smp),
                },
            ],
        });
        Self {
            verts,
            indices,
            count: model.index.len() as u32,
            uniform,
            mesh,
            mesh_group,
            view,
            depth,
            paint_shader,
            paint_layout,
            paint_group,
            pipelines: HashMap::new(),
        }
    }
    fn draw(&self, q: &w::Queue, enc: &mut w::CommandEncoder, motion: [f32; 4]) {
        q.write_buffer(&self.uniform, 0, &bytes(&motion));
        let mut p = enc.begin_render_pass(&w::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(w::RenderPassColorAttachment {
                view: &self.view,
                resolve_target: None,
                ops: w::Operations {
                    load: w::LoadOp::Clear(w::Color::TRANSPARENT),
                    store: w::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: Some(w::RenderPassDepthStencilAttachment {
                view: &self.depth,
                depth_ops: Some(w::Operations {
                    load: w::LoadOp::Clear(1.),
                    store: w::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        p.set_pipeline(&self.mesh);
        p.set_bind_group(0, &self.mesh_group, &[]);
        p.set_vertex_buffer(0, self.verts.slice(..));
        p.set_index_buffer(self.indices.slice(..), w::IndexFormat::Uint32);
        p.draw_indexed(0..self.count, 0, 0..1);
    }
    fn paint(
        &mut self,
        d: &w::Device,
        p: &mut w::RenderPass<'_>,
        format: w::TextureFormat,
        placement: [f32; 8],
    ) {
        let pipeline = self.pipelines.entry(format).or_insert_with(|| {
            let layout = d.create_pipeline_layout(&w::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(&self.paint_layout)],
                immediate_size: 32,
            });
            d.create_render_pipeline(&w::RenderPipelineDescriptor {
                label: None,
                layout: Some(&layout),
                vertex: w::VertexState {
                    module: &self.paint_shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(w::FragmentState {
                    module: &self.paint_shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(w::ColorTargetState {
                        format,
                        blend: Some(w::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: w::ColorWrites::ALL,
                    })],
                }),
                primitive: w::PrimitiveState {
                    topology: w::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        });
        p.set_pipeline(pipeline);
        p.set_bind_group(0, &self.paint_group, &[]);
        p.set_immediates(0, &bytes(&placement));
        p.draw(0..4, 0..1);
    }
}
#[derive(Default)]
pub struct MayaRuntime {
    key: Option<DeviceKey>,
    engine: Option<Engine>,
    attempted: bool,
    last: Option<[f32; 4]>,
}
impl Compositor<crate::app::State> for MayaRuntime {
    fn features(&self) -> w::Features {
        w::Features::IMMEDIATES
    }
    fn release_gpu(&mut self) {
        *self = Self::default();
    }
    fn render(&mut self, f: &mut Frame<'_, crate::app::State>) {
        if self.key != Some(f.device_key()) {
            *self = Self::default();
            self.key = Some(f.device_key());
        }
        if !f.device.features().contains(w::Features::IMMEDIATES)
            || f.device.limits().max_immediate_size < 32
        {
            return f.draw_ui();
        }
        let data = f
            .effect_slots()
            .find(|s| s.mark == SLOT && s.rect[2] > 0. && s.rect[3] > 0.)
            .map(|s| s.data);
        let Some(data) = data else {
            return f.draw_ui();
        };
        if !self.attempted {
            self.attempted = true;
            self.engine = Model::read().map(|m| Engine::new(f.device, f.queue, m));
            if self.engine.is_none() {
                eprintln!("Maya asset missing or invalid; preserving mascot fallback");
            }
        }
        let Some(engine) = self.engine.as_mut() else {
            return f.draw_ui();
        };
        let t = data[0];
        let motion = [0.052 * (t * 0.78).sin(), 0.014 * (t * 0.65).sin(), 0., 0.];
        if self.last != Some(motion) {
            engine.draw(f.queue, f.encoder, motion);
            self.last = Some(motion);
        }
        let (device, clear) = (f.device, f.rt.clear_color());
        f.prepare_ui();
        f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site| {
            if site.mark != SLOT {
                return;
            }
            let [x, y, w, h] = site.instance.rect;
            engine.paint(
                device,
                pass,
                site.format,
                [
                    x - site.origin[0],
                    y - site.origin[1],
                    w,
                    h,
                    site.size[0] as f32,
                    site.size[1] as f32,
                    if site.srgb_blend { 1. } else { 0. },
                    site.opacity,
                ],
            );
        });
    }
}
