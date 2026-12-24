//! sRGB ICC profile bytes (IEC 61966-2-1, 3024 bytes).

/// sRGB 2014 ICC profile — embedded at compile time.
/// Source: assets/icc/srgb2014.icc (3024 bytes, IEC 61966-2-1).
pub const SRGB_ICC: &[u8] = include_bytes!("../../assets/icc/srgb2014.icc");
