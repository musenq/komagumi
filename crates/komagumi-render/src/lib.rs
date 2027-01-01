//! シーンをPNGとPDFに書き出す。

mod epub;
pub mod export;
mod glyph;
pub mod overview;
pub mod pdf;
pub mod print;
mod psd;
pub mod tone;

use komagumi_core::{tr, trf};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use image::{RgbaImage, imageops};
use komagumi_core::Scene;
use komagumi_core::compose::outline;
use komagumi_core::figure::{self, load};
use komagumi_core::fit::Fit;
use komagumi_core::font::Font;
use komagumi_core::layout::Polygon;
use komagumi_core::scene::{Color as Tint, Gradient, Item, Segment, Shadow};
use tiny_skia::{
    Color, FillRule, GradientStop, IntSize, LineJoin, LinearGradient, Mask, Paint, Path as SkPath, PathBuilder, Pixmap,
    PixmapPaint, Point, SpreadMode, Stroke, Transform,
};
use tone::Tone;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}", trf!("{}: 画像 {} を読み込めません: {}", "{}: cannot load the image {}: {}", .panel, .path, .message))]
    Image { panel: String, path: String, message: String },
    #[error("{}", trf!(
        "このサイズでは描画できません（{}×{}px）。dpi を下げてください",
        "Cannot draw at this size ({} x {} px). Lower dpi",
        .width, .height
    ))]
    TooLarge { width: f32, height: f32 },
    #[error("{}", trf!("{}: 保存できません: {}", "{}: cannot be saved: {}", .path, .message))]
    Save { path: String, message: String },
    #[error("{}", trf!("画像を生成できません: {}", "Cannot make the image: {}", .0))]
    Encode(String),
    #[error("{}", trf!("PDF を生成できません: {}", "Cannot make the PDF: {}", .0))]
    Pdf(String),
    #[error("{}", trf!("EPUB を生成できません: {}", "Cannot make the EPUB: {}", .0))]
    Epub(String),
    #[error("{}", trf!("PSD を生成できません: {}", "Cannot make the PSD: {}", .0))]
    Psd(String),
    #[error("{0}")]
    Export(String),
    #[error(transparent)]
    Core(#[from] komagumi_core::Error),
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub dpi: f32,
    pub area: Area,
}

/// 描く範囲
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Area {
    /// 仕上がり
    Trim,
    /// 塗り足しまで（印刷用）。トンボがあれば、その外まで
    Bleed,
    /// ページ上のmmで [左, 上, 右, 下]
    Rect([f32; 4]),
}

impl Area {
    fn rect(self, scene: &Scene) -> [f32; 4] {
        let [w, h] = scene.size;
        match self {
            Self::Trim => [0.0, 0.0, w, h],
            Self::Bleed => {
                let [left, top, right, bottom] = scene.edges;
                [-left, -top, w + right, h + bottom]
            }
            Self::Rect(r) => r,
        }
    }
}

/// 描いた結果
pub struct Rendered {
    pub width: u32,
    pub height: u32,
    pub dpi: f32,
    /// RGBが1バイトずつ並ぶ
    pub rgb: Vec<u8>,
}

/// 1ページずつの画像の形式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    /// 劣化なし
    Webp,
    /// 絵、枠線、フキダシ、文字のレイヤーを分けたもの
    Psd,
    /// レイヤーを1枚にまとめたPSD。印刷所に出すときに使う
    PsdFlat,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Psd | Self::PsdFlat => "psd",
        }
    }

    /// 解像度を決めないときの値。PSDは、続きを描くのに使うので細かくする
    pub fn usual_dpi(self) -> f32 {
        if matches!(self, Self::Psd | Self::PsdFlat) { 350.0 } else { 150.0 }
    }

    /// ファイル名の拡張子から決める
    pub fn of(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "webp" => Some(Self::Webp),
            "psd" => Some(Self::Psd),
            _ => None,
        }
    }
}

const MAX_PIXELS: f32 = 200_000_000.0;

