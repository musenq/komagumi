//! 画面でつかんで動かした結果を、原稿の編集命令に変える。

mod balloons;
mod borders;
mod copy;
mod cut;
mod faces;
mod group;
mod join;
mod parts;
mod pour;
mod shapes;

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::Page;
use crate::compose::{Arrangement, SAME_RATIO};
use crate::edit::{Edit, round};
use crate::figure::{Figure, Piece};
use crate::fit::Fit;
use crate::layout::{Border, Line, Place, Point, Polygon, Slot, plan};
use crate::manuscript::{Cutout, Direction, Edge, HEADER, PageSetup, Shape, WHOLE_PAGE};
use crate::spread::Joint;

pub use copy::{Copied, Onto};
pub use cut::Cut;
pub use faces::{Face, Hold};
pub use group::Align;
pub use parts::Added;

/// 割合で書く値の桁。B5の幅で0.2mmほど
const DIGITS: i32 = 3;
/// これより小さいコマにはしない（mm）
const MIN_PANEL: f32 = 10.0;

/// つかめるもの。フキダシとコマはIDで指す
#[derive(Debug, Clone, PartialEq)]
pub enum Grip {
    Balloon(String),
    /// 選んである、何個かのフキダシ
    Group(Vec<String>),
    /// しっぽの先
    Tail(String),
    /// フキダシの角。左上から時計回りに何番目か。大きさを変える
    Size(String, usize),
    /// コマの中の絵
    Image(String),
    /// 枠線より手前に描く絵
    Cutout(String),
    /// 見せたい範囲の縁か角。コマと、`faces` の何番目か
    Face(String, usize, Hold),
    /// 新しく囲む、見せたい範囲
    NewFace(String),
    /// 自由な形のコマの、何番目の角か。最後が真なら、その角の次の辺の途中で、角を足す
    Vertex(String, usize, bool),
    /// 自由な形のコマの縁。全体を動かす
    Outline(String),
    Border(Border),
    /// コマの境界の端。傾きを変える。`line` の何番目の点か
    End(Border, usize),
}

/// 動かした結果
#[derive(Debug, Clone, PartialEq)]
pub struct Drag {
    pub edits: Vec<Edit>,
    /// 実際に動く長さ（mm）。コマの境界は、コマがつぶれる手前で止まる
    pub by: Point,
}

/// つかんで動かすのに使う、1ページの配置
#[derive(Debug, Clone)]
pub struct Sheet {
    panels: Vec<PanelSpot>,
    /// 下から描く順
    balloons: Vec<BalloonSpot>,
    borders: Vec<Border>,
    /// 段の中の、コマのある所
    slots: BTreeMap<String, Slot>,
    page: Page,
    setup: PageSetup,
    /// 原稿に書いてある `layout.rows`
    rows: Value,
    /// 右から左へ読むか
    rtl: bool,
    /// 紙の仕上がりの形
    whole: Polygon,
    /// 1段目のコマより上
    header: Polygon,
}

#[derive(Debug, Clone)]
struct PanelSpot {
    id: String,
    clip: Polygon,
    frame: Polygon,
    fit: Option<Fit>,
    cutout: Option<CutoutSpot>,
    zoom: f32,
    bleed: Vec<Edge>,
    /// 見せたい範囲
    keepout: Vec<[f32; 4]>,
    /// 絵のつながっている、向かいのページのコマ
    joint: Option<Joint>,
    /// 絵がまだなく、描く内容だけが書いてある
    waiting: bool,
}

#[derive(Debug, Clone)]
struct CutoutSpot {
    fit: Fit,
    clip: Polygon,
    figure: Arc<Figure>,
    /// 今の置き方の `at` と `height`
    at: Point,
    height: f32,
    /// 人物を囲む範囲
    rect: [f32; 4],
    written: Cutout,
}

#[derive(Debug, Clone)]
struct BalloonSpot {
    id: String,
    panel: String,
    shape: Shape,
    center: Point,
    radius: Point,
    /// 文字の範囲
    text: [f32; 4],
    rect: [f32; 4],
    tip: Option<Point>,
    connect_to: Option<String>,
    /// 1つにつながるもののうち、先に書いたフキダシ。枠で切るかは、これに書く
    first: String,
    /// この形の中だけに描いてある
    clip: Option<Polygon>,
}

