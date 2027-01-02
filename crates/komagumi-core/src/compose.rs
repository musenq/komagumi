//! 原稿1ページの配置を決め、シーンを作る。検査と `show` も、ここで決めた配置を使う。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::balloon::{Form, Spot, Toward};
use crate::diagnostic::{Diagnostic, Rule};
use crate::figure::{self, Figure};
use crate::fit::{Fit, image_size};
use crate::font::Fonts;
use crate::layout::{PanelShape, Point, Polygon};
use crate::manuscript::{
    Balloon, Cutout, Edge, FacePart, HEADER, Keepout, Language, NumberPosition, NumberSetup, Shape, Side, Style,
    TailTo, TextColor, WHOLE_PAGE, inside,
};
use crate::scene::{Color, Glyph, Gradient, Item, Part, Scene, Segment, Shadow, flatten};
use crate::spread::{self, Joint};
use crate::text::{Block, Face, Setting, Wrap, has_emphasis, typeset};
use crate::{Error, Page, Project, Result, balloon, check, layout, overlay};

/// 1級の長さ（mm）
pub const Q: f32 = 0.25;
/// ページ番号の大きさ（級）と、絵の上でも読めるようにするフチ（mm）
const NUMBER_SIZE: f32 = 12.0;
const NUMBER_OUTLINE: f32 = 0.5;
/// 二重にした線の、内側の線の太さ（外側の線に対する割合）
const INNER_LINE: f32 = 0.6;
/// フラッシュの線の太さ（フキダシの線の太さに対する割合）
const RAY: f32 = 1.3;

/// 飛び出す絵を広げてよい、紙の外の幅（mm）。塗り足しのほかに足す
const BEYOND: f32 = 2.0;
/// 縦横比がこれより違わなければ、飛び出す絵をコマの絵に重ねる
pub(crate) const SAME_RATIO: f32 = 0.01;

/// 置き終わった、飛び出す絵
pub struct PlacedCutout {
    pub path: PathBuf,
    /// この点につながった所だけを使う（絵に対する割合）
    pub pick: Option<Point>,
    pub fit: Fit,
    /// 描く範囲。見える所がなければ、頂点がない
    pub clip: Polygon,
    pub figure: Arc<Figure>,
    /// 人物を囲む範囲 [左, 上, 右, 下]。切れる所も含む
    pub rect: [f32; 4],
}

impl PlacedCutout {
    /// 原稿に書く `at` と `height`
    pub fn place(&self, frame: &Polygon) -> (Point, f32) {
        let ([l, t, r, b], [_, top, _, bottom]) = (self.rect, frame.bounds());
        (frame.ratio([(l + r) / 2.0, (t + b) / 2.0]), (b - t) / (bottom - top))
    }

    /// ページ上の位置に、人物が見えているか
    pub fn covers(&self, p: Point) -> bool {
        self.clip.contains(p) && self.figure.covers(self.fit.to_image(p))
    }
}

/// 置き終わったコマ
pub struct PlacedPanel {
    pub id: String,
    pub shape: PanelShape,
    pub border: bool,
    pub image: Option<(PathBuf, Fit)>,
    pub cutout: Option<PlacedCutout>,
    /// 見せたい範囲の名前と、ページ上の位置 [左, 上, 右, 下]
    pub keepout: Vec<(String, [f32; 4])>,
    /// `keepout` のうち、コマの絵のもの。残りは飛び出す絵のもの
    pub behind: usize,
    /// 絵のつながっている、向かいのページのコマ
    pub joint: Option<Joint>,
    /// 絵がまだないときの、描く内容。続きを描くコマでは、向かいのコマに書いてあるもの
    pub waiting: Option<String>,
    /// 2つのコマを合わせた範囲での、絵の置き方。つながっていなければ、`image` と同じ
    pub whole: Option<Fit>,
}

/// 文字の色と飾り
#[derive(Debug, Clone)]
pub struct Ink {
    pub color: Color,
    /// 下の端の色。1色なら空
    pub to: Option<Color>,
    /// フチの、文字の縁からの太さと色。外側から順
    pub outlines: Vec<(f32, Color)>,
    pub shadow: Option<Shadow>,
}

impl Ink {
    fn new(style: &Style) -> Self {
        let (inner, outer) = (style.outline, style.outer_outline);
        let outer = (outer > 0.0).then_some((inner + outer, style.outer_outline_color));
        let inner = (inner > 0.0).then_some((inner, style.outline_color));
        let (color, to) = match style.color {
            TextColor::Plain(color) => (color, None),
            TextColor::Gradient([color, to]) => (color, Some(to)),
        };
        Self { color, to, outlines: outer.into_iter().chain(inner).collect(), shadow: style.shadow }
    }
}

