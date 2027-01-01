//! 段と比率で書かれたコマ割りを、多角形に変える。

use std::collections::BTreeMap;

use serde_json::json;

use crate::diagnostic::{Diagnostic, Rule};
use crate::edit::Edit;
use crate::manuscript::{Cell, Direction, Edge, Gutter, Page, PageSetup, Row};

pub type Point = [f32; 2];

/// コマの形。頂点は左上から時計回り
#[derive(Debug, Clone, PartialEq)]
pub struct Polygon(pub Vec<Point>);

impl Polygon {
    /// 外接する四角 [左, 上, 右, 下]
    pub fn bounds(&self) -> [f32; 4] {
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for p in &self.0 {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        b
    }

    /// コマに対する割合を、ページ上の位置に変える
    pub fn at(&self, r: Point) -> Point {
        let b = self.bounds();
        [b[0] + (b[2] - b[0]) * r[0], b[1] + (b[3] - b[1]) * r[1]]
    }

    /// ページ上の位置を、コマに対する割合に変える
    pub fn ratio(&self, p: Point) -> Point {
        let [l, t, r, b] = self.bounds();
        [(p[0] - l) / (r - l), (p[1] - t) / (b - t)]
    }

    /// 点が形の内側にあるか
    pub fn contains(&self, [x, y]: Point) -> bool {
        let mut inside = false;
        for (i, a) in self.0.iter().enumerate() {
            let b = self.0[(i + 1) % self.0.len()];
            if (a[1] > y) != (b[1] > y) && x < a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) {
                inside = !inside;
            }
        }
        inside
    }

    /// 辺の直線を `inset` だけ内側へ寄せ、その外側を切り落とす。へこみのない形で使う
    pub(crate) fn cut(&self, line: Line, inset: f32) -> Self {
        let far = |p: Point| beyond(line, p) + inset;
        let mut out = Vec::new();
        for (i, a) in self.0.iter().enumerate() {
            let b = self.0[(i + 1) % self.0.len()];
            let (da, db) = (far(*a), far(b));
            if da <= 0.0 {
                out.push(*a);
            }
            if (da <= 0.0) != (db <= 0.0) {
                let t = da / (da - db);
                out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        }
        Self(out)
    }

    /// 全部の辺を `by`（mm）だけ内側へ寄せた形。へこみのある形でもよい。辺より短い幅で使う
    pub fn inset(&self, by: f32) -> Self {
        let n = self.0.len();
        let area: f32 = (0..n).map(|i| (self.0[i], self.0[(i + 1) % n])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum();
        // 反時計回りに書いてあれば、外と内が逆になる
        let by = if area < 0.0 { -by } else { by };
        let normal = |i: usize| outward([self.0[i % n], self.0[(i + 1) % n]]);
        let moved = (0..n).map(|i| {
            let (p, a, b) = (self.0[i], normal(i + n - 1), normal(i));
            // 前後の辺から、どちらも `by` だけ離れた点
            let k = by / (1.0 + a[0] * b[0] + a[1] * b[1]).max(0.1);
            [p[0] - (a[0] + b[0]) * k, p[1] - (a[1] + b[1]) * k]
        });
        Self(moved.collect())
    }

    /// `other` の中にある所。`other` のへこみは、埋めて考える
    pub fn within(&self, other: &Self) -> Self {
        let corners = hull(&other.0);
        let lines = (0..corners.len()).map(|i| [corners[i], corners[(i + 1) % corners.len()]]);
        lines.fold(self.clone(), |shape, line| shape.cut(line, 0.0))
    }

    /// 2つの形が重なっているか
    pub fn overlaps(&self, other: &Self) -> bool {
        let edges = |p: &Self| (0..p.0.len()).map(|i| [p.0[i], p.0[(i + 1) % p.0.len()]]).collect::<Vec<_>>();
        // 直線から見て、点がどちら側にあるか
        let side = |[a, b]: Line, p: Point| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) > 0.0;
        let ([l, t, r, b], [ol, ot, or, ob]) = (self.bounds(), other.bounds());
        if l > or || ol > r || t > ob || ot > b {
            return false;
        }
        let others = edges(other);
        self.0.first().is_some_and(|p| other.contains(*p))
            || other.0.first().is_some_and(|p| self.contains(*p))
            || edges(self)
                .iter()
                .any(|a| others.iter().any(|b| side(*a, b[0]) != side(*a, b[1]) && side(*b, a[0]) != side(*b, a[1])))
    }
}

/// コマ1つの形
#[derive(Debug, Clone, PartialEq)]
pub struct PanelShape {
    /// 画像を切り抜き、枠線を引く形。断ち切りの辺は紙の外まで延びる
    pub clip: Polygon,
    /// `at` と `tail_to` の基準。断ち切りを付け外ししても変わらない
    pub frame: Polygon,
}

impl PanelShape {
    /// 枠線を引く形の辺と、その向き。時計回り。へこんだ形は、へこみを埋めて考える
    pub fn edges(&self) -> Vec<(Edge, Line)> {
        const SIDES: [(Edge, Point); 4] = [
            (Edge::Top, [0.0, -1.0]),
            (Edge::Right, [1.0, 0.0]),
            (Edge::Bottom, [0.0, 1.0]),
            (Edge::Left, [-1.0, 0.0]),
        ];
        let corners = hull(&self.clip.0);
        let lines: Vec<Line> = (0..corners.len()).map(|i| [corners[i], corners[(i + 1) % corners.len()]]).collect();
        let along = |l: &Line, (_, to): &(Edge, Point)| {
            let n = outward(*l);
            n[0] * to[0] + n[1] * to[1]
        };
        // 四角は、大きく傾いていても、上下左右の辺が1つずつある
        if lines.len() == 4 {
            let score = |k: usize| (0..4).map(|i| along(&lines[i], &SIDES[(i + k) % 4])).sum::<f32>();
            let turn = (0..4).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or_default();
            return lines.into_iter().enumerate().map(|(i, l)| (SIDES[(i + turn) % 4].0, l)).collect();
        }
        let side = |l: &Line| SIDES.iter().max_by(|a, b| along(l, a).total_cmp(&along(l, b))).map(|s| s.0);
        lines.into_iter().filter_map(|l| Some((side(&l)?, l))).collect()
    }

