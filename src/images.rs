use std::io::Read;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, DynamicImage};
use ratatui::layout::Size;
use ratatui_image::picker::Picker;
use ratatui_image::sliced::SlicedProtocol;
use ratatui_image::{FilterType, FontSize, Resize};

use crate::doc::DiagramKind;

/// Images taller than this are capped; because the reader scrolls line by line,
/// a taller image can still be seen in full by scrolling through it.
pub const MAX_IMAGE_ROWS: u16 = 40;

pub enum SlotStatus {
    Loading,
    Ready,
    Failed(String),
}

pub struct Slot {
    pub alt: String,
    pub source: String,
    pub diagram_kind: Option<DiagramKind>,
    pub status: SlotStatus,
    pub image: Option<DynamicImage>,
    pub protocol: Option<SlicedProtocol>,
    pub protocol_width: u16,
    pub cell_size: Option<Size>,
    pub base_dims: Option<(u32, u32)>,
    frames: Vec<(DynamicImage, Duration)>,
    frame_index: usize,
    next_frame: Option<Instant>,
}

impl Slot {
    pub fn loading(
        alt: String,
        source: String,
        diagram_kind: Option<DiagramKind>,
        dims: Option<(u32, u32)>,
    ) -> Self {
        Self {
            alt,
            source,
            diagram_kind,
            status: SlotStatus::Loading,
            image: None,
            protocol: None,
            protocol_width: 0,
            cell_size: None,
            base_dims: dims,
            frames: Vec::new(),
            frame_index: 0,
            next_frame: None,
        }
    }

    pub fn failed(
        alt: String,
        source: String,
        diagram_kind: Option<DiagramKind>,
        error: String,
    ) -> Self {
        Self {
            alt,
            source,
            diagram_kind,
            status: SlotStatus::Failed(error),
            image: None,
            protocol: None,
            protocol_width: 0,
            cell_size: None,
            base_dims: None,
            frames: Vec::new(),
            frame_index: 0,
            next_frame: None,
        }
    }

    pub fn set_ready(&mut self, image: DynamicImage) {
        self.base_dims = Some((image.width(), image.height()));
        self.image = Some(image);
        self.status = SlotStatus::Ready;
        self.frames.clear();
        self.frame_index = 0;
        self.next_frame = None;
        self.protocol = None;
        self.cell_size = None;
        self.protocol_width = 0;
    }

    pub fn set_animation(&mut self, frames: Vec<(DynamicImage, Duration)>) {
        if frames.is_empty() {
            return;
        }
        self.base_dims = Some((frames[0].0.width(), frames[0].0.height()));
        self.image = Some(frames[0].0.clone());
        self.status = SlotStatus::Ready;
        self.frames = frames;
        self.frame_index = 0;
        self.next_frame = self
            .frames
            .first()
            .map(|(_, delay)| Instant::now() + animation_delay(*delay));
        self.protocol = None;
        self.cell_size = None;
        self.protocol_width = 0;
    }

    pub fn advance_animation(&mut self, now: Instant) -> bool {
        if self.frames.len() < 2 || self.next_frame.is_none_or(|deadline| now < deadline) {
            return false;
        }
        self.frame_index = (self.frame_index + 1) % self.frames.len();
        let (image, delay) = &self.frames[self.frame_index];
        self.image = Some(image.clone());
        self.next_frame = Some(now + animation_delay(*delay));
        self.protocol = None;
        self.cell_size = None;
        self.protocol_width = 0;
        true
    }

    pub fn set_failed(&mut self, error: String) {
        self.status = SlotStatus::Failed(error);
        self.image = None;
        self.frames.clear();
        self.next_frame = None;
        self.protocol = None;
        self.cell_size = None;
    }

