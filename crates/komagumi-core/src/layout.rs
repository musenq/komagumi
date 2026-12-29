//! 段と比率で書かれたコマ割りを、多角形に変える。

use std::collections::BTreeMap;

use serde_json::json;

use crate::diagnostic::{Diagnostic, Rule};
use crate::edit::Edit;
use crate::manuscript::{Direction, Edge, Page, PageSetup};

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

/// 2点を通る直線
pub type Line = [Point; 2];

/// 動かせるコマの境界
#[derive(Debug, Clone, PartialEq)]
pub struct Border {
    /// 何段目か（0から）。段の境界なら、この段と次の段の間
    pub row: usize,
    /// コマの境界なら、左と右のコマが `panels` の何番目か
    pub between: Option<[usize; 2]>,
    /// すき間の中央の線
    pub line: Line,
    /// 1mmぶんの、`height` か `widths` の値
    pub per_mm: f32,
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
fn quad(t: Line, b: Line, l: Line, r: Line) -> [Point; 4] {
    [cross(t, l), cross(t, r), cross(b, r), cross(b, l)]
}

/// 断ち切りの辺は、枠線が塗り足しの内側に残らないよう少し外まで延ばす
const OVERSHOOT: f32 = 2.0;

pub fn panels(page: &Page, setup: &PageSetup, found: &mut Vec<Diagnostic>) -> BTreeMap<String, PanelShape> {
    build(page, setup, found).0
}

pub fn borders(page: &Page, setup: &PageSetup) -> Vec<Border> {
    build(page, setup, &mut vec![]).1
}

fn build(page: &Page, setup: &PageSetup, found: &mut Vec<Diagnostic>) -> (BTreeMap<String, PanelShape>, Vec<Border>) {
    let mut out = BTreeMap::new();
    let mut borders = Vec::new();
    let (m, [w, h]) = (setup.margin, setup.size);
    let (left, top, right, bottom) = (m.left, m.top + page.layout.top, w - m.right, h - m.bottom);
    let rows = &page.layout.rows;
    let last = rows.len().saturating_sub(1);

    let usable = bottom - top - setup.gutter.rows * last as f32;
    let total: f32 = rows.iter().map(|r| r.height).sum();
    let outer = setup.bleed + OVERSHOOT;

    let mut upper: Line = [[left, top], [right, top]];
    let mut y = top;
    for (i, row) in rows.iter().enumerate() {
        y += usable * row.height / total;
        // 段の下の辺。最後の段は枠に沿わせる
        let slant = if i == last { 0.0 } else { row.slant };
        let lower: Line = [[left, y + slant / 2.0], [right, y - slant / 2.0]];

        let n = row.panels.len();
        let widths = row.widths.clone().unwrap_or_else(|| vec![1.0; n]);
        let free = right - left - setup.gutter.panels * (n - 1) as f32;
        let sum: f32 = widths.iter().sum();
        let (row_top, row_bottom) = (upper[0][1].min(upper[1][1]), lower[0][1].max(lower[1][1]));

        // 左から並べる。rtlでは読む順と逆になる
        let order: Vec<usize> = match setup.direction {
            Direction::Rtl => (0..n).rev().collect(),
            Direction::Ltr => (0..n).collect(),
        };
        let mut x = left;
        let mut side: Line = [[left, row_top], [left, row_bottom]];
        for (k, &j) in order.iter().enumerate() {
            x += free * widths[j] / sum;
            let end = k + 1 == n;
            // 境界の番号も読む順で数える
            let lean = match setup.direction {
                _ if end => 0.0,
                Direction::Rtl => row.lean.get(j.wrapping_sub(1)).copied().unwrap_or(0.0),
                Direction::Ltr => row.lean.get(j).copied().unwrap_or(0.0),
            };
            let edge: Line = [[x + lean / 2.0, row_top], [x - lean / 2.0, row_bottom]];

            let id = &row.panels[j];
            let frame = quad(upper, lower, side, edge);
            let (mut t, mut b, mut l, mut r) = (upper, lower, side, edge);
            let bleeds = page.panels.iter().find(|p| &p.id == id).map(|p| p.bleed.as_slice()).unwrap_or_default();
            for e in bleeds {
                match e {
                    Edge::Top if i == 0 => t = [[left, -outer], [right, -outer]],
                    Edge::Bottom if i == last => b = [[left, h + outer], [right, h + outer]],
                    Edge::Left if k == 0 => l = [[-outer, row_top], [-outer, row_bottom]],
                    Edge::Right if end => r = [[w + outer, row_top], [w + outer, row_bottom]],
                    _ => {
                        let kept: Vec<_> = bleeds.iter().filter(|b| *b != e).map(|b| b.name()).collect();
                        let values = [("bleed".to_string(), json!(kept))].into_iter().collect();
                        found.push(
                            Diagnostic::new(
                                Rule::BleedInner,
                                id,
                                format!("「{}」はページの外側に面していないので、断ち切りにできません", e.name()),
                                "bleed からこの辺を外してください",
                            )
                            .fix(Edit::Set { target: id.clone(), values }),
                        );
                    }
                }
            }
            let clip = quad(t, b, l, r);
            let [tl, tr, br, bl] = clip;
            // 傾けすぎて辺が入れ替わると、形がねじれる
            if ![tr[0] - tl[0], br[0] - bl[0], bl[1] - tl[1], br[1] - tr[1]].iter().all(|len| *len > 1.0) {
                found.push(Diagnostic::new(
                    Rule::PanelCollapsed,
                    id,
                    "コマがつぶれています",
                    "段の高さ、slant、lean を見直してください",
                ));
            }
            out.insert(id.clone(), PanelShape { clip: Polygon(clip.into()), frame: Polygon(frame.into()) });

            if let (false, Some(&right)) = (end, order.get(k + 1)) {
                let line = shift(edge, setup.gutter.panels / 2.0, 0.0);
                borders.push(Border { row: i, between: Some([j, right]), line, per_mm: sum / free });
            }
            side = shift(edge, setup.gutter.panels, 0.0);
            x += setup.gutter.panels;
        }
        if i != last {
            let line = shift(lower, 0.0, setup.gutter.rows / 2.0);
            borders.push(Border { row: i, between: None, line, per_mm: total / usable });
        }
        upper = shift(lower, 0.0, setup.gutter.rows);
        y += setup.gutter.rows;
    }
    for p in &page.panels {
        if let Some(points) = &p.polygon {
            let shape = Polygon(points.clone());
            out.insert(p.id.clone(), PanelShape { clip: shape.clone(), frame: shape });
        }
    }
    (out, borders)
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
    fn collapsed_panels_are_reported() {
        let (_, w) = build("", "{ height = 1, panels = [\"p1\"], slant = 400 }, { height = 1, panels = [\"p2\"] }", "");
        assert!(!w.is_empty());
    }
}