/// フキダシの塗りと線
#[derive(Debug, Clone, Copy)]
pub struct Skin {
    pub fill: Color,
    pub opacity: f32,
    /// 線の太さと色
    pub border: Option<(f32, Color)>,
    /// 内側の線までの間。1本だけなら0
    pub double: f32,
    pub shadow: Option<Shadow>,
}

impl Skin {
    /// 縁から、内側の線の内側までの幅。線が1本なら0
    fn inset(style: &Style) -> f32 {
        if style.double_border > 0.0 { style.double_border + style.border_width * INNER_LINE } else { 0.0 }
    }

    fn new(style: &Style, line: Color) -> Self {
        let border = (style.border_width > 0.0).then(|| (style.border_width, style.border_color.unwrap_or(line)));
        Self {
            fill: style.fill_color,
            opacity: style.fill_opacity,
            border,
            double: style.double_border,
            shadow: style.balloon_shadow,
        }
    }
}

/// 置き終わったページ番号
pub struct PlacedNumber {
    pub center: Point,
    pub text: Block,
    pub ink: Ink,
}

impl PlacedNumber {
    /// 文字の範囲
    pub(crate) fn area(&self) -> Polygon {
        let ([x, y], w, h) = (self.center, self.text.width / 2.0, self.text.height / 2.0);
        Polygon(vec![[x - w, y - h], [x + w, y - h], [x + w, y + h], [x - w, y + h]])
    }
}

/// 置き終わったフキダシ。位置と長さはページ上のmm
#[derive(Clone)]
pub struct PlacedBalloon {
    pub id: String,
    pub panel: String,
    pub form: Form,
    pub center: Point,
    /// 幅と高さの半分
    pub radius: Point,
    /// 文字の大きさ
    pub font_size: f32,
    pub text: Block,
    pub ink: Ink,
    pub skin: Skin,
    /// しっぽの先
    pub tip: Option<Point>,
    /// しっぽの先を名前で書いたときの相手
    pub toward: Option<Toward>,
    /// しっぽの先を置いてよい範囲
    pub room: Polygon,
    /// つなぐ相手のID
    pub connect_to: Option<String>,
    /// この形の中だけに描く。コマの枠から出さないとき
    pub clip: Option<Polygon>,
}

impl PlacedBalloon {
    /// `p1/b1` の形の名前
    pub fn target(&self) -> String {
        format!("{}/{}", self.panel, self.id)
    }

    pub fn shape(&self) -> Shape {
        self.form.shape
    }

    pub(crate) fn spot(&self) -> Spot {
        Spot { form: self.form, center: self.center, radius: self.radius }
    }

    /// フキダシの一部の形のうち、描く所
    pub(crate) fn shown(&self, shape: Polygon) -> Polygon {
        match &self.clip {
            Some(clip) => shape.within(clip),
            None => shape,
        }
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
    /// とじる側の辺。ページの番号が分からなければ `None`
    pub spine: Option<Edge>,
    /// 枠線の太さ
    pub border: f32,
    pub border_color: Color,
    /// 紙の色
    pub background: Color,
    /// 紙の仕上がりの形。`panel = "page"` のフキダシの基準
    pub(crate) page: PanelShape,
    /// 1段目のコマより上。`panel = "header"` のフキダシの基準
    pub(crate) header: PanelShape,
    pub panels: Vec<PlacedPanel>,
    pub balloons: Vec<PlacedBalloon>,
    /// ページ番号
    pub number: Option<PlacedNumber>,
    pub fonts: Fonts,
    pub diagnostics: Vec<Diagnostic>,
    /// 印刷するときだけ知らせる注意
    pub for_print: Vec<Diagnostic>,
}

impl Arrangement {
    pub fn panel(&self, id: &str) -> Option<&PlacedPanel> {
        self.panels.iter().find(|p| p.id == id)
    }

    /// フキダシの基準にする形。コマのIDか、ページ全体、コマの上
    pub fn base(&self, panel: &str) -> Option<&PanelShape> {
        self.panel(panel).map(|p| &p.shape).or(match panel {
            WHOLE_PAGE => Some(&self.page),
            HEADER => Some(&self.header),
            _ => None,
        })
    }

    /// `index` 番目と1つの形につながるフキダシ。自分も含めて、書いた順
    pub(crate) fn joined(&self, index: usize) -> Vec<usize> {
        let links: Vec<_> = self.balloons.iter().map(|b| (b.id.as_str(), b.connect_to.as_deref())).collect();
        joined(&links, index)
    }

