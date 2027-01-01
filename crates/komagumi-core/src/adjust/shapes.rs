//! コマを、段組みを使わない自由な形にする。角を動かす、足す、消す。コマの重なる順と、入れ替え。

use serde_json::{Map, Value, json};

use super::balloons::corners;
use super::borders::number;
use super::parts::Added;
use super::{PanelSpot, Sheet, each_id, pair, set};
use crate::edit::{Edit, round};
use crate::layout::{Point, Polygon};
use crate::manuscript::{Cell, Edge, Row, TailTo};

/// 角を、隣の角と縦か横にそろえる近さ（mm）
const ALIGN: f32 = 1.0;
/// 辺がこれより短くなる形にはしない（mm）
const LEAST: f32 = 3.0;
/// 新しく重ねるコマの大きさ（mm）
const NEW: [f32; 2] = [60.0, 50.0];

impl Sheet {
    /// 自由な形のコマの角
    pub fn polygon(&self, panel: &str) -> Option<&[Point]> {
        self.page.panels.iter().find(|p| p.id == panel)?.polygon.as_deref()
    }

    /// 紙の外まで描く限り（断ち切りの外まで）[左, 上, 右, 下]
    fn reach(&self) -> [f32; 4] {
        let (out, [w, h]) = (self.setup.bleed + 2.0, self.setup.size);
        [-out, -out, w + out, h + out]
    }

    /// 角を動かしたあとの形。`new` なら、`corner` 番目の辺の途中に角を足す。つぶれるか、辺が交わるなら `None`
    pub fn bent(&self, panel: &str, corner: usize, new: bool, by: Point) -> Option<Vec<Point>> {
        let mut points = self.polygon(panel)?.to_vec();
        let n = points.len();
        let from = *points.get(corner)?;
        let at = if new {
            let next = points[(corner + 1) % n];
            points.insert(corner + 1, [(from[0] + next[0]) / 2.0, (from[1] + next[1]) / 2.0]);
            corner + 1
        } else {
            corner
        };
        let n = points.len();
        let beside = [points[(at + n - 1) % n], points[(at + 1) % n]];
        let limit = self.reach();
        for i in 0..2 {
            let to = points[at][i] + by[i];
            // 隣の角とほとんど同じ高さなら、まっすぐにそろえる
            let near = beside.iter().map(|p| p[i]).filter(|v| (v - to).abs() <= ALIGN);
            let to = near.min_by(|a, b| (a - to).abs().total_cmp(&(b - to).abs())).unwrap_or(to);
            points[at][i] = to.clamp(limit[i], limit[i + 2]);
        }
        sound(&points).then_some(points)
    }

    /// 全体を動かしたあとの形。紙の外へは出さない
    pub fn moved_shape(&self, panel: &str, by: Point) -> Option<Vec<Point>> {
        let points = self.polygon(panel)?;
        let (bounds, limit) = (Polygon(points.to_vec()).bounds(), self.reach());
        let by = [0, 1].map(|i| {
            let (low, high) = (limit[i] - bounds[i], limit[i + 2] - bounds[i + 2]);
            by[i].clamp(low.min(0.0), high.max(0.0))
        });
        Some(points.iter().map(|p| [p[0] + by[0], p[1] + by[1]]).collect())
    }

    /// 自由な形のコマの角を、全部決める
    pub fn shape_panel(&self, panel: &str, points: &[Point]) -> Option<Edit> {
        self.polygon(panel)?;
        sound(points).then(|| set(panel, [("polygon", written(points))]))
    }

    /// 自由な形のコマの、つかめる所。角、辺の途中（角を足す）、縁（全体を動かす）の順に探す
    pub(super) fn hold_shape(&self, panel: &str, p: Point, reach: f32) -> Option<super::Grip> {
        let points = self.polygon(panel)?;
        let near = |a: Point| (a[0] - p[0]).hypot(a[1] - p[1]) <= reach * 1.5;
        let lines = || (0..points.len()).map(|i| [points[i], points[(i + 1) % points.len()]]);
        let id = || panel.to_owned();
        if let Some(i) = points.iter().position(|a| near(*a)) {
            return Some(super::Grip::Vertex(id(), i, false));
        }
        if let Some(i) = lines().position(|[a, b]| near([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0])) {
            return Some(super::Grip::Vertex(id(), i, true));
        }
        lines().any(|l| super::distance(l, p) <= reach).then(|| super::Grip::Outline(id()))
    }

