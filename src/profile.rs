pub const SIZE: u32 = 256;
pub const AVATAR_BYTES: usize = (SIZE * SIZE * 4) as usize;
pub struct Profile {
    pub name: String,
    pub bytes: Vec<u8>,
    pub pixels: Option<rune::Pixels>,
    pub character: Option<crate::avatar3d::Identity>,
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
            character: Some(crate::avatar3d::Identity::Maya),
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
        self.character = None;
        self.pixels = Some(rune::Pixels::from_rgba(SIZE, SIZE, bytes.clone()));
        self.bytes = bytes;
    }
    pub fn set_character(&mut self, selection: crate::avatar3d::Selection) {
        self.set_avatar(crate::avatar3d::still(selection));
        self.character = Some(crate::avatar3d::Identity::Blob(selection));
    }
    pub fn set_maya(&mut self) {
        self.character = Some(crate::avatar3d::Identity::Maya);
        self.bytes.clear();
        self.pixels = None;
    }
    pub fn render_type(&self) -> &'static str {
        match self.character {
            Some(crate::avatar3d::Identity::Maya) => "3d_human",
            Some(crate::avatar3d::Identity::Blob(_)) => "3d_glb",
            None => "2d_sprite",
        }
    }
    pub fn avatar_id(&self) -> String {
        if let Some(identity) = self.character {
            identity.id().into()
        } else {
            let digest = ring::digest::digest(&ring::digest::SHA256, &self.bytes);
            let hex = digest
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            format!("custom_{hex}")
        }
    }
    pub fn reset_avatar(&mut self) {
        self.set_maya();
    }
}
pub fn read_avatar(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let raw = crate::library::bytes(path, 12 * 1024 * 1024)?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(raw))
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
pub const SHAPES: [&str; 9] = crate::avatar3d::NAMES;
/// Human names for COLORS, for assistive-tech labels (never "Color 3").
pub const COLOR_NAMES: [&str; 8] = [
    "Cream", "Mustard", "Coral", "Orange", "Green", "Blue", "Purple", "Slate",
];
pub struct AvatarStudio {
    pub bytes: Vec<u8>,
    pub pixels: rune::Pixels,
    pub shape: usize,
    pub color: usize,
    pub tab: usize,
    pub custom: bool,
    pub maya: bool,
    pub pose: crate::avatar3d::Pose,
    pub animate: bool,
}
impl Default for AvatarStudio {
    fn default() -> Self {
        let bytes = crate::avatar3d::still(crate::avatar3d::Selection::default());
        Self {
            pixels: rune::Pixels::from_rgba(SIZE, SIZE, bytes.clone()),
            bytes,
            shape: 1,
            color: 0,
            tab: 0,
            custom: false,
            maya: true,
            pose: crate::avatar3d::Pose::Idle,
            animate: true,
        }
    }
}
impl AvatarStudio {
    pub fn set_image(&mut self, bytes: Vec<u8>) {
        self.custom = true;
        self.maya = false;
        self.pixels = rune::Pixels::from_rgba(SIZE, SIZE, bytes.clone());
        self.bytes = bytes;
    }
    pub fn update(&mut self) {
        if self.maya {
            self.custom = false;
            return;
        }
        self.set_image(crate::avatar3d::still(self.selection()));
        self.custom = false;
        self.maya = false;
    }
    pub fn selection(&self) -> crate::avatar3d::Selection {
        crate::avatar3d::Selection {
            shape: self.shape,
            color: self.color,
        }
    }
    pub fn select_character(&mut self, selection: crate::avatar3d::Selection) {
        self.maya = false;
        self.shape = selection.shape;
        self.color = selection.color;
        self.update();
    }
    pub fn choose_shape(&mut self, i: usize) {
        // Only v1 presets are newly selectable; a saved legacy character
        // (restored via select_character) is kept until a preset is chosen.
        if crate::avatar3d::is_v1_preset(i) {
            self.maya = false;
            self.shape = i;
            self.update();
        }
    }
    pub fn choose_color(&mut self, i: usize) {
        self.color = i % COLORS.len();
        self.update();
    }
    /// Honest local variation: cycle bundled v1 presets and palette only.
    /// No generation, import, network or paid service.
    pub fn next_variation(&mut self) {
        if self.maya {
            // Maya variation cycles accent color only, never blob shapes.
            self.color = (self.color + 3) % COLORS.len();
            return;
        }
        self.shape = crate::avatar3d::next_v1_preset(self.shape);
        self.color = (self.color + 3) % COLORS.len();
        self.update();
    }
}
pub fn default_avatar() -> &'static rune::Pixels {
    static DEFAULT: std::sync::OnceLock<rune::Pixels> = std::sync::OnceLock::new();
    DEFAULT.get_or_init(|| {
        rune::Pixels::from_rgba(
            SIZE,
            SIZE,
            crate::avatar3d::still(crate::avatar3d::Selection::default()),
        )
    })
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
        let mut profile = Self::from_parts(self.name.clone(), self.bytes.clone());
        profile.character = self.character;
        profile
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
        assert_eq!(profile.avatar_id(), "char_maya_01");
        assert_eq!(profile.render_type(), "3d_human");
    }
    #[test]
    fn new_profile_and_bot_default_to_maya_custom_upload_unchanged() {
        let profile = super::Profile::default();
        assert_eq!(profile.avatar_id(), "char_maya_01");
        let bot = super::Bot::new(7, "Fixture".into(), String::new());
        assert_eq!(bot.profile.avatar_id(), "char_maya_01");
        let mut custom = super::Profile::default();
        custom.set_avatar(vec![9; super::AVATAR_BYTES]);
        assert!(custom.character.is_none());
        assert_eq!(custom.render_type(), "2d_sprite");
        assert!(custom.avatar_id().starts_with("custom_"));
    }
    #[test]
    fn studio_new_selections_stay_in_v1_presets_but_legacy_restore_is_kept() {
        let mut studio = super::AvatarStudio::default();
        assert!(studio.maya, "studio opens on Maya by default");
        // Heart (8) is a hidden legacy shape: not newly selectable,
        // and trying it does not leave Maya.
        studio.choose_shape(8);
        assert!(studio.maya);
        studio.choose_shape(7);
        assert!(!studio.maya);
        assert_eq!(super::SHAPES[studio.shape], "Frog");
        // A saved legacy selection restores exactly and survives until a
        // preset is explicitly chosen.
        let heart = crate::avatar3d::Selection { shape: 8, color: 2 };
        studio.select_character(heart);
        assert_eq!(studio.selection(), heart);
        studio.choose_shape(8);
        assert_eq!(studio.selection(), heart);
        // Variation from legacy lands in the v1 set and stays there.
        for _ in 0..8 {
            studio.next_variation();
            assert!(crate::avatar3d::is_v1_preset(studio.shape));
        }
    }
}