/// 読み込んだ画像と、縮めた画像の覚え。少しずつ変えながら同じページを描き直すときに使う
///
/// 続けて2回使わなかったものは捨てる
#[derive(Default)]
pub struct Cache {
    /// 描いた回数
    count: u64,
    images: HashMap<Stamp, (u64, Arc<RgbaImage>)>,
    parts: HashMap<(Stamp, Part), (u64, Arc<Pixmap>)>,
}

/// 画像のファイル。書き換わると変わる
type Stamp = (PathBuf, u64, Option<SystemTime>, Option<[u32; 2]>);

/// 描く絵。ファイルと、そのうちの1人だけを使うときの点
#[derive(Debug, Clone, Copy)]
struct Source<'a> {
    path: &'a Path,
    pick: Option<[f32; 2]>,
}

impl Source<'_> {
    fn load(self) -> Result<RgbaImage, String> {
        let mut image = load(self.path)?;
        if let Some(pick) = self.pick {
            figure::isolate(&mut image, pick);
        }
        Ok(image)
    }
}

impl Cache {
    fn part(&mut self, source: Source, part: Part) -> Result<Arc<Pixmap>, String> {
        let Source { path, pick } = source;
        let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
        let stamp = (path.to_owned(), meta.len(), meta.modified().ok(), pick.map(|p| p.map(f32::to_bits)));
        // 縮めた画像で足りるときも、次に動かしたときのために、元の画像を残しておく
        if let Some((used, _)) = self.images.get_mut(&stamp) {
            *used = self.count;
        }
        let key = (stamp, part);
        if let Some((used, pixmap)) = self.parts.get_mut(&key) {
            *used = self.count;
            return Ok(pixmap.clone());
        }
        let image = match self.images.get(&key.0) {
            Some((_, image)) => image.clone(),
            None => {
                let image = Arc::new(source.load()?);
                self.images.insert(key.0.clone(), (self.count, image.clone()));
                image
            }
        };
        let pixmap = Arc::new(part.scale(&image)?);
        self.parts.insert(key, (self.count, pixmap.clone()));
        Ok(pixmap)
    }
}

pub fn render(scene: &Scene, options: Options) -> Result<Rendered, Error> {
    draw(scene, options, |source, part| part.scale(&source.load()?).map(Arc::new))
}

/// `render` と同じ絵を、覚えてある画像を使って速く描く
pub fn render_with(cache: &mut Cache, scene: &Scene, options: Options) -> Result<Rendered, Error> {
    cache.count += 1;
    let drawn = draw(scene, options, |source, part| cache.part(source, part));
    let oldest = cache.count.saturating_sub(1);
    cache.images.retain(|_, (used, _)| *used >= oldest);
    cache.parts.retain(|_, (used, _)| *used >= oldest);
    drawn
}

/// 描いて保存する。返すのは幅と高さ（px）
pub fn save(scene: &Scene, options: Options, path: &Path, format: Format) -> Result<[u32; 2], Error> {
    save_as(scene, options, path, format, Tone::Full)
}

/// 色を `tone` に変えて保存する。レイヤーを分けたPSDの色は変わらない
pub fn save_as(scene: &Scene, options: Options, path: &Path, format: Format, tone: Tone) -> Result<[u32; 2], Error> {
    let (size, data) = match format {
        Format::Psd => psd::encode(scene, options)?,
        format => {
            let mut image = render(scene, options)?;
            tone::apply(&mut image, tone);
            let data = match format {
                Format::PsdFlat => psd::flat(&image, scene, options, tone)?,
                Format::Png => image.png(tone == Tone::Bw)?,
                format => image.encode(format)?,
            };
            ([image.width, image.height], data)
        }
    };
    write(path, &data)?;
    Ok(size)
}

pub(crate) fn write(path: &Path, data: &[u8]) -> Result<(), Error> {
    std::fs::write(path, data).map_err(|e| Error::Save { path: path.display().to_string(), message: e.to_string() })
}