impl Sheet {
    /// `source` は、`a` の元になった原稿
    pub fn new(a: &Arrangement, page: &Page, setup: &PageSetup, source: &str) -> Self {
        let written = |id: &str| page.panels.iter().find(|p| p.id == id);
        let panels = a.panels.iter().map(|p| PanelSpot {
            id: p.id.clone(),
            clip: p.shape.clip.clone(),
            frame: p.shape.frame.clone(),
            // 続きを描くコマの絵は、向かいのページで動かす
            fit: p.whole.filter(|_| p.joint.as_ref().is_none_or(|j| !j.continues)),
            cutout: p.cutout.as_ref().zip(written(&p.id).and_then(|p| p.cutout.as_ref())).map(|(c, written)| {
                let (at, height) = c.place(&p.shape.frame);
                let (clip, figure, written) = (c.clip.clone(), c.figure.clone(), written.clone());
                CutoutSpot { fit: c.fit, clip, figure, at, height, rect: c.rect, written }
            }),
            zoom: written(&p.id).map_or(1.0, |p| p.zoom),
            bleed: written(&p.id).map(|p| p.bleed.clone()).unwrap_or_default(),
            keepout: p.keepout.iter().map(|k| k.1).collect(),
            joint: p.joint.clone(),
            waiting: p.waiting.is_some(),
        });
        let balloons = a.balloons.iter().enumerate().map(|(i, b)| BalloonSpot {
            id: b.id.clone(),
            panel: b.panel.clone(),
            shape: b.shape(),
            center: b.center,
            radius: b.radius,
            text: b.text_rect(),
            rect: b.rect(),
            tip: b.tip,
            connect_to: b.connect_to.clone(),
            first: a.balloons[a.joined(i)[0]].id.clone(),
            clip: b.clip.clone(),
        });
        let plan = plan(page, setup);
        let source: Value = toml::from_str(source).unwrap_or_default();
        Self {
            panels: panels.collect(),
            balloons: balloons.collect(),
            borders: plan.borders,
            slots: plan.slots,
            page: page.clone(),
            setup: setup.clone(),
            rows: source["layout"]["rows"].clone(),
            rtl: setup.direction == Direction::Rtl,
            whole: a.page.frame.clone(),
            header: a.header.frame.clone(),
        }
    }

    fn panel(&self, id: &str) -> Option<&PanelSpot> {
        self.panels.iter().find(|p| p.id == id)
    }

    /// フキダシの基準にする形
    fn frame(&self, panel: &str) -> Option<&Polygon> {
        self.panel(panel).map(|p| &p.frame).or(match panel {
            WHOLE_PAGE => Some(&self.whole),
            HEADER => Some(&self.header),
            _ => None,
        })
    }

    fn balloon(&self, id: &str) -> Option<&BalloonSpot> {
        self.balloons.iter().find(|b| b.id == id)
    }

    /// しっぽの先の位置
    pub fn tip(&self, balloon: &str) -> Option<Point> {
        self.balloon(balloon).and_then(|b| b.tip)
    }

    /// フキダシのある範囲。[左, 上, 右, 下]
    pub fn rect(&self, balloon: &str) -> Option<[f32; 4]> {
        self.balloon(balloon).map(|b| b.rect)
    }

    /// フキダシの見えている範囲。枠で切っていれば、枠の中だけ
    pub fn seen_rect(&self, balloon: &str) -> Option<[f32; 4]> {
        let b = self.balloon(balloon)?;
        let Some([l, t, r, bottom]) = b.clip.as_ref().map(Polygon::bounds) else { return Some(b.rect) };
        Some([b.rect[0].max(l), b.rect[1].max(t), b.rect[2].min(r), b.rect[3].min(bottom)])
    }

    /// フキダシをコマの枠で切っているか。コマの中にないものには、枠がない
    pub fn clipped(&self, balloon: &str) -> Option<bool> {
        let first = self.balloon(&self.balloon(balloon)?.first)?;
        self.panel(&first.panel).map(|_| first.clip.is_some())
    }

    /// フキダシをコマの枠で切るか、枠の外へも出す
    pub fn clip(&self, balloon: &str, clip: bool) -> Option<Edit> {
        let first = self.balloon(balloon)?.first.as_str();
        Some(set(first, [("clip", if clip { json!(true) } else { Value::Null })]))
    }

    /// 絵の拡大率。絵のないコマにはない
    pub fn zoom_of(&self, panel: &str) -> Option<f32> {
        self.panel(panel).filter(|p| p.fit.is_some()).map(|p| p.zoom)
    }

