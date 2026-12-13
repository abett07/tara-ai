pub const SIZE: u32 = 256;
pub const AVATAR_BYTES: usize = (SIZE * SIZE * 4) as usize;
pub struct Profile {
    pub name: String,
    pub bytes: Vec<u8>,
    pub pixels: Option<rune::Pixels>,
}
impl Default for Profile {
    fn default() -> Self {
        Self::from_parts("T.A.R.A".into(), Vec::new())
    }
}
impl Profile {
    pub fn from_parts(name: String, bytes: Vec<u8>) -> Self {
        let mut p = Self {
            name,
            bytes: Vec::new(),
            pixels: None,
        };
        if bytes.len() == AVATAR_BYTES {
            p.set_avatar(bytes);
        }
        p
    }
    pub fn set_avatar(&mut self, bytes: Vec<u8>) {
        if bytes.len() != AVATAR_BYTES {
            return;
        }
        self.pixels = Some(rune::Pixels::from_rgba(SIZE, SIZE, bytes.clone()));
        self.bytes = bytes;
    }
    pub fn reset_avatar(&mut self) {
        self.bytes.clear();
        self.pixels = None;
    }
}
pub fn read_avatar(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let meta = std::fs::metadata(path).map_err(|_| "Could not read the image.")?;
    if !meta.is_file() || meta.len() > 12 * 1024 * 1024 {
        return Err("Choose a PNG, JPEG or WebP image under 12 MB.".into());
    }
    let mut reader = image::ImageReader::open(path)
        .map_err(|_| "Could not open the image.")?
        .with_guessed_format()
        .map_err(|_| "Unknown image format.")?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|_| "Unsupported or oversized image. Use PNG, JPEG or WebP up to 4096×4096.")?;
    Ok(image
        .resize_to_fill(SIZE, SIZE, image::imageops::FilterType::Lanczos3)
        .to_rgba8()
        .into_raw())
}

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
pub const SHAPES: [&str; 6] = ["Pebble", "Cloud", "Bean", "Star", "Droplet", "Cube"];
pub struct AvatarStudio {
    pub bytes: Vec<u8>,
    pub pixels: rune::Pixels,
    pub shape: usize,
    pub color: usize,
    pub tab: usize,
    pub custom: bool,
    pub seed: u32,
    pub presets: Vec<rune::Pixels>,
}
impl Default for AvatarStudio {
    fn default() -> Self {
        let bytes = render(1, 0, 7);
        let presets = (0..6)
            .map(|i| {
                rune::Pixels::from_rgba(SIZE, SIZE, render(i, (i + 1) % COLORS.len(), i as u32))
            })
            .collect();
        Self {
            pixels: rune::Pixels::from_rgba(SIZE, SIZE, bytes.clone()),
            bytes,
            shape: 1,
            color: 0,
            tab: 0,
            seed: 7,
            custom: false,
            presets,
        }
    }
}
impl AvatarStudio {
    pub fn set_image(&mut self, bytes: Vec<u8>) {
        self.custom = true;
        self.pixels = rune::Pixels::from_rgba(SIZE, SIZE, bytes.clone());
        self.bytes = bytes;
    }
    pub fn update(&mut self) {
        self.set_image(render(self.shape, self.color, self.seed));
        self.custom = false;
    }
    pub fn choose_shape(&mut self, i: usize) {
        self.shape = i % SHAPES.len();
        self.update();
    }
    pub fn choose_color(&mut self, i: usize) {
        self.color = i % COLORS.len();
        self.update();
    }
    pub fn generate(&mut self) {
        self.seed = self.seed.wrapping_add(1);
        self.shape = (self.shape + 1) % SHAPES.len();
        self.color = (self.color + 3) % COLORS.len();
        self.update();
    }
}
pub fn default_avatar() -> &'static rune::Pixels {
    static DEFAULT: std::sync::OnceLock<rune::Pixels> = std::sync::OnceLock::new();
    DEFAULT.get_or_init(|| rune::Pixels::from_rgba(SIZE, SIZE, render(1, 0, 7)))
}
// Original procedural 3D-style character renderer: front-surface normals, diffuse and
// specular shading, soft edge coverage, tiny textured material variations and eye highlights.
// Output is a fixed RGBA portrait, not a rigged or animated mesh.
pub fn render(shape: usize, color: usize, seed: u32) -> Vec<u8> {
    let base = COLORS[color % COLORS.len()];
    let mut data = vec![0; AVATAR_BYTES];
    let field = |x: f32, y: f32| -> f32 {
        let a = y.atan2(x);
        let r = (x * x + y * y).sqrt();
        match shape % 6 {
            0 => (x * x / 0.83f32.powi(2) + y * y / 0.78f32.powi(2)).sqrt(),
            1 => r / (0.77 + 0.075 * (a * 6.0 + 0.3).cos()),
            2 => (((x + 0.16 * y * y - 0.06) / 0.68).powi(2) + (y / 0.88).powi(2)).sqrt(),
            3 => r / (0.69 + 0.15 * (4.0 * a + 0.2).cos()),
            4 => ((x / (0.73 + 0.22 * y)).powi(2) + ((y + 0.08) / 0.87).powi(2)).sqrt(),
            _ => ((x / 0.77).abs().powf(4.0) + (y / 0.75).abs().powf(4.0)).powf(0.25),
        }
    };
    for iy in 0..SIZE {
        for ix in 0..SIZE {
            let x = (ix as f32 + 0.5) / 128.0 - 1.0;
            let y = (iy as f32 + 0.5) / 128.0 - 1.0;
            let f = field(x, y);
            let idx = ((iy * SIZE + ix) * 4) as usize;
            let coverage = ((1.0 - f) * 105.0 + 0.5).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }
            let z = (1.0 - f * f).max(0.001).sqrt();
            let dz = |x: f32, y: f32| (1.0 - field(x, y).powi(2)).max(0.001).sqrt();
            let nx = (z - dz(x + 0.006, y)) / 0.006;
            let ny = (z - dz(x, y + 0.006)) / 0.006;
            let len = (nx * nx + ny * ny + 1.0).sqrt();
            let light = ((-0.45 * nx - 0.6 * ny + 0.66) / len).max(0.0);
            let spec = ((-0.27 * nx - 0.35 * ny + 0.9) / len).max(0.0).powf(23.0);
            let noise =
                (((ix.wrapping_mul(1973) ^ iy.wrapping_mul(9277) ^ seed.wrapping_mul(26699))
                    .wrapping_mul(2654435761)
                    >> 24) as f32
                    / 255.0
                    - 0.5)
                    * 0.045;
            let rim = (1.0 - z).powi(2) * 0.08;
            for c in 0..3 {
                data[idx + c] = (base[c] as f32 * (0.37 + 0.72 * light + noise + rim) + spec * 45.0)
                    .clamp(0.0, 255.0) as u8;
            }
            data[idx + 3] = (255.0 * coverage) as u8;
            // Original inset glossy eyes; face offset is varied by seed.
            let offset = ((seed % 5) as f32 - 2.0) * 0.018;
            for eye in [-0.21, 0.21] {
                let dx = (x - eye - offset) / 0.078;
                let dy = (y + 0.06) / 0.115;
                let q = dx * dx + dy * dy;
                if q < 1.0 {
                    let glint = ((-dx - 0.35).powi(2) + (-dy - 0.35).powi(2)) < 0.075;
                    let value = if glint {
                        225
                    } else {
                        (18.0 + 22.0 * (1.0 - q)) as u8
                    };
                    data[idx..idx + 3].copy_from_slice(&[value, value, value]);
                }
            }
            let mouth = (x / 0.09).powi(2) + ((y - 0.17 - 0.12 * x * x) / 0.023).powi(2);
            if mouth < 1.0 {
                for c in 0..3 {
                    data[idx + c] = (data[idx + c] as f32 * 0.45) as u8;
                }
            }
        }
    }
    data
}

pub struct Bot {
    pub id: i64,
    pub profile: Profile,
    pub instructions: String,
    pub notifications: bool,
    pub routine: String,
    pub hidden: bool,
}
impl Bot {
    pub fn new(id: i64, name: String, instructions: String) -> Self {
        Self {
            id,
            profile: Profile::from_parts(name, Vec::new()),
            instructions,
            notifications: false,
            routine: String::new(),
            hidden: false,
        }
    }
}
impl Profile {
    pub fn duplicate(&self) -> Self {
        Self::from_parts(self.name.clone(), self.bytes.clone())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn avatar_import_is_cropped_and_can_be_reset() {
        let path =
            std::env::temp_dir().join(format!("stillroom-avatar-{}.png", std::process::id()));
        image::RgbaImage::from_pixel(300, 180, image::Rgba([40, 130, 210, 255]))
            .save(&path)
            .unwrap();
        let bytes = super::read_avatar(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let mut profile = super::Profile::default();
        profile.set_avatar(bytes);
        assert_eq!(profile.pixels.as_ref().unwrap().size(), (256, 256));
        profile.reset_avatar();
        assert!(profile.pixels.is_none() && profile.bytes.is_empty());
    }
}