    /// `b` と、つなぐ相手の間の帯
    pub(crate) fn neck(&self, b: &PlacedBalloon, by: f32) -> Option<Vec<Segment>> {
        let to = self.balloons.iter().find(|o| Some(&o.id) == b.connect_to.as_ref())?;
        balloon::neck(b.spot(), to.spot(), by)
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

/// `links` は、フキダシのIDと、つなぐ相手のID
fn joined(links: &[(&str, Option<&str>)], index: usize) -> Vec<usize> {
    let linked = |a: usize, b: usize| links[a].1 == Some(links[b].0) || links[b].1 == Some(links[a].0);
    let mut found = vec![index];
    let mut at = 0;
    while let Some(&i) = found.get(at) {
        let new: Vec<_> = (0..links.len()).filter(|j| !found.contains(j) && linked(i, *j)).collect();
        found.extend(new);
        at += 1;
    }
    found.sort_unstable();
    found
}

/// 配置を決めて検査する
pub fn arrange(project: &Project, page: &Page) -> Result<Arrangement> {
    arrange_beside(project, page, None)
}

/// 向かいのページを `other` として配置を決める。`None` なら、ファイルのとおりにする
pub fn arrange_beside(project: &Project, page: &Page, other: Option<&Page>) -> Result<Arrangement> {
    let setup = &project.book.page;
    let (mut joints, mut diagnostics) = spread::joints(project, page, other);
    let mut fonts = Fonts::default();
    let mut shapes = layout::panels(&spread::opened(page, &joints), setup, &mut diagnostics);

    let [w, h] = setup.size;
    let mut panels = Vec::new();
    for p in &page.panels {
        let Some(shape) = shapes.remove(&p.id) else { continue };
        let mut found = |relative: &PathBuf| match find_image(project, &p.id, relative) {
            Ok(found) => Some(found),
            Err(problem) => {
                diagnostics.push(*problem);
                None
            }
        };
        let joint = joints.iter().position(|j| j.panel == p.id).map(|i| joints.swap_remove(i));
        // 続きを描くコマの絵は、向かいのコマに書いてある
        let source = joint.as_ref().map_or(p, |j| &j.source);
        let waiting = source.waiting().map(str::to_owned);
        let image = source.image.as_ref().and_then(&mut found);
        let mut whole = None;
        let image = image.map(|(path, size)| {
            let area = joint.as_ref().map(|j| j.whole(&shape.clip, w));
            let fit = Fit::new(size, area.as_ref().unwrap_or(&shape.clip), source.focus, source.zoom, source.flip);
            whole = Some(fit);
            // 描くのは、このページの中だけ
            let own = |_| Fit::placed(size, fit.origin(), fit.scale, fit.flip, &shape.clip);
            (path, joint.as_ref().map_or(fit, own))
        });
        let cutout = p.cutout.as_ref().and_then(|c| Some((c, found(&c.image)?.0)));
        let cutout = cutout.and_then(|(c, path)| {
            let border = if p.border { setup.border } else { 0.0 };
            let clip = reach(&shape, &c.edges, border, setup.size, setup.bleed);
            let behind = image.as_ref().map(|(_, fit)| *fit);
            match figure::read(&path, c.pick) {
                Ok(figure) => Some(cut_out(c, path, figure, &shape.frame, clip, behind)),
                Err(e) => {
                    diagnostics.push(unreadable(&p.id, &c.image, &e));
                    None
                }
            }
        });
        let places = |all: &[Keepout], fit: &Fit| -> Vec<_> {
            all.iter().map(|k| (k.label.clone(), fit.rect_to_page(k.rect))).collect()
        };
        let mut keepout = whole.as_ref().map(|fit| places(&source.keepout, fit)).unwrap_or_default();
        let behind = keepout.len();
        if let (Some(c), Some(placed)) = (&p.cutout, &cutout) {
            keepout.extend(places(&c.keepout, &placed.fit));
        }
        let (id, border) = (p.id.clone(), p.border);
        panels.push(PlacedPanel { id, shape, border, image, cutout, keepout, behind, joint, waiting, whole });
    }

    let area = |[l, t, r, b]: [f32; 4]| {
        let shape = Polygon(vec![[l, t], [r, t], [r, b], [l, b]]);
        PanelShape { clip: shape.clone(), frame: shape }
    };
    let whole = area([0.0, 0.0, w, h]);
    let margin = setup.margin;
    let header = area([margin.left, 0.0, w - margin.right, margin.top + page.layout.top]);
    let line = setup.balloon_border_color.unwrap_or(setup.border_color);
    let background = page.layout.background_color.unwrap_or(setup.background_color);
    let links: Vec<_> = page.balloons.iter().map(|b| (b.id.as_str(), b.connect_to.as_deref())).collect();
    let mut balloons = Vec::new();
    for (index, b) in page.balloons.iter().enumerate() {
        let panel = panels.iter().find(|p| p.id == b.panel);
        let Some(base) = panel.map(|p| &p.shape).or(match b.panel.as_str() {
            WHOLE_PAGE => Some(&whole),
            HEADER => Some(&header),
            _ => None,
        }) else {
            continue;
        };
        let style = &project.book.of(b).styles[&b.style];
        let Fitted { form, size, text, radius } = fit(project, &mut fonts, b)?;
        let center = base.frame.at(b.at);
        // つないだものは1つの形になるので、先に書いたほうに合わせる
        let first = &page.balloons[joined(&links, index)[0]];
        let clip = panels.iter().find(|p| first.clip && p.id == first.panel).map(|p| {
            // 枠線の内側の半分を、フキダシで隠さない
            p.shape.clip.inset(if p.border { setup.border / 2.0 } else { 0.0 })
        });
        let mut room = base.clip.clone();
        let toward = match &b.tail_to {
            Some(TailTo::Keepout(label)) => {
                let found = panel.and_then(|p| p.keepout.iter().position(|(l, _)| l == label).map(|i| (p, i)));
                found.map(|(p, i)| {
                    // 飛び出した顔には、枠の外まで伸ばす
                    if let Some(c) = p.cutout.as_ref().filter(|_| i >= p.behind && clip.is_none()) {
                        room = c.clip.clone();
                    }
                    Toward { rect: p.keepout[i].1, gap: b.tail_gap }
                })
            }
            _ => None,
        };
        let tip = match b.tail_to {
            Some(TailTo::At(t)) => Some(base.frame.at(t)),
            _ => toward.map(|to| balloon::tip_before(form, center, radius, to, &room)),
        };
        balloons.push(PlacedBalloon {
            id: b.id.clone(),
            panel: b.panel.clone(),
            form,
            center,
            radius,
            font_size: size,
            text,
            ink: Ink::new(style),
            skin: Skin::new(style, line),
            tip,
            toward,
            room,
            connect_to: b.connect_to.clone(),
            clip,
        });
    }

    let number = match setup.page_number.as_ref().and_then(|n| n.setup()) {
        Some(how) if page.layout.page_number && page.number > 0 && how.position != NumberPosition::Hidden => {
            Some(number(project, page.number, &how, background, &mut fonts)?)
        }
        _ => None,
    };

    let mut arrangement = Arrangement {
        size: setup.size,
        bleed: setup.bleed,
        spine: spread::binding(setup, page.number),
        border: setup.border,
        border_color: setup.border_color,
        background,
        page: whole,
        header,
        panels,
        balloons,
        number,
        fonts,
        diagnostics,
        for_print: vec![],
    };
    let found = check::run(project, page, &arrangement);
    arrangement.diagnostics.extend(found);
    arrangement.for_print = check::printing(project, page, &arrangement);
    // エラーを先に。同じ重さの中では、見つけた順のまま
    arrangement.diagnostics.sort_by_key(|d| d.severity);
    Ok(arrangement)
}

fn unreadable(panel: &str, relative: &Path, reason: &str) -> Diagnostic {
    Diagnostic::new(
        Rule::ImageUnreadable,
        panel,
        trf!("画像 {} を読み込めません（{reason}）", "Cannot load image {} ({reason})", relative.display()),
        tr!(
            "作品フォルダからの相対パスと画像形式（PNG・JPEG・WebP）を確認してください",
            "Check the path relative to the project folder and the image format (PNG, JPEG, or WebP)"
        ),
    )
}

/// 絵のファイルの場所と寸法
fn find_image(
    project: &Project,
    panel: &str,
    relative: &Path,
) -> std::result::Result<(PathBuf, Point), Box<Diagnostic>> {
    // 原稿を書き換えるだけで、関係のない場所のファイルが読まれないようにする
    if !inside(relative) {
        return Err(Box::new(Diagnostic::new(
            Rule::ImageUnreadable,
            panel,
            trf!("画像 {} は作品フォルダの外にあります", "Image {} is outside the project folder", relative.display()),
            tr!(
                "画像を作品フォルダ内にコピーし、そこからの相対パスを指定してください",
                "Copy the image into the project folder and use a path relative to the project folder"
            ),
        )));
    }
    let path = project.root.join(relative);
    let size = image_size(&path).map_err(|e| unreadable(panel, relative, &e))?;
    Ok((path, size))
}

/// 飛び出す絵を描いてよい範囲
pub(crate) fn reach(shape: &PanelShape, edges: &[Edge], border: f32, [w, h]: [f32; 2], bleed: f32) -> Polygon {
    let outer = bleed + BEYOND;
    // 枠線の内側の半分を、絵で隠さない
    shape.opened(edges, border / 2.0, [-outer, -outer, w + outer, h + outer])
}

/// 飛び出す絵を置く。`behind` は、コマの絵の置き方
fn cut_out(
    c: &Cutout,
    path: PathBuf,
    figure: Arc<Figure>,
    frame: &Polygon,
    clip: Polygon,
    behind: Option<Fit>,
) -> PlacedCutout {
    let size = figure.size;
    let together = behind.filter(|b| {
        let ratio = (b.image[0] / b.image[1]) / (size[0] / size[1]);
        c.at.is_none() && c.height.is_none() && (ratio - 1.0).abs() < SAME_RATIO
    });
    let fit = match together {
        Some(b) => Fit::placed(size, b.origin(), b.scale * b.image[0] / size[0], b.flip != c.flip, &clip),
        None => {
            let [l, t, r, b] = figure.rect;
            let [_, top, _, bottom] = frame.bounds();
            let scale = c.height.unwrap_or(1.0) * (bottom - top) / (b - t);
            let middle = [(l + r) / 2.0, (t + b) / 2.0];
            let middle = [if c.flip { size[0] - middle[0] } else { middle[0] }, middle[1]];
            let center = frame.at(c.at.unwrap_or([0.5, 0.5]));
            Fit::placed(size, [0, 1].map(|i| center[i] - middle[i] * scale), scale, c.flip, &clip)
        }
    };
    let [l, t, r, b] = figure.rect;
    let rect = fit.rect_to_page([l / size[0], t / size[1], (r - l) / size[0], (b - t) / size[1]]);
    let clip = if fit.view.iter().all(|v| *v > 0.0) { clip } else { Polygon(vec![]) };
    PlacedCutout { path, pick: c.pick, fit, clip, figure, rect }
}

/// ページ番号を、下の余白の真ん中の高さに置く
fn number(
    project: &Project,
    page: u32,
    how: &NumberSetup,
    background: Color,
    fonts: &mut Fonts,
) -> Result<PlacedNumber> {
    /// 裁断のずれを見込み、文字を置かない幅（mm）
    const SAFE: f32 = 3.0;
    let (setup, styles) = (&project.book.page, &project.book.styles);
    let style = match &how.style {
        Some(name) => styles[name].clone(),
        None => Style {
            color: background.contrast().into(),
            // 紙と同じ色なので、断ち切りの絵の上でだけ見える
            outline: NUMBER_OUTLINE,
            outline_color: background,
            ..Style::plain(&styles["normal"].font, NUMBER_SIZE)
        },
    };
    let [base, kanji, kana, strong] = faces(&style, (&project.root, project.book.language), fonts, false)?;
    let text = typeset(
        &Setting {
            fonts: &fonts.list,
            base,
            kanji,
            kana,
            strong,
            size: style.size * Q,
            line_height: style.line_height,
            wrap: Wrap::Never,
            horizontal: true,
            spacing: style.letter_spacing,
            language: project.book.language,
            uppercase: false,
        },
        &how.of(page).to_string(),
    );
    let ([w, h], margin) = (setup.size, &setup.margin);
    let side = setup.first_side().of(page);
    let left = match how.position {
        // 隠す番号は、`hidden_number` で置く
        NumberPosition::Center | NumberPosition::Hidden => None,
        NumberPosition::Outer => Some(side == Side::Left),
        NumberPosition::Inner => Some(side == Side::Right),
    };
    let (half, bottom) = (text.width / 2.0, h - SAFE - text.height / 2.0);
    let x = match left {
        None => w / 2.0,
        Some(true) => margin.left.max(SAFE) + half,
        Some(false) => w - margin.right.max(SAFE) - half,
    };
    Ok(PlacedNumber { center: [x, (h - margin.bottom / 2.0).min(bottom)], text, ink: Ink::new(&style) })
}

/// とじる側の端に置く、本にすると見えないページ番号。印刷所が、ページの順を確かめるのに使う
pub(crate) fn hidden_number(project: &Project, page: u32, a: &mut Arrangement) -> Result<Option<PlacedNumber>> {
    /// 仕上がりの線から内側へ空ける幅（mm）
    const INSIDE: f32 = 2.0;
    let Some(spine) = a.spine else { return Ok(None) };
    let setup = project.book.page.page_number.as_ref().and_then(|n| n.setup()).unwrap_or_default();
    // 読めることが一番なので、決めてある書体は使わず、黒で書く
    let how = NumberSetup { position: NumberPosition::Hidden, style: None, ..setup };
    let mut placed = number(project, page, &how, Color::WHITE, &mut a.fonts)?;
    let half = placed.text.width / 2.0 + INSIDE;
    placed.center[0] = if spine == Edge::Left { half } else { a.size[0] - half };
    Ok(Some(placed))
}

/// 組んだセリフと、フキダシの形と大きさ
struct Fitted {
    form: Form,
    /// 文字の大きさ（mm）
    size: f32,
    text: Block,
    radius: Point,
}

fn fit(project: &Project, fonts: &mut Fonts, b: &Balloon) -> Result<Fitted> {
    let book = project.book.of(b);
    let (style, language) = (&book.styles[&b.style], book.language);
    let faces = faces(style, (&project.root, language), fonts, has_emphasis(&b.text))?;
    let size = style.size * Q * b.font_scale;
    let set = |wrap| {
        let [base, kanji, kana, strong] = faces;
        let (line_height, horizontal, spacing) = (style.line_height, b.horizontal, style.letter_spacing);
        let (fonts, uppercase) = (&fonts.list, style.uppercase);
        let setting = Setting {
            fonts,
            base,
            kanji,
            kana,
            strong,
            size,
            line_height,
            wrap,
            horizontal,
            spacing,
            language,
            uppercase,
        };
        typeset(&setting, &b.text)
    };
    // フラッシュと文字だけの形には、二重にする線がない
    let inset = if b.shape.joins() { Skin::inset(style) } else { 0.0 };
    let form = Form { shape: b.shape, corner: style.corner_radius, padding: style.padding, inset };
    let mut text = set(match b.wrap {
        // ナレーションと描き文字は、短ければ1行のほうが読みやすい
        None if b.shape == Shape::Box => Wrap::Caption,
        None if b.shape == Shape::None => Wrap::Auto,
        None => Wrap::Balloon,
        Some(0) => Wrap::Never,
        Some(n) => Wrap::At(n),
    });
    text.turn(b.angle);
    let radius = match b.size {
        None => balloon::auto_radius(form, &text, size),
        Some([w, h]) => {
            let r = [w / 2.0, h / 2.0];
            // 大きさが決まっているときは、収まる折り方を探す
            if b.wrap.is_none() && !b.text.trim_end().contains('\n') && !balloon::contains(form, r, &text) {
                let ways: Vec<_> = match language {
                    Language::En if b.horizontal => (1..=14).map(Wrap::Lines).collect(),
                    _ => (3..=16).map(Wrap::At).collect(),
                };
                text = ways
                    .into_iter()
                    .map(set)
                    .chain([text])
                    .min_by(|a, c| balloon::fullness(form, r, a).total_cmp(&balloon::fullness(form, r, c)))
                    .unwrap_or_default();
            }
            r
        }
    };
    Ok(Fitted { form, size, text, radius })
}

/// 配置を決めずに、フキダシの大きさの半分（mm）だけを求める
pub(crate) fn measure(project: &Project, fonts: &mut Fonts, b: &Balloon) -> Result<Point> {
    Ok(fit(project, fonts, b)?.radius)
}

/// 強調した所の書体を傾ける度合い
const SLANT: f32 = 0.21;

/// 英数字、漢字、かな、強調した所の書体。`strong` が偽なら、強調の書体は読まない
fn faces(style: &Style, (root, language): (&Path, Language), fonts: &mut Fonts, strong: bool) -> Result<[Face; 4]> {
    let mut base = Face::plain(fonts.load(&style.font, root)?);
    let english = language == Language::En;
    if english {
        // 大文字の高さの真ん中を、行の真ん中に合わせる
        (base.latin, base.baseline) = (true, fonts.list[base.font].cap_height / 2.0);
    }
    let mut part = |p: &Option<FacePart>| -> Result<Face> {
        let Some(p) = p else { return Ok(base) };
        let font = match &p.font {
            Some(name) => fonts.load(name, root)?,
            None => base.font,
        };
        Ok(Face { font, scale: p.scale, shift: p.shift, ..base })
    };
    let (kanji, kana, mut heavy) = (part(&style.kanji)?, part(&style.kana)?, part(&style.emphasis)?);
    if !strong {
        return Ok([base, kanji, kana, base]);
    }
    if style.emphasis.as_ref().is_none_or(|e| e.font.is_none()) {
        match (english, style.font.as_str()) {
            (true, "comic") => heavy.font = fonts.load("comic-italic", root)?,
            (false, font) if font != "gothic" => heavy.font = fonts.load("gothic", root)?,
            _ => heavy.slant = SLANT,
        }
    }
    Ok([base, kanji, kana, heavy])
}

pub fn compose(project: &Project, page: &Page) -> Result<Scene> {
    scene(arrange(project, page)?, Guides::default())
}

/// 絵に重ねる、確認用の表示
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Guides {
    /// IDと `keepout`
    pub ids: bool,
    /// `at` の目盛り
    pub grid: bool,
    /// 印刷で切れたり隠れたりしない、安全な範囲
    pub safe: bool,
    /// 絵がまだないコマの、IDと描く内容
    pub art: bool,
}

/// コマどうしがこれより深く入り込んでいたら、重なっているとみなす（mm）
const TOUCH: f32 = 0.5;

/// 配置からシーンを作る
pub fn scene(mut a: Arrangement, guides: Guides) -> Result<Scene> {
    let marks = overlay::marks(&mut a, guides)?;
    let mut items = Vec::new();
    let mut borders = Vec::new();
    for (i, p) in a.panels.iter().enumerate() {
        // くっついているだけのコマは、重なりとみなさない
        let inner = p.shape.clip.inset(TOUCH);
        if a.panels[..i].iter().any(|under| inner.overlaps(&under.shape.clip)) {
            // ほかのコマに重ねたコマ。下の枠線を先に引き、中から透けないように紙の色を敷く
            items.extend(frames(&a, std::mem::take(&mut borders)));
            items.push(Item::plain(Part::Border, vec![outline(&p.shape.clip.0)], a.background));
        }
        if let Some((path, fit)) = &p.image {
            let (path, clip) = (path.clone(), p.shape.clip.clone());
            items.push(Item::Image { panel: p.id.clone(), path, clip, fit: *fit, cutout: false, pick: None });
        }
        if p.border {
            borders.push(outline(&p.shape.clip.0));
        }
    }
    items.extend(frames(&a, borders));
    for p in &a.panels {
        if let Some(c) = p.cutout.as_ref().filter(|c| !c.clip.0.is_empty()) {
            let (path, clip) = (c.path.clone(), c.clip.clone());
            items.push(Item::Image { panel: p.id.clone(), path, clip, fit: c.fit, cutout: true, pick: c.pick });
        }
    }
    items.extend(marks.under);
    for (i, b) in a.balloons.iter().enumerate() {
        let joined = a.joined(i);
        let from = items.len();
        // つないだものは、文字が隠れないよう、先に書いたほうの所で形をまとめて描く
        if joined[0] == i {
            bodies(&mut items, &a, &joined);
        }
        items.push(letters(Part::Balloon(b.id.clone()), b.center, &b.text, &b.ink));
        if let Some(clip) = &b.clip {
            items[from..].iter_mut().for_each(|item| item.cut_to(clip));
        }
    }
    items.extend(a.number.as_ref().map(|n| letters(Part::Number, n.center, &n.text, &n.ink)));
    items.extend(marks.over);
    let Arrangement { size, bleed, background, fonts, diagnostics, for_print, .. } = a;
    Ok(Scene { size, bleed, edges: [bleed; 4], background, items, fonts, diagnostics, for_print })
}

/// コマの枠線
fn frames(a: &Arrangement, paths: Vec<Vec<Segment>>) -> Option<Item> {
    (a.border > 0.0 && !paths.is_empty()).then_some(Item::Shapes {
        part: Part::Border,
        paths,
        stroke: Some((a.border, a.border_color)),
        fill: None,
        opacity: 1.0,
        shadow: None,
        clip: None,
    })
}

/// 1つにつながるフキダシの形と線。塗りと線は、先頭のものに合わせる
fn bodies(items: &mut Vec<Item>, a: &Arrangement, joined: &[usize]) {
    let all: Vec<_> = joined.iter().map(|i| &a.balloons[*i]).collect();
    let part = Part::Balloon(all.iter().map(|b| b.id.as_str()).collect::<Vec<_>>().join("+"));
    let first = all[0];
    let Skin { fill, opacity, border, double, shadow } = first.skin;
    let body = |b: &&PlacedBalloon| balloon::body(b.form, b.center, b.radius);
    let tail = |b: &&PlacedBalloon| b.tip.and_then(|tip| balloon::tail(b.form, b.center, b.radius, tip));
    let shapes = |paths, stroke, opacity, shadow| Item::Shapes {
        part: part.clone(),
        paths,
        stroke,
        fill: Some(fill),
        opacity,
        shadow,
        clip: None,
    };
    let tails: Vec<_> = all.iter().filter_map(tail).flatten().collect();
    if first.shape() == Shape::Flash {
        // 線で囲まないので、しっぽだけに線を引き、根元を地と放射状の線で隠す
        let rays = balloon::rays(first.form, first.center, first.radius, border.map_or(0.0, |b| b.0 * RAY));
        let covered: Vec<_> = tails.iter().map(|t| flatten(t)).collect();
        let open = |ray: &Vec<Segment>| {
            let [_, Segment::Line(a), _, Segment::Line(b), _] = ray[..] else { return true };
            !covered.iter().any(|t| t.contains([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]))
        };
        let rays: Vec<_> = rays.into_iter().filter(open).collect();
        if !tails.is_empty() {
            items.push(shapes(tails, border, opacity, shadow));
        }
        items.push(shapes(body(&first).into_iter().collect(), None, opacity, shadow));
        if let Some((_, color)) = border.filter(|_| !rays.is_empty()) {
            items.push(Item::plain(part, rays, color));
        }
        return;
    }
    let necks = |by: f32| all.iter().filter_map(|b| a.neck(b, by)).collect::<Vec<_>>();
    let paths: Vec<_> = all.iter().filter_map(body).chain(necks(0.0)).chain(tails).collect();
    if paths.is_empty() {
        return;
    }
    items.push(shapes(paths, border, opacity, shadow));
    if let Some((width, color)) = border.filter(|_| double > 0.0) {
        let width = width * INNER_LINE;
        let by = double + width;
        let inner = |b: &&PlacedBalloon| balloon::inner_body(b.form, b.center, b.radius, by);
        // 塗りの濃さを0にすると、つながった形の外側の線だけが残る
        let paths = all.iter().filter_map(inner).chain(necks(by)).collect();
        items.push(shapes(paths, Some((width, color)), 0.0, None));
    }
}

/// `center` を中心に置いた文字
pub(crate) fn letters(part: Part, [x, y]: Point, text: &Block, ink: &Ink) -> Item {
    let moved = |p: Point| [p[0] + x, p[1] + y];
    let glyphs = text.glyphs.iter().map(|g| Glyph { origin: moved(g.origin), ..*g }).collect();
    // 回した文字では、色の移る向きも一緒に回す
    let gradient = ink.to.filter(|_| !text.lines.is_empty()).map(|to| {
        let (top, bottom) = text.lines.iter().fold((f32::MAX, f32::MIN), |(t, b), l| (t.min(l[1]), b.max(l[3])));
        Gradient { to, line: [top, bottom].map(|y| moved(text.place([0.0, y]))) }
    });
    Item::Glyphs {
        part,
        glyphs,
        text: text.text.clone(),
        color: ink.color,
        gradient,
        outlines: ink.outlines.clone(),
        shadow: ink.shadow,
        clip: None,
    }
}

pub fn outline(points: &[Point]) -> Vec<Segment> {
    let mut out: Vec<_> = points.iter().map(|p| Segment::Line(*p)).collect();
    if let Some(first) = points.first() {
        out[0] = Segment::Move(*first);
    }
    out.push(Segment::Close);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manuscript::{parse_book, parse_page};

    /// 枠線の項目（線の数か、紙の色を敷いたか）を、描く順に返す
    fn borders(extra: &str) -> Vec<Option<usize>> {
        let project = Project { root: ".".into(), book: parse_book("schema = 1", "b").unwrap() };
        let source = format!(
            "schema = 1\n[layout]\ngutter = {{ panels = 0 }}\nrows = [{{ height = 1, panels = [\"p1\", \"p2\"] }}]\n\
             [[panel]]\nid = \"p1\"\n[[panel]]\nid = \"p2\"\n{extra}"
        );
        let scene = compose(&project, &parse_page(&source, "p", &project.book).unwrap()).unwrap();
        let border = |i: &Item| match i {
            Item::Shapes { part: Part::Border, paths, stroke, .. } => Some(stroke.map(|_| paths.len())),
            _ => None,
        };
        scene.items.iter().filter_map(border).collect()
    }

    #[test]
    fn a_panel_laid_over_others_hides_their_borders() {
        // くっついただけのコマは、まとめて引く
        assert_eq!(borders(""), [Some(2)]);
        let over = |left: f32| {
            format!("[[panel]]\nid = \"p3\"\npolygon = [[{left}, 50], [120, 50], [120, 90], [{left}, 90]]\n")
        };
        // 下の枠線、紙の色、重ねたコマの枠線の順
        assert_eq!(borders(&over(60.0)), [Some(2), None, Some(1)]);
        assert_eq!(borders(&(over(60.0) + "border = false\n")), [Some(2), None]);
    }

    /// 英語のフキダシを組む。使った書体の名前と、各行の文字
    fn english(book: &str, text: &str) -> (Vec<String>, Vec<String>) {
        let book = parse_book(&format!("schema = 1\nlanguage = \"en\"\n{book}"), "b").unwrap();
        let project = Project { root: ".".into(), book };
        let source =
            format!("schema = 1\n[[balloon]]\nid = \"b1\"\npanel = \"page\"\nat = [0.5, 0.5]\ntext = '{text}'");
        let placed = arrange(&project, &parse_page(&source, "p", &project.book).unwrap()).unwrap();
        let text = &placed.balloons[0].text;
        let mut used: Vec<_> = text.glyphs.iter().map(|g| placed.fonts.list[g.font].name.clone()).collect();
        used.dedup();
        assert!(placed.diagnostics.is_empty(), "{:?}", placed.diagnostics);
        (used, text.line_texts.clone())
    }

    #[test]
    fn english_is_set_in_capitals_with_slanted_emphasis() {
        let (fonts, lines) = english("", "I **never** said \"that!\"");
        assert_eq!(fonts, ["comic", "comic-italic", "comic"]);
        assert_eq!(lines.join(" "), "I NEVER SAID “THAT!”");
        assert_eq!(lines.len(), 2);
        // スタイルを自分で書けば、そのとおりになる
        let (fonts, lines) = english("[styles.normal]\nfont = \"bangers\"\nsize = 20\n", "I **never** said!");
        assert_eq!((fonts.len(), lines.join(" ").as_str()), (1, "I never said!"));
    }
}