    pub fn error(&self) -> Option<&str> {
        match &self.status {
            SlotStatus::Failed(error) => Some(error),
            _ => None,
        }
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.status, SlotStatus::Loading)
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.status, SlotStatus::Ready)
    }

    pub fn display_size(&self, font: FontSize, max_width: u16) -> Size {
        if let Some(size) = self.cell_size {
            return Size::new(size.width.clamp(1, max_width.max(1)), size.height);
        }
        if let Some(dims) = self.base_dims {
            return fit_cells(dims, font, max_width, MAX_IMAGE_ROWS);
        }
        Size::new(max_width.clamp(1, 48), 6)
    }

    pub fn invalidate_protocol(&mut self) {
        self.protocol = None;
        self.protocol_width = 0;
        self.cell_size = None;
    }

    /// Build (or rebuild) the terminal protocol for the current content width.
    pub fn ensure_protocol(&mut self, picker: &Picker, max_width: u16) {
        if !self.is_ready() || self.image.is_none() {
            return;
        }
        let max_width = max_width.max(1);
        if self.protocol.is_some() && self.protocol_width == max_width {
            return;
        }
        let Some(image) = self.image.as_ref() else {
            return;
        };
        let target = fit_cells(
            (image.width(), image.height()),
            picker.font_size(),
            max_width,
            MAX_IMAGE_ROWS,
        );
        match SlicedProtocol::new_with_resize(
            picker,
            image.clone(),
            target,
            Resize::Fit(Some(FilterType::Triangle)),
        ) {
            Ok(protocol) => {
                self.protocol = Some(protocol);
                self.cell_size = Some(target);
                self.protocol_width = max_width;
            }
            Err(err) => {
                self.set_failed(format!("cannot encode image for this terminal: {err}"));
            }
        }
    }

    pub fn caption(&self) -> String {
        let base = if self.alt.is_empty() {
            if self.diagram_kind.is_some() {
                "diagram".to_string()
            } else {
                file_name(&self.source)
            }
        } else {
            self.alt.clone()
        };
        match self.diagram_kind {
            Some(kind) => format!("{base} · {}", kind.label()),
            None => base,
        }
    }
}

pub fn file_name(source: &str) -> String {
    Path::new(source)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| source.to_string())
}

pub fn fit_cells(pixel: (u32, u32), font: FontSize, max_width: u16, max_height: u16) -> Size {
    let cell_w = u64::from(font.width.max(1));
    let cell_h = u64::from(font.height.max(1));
    let max_w = u64::from(max_width.max(1));
    let max_h = u64::from(max_height.max(1));

    let natural_w = u64::from(pixel.0).div_ceil(cell_w);
    let natural_h = u64::from(pixel.1).div_ceil(cell_h);
    let natural_w = natural_w.max(1);
    let natural_h = natural_h.max(1);

    if natural_w <= max_w && natural_h <= max_h {
        return Size::new(natural_w as u16, natural_h as u16);
    }

    let scale = (max_w as f64 / natural_w as f64).min(max_h as f64 / natural_h as f64);
    let width = ((natural_w as f64 * scale).round() as u64).clamp(1, max_w);
    let height = ((natural_h as f64 * scale).round() as u64).clamp(1, max_h);
    Size::new(width as u16, height as u16)
}

pub fn load_image(path: &Path) -> Result<DynamicImage> {
    if is_svg(path) {
        return load_svg(path);
    }
    let image = image::ImageReader::open(path)
        .with_context(|| format!("cannot open image {}", path.display()))?
        .with_guessed_format()
        .with_context(|| format!("cannot detect image format of {}", path.display()))?
        .decode()
        .with_context(|| format!("cannot decode image {}", path.display()))?;
    Ok(limit_size(image))
}

pub fn load_animation(path: &Path) -> Result<Vec<(DynamicImage, Duration)>> {
    let file = std::fs::File::open(path)
        .with_context(|| format!("cannot open animation {}", path.display()))?;
    let decoder = GifDecoder::new(std::io::BufReader::new(file))
        .with_context(|| format!("cannot decode GIF {}", path.display()))?;
    let frames = decoder
        .into_frames()
        .collect_frames()
        .with_context(|| format!("cannot read GIF frames {}", path.display()))?;
    Ok(frames
        .into_iter()
        .map(|frame| {
            let delay = frame.delay().into();
            (DynamicImage::ImageRgba8(frame.into_buffer()), delay)
        })
        .collect())
}