    /// `open` の辺の外へも広げた形。ほかの辺は `inset`（mm）だけ内側で切る。`within` は広げる限り [左, 上, 右, 下]
    pub fn opened(&self, open: &[Edge], inset: f32, [l, t, r, b]: [f32; 4]) -> Polygon {
        let whole = Polygon(vec![[l, t], [r, t], [r, b], [l, b]]);
        let closed = self.edges().into_iter().filter(|(e, _)| !open.contains(e));
        closed.fold(whole, |shape, (_, line)| shape.cut(line, inset))
    }
}

/// 2点を通る直線
pub type Line = [Point; 2];

/// 時計回りの形の辺から、外へ向かう長さ1の向き
fn outward([a, b]: Line) -> Point {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy).max(f32::EPSILON);
    [dy / len, -dx / len]
}

/// 時計回りの形の辺から、点がどれだけ外にあるか（mm）。内側なら負
pub fn beyond(line: Line, p: Point) -> f32 {
    let n = outward(line);
    (p[0] - line[0][0]) * n[0] + (p[1] - line[0][1]) * n[1]
}

/// 点を全部囲む、へこみのない形。時計回り
fn hull(points: &[Point]) -> Vec<Point> {
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let half = |points: &mut dyn Iterator<Item = Point>| {
        let mut out: Vec<Point> = Vec::new();
        for p in points {
            // 曲がらない点と、内側へ曲がる点は要らない
            while let [.., a, b] = out[..]
                && (b[0] - a[0]) * (p[1] - b[1]) - (b[1] - a[1]) * (p[0] - b[0]) <= 1e-4
            {
                out.pop();
            }
            out.push(p);
        }
        out.pop();
        out
    };
    let mut out = half(&mut sorted.iter().copied());
    out.extend(half(&mut sorted.iter().rev().copied()));
    out
}

/// 段の入れ子をたどる道。[何段目, その段の何番目] の並びで、空ならページの段
pub type Path = Vec<[usize; 2]>;

/// どの境界か
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Place {
    pub path: Path,
    /// 何段目か（0から）。段の境界なら、この段と次の段の間
    pub row: usize,
    /// コマの境界なら、左と右のコマが `panels` の何番目か
    pub between: Option<[usize; 2]>,
}

