//! Vector annotations and final file encoding, independent of the desktop host.
use crate::commands::{Figure, Format};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use resvg::{tiny_skia, usvg};
use std::{
    fmt::Write as _,
    io::{self, Write as _},
    path::Path,
};

type Point = [f32; 2];
type Rgb = [u8; 3];
pub enum Mark {
    Line(Point, Point, f32, Rgb),
    Circle(Point, f32, Rgb),
    Rect(Point, Point, Rgb),
    Text(Point, f32, Rgb, bool, String),
}

fn color([r, g, b]: Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[allow(clippy::many_single_char_names)]
fn svg(opts: Figure, pixels: Option<&[u8]>, marks: &[Mark]) -> io::Result<String> {
    let [w, h] = opts.size;
    let mm = |n| f64::from(n) * 25.4 / f64::from(opts.dpi);
    let mut doc = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{}mm" height="{}mm" viewBox="0 0 {w} {h}">"#,
        mm(w),
        mm(h)
    );
    if let Some(bg) = opts.background {
        let _ = write!(
            doc,
            r#"<rect width="{w}" height="{h}" fill="{}"/>"#,
            color(bg)
        );
    }
    if let Some(rgba) = pixels {
        let mut png = Vec::new();
        super::encode_png(&mut png, opts.size, rgba, None)?;
        let _ = write!(
            doc,
            r#"<image width="{w}" height="{h}" xlink:href="data:image/png;base64,"#
        );
        STANDARD.encode_string(png, &mut doc);
        doc.push_str("\"/>");
    }
    for mark in marks {
        let _ = match mark {
            Mark::Line([x, y], [u, v], width, c) => write!(
                doc,
                r#"<line x1="{x}" y1="{y}" x2="{u}" y2="{v}" stroke="{}" stroke-width="{width}" stroke-linecap="round"/>"#,
                color(*c)
            ),
            Mark::Circle([x, y], r, c) => write!(
                doc,
                r#"<circle cx="{x}" cy="{y}" r="{r}" fill="{}"/>"#,
                color(*c)
            ),
            Mark::Rect([x, y], [a, b], c) => write!(
                doc,
                r#"<rect x="{x}" y="{y}" width="{a}" height="{b}" fill="{}"/>"#,
                color(*c)
            ),
            Mark::Text([x, y], size, c, mono, text) => {
                let font = if *mono { "monospace" } else { "sans-serif" };
                let text = text
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                write!(
                    doc,
                    r#"<text x="{x}" y="{y}" text-anchor="middle" font-family="{font}" font-size="{size}" fill="{}" xml:space="preserve">{text}</text>"#,
                    color(*c)
                )
            }
        };
    }
    doc.push_str("</svg>");
    Ok(doc)
}

fn tree(doc: &str, opts: Figure, marks: &[Mark]) -> io::Result<usvg::Tree> {
    let mut options = usvg::Options {
        dpi: f32::from(opts.dpi),
        ..usvg::Options::default()
    };
    if marks.iter().any(|m| matches!(m, Mark::Text(..))) {
        let fonts = options.fontdb_mut();
        fonts.load_system_fonts();
        let family = fonts
            .faces()
            .find_map(|f| {
                f.families
                    .first()
                    .filter(|(name, _)| {
                        matches!(
                            name.as_str(),
                            "Arial" | "DejaVu Sans" | "Liberation Sans" | "Helvetica"
                        )
                    })
                    .map(|(name, _)| name.clone())
            })
            .or_else(|| {
                fonts
                    .faces()
                    .next()?
                    .families
                    .first()
                    .map(|(name, _)| name.clone())
            })
            .ok_or_else(|| io::Error::other("no fonts for image annotations"))?;
        fonts.set_sans_serif_family(family.clone());
        options.font_family = family;
    }
    usvg::Tree::from_str(doc, &options).map_err(io::Error::other)
}

