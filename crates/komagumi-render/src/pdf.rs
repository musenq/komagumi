//! シーンを1冊のPDFに書き出す。文字は輪郭にせず、フォントを埋め込む。

use komagumi_core::{tr, trf};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use komagumi_core::Scene;
use komagumi_core::compose::outline;
use komagumi_core::manuscript::Language;
use komagumi_core::overlay::rectangle;
use komagumi_core::scene::{Color, Glyph, Gradient, Item, Segment, Shadow};
use krilla::Document;
use krilla::color::{luma, rgb};
use krilla::geom::{PathBuilder, Point, Rect, Size, Transform};
use krilla::image::{BitsPerComponent, CustomImage, Image, ImageColorspace};
use krilla::metadata::{Metadata, TextDirection};
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::{Fill, FillRule, LineJoin, LinearGradient, SpreadMethod, Stop, Stroke};
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph};

use crate::{Error, Rendered, Source, glyph, gray};

/// 1mmの長さ（ポイント）
const PT: f32 = 72.0 / 25.4;

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub title: String,
    pub authors: Vec<String>,
    pub language: Language,
    /// 右から左へめくる
    pub rtl: bool,
    /// 塗り足しまで含めるか。仕上がりの位置はTrimBoxに入れる
    pub bleed: bool,
    /// 画像を劣化させずに埋め込む。偽なら、小さくなる画像を高画質のJPEGにする
    pub lossless: bool,
}

/// 並べて見比べても、違いがまず分からない画質
const JPEG_QUALITY: u8 = 90;

/// 白黒の絵をJPEGにするのは、大きさがこの割合より小さくなるときだけ。線のまわりのにじみを防ぐ
const WORTH: f32 = 0.6;

/// 絵のファイルと、そのうちの1人だけを使うときの点
type Drawn = (PathBuf, Option<[u32; 2]>);

fn drawn(path: &Path, pick: Option<[f32; 2]>) -> Drawn {
    (path.to_owned(), pick.map(|p| p.map(f32::to_bits)))
}

/// PDFを組み立てる。ページを1つずつ渡すので、全ページのシーンを同時に持たなくてよい
pub struct Pdf {
    document: Document,
    options: Options,
    /// 同じ画像とフォントは1度だけ埋め込む
    images: HashMap<Drawn, Image>,
    fonts: HashMap<String, Font>,
}

impl Pdf {
    pub fn new(options: Options) -> Self {
        let mut document = Document::new();
        let direction = if options.rtl { TextDirection::RightToLeft } else { TextDirection::LeftToRight };
        document.set_metadata(
            Metadata::new()
                .title(options.title.clone())
                .authors(options.authors.clone())
                .language(options.language.code().into())
                .creator("komagumi".into())
                .text_direction(direction),
        );
        Self { document, options, images: HashMap::new(), fonts: HashMap::new() }
    }