/// 何も描いていない、透明な紙と、ページ上のmmからピクセルへの変換
fn sheet(scene: &Scene, options: Options) -> Result<(Pixmap, Transform), Error> {
    let scale = options.dpi / 25.4;
    let [left, top, right, bottom] = options.area.rect(scene);
    let [width, height] = [right - left, bottom - top].map(|v| (v * scale).round());
    let pixmap = (width * height <= MAX_PIXELS)
        .then(|| Pixmap::new(width as u32, height as u32))
        .flatten()
        .ok_or(Error::TooLarge { width, height })?;
    Ok((pixmap, Transform::from_row(scale, 0.0, 0.0, scale, -left * scale, -top * scale)))
}

fn draw(
    scene: &Scene,
    options: Options,
    mut scaled: impl FnMut(Source, Part) -> Result<Arc<Pixmap>, String>,
) -> Result<Rendered, Error> {
    let (mut pixmap, to_px) = sheet(scene, options)?;
    let Tint([r, g, b]) = scene.background;
    pixmap.fill(Color::from_rgba8(r, g, b, 255));
    draw_items(&mut pixmap, &scene.items, &scene.fonts.list, to_px, &mut scaled)?;
    // 背景が不透明なので、アルファは捨ててよい
    let rgb = pixmap.data().as_chunks::<4>().0.iter().flat_map(|&[r, g, b, _]| [r, g, b]).collect();
    Ok(Rendered { width: pixmap.width(), height: pixmap.height(), dpi: options.dpi, rgb })
}

/// 画像のファイルから、必要な範囲を仕上がりの大きさで取り出す
type Scaled<'a> = dyn FnMut(Source, Part) -> Result<Arc<Pixmap>, String> + 'a;

/// 下から順に描く
fn draw_items(
    pixmap: &mut Pixmap,
    items: &[Item],
    fonts: &[Font],
    to_px: Transform,
    scaled: &mut Scaled,
) -> Result<(), Error> {
    let (width, height) = (pixmap.width(), pixmap.height());
    let too_large = || Error::TooLarge { width: width as f32, height: height as f32 };
    for item in items {
        // 図形と文字を、この中だけに描く
        let within = match item {
            Item::Shapes { clip: Some(clip), .. } | Item::Glyphs { clip: Some(clip), .. } => {
                let mut mask = Mask::new(width, height).ok_or_else(too_large)?;
                let Some(path) = path_of(&outline(&clip.0)) else { continue };
                mask.fill_path(&path, FillRule::Winding, true, to_px);
                Some((path, mask))
            }
            _ => None,
        };
        let inside = within.as_ref().map(|(_, mask)| mask);
        match item {
            Item::Image { panel, path, clip, fit, pick, .. } => {
                let fail =
                    |message: String| Error::Image { panel: panel.clone(), path: path.display().to_string(), message };
                let part = Part::new(fit, to_px.sx);
                let image = scaled(Source { path, pick: *pick }, part).map_err(fail)?;
                place(pixmap, &image, part, clip, fit, to_px);
            }
            // 透ける塗りでは、線と影を塗りで隠せないので、図形の外側だけに描く
            Item::Shapes { paths, stroke, fill: Some(fill), opacity, shadow, .. } if *opacity < 1.0 => {
                let Some(whole) = path_of(&paths.concat()) else { continue };
                let mut mask = Mask::new(width, height).ok_or_else(too_large)?;
                mask.fill_path(&whole, FillRule::Winding, true, to_px);
                mask.invert();
                if let Some((path, _)) = &within {
                    mask.intersect_path(path, FillRule::Winding, true, to_px);
                }
                let stroke = stroke.map(|(line, color)| (edge(line), color));
                if let Some(shadow) = shadow {
                    let whole = std::slice::from_ref(&whole);
                    cast(pixmap, whole, stroke.as_ref().map(|s| &s.0), *shadow, to_px, Some(&mask))
                        .ok_or_else(too_large)?;
                }
                if let Some((stroke, color)) = stroke {
                    pixmap.stroke_path(&whole, &ink(color), &stroke, to_px, Some(&mask));
                }
                if *opacity > 0.0 {
                    let mut paint = ink(*fill);
                    paint.shader.apply_opacity(*opacity);
                    pixmap.fill_path(&whole, &paint, FillRule::Winding, to_px, inside);
                }
            }
            Item::Shapes { paths, stroke, fill, shadow, .. } => {
                let paths: Vec<SkPath> = paths.iter().filter_map(|p| path_of(p)).collect();
                let stroke = stroke.map(|(line, color)| match fill {
                    // 塗る図形の線は、内側の半分が塗りで隠れるぶん太く引く
                    Some(_) => (edge(line), color),
                    None => (Stroke { width: line, line_join: LineJoin::Miter, ..Stroke::default() }, color),
                });
                if let Some(shadow) = shadow {
                    cast(pixmap, &paths, stroke.as_ref().map(|s| &s.0), *shadow, to_px, inside)
                        .ok_or_else(too_large)?;
                }
                if let Some((stroke, color)) = stroke {
                    for p in &paths {
                        pixmap.stroke_path(p, &ink(color), &stroke, to_px, inside);
                    }
                }
                if let Some(color) = fill {
                    for p in &paths {
                        pixmap.fill_path(p, &ink(*color), FillRule::Winding, to_px, inside);
                    }
                }
            }
            Item::Glyphs { glyphs, color, gradient, outlines, shadow, .. } => {
                let paths: Vec<SkPath> = glyph::paths(fonts, glyphs).iter().filter_map(|p| path_of(p)).collect();
                if let Some(shadow) = shadow {
                    let widest = outlines.first().map(|(width, _)| edge(*width));
                    cast(pixmap, &paths, widest.as_ref(), *shadow, to_px, inside).ok_or_else(too_large)?;
                }
                for (width, color) in outlines {
                    for p in &paths {
                        pixmap.stroke_path(p, &ink(*color), &edge(*width), to_px, inside);
                    }
                }
                let paint = match gradient {
                    Some(gradient) => blend(*color, gradient),
                    None => ink(*color),
                };
                for p in &paths {
                    pixmap.fill_path(p, &paint, FillRule::Winding, to_px, inside);
                }
            }
        }
    }
    Ok(())
}