    /// `p` にあるもの。上にあるものを先に選ぶ。しっぽの先と絵は `selected` のもの、
    /// 境界の端は `border` のものだけをつかめる
    ///
    /// `reach` は、点や線をつかめる近さ（mm）
    pub fn grab(&self, p: Point, reach: f32, selected: Option<&str>, border: Option<&Place>) -> Option<Grip> {
        let near = |a: Point| (a[0] - p[0]).hypot(a[1] - p[1]) <= reach * 1.5;
        if let Some(b) = border.and_then(|b| self.border(b))
            && let Some(end) = b.line.iter().position(|a| near(*a))
        {
            return Some(Grip::End(b.clone(), end));
        }
        if let Some(b) = selected.and_then(|id| self.balloon(id)).filter(|b| b.tip.is_some_and(near)) {
            return Some(Grip::Tail(b.id.clone()));
        }
        if let Some(id) = selected
            && let Some(corner) = self.size_corners(id).and_then(|c| c.iter().position(|c| near(*c)))
        {
            return Some(Grip::Size(id.to_owned(), corner));
        }
        let face = selected.and_then(|id| Some((id, self.hold_face(id, p, reach)?)));
        // 角は小さいので、フキダシより先につかむ
        if let Some((panel, (face, hold @ Hold::Corner(_)))) = face {
            return Some(Grip::Face(panel.to_owned(), face, hold));
        }
        if let Some(grip @ Grip::Vertex(..)) = selected.and_then(|id| self.hold_shape(id, p, reach)) {
            return Some(grip);
        }
        // 選んであるフキダシは、枠で切れて見えない所でもつかめる
        let hidden = selected.and_then(|id| self.balloon(id)).filter(|b| b.covers(p)).map(|b| b.id.as_str());
        if let Some(b) = self.balloon_at(p).or(hidden) {
            return Some(Grip::Balloon(b.to_owned()));
        }
        let close = |b: &&Border| distance(b.line, p) <= reach;
        if let Some(b) =
            self.borders.iter().filter(close).min_by(|a, b| distance(a.line, p).total_cmp(&distance(b.line, p)))
        {
            return Some(Grip::Border(b.clone()));
        }
        if let Some((panel, (face, hold))) = face {
            return Some(Grip::Face(panel.to_owned(), face, hold));
        }
        if let Some(grip) = selected.and_then(|id| self.hold_shape(id, p, reach)) {
            return Some(grip);
        }
        let panel = selected.and_then(|id| self.panel(id))?;
        if panel.cutout.as_ref().is_some_and(|c| c.covers(p)) {
            return Some(Grip::Cutout(panel.id.clone()));
        }
        (panel.fit.is_some() && panel.clip.contains(p)).then(|| Grip::Image(panel.id.clone()))
    }

    /// `p` にあるフキダシのID
    pub fn balloon_at(&self, p: Point) -> Option<&str> {
        self.balloons
            .iter()
            .rev()
            .find(|b| b.covers(p) && b.clip.as_ref().is_none_or(|c| c.contains(p)))
            .map(|b| b.id.as_str())
    }

    /// `p` にあるコマのID。飛び出した人物の上なら、その人物のコマ
    pub fn panel_at(&self, p: Point) -> Option<&str> {
        let out = self.panels.iter().rev().find(|s| s.cutout.as_ref().is_some_and(|c| c.covers(p)));
        out.or_else(|| self.panels.iter().rev().find(|s| s.clip.contains(p))).map(|s| s.id.as_str())
    }

    /// ページ上の位置を、`at` の値に変える
    pub fn ratio(&self, panel: &str, p: Point) -> Option<Value> {
        self.frame(panel).map(|f| pair(f.ratio(p)))
    }

    /// 飛び出す絵の人物を囲む範囲。[左, 上, 右, 下]
    pub fn cutout_rect(&self, panel: &str) -> Option<[f32; 4]> {
        self.panel(panel)?.cutout.as_ref().map(|c| c.rect)
    }

    /// 飛び出す絵に、離れて写っている人物
    pub fn people(&self, panel: &str) -> &[Piece] {
        self.panel(panel).and_then(|p| p.cutout.as_ref()).map_or(&[], |c| &c.figure.pieces)
    }

