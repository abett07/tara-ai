extern crate self as rune;
pub struct Pixels;
impl Pixels { pub fn from_rgba(_: u32, _: u32, _: Vec<u8>) -> Self { Self } }
mod profile {
    pub const SIZE: u32 = 256;
    pub const COLORS: [[u8;3];8] = [[239,235,226],[244,191,52],[237,91,106],[241,135,55],[97,190,121],[71,147,221],[171,104,211],[116,112,131]];
}
#[path = "../../src/avatar3d.rs"] mod avatar3d;
fn main() {
    use avatar3d::{Pose,Selection};
    for pose in Pose::ALL {
        let start=std::time::Instant::now();
        let pixels=avatar3d::render(Selection::maya(),pose,0.43,128);
        let mut ppm=b"P6\n128 128\n255\n".to_vec();
        for pixel in pixels.chunks_exact(4) { if pixel[3]==0 { ppm.extend([28,26,35]); } else { ppm.extend(&pixel[..3]); } }
        std::fs::write(format!("evidence/dc-maya-native-chat/maya-{}.ppm",pose.name()),ppm).unwrap();
        println!("{} {:?} visible={}",pose.name(),start.elapsed(),pixels.chunks_exact(4).filter(|p|p[3]>0).count());
    }
}
