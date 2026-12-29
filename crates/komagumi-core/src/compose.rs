//! 原稿1ページの配置を決め、シーンを作る。検査と `show` も、ここで決めた配置を使う。

use std::path::PathBuf;

use crate::diagnostic::{Diagnostic, Rule};
use crate::fit::{Fit, image_size};
use crate::font::Fonts;
use crate::layout::{PanelShape, Point, Polygon};
use crate::manuscript::{FacePart, Shape, Style, TailTo, WHOLE_PAGE, inside};
use crate::scene::{Color, Glyph, Item, Scene, Segment};
use crate::text::{Block, Face, Setting, Wrap, typeset};
use crate::{Error, Page, Project, Result, balloon, check, layout, overlay};

/// 1級の長さ（mm）
pub const Q: f32 = 0.25;
/// フキダシの線の太さ（mm）
const OUTLINE: f32 = 0.5;

/// 置き終わったコマ
pub struct PlacedPanel {
    pub id: String,
    pub shape: PanelShape,
    pub border: bool,
    pub image: Option<(PathBuf, Fit)>,
    /// 見せたい範囲の名前と、ページ上の位置 [左, 上, 右, 下]
    pub keepout: Vec<(String, [f32; 4])>,
}

/// 置き終わったフキダシ。位置と長さはページ上のmm
pub struct PlacedBalloon {
    pub id: String,
    pub panel: String,
    pub shape: Shape,
    pub center: Point,
    /// 幅と高さの半分
    pub radius: Point,
    /// 文字の大きさ
    pub font_size: f32,
    pub text: Block,
    pub color: Color,
    /// 文字のフチの太さと色
    pub outline: Option<(f32, Color)>,
    /// しっぽの先
    pub tip: Option<Point>,
    /// しっぽの先を名前で書いたときの、相手の範囲 [左, 上, 右, 下]
    pub toward: Option<[f32; 4]>,
}

impl PlacedBalloon {
    /// `p1/b1` の形の名前
    pub fn target(&self) -> String {
        format!("{}/{}", self.panel, self.id)
    }

    /// 文字の範囲 [左, 上, 右, 下]
    pub fn text_rect(&self) -> [f32; 4] {
        let ([x, y], w, h) = (self.center, self.text.width / 2.0, self.text.height / 2.0);
        [x - w, y - h, x + w, y + h]
    }

    /// 形と文字を合わせた範囲 [左, 上, 右, 下]。描き文字は、形がなくても文字の範囲がある
    pub fn rect(&self) -> [f32; 4] {
        let ([l, t, r, b], [x, y], [w, h]) = (self.text_rect(), self.center, self.radius);
        [l.min(x - w), t.min(y - h), r.max(x + w), b.max(y + h)]
    }
}

/// 1ページの配置
pub struct Arrangement {
    pub size: [f32; 2],
    pub bleed: f32,
    /// 枠線の太さ
    pub border: f32,
    pub border_color: Color,
    pub balloon_border_color: Color,
    /// 紙の仕上がりの形。`panel = "page"` のフキダシの基準
    pub(crate) page: PanelShape,
    pub panels: Vec<PlacedPanel>,
    pub balloons: Vec<PlacedBalloon>,
    pub fonts: Fonts,
    pub diagnostics: Vec<Diagnostic>,
}

impl Arrangement {
    pub fn panel(&self, id: &str) -> Option<&PlacedPanel> {
        self.panels.iter().find(|p| p.id == id)
    }

    /// フキダシの基準にする形。コマのIDか、ページ全体
    pub fn base(&self, panel: &str) -> Option<&PanelShape> {
        self.panel(panel).map(|p| &p.shape).or_else(|| (panel == WHOLE_PAGE).then_some(&self.page))
    }