    /// 飛び出す絵の高さ。コマの高さに対する割合
    pub fn cutout_height(&self, panel: &str) -> Option<f32> {
        self.panel(panel)?.cutout.as_ref().map(|c| c.height)
    }

    /// 飛び出す絵を、コマの絵にぴったり重ねられるか
    pub fn can_follow(&self, panel: &str) -> bool {
        let Some(PanelSpot { fit: Some(fit), cutout: Some(c), .. }) = self.panel(panel) else { return false };
        let ratio = |[w, h]: Point| w / h;
        (ratio(fit.image) / ratio(c.figure.size) - 1.0).abs() < SAME_RATIO
    }

    /// 飛び出す絵の高さを変える。足元の位置は変えない
    pub fn resize_cutout(&self, panel: &str, height: f32) -> Option<Edit> {
        let c = self.panel(panel)?.cutout.as_ref()?;
        let height = height.max(0.01);
        let at = [c.at[0], c.at[1] + (c.height - height) / 2.0];
        Some(c.place(panel, at, height))
    }

    /// `from` でつかんで `to` まで動かす
    pub fn drag(&self, grip: &Grip, from: Point, to: Point) -> Option<Drag> {
        let by = [to[0] - from[0], to[1] - from[1]];
        let edit = match grip {
            Grip::Group(ids) => return Some(Drag { edits: self.shift_all(ids, by)?, by }),
            Grip::Balloon(id) => {
                let b = self.balloon(id)?;
                let center = [b.center[0] + by[0], b.center[1] + by[1]];
                Some(set(id, [("at", pair(self.frame(&b.panel)?.ratio(center)))]))
            }
            Grip::Tail(id) => {
                let b = self.balloon(id)?;
                let tip = b.tip?;
                Some(set(id, [("tail_to", self.tail_at(b, [tip[0] + by[0], tip[1] + by[1]])?)]))
            }
            Grip::Size(id, corner) => self.resize(id, *corner, by),
            Grip::Vertex(id, at, new) => self.shape_panel(id, &self.bent(id, *at, *new, by)?),
            Grip::Outline(id) => self.shape_panel(id, &self.moved_shape(id, by)?),
            Grip::Image(id) => {
                let fit = self.panel(id)?.fit?;
                Some(set(id, [("focus", pair(fit.moved(by)))]))
            }
            Grip::Cutout(id) => {
                let s = self.panel(id)?;
                let c = s.cutout.as_ref()?;
                let [l, t, r, b] = c.rect;
                Some(c.place(id, s.frame.ratio([(l + r) / 2.0 + by[0], (t + b) / 2.0 + by[1]]), c.height))
            }
            Grip::Face(id, face, hold) => self.move_face(id, *face, *hold, by),
            Grip::NewFace(id) => self.add_face(id, from, to),
            Grip::Border(border) => return self.move_border(border, by),
            Grip::End(border, end) => Some(self.turn_border(border, *end, by)?),
        };
        Some(Drag { edits: vec![edit?], by })
    }

    fn tail_at(&self, b: &BalloonSpot, tip: Point) -> Option<Value> {
        Some(pair(self.frame(&b.panel)?.ratio(tip)))
    }

    /// しっぽを付ける。向きは、コマの中央の側にする
    pub fn add_tail(&self, balloon: &str) -> Option<Edit> {
        let b = self.balloon(balloon).filter(|b| b.shape != Shape::None)?;
        let [l, t, r, bottom] = self.frame(&b.panel)?.bounds();
        let to = [(l + r) / 2.0 - b.center[0], (t + bottom) / 2.0 - b.center[1]];
        // 中央にあるフキダシは、下に向ける
        let to = if (to[0] / b.radius[0]).hypot(to[1] / b.radius[1]) < 0.2 { [0.0, 1.0] } else { to };
        // フキダシの縁から、半分の大きさぶん先まで
        let edge = 1.5 / (to[0] / b.radius[0]).hypot(to[1] / b.radius[1]);
        let tip = [b.center[0] + to[0] * edge, b.center[1] + to[1] * edge];
        Some(set(balloon, [("tail_to", self.tail_at(b, tip)?)]))
    }

    /// 絵の拡大率を変える。`focus` は書いてあるままにする
    pub fn zoom(&self, panel: &str, zoom: f32) -> Option<Edit> {
        self.zoom_of(panel)?;
        Some(set(panel, [("zoom", json!(round(zoom.max(1.0), 2)))]))
    }