/// 内側の半分が隠れる線。見える太さの倍で引く
fn edge(width: f32) -> Stroke {
    Stroke { width: width * 2.0, line_join: LineJoin::Round, ..Stroke::default() }
}

/// 影を描く。重なった所が濃くならないよう、別の絵に描いてから重ねる。大きすぎれば `None`
fn cast(
    pixmap: &mut Pixmap,
    paths: &[SkPath],
    stroke: Option<&Stroke>,
    Shadow { offset: [x, y], color, opacity }: Shadow,
    to_px: Transform,
    mask: Option<&Mask>,
) -> Option<()> {
    let mut layer = Pixmap::new(pixmap.width(), pixmap.height())?;
    let (to, paint) = (to_px.pre_translate(x, y), ink(color));
    for p in paths {
        if let Some(stroke) = stroke {
            layer.stroke_path(p, &paint, stroke, to, None);
        }
        layer.fill_path(p, &paint, FillRule::Winding, to, None);
    }
    let paint = PixmapPaint { opacity, ..PixmapPaint::default() };
    pixmap.draw_pixmap(0, 0, layer.as_ref(), &paint, Transform::identity(), mask);
    Some(())
}

impl Rendered {
    /// 別の絵を、左上が `at`（px）になるように置く。はみ出す所は切る
    pub fn paste(&mut self, other: &Self, [x, y]: [u32; 2]) {
        let width = other.width.min(self.width.saturating_sub(x)) as usize * 3;
        for row in 0..other.height.min(self.height.saturating_sub(y)) {
            let from = (row * other.width) as usize * 3;
            let to = ((y + row) * self.width + x) as usize * 3;
            self.rgb[to..to + width].copy_from_slice(&other.rgb[from..from + width]);
        }
    }