    pub fn add_page(&mut self, scene: &Scene) -> Result<(), Error> {
        // 画像とフォントを先に読み、失敗したらページを足さない
        for item in &scene.items {
            if let Item::Image { panel, path, pick, .. } = item
                && !self.images.contains_key(&drawn(path, *pick))
            {
                let image = image(Source { path, pick: *pick }, self.options.lossless).map_err(|message| {
                    Error::Image { panel: panel.clone(), path: path.display().to_string(), message }
                })?;
                self.images.insert(drawn(path, *pick), image);
            }
        }
        for font in &scene.fonts.list {
            if !self.fonts.contains_key(&font.name) {
                let data: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(font.data.clone());
                let loaded = Font::new(data.into(), 0).ok_or_else(|| {
                    Error::Pdf(trf!("フォント「{}」を埋め込めません", "The font \"{}\" cannot be embedded", font.name))
                })?;
                self.fonts.insert(font.name.clone(), loaded);
            }
        }

        let [left, top, right, bottom] = if self.options.bleed { scene.edges } else { [0.0; 4] };
        let [width, height] = [(scene.size[0] + left + right) * PT, (scene.size[1] + top + bottom) * PT];
        let trim = Rect::from_xywh(left * PT, top * PT, scene.size[0] * PT, scene.size[1] * PT);
        // トンボがあれば、塗り足しはその内側まで
        let [l, t, r, b] = [left, top, right, bottom].map(|v| v.min(scene.bleed));
        let size = [scene.size[0] + l + r, scene.size[1] + t + b].map(|v| v * PT);
        let bled = Rect::from_xywh((left - l) * PT, (top - t) * PT, size[0], size[1]);
        let settings = PageSettings::from_wh(width, height)
            .ok_or_else(|| Error::Pdf(tr!("ページの寸法が正しくありません", "The page size is not valid").into()))?
            .with_trim_box(trim)
            .with_bleed_box(bled);
        let mut page = self.document.start_page_with(settings);
        let mut surface = page.surface();
        surface.push_transform(&Transform::from_row(PT, 0.0, 0.0, PT, left * PT, top * PT));
        let area = [-left, -top, scene.size[0] + right, scene.size[1] + bottom];
        if scene.background != Color::WHITE {
            draw(&mut surface, path_of(&rectangle(area)).as_slice(), Some(ink(scene.background)), None);
        }
        for item in &scene.items {
            let clip = match item {
                Item::Image { .. } => None,
                Item::Shapes { clip, .. } | Item::Glyphs { clip, .. } => clip.as_ref().map(|c| path_of(&outline(&c.0))),
            };
            match &clip {
                Some(Some(clip)) => surface.push_clip_path(clip, &FillRule::NonZero),
                // つぶれたコマの中には、何も見えない
                Some(None) => continue,
                None => {}
            }
            match item {
                Item::Image { path, clip, fit, pick, .. } => {
                    let image = self.images.get(&drawn(path, *pick));
                    let (Some(clip), Some(image)) = (path_of(&outline(&clip.0)), image) else {
                        continue;
                    };
                    let [x, y] = fit.to_page([0.0, 0.0]);
                    let Some(size) = Size::from_wh(fit.image[0] * fit.scale, fit.image[1] * fit.scale) else {
                        continue;
                    };
                    surface.push_clip_path(&clip, &FillRule::NonZero);
                    // 反転するときの (x, y) は、絵の右上になる
                    let turn = if fit.flip { -1.0 } else { 1.0 };
                    surface.push_transform(&Transform::from_row(turn, 0.0, 0.0, 1.0, x, y));
                    surface.draw_image(image.clone(), size);
                    surface.pop();
                    surface.pop();
                }
                // 透ける塗りでは、線と影を塗りで隠せないので、図形の外側だけに描く
                Item::Shapes { paths, stroke, fill: Some(fill), opacity, shadow, .. } if *opacity < 1.0 => {
                    let whole: Vec<_> = path_of(&paths.concat()).into_iter().collect();
                    let edge = stroke.map(|(width, color)| pen(color, width * 2.0, LineJoin::Round));
                    if edge.is_some() || shadow.is_some() {
                        // 紙を覆う四角から図形を抜いた形で、1つずつ切り抜く
                        let around = rectangle([-1e4, -1e4, 1e4, 1e4]);
                        let holes: Vec<_> =
                            paths.iter().filter_map(|p| path_of(&[around.as_slice(), p].concat())).collect();
                        holes.iter().for_each(|p| surface.push_clip_path(p, &FillRule::EvenOdd));
                        if let Some(shadow) = shadow {
                            cast(&mut surface, &whole, stroke.map(|(width, _)| width), *shadow);
                        }
                        if edge.is_some() {
                            draw(&mut surface, &whole, None, edge);
                        }
                        holes.iter().for_each(|_| surface.pop());
                    }
                    if *opacity > 0.0 {
                        let fill = Fill { opacity: normal(*opacity), rule: FillRule::NonZero, ..ink(*fill) };
                        draw(&mut surface, &whole, Some(fill), None);
                    }
                }
                Item::Shapes { paths, stroke, fill, shadow, .. } => {
                    let paths: Vec<_> = paths.iter().filter_map(|p| path_of(p)).collect();
                    if let Some(shadow) = shadow {
                        // 線だけの図形では、線の半分が外に出る
                        let half = if fill.is_some() { 1.0 } else { 0.5 };
                        cast(&mut surface, &paths, stroke.map(|(width, _)| width * half), *shadow);
                    }
                    if let Some((width, color)) = stroke {
                        // 塗る図形の線は、内側の半分が塗りで隠れるぶん太く引く
                        let (width, join) =
                            if fill.is_some() { (width * 2.0, LineJoin::Round) } else { (*width, LineJoin::Miter) };
                        draw(&mut surface, &paths, None, Some(pen(*color, width, join)));
                    }
                    if let Some(color) = fill {
                        draw(&mut surface, &paths, Some(ink(*color)), None);
                    }
                }
                Item::Glyphs { glyphs, text, color, gradient, outlines, shadow, .. } => {
                    let paths: Vec<_> = if outlines.is_empty() && shadow.is_none() {
                        vec![]
                    } else {
                        glyph::paths(&scene.fonts.list, glyphs).iter().filter_map(|p| path_of(p)).collect()
                    };
                    if let Some(shadow) = shadow {
                        cast(&mut surface, &paths, outlines.first().map(|o| o.0), *shadow);
                    }
                    for (width, color) in outlines {
                        draw(&mut surface, &paths, None, Some(pen(*color, width * 2.0, LineJoin::Round)));
                    }
                    surface.set_stroke(None);
                    surface.set_fill(Some(ink(*color)));
                    for run in glyphs.chunk_by(|a, b| a.font == b.font && a.matrix == b.matrix) {
                        if let Some(font) = self.fonts.get(&scene.fonts.list[run[0].font].name) {
                            draw_text(&mut surface, font, run, text, gradient.as_ref().map(|g| (*color, g)));
                        }
                    }
                }
            }
            if clip.is_some() {
                surface.pop();
            }
        }
        surface.pop();
        surface.finish();
        page.finish();
        Ok(())
    }

