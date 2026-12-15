//! Opt-in Rune compositor using the app's own GPU device and encoder.
// The cached CPU thumbnail remains underneath when the GPU is unavailable.
use crate::maya_gpu::{MayaGpu, SLOT, idle_params};
use rune::{
    compose::{Compositor, DeviceKey, Frame},
    wgpu,
};
#[derive(Default)]
pub struct MayaCompositor {
    key: Option<DeviceKey>,
    engine: Option<MayaGpu>,
    studio: bool,
    last: Option<[f32; 8]>,
}
pub fn enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("TARA_MAYA_GPU").is_ok_and(|v| v == "1"))
}
impl<S: 'static> Compositor<S> for MayaCompositor {
    fn features(&self) -> wgpu::Features {
        wgpu::Features::IMMEDIATES
    }
    fn release_gpu(&mut self) {
        *self = Self::default();
    }
    fn render(&mut self, f: &mut Frame<'_, S>) {
        if self.key != Some(f.device_key()) {
            *self = Self::default();
            self.key = Some(f.device_key());
        }
        if !f.device.features().contains(wgpu::Features::IMMEDIATES)
            || f.device.limits().max_immediate_size < 32
        {
            return f.draw_ui();
        }
        let slot = f
            .effect_slots()
            .filter(|s| s.mark == SLOT && s.rect[2] > 0. && s.rect[3] > 0.)
            .max_by(|a, b| a.rect[2].total_cmp(&b.rect[2]))
            .map(|s| (s.rect[2] >= 192., s.data));
        let Some((studio, data)) = slot else {
            return f.draw_ui();
        };
        if self.engine.is_none() || self.studio != studio {
            self.engine = Some(MayaGpu::new(
                f.device,
                f.queue,
                studio,
                if studio { 512 } else { 256 },
            ));
            self.studio = studio;
            self.last = None;
        }
        let engine = self.engine.as_mut().unwrap();
        let params = idle_params(data[0], data[1] > 0.5);
        if self.last != Some(params) {
            engine.render(f.queue, f.encoder, params);
            self.last = Some(params);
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
