// Synthetic geometry smoke only. Actual Woman_01 asset is not on this device yet.
mod app {
    #[derive(Default)] pub struct State;
    pub struct Profile {pub character:Option<Character>}
    pub struct Character;
    impl Character {pub fn id(&self)->&str{"char_star_01"}}
    // The production module is type-checked in full app separately; here it is
    // included after stripping only the UI-specific primary and widget helpers.
}
#[path="maya_woman_probe_module.rs"] mod maya_woman;
use rune::{compose::{Compositor,Frame}, render::{Gpu,Renderer,Offscreen,OFFSCREEN_FORMAT}, Runtime,Cx,Env,El};
fn view(_: &app::State,_:&mut Cx<app::State>)->El {
    rune::el().size(256.,256.).effect(0x4d415942).effect_data([0.,0.,0.,0.]).key("maya")
}
fn main(){
    let mut c=maya_woman::MayaRuntime::default();
    let gpu=Gpu::try_with_features(Gpu::instance(),None,<maya_woman::MayaRuntime as Compositor<app::State>>::features(&c)).expect("GPU");
    let (w,h)=(256u32,256u32);
    let mut rt=Runtime::new(app::State,view,(w as f32,h as f32),Env{system_dark:true,scale:1.});
    let mut ui=Renderer::new(&gpu.device,OFFSCREEN_FORMAT);
    ui.attach_text(&mut rt.text.atlas);
    let off=Offscreen::new(&gpu.device,w,h);
    rt.frame(0.);
    let mut encoder=gpu.device.create_command_encoder(&Default::default());
    let mut f=Frame{device:&gpu.device,queue:&gpu.queue,encoder:&mut encoder,target:&off.view,format:OFFSCREEN_FORMAT,size:(w,h),dt:0.,update_ms:0.,rt:&mut rt,ui:&mut ui};
    c.render(&mut f);
    off.copy(&mut encoder);ui.submit(&gpu.queue,encoder);
    let pixels=off.read(&gpu.device);
    let mid=(128*256+128)*4;
    println!("center={:?}, corner={:?}",&pixels[mid..mid+4],&pixels[..4]);
    assert_ne!(&pixels[mid..mid+4],&pixels[..4]);
    assert!(pixels[mid]>pixels[mid+1],"fixture red texture not drawn");
    println!("TEXTURED_GLTF_PARSE_AND_RUNE_GPU_COMPOSITE_PASS");
}