    pub fn finish(self) -> Result<Vec<u8>, Error> {
        self.document.finish().map_err(|e| Error::Pdf(format!("{e:?}")))
    }
}

/// 同じ書体で、同じ向きと大きさの字形を続けて描く
fn draw_text(surface: &mut Surface, font: &Font, run: &[Glyph], text: &str, colors: Option<(Color, &Gradient)>) {
    let [xx, yx, xy, yy] = run[0].matrix;
    let origin = run[0].origin;
    let det = xx * yy - xy * yx;
    if det == 0.0 {
        return;
    }
    let glyphs: Vec<_> = run
        .iter()
        .map(|g| {
            // ページ上の位置を、字形の座標（em単位、yは上向き）に戻す
            let d = [g.origin[0] - origin[0], g.origin[1] - origin[1]];
            KrillaGlyph {
                glyph_id: GlyphId::new(g.id),
                text_range: g.text[0]..g.text[1],
                x_advance: 0.0,
                x_offset: (yy * d[0] - xy * d[1]) / det,
                y_offset: (xx * d[1] - yx * d[0]) / det,
                y_advance: 0.0,
                location: None,
            }
        })
        .collect();
    // krillaの座標はyが下向きなので、2列目の符号を変える
    let to_page = Transform::from_row(xx, yx, -xy, -yy, origin[0], origin[1]);
    if let Some((color, gradient)) = colors {
        // 色の移る向きは、ページ上の位置で決めてある
        surface.set_fill(Some(blend(color, gradient, to_page.invert().unwrap_or_default())));
    }
    surface.push_transform(&to_page);
    surface.draw_glyphs(Point::from_xy(0.0, 0.0), &glyphs, font.clone(), text, 1.0, false);
    surface.pop();
}

/// 影を描く。重なった所が濃くならないよう、まとめてから透かす。`edge` は、縁の外に見える線の太さ
fn cast(
    surface: &mut Surface,
    paths: &[krilla::geom::Path],
    edge: Option<f32>,
    Shadow { offset: [x, y], color, opacity }: Shadow,
) {
    surface.push_transform(&Transform::from_translate(x, y));
    surface.push_opacity(normal(opacity));
    if let Some(width) = edge {
        draw(surface, paths, None, Some(pen(color, width * 2.0, LineJoin::Round)));
    }
    draw(surface, paths, Some(ink(color)), None);
    surface.pop();
    surface.pop();
}

/// `color` から移っていく色。`transform` は、ページ上の位置から、今の座標への変換
fn blend(color: Color, gradient: &Gradient, transform: Transform) -> Fill {
    let [[x1, y1], [x2, y2]] = gradient.line;
    let gray = [color, gradient.to].iter().all(|c| c.0[0] == c.0[1] && c.0[1] == c.0[2]);
    // 端と端は、同じ種類の色で書く
    let stop = |offset: f32, Color([r, g, b]): Color| Stop {
        offset: normal(offset),
        color: if gray { luma::Color::new(r).into() } else { rgb::Color::new(r, g, b).into() },
        opacity: NormalizedF32::ONE,
    };
    let stops = vec![stop(0.0, color), stop(1.0, gradient.to)];
    let paint =
        LinearGradient { x1, y1, x2, y2, transform, spread_method: SpreadMethod::Pad, stops, anti_alias: false };
    Fill { paint: paint.into(), ..Fill::default() }
}