fn animation_delay(delay: Duration) -> Duration {
    let millis = delay.as_millis() as u64;
    Duration::from_millis(millis.clamp(40, 1000))
}

pub fn dimensions(path: &Path) -> Result<(u32, u32)> {
    if is_svg(path) {
        return svg_dimensions(path);
    }
    image::image_dimensions(path)
        .with_context(|| format!("cannot read image dimensions of {}", path.display()))
}

fn is_svg(path: &Path) -> bool {
    if let Some(extension) = path.extension() {
        if extension.eq_ignore_ascii_case("svg") || extension.eq_ignore_ascii_case("svgz") {
            return true;
        }
        if [
            "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "ico", "qoi", "tga", "hdr",
            "avif", "exr", "pnm", "dds", "ff",
        ]
        .iter()
        .any(|known| extension.eq_ignore_ascii_case(known))
        {
            return false;
        }
    }
    // Allow extensionless SVG files: sniff only a small XML header.
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = [0u8; 2048];
    let Ok(read) = file.read(&mut head) else {
        return false;
    };
    let head = String::from_utf8_lossy(&head[..read]);
    let trimmed = head.trim_start_matches(['\u{feff}', ' ', '\n', '\r', '\t']);
    trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg"))
}

fn svg_has_text(data: &[u8]) -> bool {
    const NEEDLES: [&[u8]; 4] = [b"<text", b"<tspan", b":text", b":tspan"];
    NEEDLES
        .iter()
        .any(|needle| data.windows(needle.len()).any(|window| window == *needle))
}

fn svg_dimensions(path: &Path) -> Result<(u32, u32)> {
    let data =
        std::fs::read(path).with_context(|| format!("cannot read SVG {}", path.display()))?;
    let tree = resvg::usvg::Tree::from_data(&data, &resvg::usvg::Options::default())
        .map_err(|error| anyhow::anyhow!("cannot parse SVG {}: {error}", path.display()))?;
    let (_, width, height) = svg_render_size(tree.size());
    Ok((width, height))
}

fn svg_render_size(size: resvg::usvg::Size) -> (f32, u32, u32) {
    let scale = (1600.0 / size.width())
        .min(2400.0 / size.height())
        .clamp(0.05, 8.0);
    let width = (size.width() * scale).round().max(1.0) as u32;
    let height = (size.height() * scale).round().max(1.0) as u32;
    (scale, width, height)
}

fn font_database() -> Arc<resvg::usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<resvg::usvg::fontdb::Database>> = OnceLock::new();
    Arc::clone(FONTS.get_or_init(|| {
        let mut database = resvg::usvg::fontdb::Database::new();
        database.load_system_fonts();
        Arc::new(database)
    }))
}

/// Font inventory for `--doctor`. SVG text (and raster diagram labels) need
/// system fonts; without a CJK family, Chinese labels render as boxes.
pub fn font_report() -> String {
    let database = font_database();
    let faces = database.len();
    let mut cjk: Option<String> = None;
    for face in database.faces() {
        for (family, _) in &face.families {
            let name = family.to_lowercase();
            let looks_cjk = [
                "cjk",
                "wenquanyi",
                "yahei",
                "pingfang",
                "source han",
                "noto sans sc",
                "noto sans tc",
                "noto sans jp",
                "noto serif sc",
                "droid sans fallback",
                "simhei",
                "simsun",
                "sarasa",
                "arphic",
                "uming",
                "ukai",
            ]
            .iter()
            .any(|needle| name.contains(needle));
            if looks_cjk {
                cjk = Some(family.clone());
                break;
            }
        }
        if cjk.is_some() {
            break;
        }
    }
    match cjk {
        Some(family) => format!("{faces} faces · CJK: {family}"),
        None => format!("{faces} faces · CJK: none found (CJK text may render as boxes)"),
    }
}