    fn move_border(&self, border: &Border, by: Point) -> Option<Drag> {
        let mut all = self.rows.clone();
        let rows = rows_at(&mut all, &border.place.path)?;
        let heights: Vec<f32> =
            rows.as_array()?.iter().map(|r| r["height"].as_f64().map(|v| v as f32)).collect::<Option<_>>()?;
        let at = border.place.row;
        let moved = match border.place.between {
            None => {
                let pair = [*heights.get(at)?, *heights.get(at + 1)?];
                let ([upper, lower], moved) = share(pair, by[1], border.per_mm)?;
                rows[at]["height"] = upper;
                rows[at + 1]["height"] = lower;
                [0.0, moved]
            }
            Some([left, right]) => {
                let row = rows.get_mut(at)?;
                let count = row["panels"].as_array()?.len();
                let widths = match row.get("widths").and_then(Value::as_array) {
                    Some(w) => w.clone(),
                    None => vec![json!(1); count],
                };
                let width = |i: usize| widths.get(i)?.as_f64().map(|v| v as f32);
                let ([a, b], moved) = share([width(left)?, width(right)?], by[0], border.per_mm)?;
                let mut widths = widths.clone();
                widths[left] = a;
                widths[right] = b;
                row["widths"] = widths.into();
                [moved, 0.0]
            }
        };
        Some(Drag { edits: vec![set("layout", [("rows", all)])], by: moved })
    }
}

impl CutoutSpot {
    fn covers(&self, p: Point) -> bool {
        self.clip.contains(p) && self.figure.covers(self.fit.to_image(p))
    }

    fn place(&self, panel: &str, at: Point, height: f32) -> Edit {
        let to = |v: f32| round(v, DIGITS) as f32;
        let moved = Cutout { at: Some(at.map(to)), height: Some(to(height)), ..self.written.clone() };
        set(panel, [("cutout", moved.value())])
    }
}

impl BalloonSpot {
    fn covers(&self, p: Point) -> bool {
        let [x, y] = [0, 1].map(|i| (p[i] - self.center[i]).abs() / self.radius[i].max(0.01));
        let [l, t, r, b] = self.text;
        let body = match self.shape {
            Shape::None => false,
            Shape::Box => x <= 1.0 && y <= 1.0,
            _ => x.hypot(y) <= 1.0,
        };
        body || (l <= p[0] && p[0] <= r && t <= p[1] && p[1] <= b)
    }
}

/// 2つの大きさの合計を保って、境目を `by`（mm）動かす。値は0.2mmより細かく書ける桁に丸める。
/// 新しい大きさと、実際に動く長さ（mm）を返す
fn share([a, b]: [f32; 2], by: f32, per_mm: f32) -> Option<([Value; 2], f32)> {
    let (least, total) = (MIN_PANEL * per_mm, a + b);
    // もともと小さいコマは、それ以上小さくしない
    let (low, high) = (least.min(a), total - least.min(b));
    let digits = (-(per_mm * 0.2).log10()).ceil().clamp(0.0, 5.0) as i32;
    let first = round((a + by * per_mm).clamp(low, high), digits);
    let second = round(total - first as f32, digits);
    (first > 0.0 && second > 0.0).then(|| ([json!(first), json!(second)], (first as f32 - a) / per_mm))
}

/// 入れ子をたどった所の段。`rows` はページの段
fn rows_at<'a>(rows: &'a mut Value, path: &[[usize; 2]]) -> Option<&'a mut Value> {
    path.iter().try_fold(rows, |rows, [row, at]| rows.get_mut(row)?.get_mut("panels")?.get_mut(at)?.get_mut("rows"))
}

/// 段にある全部のコマのID
pub(crate) fn each_id(rows: &mut Value, change: &mut impl FnMut(&mut Value)) {
    let rows = rows.as_array_mut().into_iter().flatten();
    for cell in rows.filter_map(|row| row.get_mut("panels")?.as_array_mut()).flatten() {
        match cell.get_mut("rows") {
            Some(rows) => each_id(rows, change),
            None => change(cell),
        }
    }
}

/// 線分と点の距離
fn distance([a, b]: Line, p: Point) -> f32 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let t = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(f32::EPSILON);
    let t = t.clamp(0.0, 1.0);
    (a[0] + d[0] * t - p[0]).hypot(a[1] + d[1] * t - p[1])
}