    /// 段組みのコマを、全部そのままの見た目で自由な形にする。段組みのコマがなければ `None`
    pub fn free_panels(&self) -> Option<Vec<Edit>> {
        let placed: Vec<_> = self.panels.iter().filter(|p| self.polygon(&p.id).is_none()).collect();
        if placed.is_empty() {
            return None;
        }
        let mut edits = vec![set("layout", [("rows", json!([]))])];
        for p in placed {
            let points: Vec<_> = p.clip.0.iter().map(|p| p.map(|v| round(v, 1) as f32)).collect();
            edits.push(set(&p.id, [("polygon", written(&points)), ("bleed", Value::Null)]));
            if p.clip != p.frame {
                // 断ち切りのぶんまで形に入るので、中の位置の基準が変わる
                edits.extend(self.rebased(p, &Polygon(points)));
            }
        }
        Some(edits)
    }

    /// コマの形の基準が `frame` に変わっても、中のものが動かないようにする編集
    pub(super) fn rebased(&self, p: &PanelSpot, frame: &Polygon) -> Vec<Edit> {
        let mut edits = vec![];
        for b in self.balloons.iter().filter(|b| b.panel == p.id) {
            let mut values = vec![("at", pair(frame.ratio(b.center)))];
            let to = self.page.balloons.iter().find(|w| w.id == b.id).and_then(|b| b.tail_to.as_ref());
            if let (Some(TailTo::At(_)), Some(tip)) = (to, b.tip) {
                values.push(("tail_to", pair(frame.ratio(tip))));
            }
            edits.extend(values.into_iter().map(|v| set(&b.id, [v])));
        }
        if let Some(c) = p.cutout.as_ref().filter(|c| c.written.at.is_some() || c.written.height.is_some()) {
            let tall = |f: &Polygon| f.bounds()[3] - f.bounds()[1];
            let at = frame.ratio(p.frame.at(c.at));
            edits.push(c.place(&p.id, at, c.height * tall(&p.frame) / tall(frame)));
        }
        edits
    }

    /// 自由な形のコマを、一番下の段に入れる
    pub fn into_row(&self, panel: &str) -> Option<Vec<Edit>> {
        self.polygon(panel)?;
        let mut rows = self.rows.as_array().cloned().unwrap_or_default();
        let heights: Vec<f32> = self.page.layout.rows.iter().map(|r| r.height).collect();
        let height = if heights.is_empty() { 1.0 } else { heights.iter().sum::<f32>() / heights.len() as f32 };
        rows.push(json!({ "height": number(height, 2), "panels": [panel] }));
        let mut edits = vec![set(panel, [("polygon", Value::Null)])];
        let rows = rows.into();
        // 一番下でなくなる段の、下の断ち切りを外す
        edits.extend(self.inner_bleeds(&rows));
        edits.push(set("layout", [("rows", rows)]));
        Some(edits)
    }

    /// ほかのコマの上に、四角いコマを重ねる。`at` は中心
    pub fn add_free_panel(&self, at: Point) -> Added {
        let size = self.setup.size;
        let half = [0, 1].map(|i| (NEW[i] / 2.0).min(size[i] / 3.0));
        let [x, y] = [0, 1].map(|i| at[i].clamp(half[i], size[i] - half[i]));
        let rect = corners([x - half[0], y - half[1], x + half[0], y + half[1]]);
        let id = self.new_id("p");
        let panel: Map<String, Value> =
            [("id".to_owned(), json!(id)), ("polygon".to_owned(), written(&rect))].into_iter().collect();
        Added { id, edits: vec![Edit::Add { panel: Some(panel), balloon: None, before: None, after: None }] }
    }

    /// 重なり方を変える意味があるか。自由な形のコマか、飛び出す人物があるとき
    pub fn stacks(&self) -> bool {
        self.panels.len() > 1 && self.panels.iter().any(|p| p.cutout.is_some() || self.polygon(&p.id).is_some())
    }

    /// コマを、一番手前か一番奥にする。もうそこにあれば `None`
    pub fn stack(&self, panel: &str, front: bool) -> Option<Edit> {
        let end = &if front { self.panels.last() } else { self.panels.first() }?.id;
        if end == panel || self.panel(panel).is_none() {
            return None;
        }
        let end = Some(end.clone());
        let (before, after) = if front { (None, end) } else { (end, None) };
        Some(Edit::Move { target: panel.into(), before, after })
    }

