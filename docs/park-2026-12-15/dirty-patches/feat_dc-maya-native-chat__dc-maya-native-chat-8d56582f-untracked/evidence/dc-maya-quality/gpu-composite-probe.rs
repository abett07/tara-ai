// Offscreen wgpu proof: all Maya parts, static buffers and GPU-side morphing.
// No window, no voice, no second renderer in the production UI.
extern crate self as rune;
pub extern crate wgpu;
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
#[path = "../../src/maya_gpu.rs"]
mod maya_gpu;
use wgpu as w;
fn main() {
    let studio = std::env::args().any(|s| s == "--studio");
    let size = if studio { 512 } else { 256 };
    let instance = w::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&w::RequestAdapterOptions {
        power_preference: w::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .unwrap();
    let info = adapter.get_info();
    println!("adapter={} backend={:?}", info.name, info.backend);
    assert!(adapter.features().contains(w::Features::IMMEDIATES));
    let (device, queue) = pollster::block_on(adapter.request_device(&w::DeviceDescriptor {
        required_features: w::Features::IMMEDIATES,
        required_limits: w::Limits {
            max_immediate_size: 32,
            ..Default::default()
        },
        ..Default::default()
    }))
    .unwrap();
    let mut maya = maya_gpu::MayaGpu::new(&device, &queue, studio, size);
    let extent = w::Extent3d {
        width: size,
        height: size,
        depth_or_array_layers: 1,
    };
    let target = device.create_texture(&w::TextureDescriptor {
        label: Some("composited screenshot"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format: w::TextureFormat::Rgba8Unorm,
        usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let mut times = Vec::new();
    for frame in 0..61 {
        let start = std::time::Instant::now();
        let mut enc = device.create_command_encoder(&Default::default());
        maya.render(
            &queue,
            &mut enc,
            maya_gpu::idle_params(frame as f32 / 30., false),
        );
        {
            let mut pass = enc.begin_render_pass(&w::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color {
                            r: 0.065,
                            g: 0.06,
                            b: 0.085,
                            a: 1.,
                        }),
                        store: w::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            maya.paint(
                &device,
                &mut pass,
                w::TextureFormat::Rgba8Unorm,
                [
                    0.,
                    0.,
                    size as f32,
                    size as f32,
                    size as f32,
                    size as f32,
                    1.,
                    1.,
                ],
            );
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
        "60 frames mesh + GPU composite: median={:.3}ms p95={:.3}ms",
        times[30], times[56]
    );
    // The sole CPU readback happens AFTER the measured loop, for screenshot evidence.
    let read = device.create_buffer(&w::BufferDescriptor {
        label: None,
        size: (size * size * 4) as u64,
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
                bytes_per_row: Some(size * 4),
                rows_per_image: Some(size),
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
    let mut ppm = format!("P6\n{size} {size}\n255\n").into_bytes();
    for p in map.chunks_exact(4) {
        ppm.extend_from_slice(&p[..3]);
    }
    std::fs::write(
        if studio {
            "maya-final-studio.ppm"
        } else {
            "maya-final-compact.ppm"
        },
        ppm,
    )
    .unwrap();
}
