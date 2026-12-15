// Offscreen wgpu proof: all Maya parts, static buffers and GPU-side morphing.
// No window, no voice, no second renderer in the production UI.
extern crate self as rune;
pub struct Pixels;
impl Pixels {
    pub fn from_rgba(_: u32, _: u32, _: Vec<u8>) -> Self {
        Self
    }
}
mod profile {
    pub const SIZE: u32 = 256;
    pub const COLORS: [[u8; 3]; 8] = [
        [239, 235, 226],
        [244, 191, 52],
        [237, 91, 106],
        [241, 135, 55],
        [97, 190, 121],
        [71, 147, 221],
        [171, 104, 211],
        [116, 112, 131],
    ];
}
#[path = "../../src/avatar3d.rs"]
mod avatar3d;
use wgpu as w;
fn bytes_f(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
fn main() {
    const SIZE: u32 = 256;
    let studio = std::env::args().any(|s| s == "--studio");
    let instance = w::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&w::RequestAdapterOptions {
        power_preference: w::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .expect("GPU adapter");
    let info = adapter.get_info();
    println!(
        "adapter={} backend={:?} type={:?}",
        info.name, info.backend, info.device_type
    );
    let (device, queue) =
        pollster::block_on(adapter.request_device(&w::DeviceDescriptor::default())).unwrap();
    let (verts, indices) = avatar3d::maya_gpu_mesh(studio);
    println!(
        "vertices={} triangles={}",
        verts.len() / 19,
        indices.len() / 3
    );
    let upload = |data: &[u8], usage| {
        let b = device.create_buffer(&w::BufferDescriptor {
            label: None,
            size: data.len() as u64,
            usage: usage | w::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&b, 0, data);
        b
    };
    let vb = upload(&bytes_f(&verts), w::BufferUsages::VERTEX);
    let ib = upload(
        &indices
            .iter()
            .flat_map(|i| i.to_le_bytes())
            .collect::<Vec<_>>(),
        w::BufferUsages::INDEX,
    );
    let uniform = upload(&[0u8; 32], w::BufferUsages::UNIFORM);
    let module = device.create_shader_module(w::ShaderModuleDescriptor {
        label: Some("Maya"),
        source: w::ShaderSource::Wgsl(include_str!("maya.wgsl").into()),
    });
    let attrs = w::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x3,3=>Float32,4=>Float32x3,5=>Float32x3,6=>Float32x3];
    let pipeline = device.create_render_pipeline(&w::RenderPipelineDescriptor {
        label: Some("Maya"),
        layout: None,
        vertex: w::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[Some(w::VertexBufferLayout {
                array_stride: 76,
                step_mode: w::VertexStepMode::Vertex,
                attributes: &attrs,
            })],
        },
        fragment: Some(w::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(w::ColorTargetState {
                format: w::TextureFormat::Rgba8Unorm,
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
    let group = device.create_bind_group(&w::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[w::BindGroupEntry {
            binding: 0,
            resource: uniform.as_entire_binding(),
        }],
    });
    let extent = w::Extent3d {
        width: SIZE,
        height: SIZE,
        depth_or_array_layers: 1,
    };
    let tex = |format, usage| {
        device.create_texture(&w::TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let target = tex(
        w::TextureFormat::Rgba8Unorm,
        w::TextureUsages::RENDER_ATTACHMENT
            | w::TextureUsages::COPY_SRC
            | w::TextureUsages::TEXTURE_BINDING,
    );
    let depth = tex(
        w::TextureFormat::Depth24Plus,
        w::TextureUsages::RENDER_ATTACHMENT,
    );
    let view = target.create_view(&Default::default());
    let dview = depth.create_view(&Default::default());
    let mut times = Vec::new();
    for frame in 0..61 {
        let t = frame as f32 / 30.;
        let start = std::time::Instant::now();
        let blink = if frame >= 32 && frame <= 38 {
            (1. - ((frame as f32 - 35.) / 3.).abs()).max(0.)
        } else {
            0.
        };
        queue.write_buffer(
            &uniform,
            0,
            &bytes_f(&[
                0.055 * (t * 1.2).sin(),
                0.012 * t.sin(),
                0.,
                0.,
                blink,
                0.,
                0.16,
                0.,
            ]),
        );
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&w::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color {
                            r: 0.10,
                            g: 0.09,
                            b: 0.13,
                            a: 1.,
                        }),
                        store: w::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(w::RenderPassDepthStencilAttachment {
                    view: &dview,
                    depth_ops: Some(w::Operations {
                        load: w::LoadOp::Clear(1.),
                        store: w::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), w::IndexFormat::Uint32);
            pass.draw_indexed(0..indices.len() as u32, 0, 0..1);
        }
        queue.submit([enc.finish()]);
        device
            .poll(w::PollType::Wait {
                submission_index: None,
                timeout: None,
            })
            .unwrap();
        if frame > 0 {
            times.push(start.elapsed().as_secs_f64() * 1000.);
        }
    }
    times.sort_by(f64::total_cmp);
    println!(
        "60 completed frames median_ms={:0.3} p95_ms={:0.3} (offscreen, no UI)",
        times[30], times[56]
    );
    let read = device.create_buffer(&w::BufferDescriptor {
        label: None,
        size: (SIZE * SIZE * 4) as u64,
        usage: w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        w::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: w::Origin3d::ZERO,
            aspect: w::TextureAspect::All,
        },
        w::TexelCopyBufferInfo {
            buffer: &read,
            layout: w::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SIZE * 4),
                rows_per_image: Some(SIZE),
            },
        },
        extent,
    );
    queue.submit([enc.finish()]);
    let slice = read.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(w::MapMode::Read, move |r| {
        tx.send(r).ok();
    });
    device
        .poll(w::PollType::Wait {
            submission_index: None,
            timeout: None,
        })
        .unwrap();
    rx.recv().unwrap().unwrap();
    let map = slice.get_mapped_range().unwrap();
    let mut ppm = format!("P6\n{SIZE} {SIZE}\n255\n").into_bytes();
    for p in map.chunks_exact(4) {
        ppm.extend_from_slice(&p[..3]);
    }
    std::fs::write(
        if studio {
            "maya-gpu-studio.ppm"
        } else {
            "maya-gpu-compact.ppm"
        },
        ppm,
    )
    .unwrap();
}