/// 動かせるコマの境界
#[derive(Debug, Clone, PartialEq)]
pub struct Border {
    pub place: Place,
    /// すき間の中央の線
    pub line: Line,
    /// 1mmぶんの、`height` か `widths` の値
    pub per_mm: f32,
    /// 傾き（mm）。段の境界なら `slant`、コマの境界なら `lean`
    pub tilt: f32,
    /// 傾きを測る長さ（mm）。この長さの端から端までで、`tilt` だけずれる
    pub span: f32,
    /// 傾けるときに動かない点
    pub pivot: Point,
    /// すき間の幅（mm）
    pub gap: f32,
}

/// 段の中のコマの場所。コマを切るときに使う
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub path: Path,
    pub row: usize,
    /// 読む順で何番目か
    pub at: usize,
    /// 上、下、左、右の辺を延ばした線
    pub lines: [Line; 4],
    /// この段の上の端と下の端。コマの境界の傾きは、この間で測る
    pub down: [f32; 2],
    /// 段の並ぶ範囲の、左の端と右の端。段の境界の傾きは、この間で測る
    pub across: [f32; 2],
    /// 1mmぶんの、`widths` と `height` の値
    pub per_mm: [f32; 2],
}

fn cross(a: Line, b: Line) -> Point {
    let (d1, d2) = ([a[1][0] - a[0][0], a[1][1] - a[0][1]], [b[1][0] - b[0][0], b[1][1] - b[0][1]]);
    let det = d1[0] * d2[1] - d1[1] * d2[0];
    let t = ((b[0][0] - a[0][0]) * d2[1] - (b[0][1] - a[0][1]) * d2[0]) / det;
    [a[0][0] + d1[0] * t, a[0][1] + d1[1] * t]
}

fn shift(l: Line, dx: f32, dy: f32) -> Line {
    [[l[0][0] + dx, l[0][1] + dy], [l[1][0] + dx, l[1][1] + dy]]
}

/// 上下左右の辺から、左上から時計回りの4つの頂点を求める
pub(crate) fn quad(t: Line, b: Line, l: Line, r: Line) -> [Point; 4] {
    [cross(t, l), cross(t, r), cross(b, r), cross(b, l)]
}

/// 上、下、左、右の辺の長さ。傾けすぎて辺が入れ替わると、負になる
pub fn sides([tl, tr, br, bl]: [Point; 4]) -> [f32; 4] {
    [tr[0] - tl[0], br[0] - bl[0], bl[1] - tl[1], br[1] - tr[1]]
}

/// 断ち切りの辺は、枠線が塗り足しの内側に残らないよう少し外まで延ばす
const OVERSHOOT: f32 = 2.0;

/// 段の中で、コマのページの外側に面する辺。段にないコマにはない
pub fn outer_edges(rows: &[Row], panel: &str, rtl: bool) -> Vec<Edge> {
    let (first, last) = if rtl { (Edge::Right, Edge::Left) } else { (Edge::Left, Edge::Right) };
    let found = rows.iter().enumerate().find_map(|(i, row)| {
        let at = row.panels.iter().position(|cell| cell.ids().contains(&panel))?;
        Some((i, at, row))
    });
    let Some((i, at, row)) = found else { return vec![] };
    let inner = match &row.panels[at] {
        Cell::Panel(_) => [Edge::Top, Edge::Bottom, first, last].into(),
        Cell::Rows(stack) => outer_edges(&stack.rows, panel, rtl),
    };
    let here = |e: &Edge| match e {
        Edge::Top => i == 0,
        Edge::Bottom => i + 1 == rows.len(),
        e if *e == first => at == 0,
        _ => at + 1 == row.panels.len(),
    };
    inner.into_iter().filter(here).collect()
}

/// ページのコマ割りを計算した結果
#[derive(Debug, Default)]
pub struct Plan {
    pub shapes: BTreeMap<String, PanelShape>,
    pub borders: Vec<Border>,
    /// 段にあるコマの場所
    pub slots: BTreeMap<String, Slot>,
    pub found: Vec<Diagnostic>,
}

pub fn panels(page: &Page, setup: &PageSetup, found: &mut Vec<Diagnostic>) -> BTreeMap<String, PanelShape> {
    let plan = plan(page, setup);
    found.extend(plan.found);
    plan.shapes
}

pub fn borders(page: &Page, setup: &PageSetup) -> Vec<Border> {
    plan(page, setup).borders
}