fn load_svg(path: &Path) -> Result<DynamicImage> {
    let data =
        std::fs::read(path).with_context(|| format!("cannot read SVG {}", path.display()))?;
    let compressed = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("svgz"));
    let options = resvg::usvg::Options {
        resources_dir: path.parent().map(Path::to_path_buf),
        fontdb: if compressed || svg_has_text(&data) {
            font_database()
        } else {
            Default::default()
        },
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_data(&data, &options)
        .map_err(|error| anyhow::anyhow!("cannot parse SVG {}: {error}", path.display()))?;
    let (scale, width, height) = svg_render_size(tree.size());
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height).with_context(|| {
        format!(
            "cannot allocate {width}x{height} pixmap for {}",
            path.display()
        )
    })?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let png = pixmap
        .encode_png()
        .with_context(|| format!("cannot encode SVG {} as PNG", path.display()))?;
    let image = image::load_from_memory(&png)
        .with_context(|| format!("cannot decode rendered SVG {}", path.display()))?;
    Ok(limit_size(image))
}

fn limit_size(image: DynamicImage) -> DynamicImage {
    const MAX_PIXELS: u32 = 2400;
    if image.width() <= MAX_PIXELS && image.height() <= MAX_PIXELS {
        return image;
    }
    let scale =
        (MAX_PIXELS as f64 / image.width() as f64).min(MAX_PIXELS as f64 / image.height() as f64);
    let width = (image.width() as f64 * scale).round().max(1.0) as u32;
    let height = (image.height() as f64 * scale).round().max(1.0) as u32;
    image.resize(width, height, FilterType::Triangle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_without_upscaling() {
        let font = FontSize::new(10, 20);
        let size = fit_cells((100, 100), font, 40, 40);
        assert_eq!(size, Size::new(10, 5));
    }

    #[test]
    fn reads_and_loads_png_asset() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assets/sample.png");
        assert!(!is_svg(&path));
        assert_eq!(dimensions(&path).expect("png dimensions"), (640, 360));
        let image = load_image(&path).expect("load png");
        assert_eq!((image.width(), image.height()), (640, 360));
    }

    #[test]
    fn renders_local_svg_asset() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assets/sample.svg");
        let dimensions = dimensions(&path).expect("svg dimensions");
        assert!(dimensions.0 > 0 && dimensions.1 > 0);
        let image = load_image(&path).expect("render svg");
        assert!(image.width() > 0);
        assert!(image.height() > 0);
    }

    #[test]
    fn svg_viewbox_is_used_for_aspect_ratio() {
        let path = std::env::temp_dir().join(format!("md-rs-viewbox-{}.svg", std::process::id()));
        std::fs::write(
            &path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100"><rect width="200" height="100" fill="#000"/></svg>"##,
        )
        .unwrap();
        let (width, height) = dimensions(&path).expect("viewbox dimensions");
        assert!(width > height, "unexpected size {width}x{height}");
        let image = load_image(&path).expect("render viewbox svg");
        assert!(image.width() > image.height());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn detects_extensionless_svg() {
        let path = std::env::temp_dir().join(format!("md-rs-svg-named-{}", std::process::id()));
        std::fs::write(
            &path,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"></svg>"#,
        )
        .unwrap();
        assert!(is_svg(&path));
        let (width, height) = dimensions(&path).expect("dimensions");
        assert_eq!(width / height, 2);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn caps_height_and_keeps_aspect() {
        let font = FontSize::new(10, 20);
        let size = fit_cells((2000, 4000), font, 80, 30);
        assert!(size.width <= 80);
        assert!(size.height <= 30);
        assert!(size.width > 0);
        assert!(size.height > 0);
    }
}