fn pair(p: Point) -> Value {
    json!([round(p[0], DIGITS), round(p[1], DIGITS)])
}

fn set<'a>(target: &str, values: impl IntoIterator<Item = (&'a str, Value)>) -> Edit {
    let values: Map<String, Value> = values.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
    Edit::Set { target: target.into(), values }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::apply;
    use crate::manuscript::{parse_book, parse_page};
    use crate::{Project, arrange};

    const SOURCE: &str = r#"schema = 1

[layout]
rows = [
  { height = 100, panels = ["p1", "p2"], widths = [2, 1], slant = 8 },  # 上の段
  { height = 123, panels = ["p3"] },
]

[[panel]]
id = "p1"

[[panel]]
id = "p2"

[[panel]]
id = "p3"

[[balloon]]
id = "b1"
panel = "p1"
at = [0.5, 0.5]   # 中央
tail_to = [0.5, 0.9]
text = "こんにちは"

[[balloon]]
id = "b2"
panel = "p3"
at = [0.2, 0.3]
text = "やあ"
"#;

    pub(super) fn project_in(root: &std::path::Path) -> Project {
        Project { root: root.into(), book: parse_book("schema = 1", "b").unwrap() }
    }

    fn placed(source: &str) -> (Arrangement, Sheet) {
        placed_in(&project_in(".".as_ref()), source)
    }

    pub(super) fn placed_in(project: &Project, source: &str) -> (Arrangement, Sheet) {
        let page = parse_page(source, "p", &project.book).unwrap();
        let a = arrange(project, &page).unwrap();
        let sheet = Sheet::new(&a, &page, &project.book.page, source);
        (a, sheet)
    }

    fn close(a: Point, b: Point) {
        assert!((a[0] - b[0]).abs() < 0.2 && (a[1] - b[1]).abs() < 0.2, "{a:?} != {b:?}");
    }

    #[test]
    fn balloon_follows_the_pointer() {
        let (a, sheet) = placed(SOURCE);
        let [x, y] = a.balloons[0].center;
        let from = [x + 2.0, y - 3.0];
        let grip = sheet.grab(from, 1.0, None, None).unwrap();
        assert_eq!(grip, Grip::Balloon("b1".into()));
        let edit = sheet.drag(&grip, from, [from[0] - 12.5, from[1] + 20.0]).unwrap().edits.remove(0);
        let moved = apply(SOURCE, &[edit]).unwrap();
        // しっぽの先は動かない
        let (b, _) = placed(&moved);
        close(b.balloons[0].center, [x - 12.5, y + 20.0]);
        close(b.balloons[0].tip.unwrap(), a.balloons[0].tip.unwrap());
        assert!(moved.contains("# 中央") && moved.contains("# 上の段"));
    }

    #[test]
    fn a_clipped_balloon_is_grabbed_where_it_is_seen() {
        let (a, sheet) = placed(SOURCE);
        assert_eq!(sheet.clipped("b1"), Some(false));
        let left = a.panel(&a.balloons[0].panel).unwrap().shape.frame.bounds()[0];
        let [x, y] = a.balloons[0].center;
        // 左の枠に半分かかる所まで動かす
        let moved = sheet.drag(&Grip::Balloon("b1".into()), [x, y], [left, y]).unwrap().edits.remove(0);
        let source = apply(SOURCE, &[moved, sheet.clip("b1", true).unwrap()]).unwrap();
        let (_, sheet) = placed(&source);
        assert_eq!(sheet.clipped("b1"), Some(true));
        assert_eq!(sheet.balloon_at([left + 2.0, y]), Some("b1"));
        assert_eq!(sheet.balloon_at([left - 2.0, y]), None);
        // 選んであれば、切れて見えない所からでも引き戻せる
        assert_eq!(sheet.grab([left - 2.0, y], 0.5, Some("b1"), None), Some(Grip::Balloon("b1".into())));
        assert!(!apply(&source, &[sheet.clip("b1", false).unwrap()]).unwrap().contains("clip"));
    }

    #[test]
    fn tail_is_grabbed_only_on_the_selected_balloon() {
        let (a, sheet) = placed(SOURCE);
        let tip = a.balloons[0].tip.unwrap();
        assert_eq!(sheet.grab(tip, 1.0, None, None), None);
        let grip = sheet.grab(tip, 1.0, Some("b1"), None).unwrap();
        assert_eq!(grip, Grip::Tail("b1".into()));
        let to = [tip[0] + 15.0, tip[1] - 4.0];
        let (b, _) = placed(&apply(SOURCE, &sheet.drag(&grip, tip, to).unwrap().edits).unwrap());
        close(b.balloons[0].tip.unwrap(), to);
        close(b.balloons[0].center, a.balloons[0].center);
    }

    #[test]
    fn added_tail_can_be_drawn() {
        let (_, sheet) = placed(SOURCE);
        let (b, _) = placed(&apply(SOURCE, &[sheet.add_tail("b2").unwrap()]).unwrap());
        let b2 = &b.balloons[1];
        let tip = b2.tip.unwrap();
        // コマの中央（右下）へ向く
        assert!(tip[0] > b2.center[0] && tip[1] > b2.center[1]);
        assert!(crate::balloon::tail(b2.form, b2.center, b2.radius, tip).is_some());
    }

    #[test]
    fn row_border_keeps_the_total_and_the_other_items() {
        let (a, sheet) = placed(SOURCE);
        let line = sheet.borders.iter().find(|b| b.place.between.is_none()).unwrap().line;
        let from = [(line[0][0] + line[1][0]) / 2.0, (line[0][1] + line[1][1]) / 2.0];
        let grip = sheet.grab(from, 1.0, None, None).unwrap();
        let moved = apply(SOURCE, &[sheet.drag(&grip, from, [from[0] + 9.0, from[1] - 15.0]).unwrap().edits.remove(0)])
            .unwrap();
        assert!(moved.contains("# 上の段") && moved.contains("slant = 8"), "{moved}");
        let (b, _) = placed(&moved);
        let top = |a: &Arrangement| a.panel("p3").unwrap().shape.frame.bounds();
        assert!((top(&a)[1] - 15.0 - top(&b)[1]).abs() < 0.2);
        assert!((top(&a)[3] - top(&b)[3]).abs() < 0.01);
        // どれだけ動かしても、コマはつぶれない
        for far in [-900.0, 900.0] {
            let moved =
                apply(SOURCE, &[sheet.drag(&grip, from, [from[0], from[1] + far]).unwrap().edits.remove(0)]).unwrap();
            let (b, _) = placed(&moved);
            let heights = ["p1", "p3"].map(|id| b.panel(id).unwrap().shape.frame.bounds()).map(|f| f[3] - f[1]);
            assert!(heights.iter().all(|h| *h > MIN_PANEL - 0.5), "{heights:?}");
        }
    }

    #[test]
    fn panel_border_moves_both_neighbors() {
        // rtlなので、p1が右にある。widthsを省いていても動かせる
        for source in [SOURCE.to_owned(), SOURCE.replace(", widths = [2, 1]", "")] {
            let (a, sheet) = placed(&source);
            let line = sheet.borders.iter().find(|b| b.place.between.is_some()).unwrap().line;
            let from = [line[0][0], (line[0][1] + line[1][1]) / 2.0];
            let grip = sheet.grab(from, 1.0, None, None).unwrap();
            let (b, _) = placed(
                &apply(&source, &[sheet.drag(&grip, from, [from[0] + 12.0, 0.0]).unwrap().edits.remove(0)]).unwrap(),
            );
            let side = |a: &Arrangement| {
                let [p1, p2] = ["p1", "p2"].map(|id| a.panel(id).unwrap().shape.frame.bounds());
                [p1[0], p2[2]]
            };
            let (before, after) = (side(&a), side(&b));
            close([before[0] + 12.0, before[1] + 12.0], after);
        }
    }

    fn with_image(focus: Point, zoom: f32, flip: bool) -> Sheet {
        let clip = Polygon(vec![[10.0, 20.0], [110.0, 20.0], [110.0, 80.0], [10.0, 80.0]]);
        let fit = Some(Fit::new([2000.0, 2400.0], &clip, focus, zoom, flip));
        let panels = vec![PanelSpot {
            id: "p1".into(),
            frame: clip.clone(),
            clip,
            fit,
            cutout: None,
            zoom,
            bleed: vec![],
            joint: None,
            waiting: false,
            keepout: vec![],
        }];
        Sheet { panels, balloons: vec![], borders: vec![], ..placed(SOURCE).1 }
    }

    fn written(drag: &Drag) -> Point {
        let Edit::Set { values, .. } = &drag.edits[0] else { panic!() };
        [0, 1].map(|i| values["focus"][i].as_f64().unwrap() as f32)
    }

    #[test]
    fn image_follows_the_pointer() {
        for flip in [false, true] {
            let sheet = with_image([0.5, 0.5], 2.0, flip);
            assert_eq!(sheet.grab([60.0, 50.0], 1.0, None, None), None);
            let grip = sheet.grab([60.0, 50.0], 1.0, Some("p1"), None).unwrap();
            let seen = sheet.panels[0].fit.unwrap().to_image([60.0, 50.0]);
            let focus = written(&sheet.drag(&grip, [60.0, 50.0], [72.0, 43.0]).unwrap());
            let next = with_image(focus, 2.0, flip);
            close(next.panels[0].fit.unwrap().to_page(seen), [72.0, 43.0]);
            // 端より先へは動かず、行きすぎた値も書かない
            let focus = written(&sheet.drag(&grip, [60.0, 50.0], [900.0, 50.0]).unwrap());
            let stopped = with_image(focus, 2.0, flip).panels[0].fit.unwrap().center();
            assert!((stopped[0] - focus[0]).abs() < 0.002, "{stopped:?} {focus:?}");
        }
    }

    #[test]
    fn a_cutout_follows_the_pointer_even_outside_the_frame() {
        let root = std::env::temp_dir().join(format!("komagumi-adjust-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let solid = |x, y| (200..500).contains(&x) && (100..900).contains(&y);
        let draw = |x, y| image::Rgba([9, 9, 9, if solid(x, y) { 255 } else { 0 }]);
        image::RgbaImage::from_fn(1000, 1000, draw).save(root.join("c.png")).unwrap();
        let project = project_in(&root);
        let source = SOURCE.replace(
            "id = \"p3\"\n\n[[balloon]]",
            "id = \"p3\"\ncutout = { image = \"c.png\", edges = [\"top\"] }  # 手前\n\n[[balloon]]",
        );
        let sheet = |source: &str| {
            let page = parse_page(source, "p", &project.book).unwrap();
            Sheet::new(&arrange(&project, &page).unwrap(), &page, &project.book.page, source)
        };
        let s = sheet(&source);
        let [l, t, r, b] = s.cutout_rect("p3").unwrap();
        let middle = [(l + r) / 2.0, (t + b) / 2.0];
        assert!(s.grab(middle, 1.0, None, None).is_none());
        let grip = s.grab(middle, 1.0, Some("p3"), None).unwrap();
        assert_eq!(grip, Grip::Cutout("p3".into()));
        let moved =
            apply(&source, &[s.drag(&grip, middle, [middle[0] + 20.0, middle[1] - 50.0]).unwrap().edits.remove(0)])
                .unwrap();
        assert!(moved.contains("# 手前") && moved.contains("edges = [\"top\"]"), "{moved}");
        let s = sheet(&moved);
        let rect = s.cutout_rect("p3").unwrap();
        close([rect[0], rect[1]], [l + 20.0, t - 50.0]);
        close([rect[2], rect[3]], [r + 20.0, b - 50.0]);
        // 飛び出した頭をクリックしても、その人物のコマを選ぶ
        assert_eq!(s.panel_at([middle[0] + 20.0, rect[1] + 5.0]), Some("p3"));
        assert_ne!(s.panel_at([r + 40.0, rect[1] + 5.0]), Some("p3"));
        // 大きさを変えても、足元は動かない
        let larger = sheet(&apply(&moved, &[s.resize_cutout("p3", 1.5).unwrap()]).unwrap());
        let taller = larger.cutout_rect("p3").unwrap();
        assert!((taller[3] - rect[3]).abs() < 0.2, "{taller:?} {rect:?}");
        assert!((larger.cutout_height("p3").unwrap() - 1.5).abs() < 0.001);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn zoom_never_leaves_a_gap() {
        let sheet = with_image([0.4, 0.6], 1.5, false);
        assert_eq!(sheet.zoom_of("p1"), Some(1.5));
        for (given, expected) in [(2.504, 2.5), (0.1, 1.0)] {
            let Edit::Set { target, values } = sheet.zoom("p1", given).unwrap() else { panic!() };
            assert_eq!((target.as_str(), &json!(values)), ("p1", &json!({ "zoom": expected })));
        }
        assert_eq!(placed(SOURCE).1.zoom("p1", 2.0), None, "絵のないコマ");
    }
}
