use super::PngQuality;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Tiff,
    Svg,
    Pdf,
}

impl Format {
    #[must_use]
    pub fn parse(extension: &str) -> Option<Self> {
        match extension.to_ascii_lowercase().as_str() {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "tif" | "tiff" => Some(Self::Tiff),
            "svg" => Some(Self::Svg),
            "pdf" => Some(Self::Pdf),
            _ => None,
        }
    }
    #[must_use]
    pub fn from_path(path: &Path) -> Option<Self> {
        Self::parse(path.extension()?.to_str()?)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Figure {
    pub size: [u32; 2],
    pub sampling: PngQuality,
    pub format: Format,
    pub dpi: u16,
    pub background: Option<[u8; 3]>,
    pub jpeg_quality: u8,
}

impl Figure {
    #[must_use]
    pub fn png(size: [u32; 2], sampling: PngQuality) -> Self {
        Self {
            size,
            sampling,
            format: Format::Png,
            dpi: 300,
            background: None,
            jpeg_quality: 95,
        }
    }

    /// # Errors
    /// Rejects invalid physical sizes and dimensions outside the render budget.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn pixels(mm: f64, dpi: u16) -> Result<u32, String> {
        let n = (mm * f64::from(dpi) / 25.4).round();
        if !(1.0..=65536.0).contains(&n) {
            return Err("physical size must produce 1..65536 pixels per edge".into());
        }
        Ok(n as u32)
    }

    /// # Errors
    /// Rejects unsupported formats, invalid backgrounds and incompatible JPEG options.
    pub fn new(
        path: &Path,
        size: [u32; 2],
        sampling: PngQuality,
        dpi: u16,
        bg: Option<&str>,
        quality: Option<u8>,
    ) -> Result<Self, String> {
        let format = Format::from_path(path)
            .ok_or("expected .png, .jpg, .jpeg, .tif, .tiff, .svg or .pdf")?;
        if dpi == 0 {
            return Err("--dpi must be positive".into());
        }
        if quality.is_some() && format != Format::Jpeg {
            return Err("--quality applies only to JPEG".into());
        }
        let jpeg_quality = quality.unwrap_or(95);
        if !(1..=100).contains(&jpeg_quality) {
            return Err("--quality expects 1..100".into());
        }
        if format == Format::Jpeg && size.iter().any(|&n| n > 65535) {
            return Err("JPEG dimensions cannot exceed 65535".into());
        }
        let background = match bg.unwrap_or(if format == Format::Jpeg {
            "white"
        } else {
            "transparent"
        }) {
            "white" => Some([255; 3]),
            "black" => Some([0; 3]),
            "transparent" if format == Format::Jpeg => {
                return Err("JPEG needs an opaque background".into());
            }
            "transparent" => None,
            value
                if value.starts_with('#')
                    && value.len() == 7
                    && value[1..].bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                let [_, r, g, b] = u32::from_str_radix(&value[1..], 16)
                    .map_err(|_| "invalid background")?
                    .to_be_bytes();
                Some([r, g, b])
            }
            _ => return Err("--bg expects transparent, white, black or #RRGGBB".into()),
        };
        Ok(Self {
            size,
            sampling,
            format,
            dpi,
            background,
            jpeg_quality,
        })
    }
}
