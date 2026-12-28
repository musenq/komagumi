//! シーンをPNGに描く。

use std::path::Path;

use image::{DynamicImage, RgbaImage, imageops};
use komagumi_core::Scene;
use komagumi_core::layout::{Point, Polygon};
use komagumi_core::scene::{Gray, Item, Segment};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use tiny_skia::{
    Color, FillRule, IntSize, LineJoin, Mask, Paint, Path as SkPath, PathBuilder, Pixmap, PixmapPaint, Stroke,
    Transform,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{panel}: 画像 {path} を読み込めません: {message}")]
    Image { panel: String, path: String, message: String },
    #[error("この大きさでは描けません（{width}×{height}px）。dpiを下げてください")]
    TooLarge { width: f32, height: f32 },
    #[error("{path}: 保存できません: {message}")]
    Save { path: String, message: String },
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub dpi: f32,
    /// 塗り足しまで含めて描くか
    pub bleed: bool,
}

/// 描いた結果
pub struct Rendered {
    pub width: u32,
    pub height: u32,
    pub dpi: f32,
    /// RGBが1バイトずつ並ぶ
    pub rgb: Vec<u8>,
    pub warnings: Vec<String>,
}

const MAX_PIXELS: f32 = 200_000_000.0;

pub fn render(scene: &Scene, options: Options) -> Result<Rendered, Error> {
    let scale = options.dpi / 25.4;
    let bleed = if options.bleed { scene.bleed } else { 0.0 };
    let [width, height] = scene.size.map(|v| ((v + bleed * 2.0) * scale).round());
    let mut pixmap = (width * height <= MAX_PIXELS)
        .then(|| Pixmap::new(width as u32, height as u32))
        .flatten()
        .ok_or(Error::TooLarge { width, height })?;
    pixmap.fill(Color::WHITE);
    let to_px = Transform::from_row(scale, 0.0, 0.0, scale, bleed * scale, bleed * scale);
    let mut warnings = Vec::new();

    for item in &scene.items {
        match item {
            Item::Image { panel, path, clip, focus, zoom } => {
                let fail =
                    |message: String| Error::Image { panel: panel.clone(), path: path.display().to_string(), message };
                let image = load(path).map_err(fail)?;
                place(&mut pixmap, &image, clip, *focus, *zoom, to_px);
                // 印刷で粗く見える目安
                let shown = scale_to_cover(&image, clip, *zoom);
                let dpi = 25.4 / shown;
                if dpi < 200.0 {
                    warnings.push(format!("{panel}: 画像の解像度が低めです（仕上がりで約{dpi:.0}dpi）"));
                }
            }
            Item::Shapes { paths, stroke, fill } => {
                let paths: Vec<SkPath> = paths.iter().filter_map(|p| path_of(p)).collect();
                if let Some(width) = stroke {
                    // 塗る図形の線は、内側の半分が塗りで隠れるぶん太く引く
                    let width = if fill.is_some() { width * 2.0 } else { *width };
                    let line_join = if fill.is_some() { LineJoin::Round } else { LineJoin::Miter };
                    let stroke = Stroke { width, line_join, ..Stroke::default() };
                    for p in &paths {
                        pixmap.stroke_path(p, &ink(Gray(0)), &stroke, to_px, None);
                    }
                }
                if let Some(gray) = fill {
                    for p in &paths {
                        pixmap.fill_path(p, &ink(*gray), FillRule::Winding, to_px, None);
                    }
                }
            }
            Item::Glyphs { font, glyphs } => {
                let font = &scene.fonts.list[*font];
                // 読み込み時に確かめてあるので、ここで失敗することはない
                let Ok(face) = FontRef::from_index(&font.data, 0) else { continue };
                let outlines = face.outline_glyphs();
                for g in glyphs {
                    let Some(outline) = outlines.get(GlyphId::new(g.id)) else { continue };
                    let mut pen = Pen { path: PathBuilder::new(), origin: g.origin, matrix: g.matrix };
                    let settings = DrawSettings::unhinted(Size::new(1.0), LocationRef::default());
                    if outline.draw(settings, &mut pen).is_ok()
                        && let Some(p) = pen.path.finish()
                    {
                        pixmap.fill_path(&p, &ink(Gray(0)), FillRule::Winding, to_px, None);
                    }
                }
            }
        }
    }
    // 背景が不透明な白なので、アルファは捨ててよい
    let rgb = pixmap.data().as_chunks::<4>().0.iter().flat_map(|&[r, g, b, _]| [r, g, b]).collect();
    Ok(Rendered { width: pixmap.width(), height: pixmap.height(), dpi: options.dpi, rgb, warnings })
}

impl Rendered {
    /// 印刷ソフトで実寸になるよう、解像度の情報を付けて保存する
    pub fn save_png(&self, path: &Path) -> Result<(), Error> {
        let fail = |message: String| Error::Save { path: path.display().to_string(), message };
        let file = std::fs::File::create(path).map_err(|e| fail(e.to_string()))?;
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), self.width, self.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let ppm = (self.dpi / 0.0254).round() as u32;
        encoder.set_pixel_dims(Some(png::PixelDimensions { xppu: ppm, yppu: ppm, unit: png::Unit::Meter }));
        let mut writer = encoder.write_header().map_err(|e| fail(e.to_string()))?;
        writer.write_image_data(&self.rgb).map_err(|e| fail(e.to_string()))?;
        writer.finish().map_err(|e| fail(e.to_string()))
    }
}