    /// 段組みの中で、`side` にある隣のコマ。いくつかに分かれていれば、長く接している、近いコマ
    pub fn neighbor(&self, panel: &str, side: Edge) -> Option<&str> {
        let slot = self.place(panel)?;
        // その向きに隣がなければ、入れ子の外へ出て探す
        let (mut path, mut row, mut at) = (slot.path.as_slice(), slot.row, slot.at);
        let ids = loop {
            let rows = self.page.layout.rows_at(path)?;
            let found = match side {
                Edge::Top => row.checked_sub(1).and_then(|i| rows.get(i)).map(Row::ids),
                Edge::Bottom => rows.get(row + 1).map(Row::ids),
                // 読む順で次か
                _ if (side == Edge::Left) == self.rtl => rows[row].panels.get(at + 1).map(Cell::ids),
                _ => at.checked_sub(1).map(|i| rows[row].panels[i].ids()),
            };
            match found {
                Some(ids) => break ids,
                None => {
                    let ([outer, cell], above) = path.split_last()?;
                    (path, row, at) = (above, *outer, *cell);
                }
            }
        };
        let from = self.panel(panel)?.frame.bounds();
        let (along, apart) = if matches!(side, Edge::Top | Edge::Bottom) { (0, 1) } else { (1, 0) };
        let score = |id: &str| {
            let to = self.panel(id)?.frame.bounds();
            let shared = from[along + 2].min(to[along + 2]) - from[along].max(to[along]);
            let away = (from[apart].max(to[apart]) - from[apart + 2].min(to[apart + 2])).max(0.0);
            Some(shared - away)
        };
        let scored = ids.into_iter().filter_map(|id| Some((score(id)?, id)));
        // 同じなら、先に読むほう
        scored.reduce(|best, next| if next.0 > best.0 + 0.1 { next } else { best }).map(|(_, id)| id)
    }

    /// 隣のコマと、場所を入れ替える。段や幅の大きさは、場所のほうに残す
    pub fn swap(&self, panel: &str, side: Edge) -> Option<Vec<Edit>> {
        let other = self.neighbor(panel, side)?;
        let mut rows = self.rows.clone();
        each_id(&mut rows, &mut |id| {
            if *id == panel {
                *id = json!(other);
            } else if *id == other {
                *id = json!(panel);
            }
        });
        let bleeds = self.inner_bleeds(&rows);
        let mut edits = vec![set("layout", [("rows", rows)])];
        edits.extend(bleeds);
        Some(edits)
    }
}

pub(super) fn written(points: &[Point]) -> Value {
    points.iter().map(|p| json!(p.map(|v| number(v, 1)))).collect()
}