    /// コマ1つを拡大して見るときの範囲 [左, 上, 右, 下]。はみ出したフキダシも入れ、ページの外は除く
    pub fn area_of(&self, id: &str) -> Result<[f32; 4]> {
        const MARGIN: f32 = 3.0;
        let panel = self.panel(id).ok_or_else(|| {
            let known: Vec<_> = self.panels.iter().map(|p| p.id.as_str()).collect();
            Error::NoPanel { id: id.into(), known: known.join(", ") }
        })?;
        let mut area = panel.shape.clip.bounds();
        for b in self.balloons.iter().filter(|b| b.panel == id) {
            let text = b.text_rect();
            for i in 0..2 {
                area[i] = area[i].min(b.center[i] - b.radius[i]).min(text[i]);
                area[i + 2] = area[i + 2].max(b.center[i] + b.radius[i]).max(text[i + 2]);
            }
        }
        let [l, t, r, b] = area;
        let [w, h] = self.size;
        Ok([(l - MARGIN).max(0.0), (t - MARGIN).max(0.0), (r + MARGIN).min(w), (b + MARGIN).min(h)])
    }
}

/// 配置を決めて検査する
pub fn arrange(project: &Project, page: &Page) -> Result<Arrangement> {
    let setup = &project.book.page;
    let mut diagnostics = Vec::new();
    let mut fonts = Fonts::default();
    let mut shapes = layout::panels(page, setup, &mut diagnostics);

    let mut panels = Vec::new();
    for p in &page.panels {
        let Some(shape) = shapes.remove(&p.id) else { continue };
        let mut image = None;
        if let Some(relative) = &p.image {
            let path = project.root.join(relative);
            // 原稿を書き換えるだけで、関係のない場所のファイルが読まれないようにする
            match image_size(&path) {
                _ if !inside(relative) => diagnostics.push(Diagnostic::new(
                    Rule::ImageUnreadable,
                    &p.id,
                    format!("画像 {} は作品フォルダの外にあります", relative.display()),
                    "画像を作品フォルダの中にコピーして、そこからの相対パスを書いてください",
                )),
                Ok(size) => image = Some((path, Fit::new(size, &shape.clip, p.focus, p.zoom, p.flip))),
                Err(e) => diagnostics.push(Diagnostic::new(
                    Rule::ImageUnreadable,
                    &p.id,
                    format!("画像 {} を読み込めません（{e}）", relative.display()),
                    "作品フォルダからの相対パスと、形式（PNG、JPEG、WebP）を確かめてください",
                )),
            }
        }
        let keepout = match &image {
            Some((_, fit)) => p.keepout.iter().map(|k| (k.label.clone(), fit.rect_to_page(k.rect))).collect(),
            None => vec![],
        };
        panels.push(PlacedPanel { id: p.id.clone(), shape, border: p.border, image, keepout });
    }

    let [w, h] = setup.size;
    let whole = Polygon(vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]);
    let whole = PanelShape { clip: whole.clone(), frame: whole };
    let mut balloons = Vec::new();
    for b in &page.balloons {
        let panel = panels.iter().find(|p| p.id == b.panel);
        let Some(base) = panel.map(|p| &p.shape).or_else(|| (b.panel == WHOLE_PAGE).then_some(&whole)) else {
            continue;
        };
        let style = &project.book.styles[&b.style];
        let faces = faces(style, project, &mut fonts)?;
        let size = style.size * Q * b.font_scale;
        let set = |wrap| {
            let [base, kanji, kana] = faces;
            let (line_height, horizontal) = (style.line_height, b.horizontal);
            typeset(&Setting { fonts: &fonts.list, base, kanji, kana, size, line_height, wrap, horizontal }, &b.text)
        };
        let mut text = set(match b.wrap {
            // ナレーションと描き文字は、短ければ1行のほうが読みやすい
            None if matches!(b.shape, Shape::Box | Shape::None) => Wrap::Auto,
            None => Wrap::Balloon,
            Some(0) => Wrap::Never,
            Some(n) => Wrap::At(n),
        });
        text.turn(b.angle);
        let radius = match b.size {
            None => balloon::auto_radius(b.shape, &text, size),
            Some([w, h]) => {
                let r = [w / 2.0, h / 2.0];
                // 大きさが決まっているときは、収まる折り方を探す
                if b.wrap.is_none() && !b.text.trim_end().contains('\n') && !balloon::contains(b.shape, r, &text) {
                    text = (3..=16)
                        .map(|n| set(Wrap::At(n)))
                        .chain([text])
                        .min_by(|a, c| balloon::fullness(b.shape, r, a).total_cmp(&balloon::fullness(b.shape, r, c)))
                        .unwrap_or_default();
                }
                r
            }
        };
        let center = base.frame.at(b.at);
        let toward = match &b.tail_to {
            Some(TailTo::Keepout(label)) => {
                panel.and_then(|p| p.keepout.iter().find(|(l, _)| l == label)).map(|(_, rect)| *rect)
            }
            _ => None,
        };
        let tip = match b.tail_to {
            Some(TailTo::At(t)) => Some(base.frame.at(t)),
            _ => toward.map(|rect| balloon::tip_before(b.shape, center, radius, rect, &base.clip)),
        };
        balloons.push(PlacedBalloon {
            id: b.id.clone(),
            panel: b.panel.clone(),
            shape: b.shape,
            center,
            radius,
            font_size: size,
            text,
            color: style.color,
            outline: (style.outline > 0.0).then_some((style.outline, style.outline_color)),
            tip,
            toward,
        });
    }

    let mut arrangement = Arrangement {
        size: setup.size,
        bleed: setup.bleed,
        border: setup.border,
        border_color: setup.border_color,
        balloon_border_color: setup.balloon_border_color.unwrap_or(setup.border_color),
        page: whole,
        panels,
        balloons,
        fonts,
        diagnostics,
    };
    let found = check::run(project, page, &arrangement);
    arrangement.diagnostics.extend(found);
    // エラーを先に。同じ重さの中では、見つけた順のまま
    arrangement.diagnostics.sort_by_key(|d| d.severity);
    Ok(arrangement)
}