fn load(path: &Path) -> Result<RgbaImage, String> {
    use image::ImageDecoder;
    let reader =
        image::ImageReader::open(path).and_then(image::ImageReader::with_guessed_format).map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().map_err(|e| e.to_string())?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    image.apply_orientation(orientation);
    Ok(image.into_rgba8())
}

/// 画像1pxを何mmにすると、コマをちょうど覆うか
fn scale_to_cover(image: &RgbaImage, clip: &Polygon, zoom: f32) -> f32 {
    let [l, t, r, b] = clip.bounds();
    ((r - l) / image.width() as f32).max((b - t) / image.height() as f32) * zoom
}

fn place(pixmap: &mut Pixmap, image: &RgbaImage, clip: &Polygon, focus: Point, zoom: f32, to_px: Transform) {
    let [l, t, r, b] = clip.bounds();
    let mm = scale_to_cover(image, clip, zoom);
    let (iw, ih) = (image.width() as f32, image.height() as f32);
    // 注目点をコマの中心に寄せる。ただし画像の端より外は見せない
    let start = |focus: f32, len: f32, view: f32| (focus * len - view / 2.0).clamp(0.0, (len - view).max(0.0));
    let (vw, vh) = ((r - l) / mm, (b - t) / mm);
    let (sx, sy) = (start(focus[0], iw, vw), start(focus[1], ih, vh));

    // 必要な範囲だけを切り出し、仕上がりのピクセル数へ直接縮める
    let (x0, y0) = (sx.floor() as u32, sy.floor() as u32);
    let (x1, y1) = ((sx + vw).ceil().min(iw) as u32, (sy + vh).ceil().min(ih) as u32);
    let (cw, ch) = (x1.saturating_sub(x0).max(1), y1.saturating_sub(y0).max(1));
    let k = mm * to_px.sx;
    // 端に隙間が出ないよう、1px大きめに描いて切り抜く
    let (tw, th) = ((cw as f32 * k).ceil() as u32 + 1, (ch as f32 * k).ceil() as u32 + 1);
    let filter = if k < 1.0 { imageops::FilterType::Lanczos3 } else { imageops::FilterType::CatmullRom };
    let mut part = imageops::resize(&*imageops::crop_imm(image, x0, y0, cw, ch), tw, th, filter);
    for p in part.pixels_mut() {
        let a = u16::from(p[3]);
        for c in 0..3 {
            p[c] = ((u16::from(p[c]) * a + 127) / 255) as u8;
        }
    }
    let (Some(size), Some(mut mask), Some(path)) =
        (IntSize::from_wh(tw, th), Mask::new(pixmap.width(), pixmap.height()), path_of(&polygon(clip)))
    else {
        return;
    };
    let Some(part) = Pixmap::from_vec(part.into_raw(), size) else { return };
    mask.fill_path(&path, FillRule::Winding, true, to_px);
    let x = (l - (sx - x0 as f32) * mm) * to_px.sx + to_px.tx;
    let y = (t - (sy - y0 as f32) * mm) * to_px.sy + to_px.ty;
    pixmap.draw_pixmap(
        x.floor() as i32,
        y.floor() as i32,
        part.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        Some(&mask),
    );
}

fn polygon(p: &Polygon) -> Vec<Segment> {
    let mut out: Vec<_> = p.0.iter().map(|p| Segment::Line(*p)).collect();
    if let Some(first) = p.0.first() {
        out[0] = Segment::Move(*first);
    }
    out.push(Segment::Close);
    out
}

fn path_of(segments: &[Segment]) -> Option<SkPath> {
    let mut pb = PathBuilder::new();
    for s in segments {
        match *s {
            Segment::Move(p) => pb.move_to(p[0], p[1]),
            Segment::Line(p) => pb.line_to(p[0], p[1]),
            Segment::Quad(a, p) => pb.quad_to(a[0], a[1], p[0], p[1]),
            Segment::Cubic(a, b, p) => pb.cubic_to(a[0], a[1], b[0], b[1], p[0], p[1]),
            Segment::Close => pb.close(),
        }
    }
    pb.finish()
}

fn ink(Gray(v): Gray) -> Paint<'static> {
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(v, v, v, 255);
    paint
}

/// フォントの輪郭を、ページ上の位置に変えながら受け取る
struct Pen {
    path: PathBuilder,
    origin: Point,
    matrix: [f32; 4],
}

impl Pen {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let [xx, yx, xy, yy] = self.matrix;
        (self.origin[0] + xx * x + xy * y, self.origin[1] + yx * x + yy * y)
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.line_to(x, y);
    }
    fn quad_to(&mut self, ax: f32, ay: f32, x: f32, y: f32) {
        let ((ax, ay), (x, y)) = (self.at(ax, ay), self.at(x, y));
        self.path.quad_to(ax, ay, x, y);
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let ((ax, ay), (bx, by), (x, y)) = (self.at(ax, ay), self.at(bx, by), self.at(x, y));
        self.path.cubic_to(ax, ay, bx, by, x, y);
    }
    fn close(&mut self) {
        self.path.close();
    }
}