/// コマにできる形か。辺が短すぎたり、交わったりしていない
pub(super) fn sound(points: &[Point]) -> bool {
    let n = points.len();
    let line = |i: usize| [points[i], points[(i + 1) % n]];
    let side = |[a, b]: [Point; 2], p: Point| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) > 0.0;
    let cross = |a: [Point; 2], b: [Point; 2]| side(a, b[0]) != side(a, b[1]) && side(b, a[0]) != side(b, a[1]);
    let apart = |i: usize, j: usize| j != i + 1 && (j + 1) % n != i;
    let area: f32 = (0..n).map(line).map(|[a, b]| a[0] * b[1] - b[0] * a[1]).sum::<f32>().abs() / 2.0;
    n >= 3
        && points.iter().flatten().all(|v| v.is_finite())
        && area >= super::MIN_PANEL * super::MIN_PANEL / 2.0
        && (0..n).map(line).all(|[a, b]| (a[0] - b[0]).hypot(a[1] - b[1]) >= LEAST)
        && (0..n).all(|i| (i + 1..n).filter(|j| apart(i, *j)).all(|j| !cross(line(i), line(j))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adjust::Grip;
    use crate::adjust::tests::{placed_in, project_in};
    use crate::compose::Arrangement;
    use crate::edit::apply;

    const PAGE: &str = r#"schema = 1
[layout]
rows = [
  { height = 3, panels = ["p1", "p2"], widths = [2, 1], slant = 8 },
  { height = 2, panels = ["p3"] },
]
[[panel]]
id = "p1"
bleed = ["top", "right"]
[[panel]]
id = "p2"
[[panel]]
id = "p3"
bleed = ["bottom"]
[[balloon]]
id = "b1"
panel = "p1"
at = [0.75, 0.25]
tail_to = [0.5, 0.5]
text = "あ"
"#;

    fn read(source: &str) -> (Arrangement, Sheet) {
        placed_in(&project_in(".".as_ref()), source)
    }

    fn close(a: Point, b: Point) {
        assert!((a[0] - b[0]).abs() < 0.3 && (a[1] - b[1]).abs() < 0.3, "{a:?} {b:?}");
    }

    #[test]
    fn freed_panels_look_the_same() {
        let (before, s) = read(PAGE);
        let free = apply(PAGE, &s.free_panels().unwrap()).unwrap();
        let (after, s) = read(&free);
        assert!(after.diagnostics.is_empty(), "{:?}", after.diagnostics);
        for (a, b) in before.panels.iter().zip(&after.panels) {
            a.shape.clip.0.iter().zip(&b.shape.clip.0).for_each(|(a, b)| close(*a, *b));
        }
        close(before.balloons[0].center, after.balloons[0].center);
        close(before.balloons[0].tip.unwrap(), after.balloons[0].tip.unwrap());
        assert!(s.free_panels().is_none() && s.outer_edges("p1").is_empty());
        // 段に戻せる
        let back = apply(&free, &s.into_row("p2").unwrap()).unwrap();
        assert!(read(&back).1.polygon("p2").is_none() && read(&back).1.polygon("p1").is_some());
    }

    #[test]
    fn corners_are_moved_added_and_kept_sound() {
        let (_, s) = read(PAGE);
        let added = s.add_free_panel([90.0, 120.0]);
        let source = apply(PAGE, &added.edits).unwrap();
        let (_, s) = read(&source);
        let id = added.id.as_str();
        let old = s.polygon(id).unwrap().to_vec();
        assert_eq!(old, [[60.0, 95.0], [120.0, 95.0], [120.0, 145.0], [60.0, 145.0]]);
        // 選ぶまではつかめない
        assert!(!matches!(s.grab(old[0], 1.0, None, None), Some(Grip::Vertex(..))));
        let pull = |from: Point, by: Point| {
            let grip = s.grab(from, 1.0, Some(id), None).unwrap();
            let edit = s.drag(&grip, from, [from[0] + by[0], from[1] + by[1]])?.edits.remove(0);
            Some(read(&apply(&source, &[edit]).unwrap()).1.polygon(id).unwrap().to_vec())
        };
        assert_eq!(pull(old[2], [10.0, 20.0]).unwrap()[2], [130.0, 165.0]);
        // 隣の角と、ほとんど同じ高さならそろう
        assert_eq!(pull(old[1], [15.0, 0.7]).unwrap()[1], [135.0, 95.0]);
        let more = pull([90.0, 95.0], [0.0, -12.0]).unwrap();
        assert_eq!((more.len(), more[1]), (5, [90.0, 83.0]));
        assert_eq!(pull([70.0, 95.0], [5.0, 6.0]).unwrap()[0], [65.0, 101.0]);
        // 辺が交わる形や、つぶれた形にはしない
        assert!(pull(old[0], [40.0, 60.0]).is_none());
        assert!(s.shape_panel(id, &old[..2]).is_none() && s.shape_panel(id, &old[..3]).is_some());
    }

    #[test]
    fn panels_are_stacked_and_swapped() {
        let (_, s) = read(PAGE);
        assert!(!s.stacks() && s.stack("p3", true).is_none());
        let ids = |source: &str| read(source).1.panels.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&apply(PAGE, &[s.stack("p1", true).unwrap()]).unwrap()), ["p2", "p3", "p1"]);
        assert_eq!(ids(&apply(PAGE, &[s.stack("p3", false).unwrap()]).unwrap()), ["p3", "p1", "p2"]);

        assert_eq!(s.neighbor("p1", Edge::Left), Some("p2"));
        assert_eq!((s.neighbor("p1", Edge::Right), s.neighbor("p3", Edge::Top)), (None, Some("p1")));
        for side in [Edge::Left, Edge::Bottom] {
            let (after, _) = read(&apply(PAGE, &s.swap("p1", side).unwrap()).unwrap());
            // 断ち切りにできない辺は外れる
            assert!(after.diagnostics.is_empty(), "{:?}", after.diagnostics);
            let other = s.neighbor("p1", side).unwrap();
            let place = |a: &Sheet, id: &str| a.panel(id).unwrap().frame.bounds();
            let now = after.panels.iter().find(|p| p.id == "p1").unwrap().shape.frame.bounds();
            assert!(now.iter().zip(place(&s, other)).all(|(a, b)| (a - b).abs() < 0.1));
        }
    }
}
