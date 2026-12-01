use macroquad::prelude::{load_ttf_font_from_bytes, Font};

const CASCADIA_MONO_BYTES: &[u8] = include_bytes!("../../../assets/fonts/CascadiaMono.ttf");

/// Shared embedded assets loaded once at startup.
pub struct AppAssets {
    pub font: Font,
    pub board_font: Font,
}

impl AppAssets {
    pub fn load() -> Self {
        let font = load_ttf_font_from_bytes(CASCADIA_MONO_BYTES)
            .expect("Embedded CascadiaMono.ttf must parse cleanly");
        let board_font = load_ttf_font_from_bytes(CASCADIA_MONO_BYTES)
            .expect("Embedded CascadiaMono.ttf must parse cleanly");
        crate::renderer::prewarm_board_font(&board_font);
        Self { font, board_font }
    }
}

#[cfg(test)]
mod tests {
    use super::CASCADIA_MONO_BYTES;

    #[test]
    fn embedded_font_is_valid_ttf() {
        assert!(CASCADIA_MONO_BYTES.len() > 100_000);
        // TrueType SFNT signature: 0x00010000
        assert_eq!(&CASCADIA_MONO_BYTES[0..4], &[0x00, 0x01, 0x00, 0x00]);
    }
}