    /// AIや画面に渡すための、小さいJPEG
    pub fn jpeg(&self, quality: u8) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
            .encode(&self.rgb, self.width, self.height, image::ExtendedColorType::Rgb8)
            .map_err(|e| Error::Encode(e.to_string()))?;
        Ok(out)
    }

    /// 仕上がりの画像のファイルにする
    fn encode(&self, format: Format) -> Result<Vec<u8>, Error> {
        use image::ExtendedColorType::{L8, Rgb8};
        /// 並べて見比べても、違いがまず分からない画質
        const QUALITY: u8 = 92;
        let mut data = Vec::new();
        let (w, h) = (self.width, self.height);
        let encoded = match format {
            Format::Png => return self.png(false),
            Format::Jpeg => {
                let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, QUALITY);
                encoder.set_pixel_density(image::codecs::jpeg::PixelDensity::dpi(self.dpi.round() as u16));
                match self.gray() {
                    Some(gray) => encoder.encode(&gray, w, h, L8),
                    None => encoder.encode(&self.rgb, w, h, Rgb8),
                }
            }
            Format::Webp => image::codecs::webp::WebPEncoder::new_lossless(&mut data).encode(&self.rgb, w, h, Rgb8),
            Format::Psd | Format::PsdFlat => {
                return Err(Error::Psd(
                    tr!(
                        "合成済みの1枚画像からはレイヤーを分離できません",
                        "A flattened image cannot be split into layers"
                    )
                    .into(),
                ));
            }
        };
        encoded.map_err(|e| Error::Encode(e.to_string()))?;
        Ok(data)
    }

    /// 色を使っていなければ、その明るさ
    fn gray(&self) -> Option<Vec<u8>> {
        self.rgb.as_chunks::<3>().0.iter().map(|&[r, g, b]| (r == g && g == b).then_some(r)).collect()
    }

    /// 印刷ソフトで実寸になるよう、解像度の情報を付けて保存する。色を使っていなければグレースケールにする
    pub fn save_png(&self, path: &Path) -> Result<(), Error> {
        write(path, &self.encode(Format::Png)?)
    }

    /// `bits` なら、黒と白だけの絵を、1pxに1ビットで書く
    fn png(&self, bits: bool) -> Result<Vec<u8>, Error> {
        let mut data = Vec::new();
        self.encode_png(&mut data, bits).map_err(|e| Error::Encode(e.to_string()))?;
        Ok(data)
    }

    /// 黒と白だけの絵を、左から1pxずつ、上の位のビットに詰める。1が白
    fn bits(&self) -> Vec<u8> {
        let row = self.width as usize * 3;
        let pack = |px: &[u8]| px.chunks(3).enumerate().fold(0, |v, (i, p)| v | (u8::from(p[0] > 127) << (7 - i)));
        self.rgb.chunks(row).flat_map(|row| row.chunks(24).map(pack)).collect()
    }

    fn encode_png(&self, out: &mut Vec<u8>, bits: bool) -> Result<(), png::EncodingError> {
        let mut encoder = png::Encoder::new(out, self.width, self.height);
        let gray = if bits { Some(self.bits()) } else { self.gray() };
        encoder.set_color(if gray.is_some() { png::ColorType::Grayscale } else { png::ColorType::Rgb });
        encoder.set_depth(if bits { png::BitDepth::One } else { png::BitDepth::Eight });
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let ppm = (self.dpi / 0.0254).round() as u32;
        encoder.set_pixel_dims(Some(png::PixelDimensions { xppu: ppm, yppu: ppm, unit: png::Unit::Meter }));
        let mut writer = encoder.write_header()?;
        writer.write_image_data(gray.as_ref().unwrap_or(&self.rgb))?;
        writer.finish()
    }
}

/// 色を使っていない画像の明るさ。色があれば `None`
fn gray(image: &RgbaImage) -> Option<Vec<u8>> {
    // 透明な所に残った色は見えない
    image.pixels().map(|p| (p[3] == 0 || p[0] == p[1] && p[1] == p[2]).then_some(p[0])).collect()
}

/// 画像から切り出す範囲（px）と、描く倍率。範囲は、左右反転したあとの画像で測る
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Part {
    corner: [u32; 2],
    size: [u32; 2],
    /// 倍率のf32のビット。覚えを探す鍵に使うため
    scale: u32,
    flip: bool,
}