fn encode(
    file: &mut std::fs::File,
    opts: Figure,
    pixels: Option<Vec<u8>>,
    marks: &[Mark],
) -> io::Result<()> {
    let [w, h] = opts.size;
    if matches!(opts.format, Format::Pdf | Format::Svg) {
        let mut pixels = pixels;
        if let Some(rgba) = &mut pixels {
            super::straight_alpha(rgba);
        }
        let doc = svg(opts, pixels.as_deref(), marks)?;
        drop(pixels);
        if opts.format == Format::Svg {
            return file.write_all(doc.as_bytes());
        }
        let source = tree(&doc, opts, marks)?;
        drop(doc);
        let pdf = svg2pdf::to_pdf(
            &source,
            svg2pdf::ConversionOptions::default(),
            svg2pdf::PageOptions {
                dpi: f32::from(opts.dpi),
            },
        )
        .map_err(|e| io::Error::other(format!("PDF conversion failed: {e:?}")))?;
        return file.write_all(&pdf);
    }
    let mut rgba = pixels.unwrap_or_else(|| vec![0; (w * h) as usize * 4]);
    if !marks.is_empty() {
        let overlay = Figure {
            background: None,
            ..opts
        };
        let source = tree(&svg(overlay, None, marks)?, opts, marks)?;
        let mut dest = tiny_skia::PixmapMut::from_bytes(&mut rgba, w, h)
            .ok_or_else(|| io::Error::other("invalid annotation canvas"))?;
        resvg::render(&source, tiny_skia::Transform::identity(), &mut dest);
    }
    if let Some(bg) = opts.background {
        for p in rgba.as_chunks_mut::<4>().0 {
            let inverse = 255 - u16::from(p[3]);
            for (channel, b) in p[..3].iter_mut().zip(bg) {
                *channel = channel.saturating_add(
                    u8::try_from((inverse * u16::from(b) + 127) / 255).unwrap_or(255),
                );
            }
            p[3] = 255;
        }
    } else {
        super::straight_alpha(&mut rgba);
    }
    match opts.format {
        Format::Png => super::encode_png(file, opts.size, &rgba, Some(opts.dpi)),
        Format::Jpeg => {
            use image::codecs::jpeg::{JpegEncoder, PixelDensity};
            for i in 0..(w * h) as usize {
                rgba.copy_within(4 * i..4 * i + 3, 3 * i);
            }
            rgba.truncate((w * h) as usize * 3);
            let mut encoder = JpegEncoder::new_with_quality(file, opts.jpeg_quality);
            encoder.set_pixel_density(PixelDensity::dpi(opts.dpi));
            encoder
                .encode(&rgba, w, h, image::ExtendedColorType::Rgb8)
                .map_err(io::Error::other)
        }
        Format::Tiff => {
            use tiff::{
                encoder::{Compression, Rational, TiffEncoder, colortype::RGB8},
                tags::{ExtraSamples, ResolutionUnit},
            };
            let mut encoder = TiffEncoder::new(file)
                .map_err(io::Error::other)?
                .with_compression(Compression::Deflate(tiff::encoder::DeflateLevel::Balanced));
            let mut page = encoder.new_image::<RGB8>(w, h).map_err(io::Error::other)?;
            page.extra_samples(&[ExtraSamples::UnassociatedAlpha])
                .map_err(io::Error::other)?;
            page.resolution(
                ResolutionUnit::Inch,
                Rational {
                    n: opts.dpi.into(),
                    d: 1,
                },
            );
            page.write_data(&rgba).map_err(io::Error::other)
        }
        _ => Err(io::Error::other("invalid raster format")),
    }
}

pub fn write(
    path: &Path,
    opts: Figure,
    pixels: Option<Vec<u8>>,
    marks: &[Mark],
) -> Result<(), String> {
    super::validate_size(opts.size)?;
    if opts.dpi == 0
        || pixels
            .as_ref()
            .is_some_and(|p| p.len() != (opts.size[0] * opts.size[1]) as usize * 4)
    {
        return Err("invalid image data or DPI".into());
    }
    if pixels.is_none() && marks.is_empty() {
        return Err("nothing to export".into());
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    encode(file.as_file_mut(), opts, pixels, marks).map_err(|e| e.to_string())?;
    file.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}