pub fn plan(page: &Page, setup: &PageSetup) -> Plan {
    let (m, [w, h]) = (setup.margin, setup.size);
    let (left, top, right, bottom) = (m.left, m.top + page.layout.top, w - m.right, h - m.bottom);
    let whole = Area {
        upper: [[left, top], [right, top]],
        lower: [[left, bottom], [right, bottom]],
        left: [[left, top], [left, bottom]],
        right: [[right, top], [right, bottom]],
        outer: Edge::ALL.to_vec(),
    };
    let mut builder = Builder { page, setup, gutter: page.layout.gutter(setup), plan: Plan::default() };
    builder.rows(&page.layout.rows, &vec![], &whole);
    let mut plan = builder.plan;
    for p in &page.panels {
        if let Some(points) = &p.polygon {
            let shape = Polygon(points.clone());
            plan.shapes.insert(p.id.clone(), PanelShape { clip: shape.clone(), frame: shape });
        }
    }
    plan
}

/// 段を並べる範囲。辺は、傾いていることもある
struct Area {
    upper: Line,
    lower: Line,
    left: Line,
    right: Line,
    /// ページの外側に面した辺
    outer: Vec<Edge>,
}

/// 線の上で、横の位置が `x` の点の高さ
pub(crate) fn height_at([a, b]: Line, x: f32) -> f32 {
    a[1] + (b[1] - a[1]) * ((x - a[0]) / (b[0] - a[0]))
}

/// 線の上で、高さが `y` の点の横の位置
pub(crate) fn across_at([a, b]: Line, y: f32) -> f32 {
    a[0] + (b[0] - a[0]) * ((y - a[1]) / (b[1] - a[1]))
}

struct Builder<'a> {
    page: &'a Page,
    setup: &'a PageSetup,
    gutter: Gutter,
    plan: Plan,
}