impl Part {
    /// 必要な範囲だけを切り出す。`px` は1mmのピクセル数
    fn new(fit: &Fit, px: f32) -> Self {
        let Fit { image: [iw, ih], scale, start: [sx, sy], view: [vw, vh], flip, .. } = *fit;
        let (x0, y0) = (sx.floor() as u32, sy.floor() as u32);
        let (x1, y1) = ((sx + vw).ceil().min(iw) as u32, (sy + vh).ceil().min(ih) as u32);
        let size = [x1.saturating_sub(x0).max(1), y1.saturating_sub(y0).max(1)];
        Self { corner: [x0, y0], size, scale: (scale * px).to_bits(), flip }
    }

    /// 仕上がりのピクセル数へ直接縮める
    fn scale(self, image: &RgbaImage) -> Result<Pixmap, String> {
        let Self { corner: [x0, y0], size: [cw, ch], scale, flip } = self;
        let k = f32::from_bits(scale);
        // 端に隙間が出ないよう、1px大きめに描いて切り抜く
        let (tw, th) = ((cw as f32 * k).ceil() as u32 + 1, (ch as f32 * k).ceil() as u32 + 1);
        let filter = if k < 1.0 { imageops::FilterType::Lanczos3 } else { imageops::FilterType::CatmullRom };
        // 範囲は反転したあとの画像で測ってあるので、元の画像では左右が逆になる
        let left = if flip { image.width().saturating_sub(x0 + cw) } else { x0 };
        let mut whole = imageops::crop_imm(image, left, y0, cw, ch).to_image();
        // 縮めてから掛けると、透明な所に残った色が、縁ににじむ
        for p in whole.pixels_mut().filter(|p| p[3] < 255) {
            let a = u16::from(p[3]);
            for c in 0..3 {
                p[c] = ((u16::from(p[c]) * a + 127) / 255) as u8;
            }
        }
        let mut part = imageops::resize(&whole, tw, th, filter);
        if flip {
            imageops::flip_horizontal_in_place(&mut part);
        }
        for p in part.pixels_mut() {
            // 縮めるときの計算で、色が濃さをわずかに超えることがある
            for c in 0..3 {
                p[c] = p[c].min(p[3]);
            }
        }
        IntSize::from_wh(tw, th)
            .and_then(|size| Pixmap::from_vec(part.into_raw(), size))
            .ok_or(tr!("大きすぎます", "it is too large").into())
    }
}

fn place(pixmap: &mut Pixmap, image: &Pixmap, part: Part, clip: &Polygon, fit: &Fit, to_px: Transform) {
    let Fit { scale: mm, corner: [l, t], start: [sx, sy], .. } = *fit;
    let [x0, y0] = part.corner;
    let (Some(mut mask), Some(path)) = (Mask::new(pixmap.width(), pixmap.height()), path_of(&outline(&clip.0))) else {
        return;
    };
    mask.fill_path(&path, FillRule::Winding, true, to_px);
    let x = (l - (sx - x0 as f32) * mm) * to_px.sx + to_px.tx;
    let y = (t - (sy - y0 as f32) * mm) * to_px.sy + to_px.ty;
    pixmap.draw_pixmap(
        x.floor() as i32,
        y.floor() as i32,
        image.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        Some(&mask),
    );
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

fn ink(Tint([r, g, b]): Tint) -> Paint<'static> {
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(r, g, b, 255);
    paint
}

/// `color` から移っていく色
fn blend(color: Tint, gradient: &Gradient) -> Paint<'static> {
    let stop = |at: f32, Tint([r, g, b]): Tint| GradientStop::new(at, Color::from_rgba8(r, g, b, 255));
    let [from, to] = gradient.line.map(|[x, y]| Point::from_xy(x, y));
    let stops = vec![stop(0.0, color), stop(1.0, gradient.to)];
    let mut paint = ink(color);
    if let Some(shader) = LinearGradient::new(from, to, stops, SpreadMode::Pad, Transform::identity()) {
        paint.shader = shader;
    }
    paint
}