/// 英数字、漢字、かなの書体
fn faces(style: &Style, project: &Project, fonts: &mut Fonts) -> Result<[Face; 3]> {
    let base = Face::plain(fonts.load(&style.font, &project.root)?);
    let mut part = |p: &Option<FacePart>| -> Result<Face> {
        let Some(p) = p else { return Ok(base) };
        let font = match &p.font {
            Some(name) => fonts.load(name, &project.root)?,
            None => base.font,
        };
        Ok(Face { font, scale: p.scale, shift: p.shift })
    };
    Ok([base, part(&style.kanji)?, part(&style.kana)?])
}

pub fn compose(project: &Project, page: &Page) -> Result<Scene> {
    scene(arrange(project, page)?, Guides::default())
}

/// 絵に重ねる、確認用の表示
#[derive(Debug, Clone, Copy, Default)]
pub struct Guides {
    /// IDと `keepout`
    pub ids: bool,
    /// `at` の目盛り
    pub grid: bool,
}

/// 配置からシーンを作る
pub fn scene(mut a: Arrangement, guides: Guides) -> Result<Scene> {
    let marks = overlay::items(&mut a, guides)?;
    let mut items = Vec::new();
    for p in &a.panels {
        if let Some((path, fit)) = &p.image {
            items.push(Item::Image { panel: p.id.clone(), path: path.clone(), clip: p.shape.clip.clone(), fit: *fit });
        }
    }
    let borders: Vec<_> = a.panels.iter().filter(|p| p.border).map(|p| outline(&p.shape.clip.0)).collect();
    if a.border > 0.0 && !borders.is_empty() {
        items.push(Item::Shapes { paths: borders, stroke: Some((a.border, a.border_color)), fill: None });
    }
    for b in a.balloons {
        if let Some(body) = balloon::body(b.shape, b.center, b.radius) {
            let tail = b.tip.and_then(|tip| balloon::tail(b.shape, b.center, b.radius, tip));
            let paths = std::iter::once(body).chain(tail.into_iter().flatten()).collect();
            let stroke = Some((OUTLINE, a.balloon_border_color));
            items.push(Item::Shapes { paths, stroke, fill: Some(Color::WHITE) });
        }
        let [x, y] = b.center;
        let glyphs = b.text.glyphs.iter().map(|g| Glyph { origin: [g.origin[0] + x, g.origin[1] + y], ..*g }).collect();
        items.push(Item::Glyphs { glyphs, text: b.text.text, color: b.color, outline: b.outline });
    }
    items.extend(marks);
    Ok(Scene { size: a.size, bleed: a.bleed, items, fonts: a.fonts, diagnostics: a.diagnostics })
}

pub fn outline(points: &[Point]) -> Vec<Segment> {
    let mut out: Vec<_> = points.iter().map(|p| Segment::Line(*p)).collect();
    if let Some(first) = points.first() {
        out[0] = Segment::Move(*first);
    }
    out.push(Segment::Close);
    out
}