fn draw(surface: &mut Surface, paths: &[krilla::geom::Path], fill: Option<Fill>, stroke: Option<Stroke>) {
    surface.set_fill(fill);
    surface.set_stroke(stroke);
    for p in paths {
        surface.draw_path(p);
    }
}

/// 黒や灰色はグレースケールで入れる。印刷のときに、4色の重ね刷りになるのを防ぐ
fn paint(Color([r, g, b]): Color) -> krilla::paint::Paint {
    if r == g && g == b { luma::Color::new(r).into() } else { rgb::Color::new(r, g, b).into() }
}

fn ink(color: Color) -> Fill {
    Fill { paint: paint(color), ..Fill::default() }
}

/// 0〜1に収めた濃さ
fn normal(opacity: f32) -> NormalizedF32 {
    NormalizedF32::new(opacity.clamp(0.0, 1.0)).unwrap_or(NormalizedF32::ONE)
}

fn pen(color: Color, width: f32, line_join: LineJoin) -> Stroke {
    Stroke { paint: paint(color), width, line_join, ..Stroke::default() }
}

/// 撮影の向きの情報がないJPEGは、圧縮し直さずにそのまま埋め込む
fn image(source: Source, lossless: bool) -> Result<Image, String> {
    let data = std::fs::read(source.path).map_err(|e| e.to_string())?;
    if image::guess_format(&data).is_ok_and(|f| f == image::ImageFormat::Jpeg) && !turned(&data) {
        return Image::from_jpeg(data.into(), true);
    }
    let pixels = source.load()?;
    let (w, h) = pixels.dimensions();
    if let Some(luma) = gray(&pixels) {
        return mono(luma, &pixels, lossless);
    }
    // JPEGは透明を持てない。線画のように、元のファイルより大きくなる絵もそのままにする
    if !lossless && pixels.pixels().all(|p| p[3] == 255) {
        let rgb = pixels.pixels().flat_map(|p| [p[0], p[1], p[2]]).collect();
        let jpeg = Rendered { width: w, height: h, dpi: 0.0, rgb }.jpeg(JPEG_QUALITY).map_err(|e| e.to_string())?;
        if jpeg.len() < data.len() {
            return Image::from_jpeg(jpeg.into(), true);
        }
    }
    Ok(Image::from_rgba8(pixels.into_raw(), w, h))
}

/// 白黒の絵は、グレースケールで入れる。印刷のときに、黒が4色の重ね刷りになるのを防ぐ
fn mono(luma: Vec<u8>, pixels: &image::RgbaImage, lossless: bool) -> Result<Image, String> {
    let size = pixels.dimensions();
    let alpha = pixels.pixels().any(|p| p[3] != 255).then(|| pixels.pixels().map(|p| p[3]).collect());
    if !lossless && alpha.is_none() {
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
            .encode(&luma, size.0, size.1, image::ExtendedColorType::L8)
            .map_err(|e| e.to_string())?;
        if (jpeg.len() as f32) < packed(&luma, size)? as f32 * WORTH {
            return Image::from_jpeg(jpeg.into(), true);
        }
    }
    Image::from_custom(Mono { luma: luma.into(), alpha, size }, true)
}

/// PDFに劣化なしで入れたときの、おおよその大きさ
fn packed(luma: &[u8], (w, h): (u32, u32)) -> Result<usize, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_filter(png::Filter::NoFilter);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(luma).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out.len())
}

#[derive(Clone, Hash)]
struct Mono {
    luma: Arc<[u8]>,
    alpha: Option<Arc<[u8]>>,
    size: (u32, u32),
}

impl CustomImage for Mono {
    fn color_channel(&self) -> &[u8] {
        &self.luma
    }

    fn alpha_channel(&self) -> Option<&[u8]> {
        self.alpha.as_deref()
    }

    fn bits_per_component(&self) -> BitsPerComponent {
        BitsPerComponent::Eight
    }

    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn icc_profile(&self) -> Option<&[u8]> {
        None
    }

    fn color_space(&self) -> ImageColorspace {
        ImageColorspace::Luma
    }
}

fn turned(jpeg: &[u8]) -> bool {
    use image::ImageDecoder;
    image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(jpeg))
        .and_then(|mut d| d.orientation())
        .map_or(true, |o| o != image::metadata::Orientation::NoTransforms)
}

fn path_of(segments: &[Segment]) -> Option<krilla::geom::Path> {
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
