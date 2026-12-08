/// A semantic color expressed as 8-bit RGB. Kept dependency-free so this crate
/// stays UI-agnostic; the desktop shell converts it to its own color type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// `0xRRGGBB` form, the shape most color pickers and JSON themes use.
    pub const fn hex(self) -> u32 {
        ((self.0 as u32) << 16) | ((self.1 as u32) << 8) | (self.2 as u32)
    }
}

/// Colors for the four note statuses shown in the sidebar and note list.
pub mod status {
    use super::Rgb;

    pub const ACTIVE: Rgb = Rgb(0x3b, 0x82, 0xf6);
    pub const ON_HOLD: Rgb = Rgb(0xf5, 0x9e, 0x0b);
    pub const COMPLETED: Rgb = Rgb(0x16, 0xa3, 0x4a);
    pub const DROPPED: Rgb = Rgb(0xf4, 0x3f, 0x5e);
}

/// The tag palette, matched to the swatches visible in the reference sidebar.
pub const TAG_PALETTE: [(&str, Rgb); 6] = [
    ("blue", Rgb(0x3b, 0x82, 0xf6)),
    ("green", Rgb(0x22, 0xc5, 0x5e)),
    ("red", Rgb(0xef, 0x44, 0x44)),
    ("purple", Rgb(0xa8, 0x55, 0xf7)),
    ("orange", Rgb(0xf9, 0x73, 0x16)),
    ("teal", Rgb(0x14, 0xb8, 0xa6)),
];

/// Returns the palette entry for a tag name, hashing stable across runs so the
/// same tag keeps its color even before a color is stored on disk.
pub fn tag_color(name: &str) -> Rgb {
    let idx = name.bytes().fold(0u32, |acc, byte| {
        acc.wrapping_mul(31).wrapping_add(byte as u32)
    }) as usize
        % TAG_PALETTE.len();
    TAG_PALETTE[idx].1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_is_rrggbb() {
        assert_eq!(Rgb(0x3b, 0x82, 0xf6).hex(), 0x3b82f6);
    }

    #[test]
    fn tag_color_is_stable() {
        assert_eq!(tag_color("work"), tag_color("work"));
        assert_eq!(tag_color(""), TAG_PALETTE[0].1);
    }
}