impl Builder<'_> {
    fn rows(&mut self, rows: &[Row], path: &Path, area: &Area) {
        let last = rows.len().saturating_sub(1);
        let [left, _, right, _] = Polygon(quad(area.upper, area.lower, area.left, area.right).into()).bounds();
        let center = (left + right) / 2.0;
        let usual = self.gutter;
        let below = |row: &Row| row.gap_below.unwrap_or(usual.rows);
        let (top, bottom) = (height_at(area.upper, center), height_at(area.lower, center));
        let usable = bottom - top - rows.iter().take(last).map(below).sum::<f32>();
        let total: f32 = rows.iter().map(|r| r.height).sum();

        let mut upper = area.upper;
        let mut y = top;
        for (i, row) in rows.iter().enumerate() {
            y += usable * row.height / total;
            // 段の下の辺。最後の段は枠に沿わせる
            let slant = if i == last { 0.0 } else { row.slant };
            let lower = if i == last { area.lower } else { [[left, y + slant / 2.0], [right, y - slant / 2.0]] };
            let outer = |e: &Edge| match e {
                Edge::Top => i == 0,
                Edge::Bottom => i == last,
                _ => true,
            };
            let band = Area {
                upper,
                lower,
                left: area.left,
                right: area.right,
                outer: area.outer.iter().copied().filter(outer).collect(),
            };
            self.row(row, path, i, &band, [left, right], total / usable);
            if i != last {
                let gap = below(row);
                let middle = shift(lower, 0.0, gap / 2.0);
                self.plan.borders.push(Border {
                    place: Place { path: path.clone(), row: i, between: None },
                    line: [cross(area.left, middle), cross(area.right, middle)],
                    per_mm: total / usable,
                    tilt: slant,
                    span: right - left,
                    pivot: [center, y + gap / 2.0],
                    gap,
                });
                upper = shift(lower, 0.0, gap);
                y += gap;
            }
        }
    }

    /// 1つの段のコマを、左から並べる
    fn row(&mut self, row: &Row, path: &Path, i: usize, area: &Area, across: [f32; 2], row_per_mm: f32) {
        let n = row.panels.len();
        let (upper, lower) = (area.upper, area.lower);
        let widths = row.widths.clone().unwrap_or_else(|| vec![1.0; n]);
        let usual = self.gutter.panels;
        // 境界の番号も読む順で数える
        let between = |i: usize| row.gap_between.get(i).copied().unwrap_or(usual);
        let ends = |line: Line| across.map(|x| height_at(line, x));
        let (top, bottom) = (ends(upper), ends(lower));
        let (row_top, row_bottom) = (top[0].min(top[1]), bottom[0].max(bottom[1]));
        let middle = (row_top + row_bottom) / 2.0;
        let (left, right) = (across_at(area.left, middle), across_at(area.right, middle));
        let free = right - left - (0..n - 1).map(between).sum::<f32>();
        let sum: f32 = widths.iter().sum();

        // rtlでは読む順と逆になる
        let rtl = self.setup.direction == Direction::Rtl;
        let order: Vec<usize> = if rtl { (0..n).rev().collect() } else { (0..n).collect() };
        let mut x = left;
        let mut side = area.left;
        for (k, &j) in order.iter().enumerate() {
            x += free * widths[j] / sum;
            let end = k + 1 == n;
            let border = if rtl { j.wrapping_sub(1) } else { j };
            let lean = if end { 0.0 } else { row.lean.get(border).copied().unwrap_or(0.0) };
            let edge = if end { area.right } else { [[x + lean / 2.0, row_top], [x - lean / 2.0, row_bottom]] };
            let outer = |e: &Edge| match e {
                Edge::Left => k == 0,
                Edge::Right => end,
                _ => true,
            };
            let outer = area.outer.iter().copied().filter(outer).collect();
            let cell = Area { upper, lower, left: side, right: edge, outer };
            match &row.panels[j] {
                Cell::Panel(id) => {
                    self.panel(id, &cell);
                    let slot = Slot {
                        path: path.clone(),
                        row: i,
                        at: j,
                        lines: [upper, lower, side, edge],
                        down: [row_top, row_bottom],
                        across,
                        per_mm: [sum / free, row_per_mm],
                    };
                    self.plan.slots.insert(id.clone(), slot);
                }
                Cell::Rows(stack) => {
                    let inner = path.iter().copied().chain([[i, j]]).collect();
                    self.rows(&stack.rows, &inner, &cell);
                }
            }

            if let (false, Some(&next)) = (end, order.get(k + 1)) {
                let gap = between(border);
                let middle = shift(edge, gap / 2.0, 0.0);
                self.plan.borders.push(Border {
                    place: Place { path: path.clone(), row: i, between: Some([j, next]) },
                    // 段の傾きに合わせて、コマのある所だけにする
                    line: [cross(upper, middle), cross(lower, middle)],
                    per_mm: sum / free,
                    tilt: lean,
                    span: row_bottom - row_top,
                    pivot: [x + gap / 2.0, (row_top + row_bottom) / 2.0],
                    gap,
                });
                side = shift(edge, gap, 0.0);
                x += gap;
            }
        }
    }

    fn panel(&mut self, id: &str, area: &Area) {
        let out = self.setup.bleed + OVERSHOOT;
        let [w, h] = self.setup.size;
        let Area { upper, lower, left, right, .. } = *area;
        let frame = quad(upper, lower, left, right);
        let (mut t, mut b, mut l, mut r) = (upper, lower, left, right);
        let bleeds = self.page.panels.iter().find(|p| p.id == id).map(|p| p.bleed.as_slice()).unwrap_or_default();
        for e in bleeds {
            match e {
                _ if !area.outer.contains(e) => {
                    let kept: Vec<_> = bleeds.iter().filter(|b| *b != e).map(|b| b.name()).collect();
                    let values = [("bleed".to_string(), json!(kept))].into_iter().collect();
                    self.plan.found.push(
                        Diagnostic::new(
                            Rule::BleedInner,
                            id,
                            trf!(
                                "「{}」はページ外周に面していないため、断ち切りにできません",
                                "The {} edge is not on the outside of the page, so it cannot bleed",
                                e.name()
                            ),
                            tr!("bleed からこの辺を外してください", "Remove this edge from bleed"),
                        )
                        .fix(Edit::Set { target: id.into(), values }),
                    );
                }
                Edge::Top => t = [[0.0, -out], [w, -out]],
                Edge::Bottom => b = [[0.0, h + out], [w, h + out]],
                Edge::Left => l = [[-out, 0.0], [-out, h]],
                Edge::Right => r = [[w + out, 0.0], [w + out, h]],
            }
        }
        let clip = quad(t, b, l, r);
        if !sides(clip).iter().all(|len| *len > 1.0) {
            self.plan.found.push(Diagnostic::new(
                Rule::PanelCollapsed,
                id,
                tr!("コマがつぶれています", "The panel has collapsed"),
                tr!(
                    "段の高さ、幅、傾き（slant、lean）、コマ間隔（gutter、gap_below、gap_between）を見直してください",
                    "Review the row height, the width, the slant (slant, lean), and the gutters (gutter, gap_below, gap_between)"
                ),
            ));
        }
        self.plan.shapes.insert(id.into(), PanelShape { clip: Polygon(clip.into()), frame: Polygon(frame.into()) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manuscript::{parse_book, parse_page};

    fn build(book: &str, layout: &str, extra: &str) -> (BTreeMap<String, PanelShape>, Vec<Diagnostic>) {
        let book = parse_book(&format!("schema = 1\n{book}"), "b").unwrap();
        let ids = ["p1", "p2", "p3"].iter().filter(|i| layout.contains(**i));
        let panels: String =
            ids.map(|i| format!("[[panel]]\nid = \"{i}\"\n{}", if *i == "p1" { extra } else { "" })).collect();
        let page = parse_page(&format!("schema = 1\n[layout]\nrows = [{layout}]\n{panels}"), "p", &book).unwrap();
        let mut w = vec![];
        (panels_of(&page, &book.page, &mut w), w)
    }
    use super::panels as panels_of;

    fn close(a: [f32; 4], b: [f32; 4]) {
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01), "{a:?} != {b:?}");
    }

    #[test]
    fn first_panel_is_on_the_right_in_rtl() {
        let (p, _) = build("", "{ height = 1, panels = [\"p1\", \"p2\"], widths = [2, 1] }", "");
        // 使える幅 156 - 3 = 153 を 2:1 に分ける
        close(p["p1"].clip.bounds(), [67.0, 14.0, 169.0, 243.0]);
        close(p["p2"].clip.bounds(), [13.0, 14.0, 64.0, 243.0]);
        let (p, _) =
            build("[page]\ndirection = \"ltr\"", "{ height = 1, panels = [\"p1\", \"p2\"], widths = [2, 1] }", "");
        close(p["p1"].clip.bounds(), [13.0, 14.0, 115.0, 243.0]);
    }

    #[test]
    fn slanted_rows_keep_an_even_gutter() {
        let (p, w) = build("", "{ height = 1, panels = [\"p1\"], slant = 10 }, { height = 1, panels = [\"p2\"] }", "");
        assert!(w.is_empty(), "{w:?}");
        let (a, b) = (&p["p1"].clip.0, &p["p2"].clip.0);
        assert!(a[3][1] > a[2][1], "左が下がる");
        assert!((b[0][1] - a[3][1] - 6.0).abs() < 0.01 && (b[1][1] - a[2][1] - 6.0).abs() < 0.01);
    }

    #[test]
    fn each_gap_can_be_set() {
        let rows = |more: &str| {
            format!("{{ height = 1, panels = [\"p1\", \"p2\"]{more} }}, {{ height = 1, panels = [\"p3\"] }}")
        };
        let gaps = |book: &str, page: &str, more: &str| {
            let book = parse_book(&format!("schema = 1\n{book}"), "b").unwrap();
            let panels = "[[panel]]\nid = \"p1\"\n[[panel]]\nid = \"p2\"\n[[panel]]\nid = \"p3\"\n";
            let source = format!("schema = 1\n[layout]\n{page}\nrows = [{}]\n{panels}", rows(more));
            let page = parse_page(&source, "p", &book).unwrap();
            let p = panels_of(&page, &book.page, &mut vec![]);
            let [a, b, c] = ["p1", "p2", "p3"].map(|id| p[id].frame.bounds());
            // 外側の辺は、空白を変えても動かない
            close([a[1], a[2], b[0], c[3]], [14.0, 169.0, 13.0, 243.0]);
            let found: Vec<_> = borders(&page, &book.page).iter().map(|b| b.gap).collect();
            let shown = [a[0] - b[2], c[1] - a[3]];
            assert!((shown[0] - found[0]).abs() < 0.01 && (shown[1] - found[1]).abs() < 0.01, "{shown:?} {found:?}");
            found
        };
        assert_eq!(gaps("", "", ""), [3.0, 6.0]);
        assert_eq!(gaps("[page]\ngutter = { rows = 8, panels = 4 }", "gutter = { rows = 2 }", ""), [4.0, 2.0]);
        assert_eq!(gaps("", "gutter = { rows = 2, panels = 1 }", ", gap_below = 15"), [1.0, 15.0]);
        assert_eq!(gaps("", "", ", gap_below = 0, gap_between = [0]"), [0.0, 0.0]);
    }

    #[test]
    fn gaps_are_counted_in_reading_order() {
        let row = "{ height = 1, panels = [\"p1\", \"p2\", \"p3\"], gap_between = [0, 10] }";
        for (book, sign) in [("", 1.0), ("[page]\ndirection = \"ltr\"", -1.0)] {
            let p = build(book, row, "").0;
            let [a, b, c] = ["p1", "p2", "p3"].map(|id| p[id].frame.bounds());
            let gap = |x: [f32; 4], y: [f32; 4]| if sign > 0.0 { x[0] - y[2] } else { y[0] - x[2] };
            assert!(gap(a, b).abs() < 0.01 && (gap(b, c) - 10.0).abs() < 0.01, "{a:?} {b:?} {c:?}");
        }
    }

    #[test]
    fn bleed_reaches_past_the_trim_and_inner_edges_warn() {
        let row = "{ height = 1, panels = [\"p1\", \"p2\"] }";
        let (p, w) = build("", row, "bleed = [\"top\", \"right\"]\n");
        let b = p["p1"].clip.bounds();
        assert!(b[1] < -3.0 && b[2] > 185.0 && w.is_empty());
        let (_, w) = build("", row, "bleed = [\"left\"]\n");
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn bleed_does_not_move_the_frame() {
        let row = "{ height = 1, panels = [\"p1\"], slant = 8 }, { height = 1, panels = [\"p2\"] }";
        let (plain, _) = build("", row, "");
        let (bled, w) = build("", row, "bleed = [\"top\", \"left\", \"right\"]\n");
        assert!(w.is_empty());
        assert_ne!(plain["p1"].clip, bled["p1"].clip);
        assert_eq!(plain["p1"].frame, bled["p1"].frame);
        assert_eq!(plain["p1"].frame, plain["p1"].clip);
    }

    #[test]
    fn opened_edges_let_things_out_and_the_others_stop_them() {
        let row =
            "{ height = 1, panels = [\"p1\", \"p2\"], slant = 30, lean = [40] }, { height = 1, panels = [\"p3\"] }";
        let p = build("", row, "").0;
        let shape = &p["p2"];
        let names: Vec<_> = shape.edges().iter().map(|e| e.0).collect();
        assert_eq!(names.iter().collect::<std::collections::HashSet<_>>().len(), 4, "{names:?}");
        let [l, t, r, b] = shape.frame.bounds();
        let page = [-5.0, -5.0, 187.0, 262.0];
        let middle = [(l + r) / 2.0, (t + b) / 2.0];
        let closed = shape.opened(&[], 0.4, page);
        assert!(
            closed.contains(middle) && !closed.contains([middle[0], t + 0.2]) && closed.contains([middle[0], t + 0.6])
        );
        let up = shape.opened(&[Edge::Top], 0.4, page);
        assert!(up.contains([middle[0], 0.0]) && !up.contains([l - 1.0, 0.0]) && !up.contains([middle[0], b + 5.0]));
        let all = shape.opened(&[Edge::Top, Edge::Bottom, Edge::Left, Edge::Right], 0.4, page);
        assert_eq!(all.bounds(), page);
        // 頂点をどこから書いても、へこんでいても、辺の向きは変わらない
        let turned = Polygon(vec![[100.0, 0.0], [100.0, 50.0], [50.0, 30.0], [0.0, 50.0], [0.0, 0.0]]);
        let turned = PanelShape { clip: turned.clone(), frame: turned };
        let up = turned.opened(&[Edge::Top], 0.0, page);
        assert!(up.contains([50.0, -4.0]) && !up.contains([50.0, 55.0]) && !up.contains([-2.0, 20.0]));
    }

    #[test]
    fn shapes_shrink_evenly_and_are_cut_by_others() {
        let square = Polygon(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]);
        let near = |a: &Polygon, b: &[Point]| {
            assert_eq!(a.0.len(), b.len(), "{a:?}");
            assert!(a.0.iter().zip(b).all(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-3), "{a:?} {b:?}");
        };
        near(&square.inset(1.0), &[[1.0, 1.0], [9.0, 1.0], [9.0, 9.0], [1.0, 9.0]]);
        let back = Polygon(square.0.iter().rev().copied().collect());
        near(&back.inset(1.0), &[[1.0, 9.0], [9.0, 9.0], [9.0, 1.0], [1.0, 1.0]]);
        // へこんだ角では、外へ広がる
        let corner = Polygon(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 5.0], [5.0, 5.0], [5.0, 10.0], [0.0, 10.0]]);
        near(&corner.inset(1.0), &[[1.0, 1.0], [9.0, 1.0], [9.0, 4.0], [4.0, 4.0], [4.0, 9.0], [1.0, 9.0]]);

        let wide = Polygon(vec![[-5.0, 2.0], [15.0, 2.0], [15.0, 4.0], [-5.0, 4.0]]);
        assert_eq!(wide.within(&square).bounds(), [0.0, 2.0, 10.0, 4.0]);
        let far = Polygon(vec![[20.0, 2.0], [25.0, 2.0], [25.0, 4.0]]).within(&square);
        assert!(far.0.is_empty() && !far.overlaps(&square) && !square.overlaps(&far));
    }

    #[test]
    fn collapsed_panels_are_reported() {
        let (_, w) = build("", "{ height = 1, panels = [\"p1\"], slant = 400 }, { height = 1, panels = [\"p2\"] }", "");
        assert!(!w.is_empty());
    }

    const NESTED: &str = "{ height = 1, panels = [\"p1\", { rows = [{ height = 1, panels = [\"p2\"] }, { height = 2, panels = [\"p3\"] }] }] }";

    #[test]
    fn a_tall_panel_stands_beside_stacked_ones() {
        let (p, w) = build("", NESTED, "");
        assert!(w.is_empty(), "{w:?}");
        // 右の縦長のコマの横に、2つを積む。高さは 229 - 6 = 223 を 1:2 に分ける
        close(p["p1"].frame.bounds(), [92.5, 14.0, 169.0, 243.0]);
        close(p["p2"].frame.bounds(), [13.0, 14.0, 89.5, 14.0 + 223.0 / 3.0]);
        close(p["p3"].frame.bounds(), [13.0, 20.0 + 223.0 / 3.0, 89.5, 243.0]);
        // 断ち切りにできるのは、外側の辺だけ
        let bled = |id: &str, edges: &str| {
            let book = parse_book("schema = 1", "b").unwrap();
            let panels = ["p1", "p2", "p3"].map(|p| {
                format!(
                    "[[panel]]\nid = \"{p}\"\n{}",
                    if p == id { format!("bleed = [{edges}]\n") } else { String::new() }
                )
            });
            let source = format!("schema = 1\n[layout]\nrows = [{NESTED}]\n{}", panels.concat());
            panels_of(&parse_page(&source, "p", &book).unwrap(), &book.page, &mut vec![]).remove(id).unwrap()
        };
        let [l, t, r, b] = bled("p2", "\"top\", \"left\", \"right\", \"bottom\"").clip.bounds();
        assert!(l < -3.0 && t < -3.0 && (r - 89.5).abs() < 0.01 && (b - 14.0 - 223.0 / 3.0).abs() < 0.01);
    }

    #[test]
    fn stacked_panels_follow_leaning_sides() {
        let layout = r#"{ height = 1, panels = ["p4"], slant = 20 },
            { height = 1, panels = ["p1", { rows = [
                { height = 1, panels = ["p2"], slant = 6 },
                { height = 2, panels = ["p3"] },
            ] }], lean = [30] }"#;
        let book = parse_book("schema = 1", "b").unwrap();
        let panels: String = (1..5).map(|i| format!("[[panel]]\nid = \"p{i}\"\n")).collect();
        let source = format!("schema = 1\n[layout]\nrows = [{layout}]\n{panels}");
        let plan = plan(&parse_page(&source, "p", &book).unwrap(), &book.page);
        assert!(plan.found.is_empty(), "{:?}\n{source}", plan.found);
        let corners = |id: &str| plan.shapes[id].frame.0.clone();
        let (upper, lower, tall) = (corners("p2"), corners("p3"), corners("p1"));
        // 積んだコマの右の辺は、縦長のコマの左の辺と平行で、どこでも3mm空く
        for p in [upper[1], upper[2], lower[1], lower[2]] {
            assert!((across_at([tall[0], tall[3]], p[1]) - p[0] - 3.0).abs() < 0.01, "{p:?} {tall:?}");
        }
        // 上の辺は、段の傾きのまま。間の空白は、どこでも6mm
        assert!((upper[0][1] - upper[1][1]) > 5.0);
        let gap = |x: f32| height_at([lower[0], lower[1]], x) - height_at([upper[3], upper[2]], x);
        assert!([20.0, 50.0, 80.0].iter().all(|x| (gap(*x) - 6.0).abs() < 0.01));
        assert!(
            plan.borders
                .iter()
                .any(|b| b.place == Place { path: vec![[1, 1]], row: 0, between: None } && b.tilt == 6.0)
        );
    }
}
