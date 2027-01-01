//! 引いた線でコマを2つに切る。切っても、ほかのコマと中のフキダシは、ページの上で動かさない。

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::borders::number;
use super::shapes::{sound, written};
use super::{MIN_PANEL, PanelSpot, Sheet, pair, rows_at, set};
use crate::edit::{Edit, round};
use crate::layout::{self, Line, PanelShape, Point, Polygon, Slot};
use crate::manuscript::Page;

/// 線の端から端までのずれが、長さのこの割合より小さければ、まっすぐにする（3度ほど）
const STRAIGHT: f32 = 0.05;
/// 真ん中からこれより近ければ、ちょうど半分にする（mm）
const HALF: f32 = 1.5;
/// 線がどのコマを通るかを調べる点の数
const STEPS: usize = 64;

/// コマを切った結果
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    /// 切ったコマ。先に読むほうに残る
    pub panel: String,
    /// 新しいコマのID
    pub id: String,
    pub edits: Vec<Edit>,
    /// 切ったあとの2つの形。先に読むほうが先
    pub shapes: [Polygon; 2],
}

/// 切る線を、縦か横の向きと、傾きに直したもの
struct Blade {
    /// 左右に分けるか
    upright: bool,
    /// 線の上の点
    on: Point,
    /// 1mm進むごとのずれ。縦の線なら下へ、横の線なら右へ進む
    slope: f32,
}

impl Blade {
    fn new([a, b]: Line) -> Option<Self> {
        let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
        let upright = dy.abs() >= dx.abs();
        let (long, off) = if upright { (dy, dx) } else { (dx, dy) };
        let slope = if long == 0.0 { return None } else { off / long };
        let slope = if slope.abs() < STRAIGHT { 0.0 } else { slope };
        Some(Self { upright, on: [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], slope })
    }

    /// 縦の線なら高さ `along` での横の位置、横の線なら横の位置 `along` での高さ
    fn at(&self, along: f32) -> f32 {
        let (i, k) = if self.upright { (0, 1) } else { (1, 0) };
        self.on[i] + (along - self.on[k]) * self.slope
    }
}

impl Sheet {
    /// 線が一番長く通るコマ
    pub fn crossed(&self, [a, b]: Line) -> Option<&str> {
        let mut passed: BTreeMap<&str, usize> = BTreeMap::new();
        for i in 0..=STEPS {
            let t = i as f32 / STEPS as f32;
            if let Some(id) = self.panel_at([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]) {
                *passed.entry(id).or_default() += 1;
            }
        }
        passed.into_iter().max_by_key(|(_, count)| *count).map(|(id, _)| id)
    }

    /// `line` を延ばした線で、コマを2つに切る。細くなりすぎるなら `None`
    pub fn cut_panel(&self, panel: &str, line: Line) -> Option<Cut> {
        let blade = Blade::new(line)?;
        let id = self.new_id("p");
        let old = self.panel(panel)?;
        let (page, mut edits, shapes) = match self.place(panel) {
            Some(slot) => {
                let rows = self.rows_cut(slot, &id, &blade)?;
                let page = self.with_rows(&rows)?;
                let mut shapes = layout::plan(&page, &self.setup).shapes;
                let shapes = [shapes.remove(panel)?, shapes.remove(&id)?];
                let wide = |s: &PanelShape| {
                    let [tl, tr, br, bl] = s.frame.0[..] else { return false };
                    let sides = layout::sides([tl, tr, br, bl]);
                    let across = if blade.upright { [sides[0], sides[1]] } else { [sides[2], sides[3]] };
                    across.iter().all(|len| *len >= MIN_PANEL)
                };
                if !shapes.iter().all(wide) {
                    return None;
                }
                let bleeds = self.inner_bleeds(&rows);
                let mut edits = vec![set("layout", [("rows", rows)])];
                edits.extend(bleeds);
                (page, edits, shapes.map(|s| s.frame))
            }
            None => {
                let halves = self.halves(old, &blade)?;
                let edits = vec![set(panel, [("polygon", written(&halves[0].0))])];
                (self.page.clone(), edits, halves)
            }
        };
        edits.insert(0, self.new_half(old, &id, &page, &shapes[1])?);
        edits.extend(self.moved_balloons(old, &id, &blade, &shapes));
        Some(Cut { panel: panel.into(), id, edits, shapes })
    }

    /// 切ってできる、新しいコマを足す編集
    fn new_half(&self, old: &PanelSpot, id: &str, page: &Page, shape: &Polygon) -> Option<Edit> {
        let mut values: Map<String, Value> = [("id".to_owned(), json!(id))].into_iter().collect();
        if self.polygon(&old.id).is_some() {
            values.insert("polygon".into(), written(&shape.0));
        }
        let outer = layout::outer_edges(&page.layout.rows, id, self.rtl);
        let bleed: Vec<_> = old.bleed.iter().filter(|e| outer.contains(e)).map(|e| e.name()).collect();
        if !bleed.is_empty() {
            values.insert("bleed".into(), json!(bleed));
        }
        if self.page.panels.iter().any(|p| p.id == old.id && !p.border) {
            values.insert("border".into(), json!(false));
        }
        Some(Edit::Add { panel: Some(values), balloon: None, before: None, after: Some(old.id.clone()) })
    }

    /// 先に読むほうが、左か上にあるか
    fn first_is_low(&self, blade: &Blade) -> bool {
        !blade.upright || !self.rtl
    }

    /// 切ったあとの段。切り口の空白は、書いていないときの値にする
    fn rows_cut(&self, slot: &Slot, id: &str, blade: &Blade) -> Option<Value> {
        let usual = self.page.layout.gutter(&self.setup);
        let mut all = self.rows.clone();
        let rows = rows_at(&mut all, &slot.path)?;
        let count = rows[slot.row]["panels"].as_array()?.len();
        let [upper, lower, left, right] = slot.lines;
        if blade.upright {
            let middle = (slot.down[0] + slot.down[1]) / 2.0;
            let ends = [layout::across_at(left, middle), layout::across_at(right, middle)];
            let sizes = halve(ends, blade.at(middle), usual.panels, slot.per_mm[0])?;
            let sizes = if self.first_is_low(blade) { sizes } else { [sizes[1].clone(), sizes[0].clone()] };
            let lean = number(blade.at(slot.down[0]) - blade.at(slot.down[1]), 1);
            let row = rows.get_mut(slot.row)?;
            let mut widths = super::parts::widths(row, count)?;
            widths.splice(slot.at..=slot.at, sizes);
            // 等分なら書かない
            if widths.iter().all(|w| w.as_f64() == widths[0].as_f64()) {
                row.as_object_mut()?.remove("widths");
            } else {
                row["widths"] = widths.into();
            }
            row["panels"].as_array_mut()?.insert(slot.at + 1, json!(id));
            self.open_gap(row, slot.at, lean)?;
            return Some(all);
        }
        // 1つだけの段なら、段を分ける。横にほかのコマがあれば、この場所の中を段に分ける
        let alone = count == 1;
        let [from, to] = if alone {
            slot.across
        } else {
            let corners = Polygon(layout::quad(upper, lower, left, right).into()).bounds();
            [corners[0], corners[2]]
        };
        let center = (from + to) / 2.0;
        let ends = [layout::height_at(upper, center), layout::height_at(lower, center)];
        let per_mm = if alone { slot.per_mm[1] } else { 2.0 / (ends[1] - ends[0] - usual.rows) };
        let [first, second] = halve(ends, blade.at(center), usual.rows, per_mm)?;
        let slant = number(blade.at(from) - blade.at(to), 1);
        let tilted = |mut row: Value| {
            if slant.as_f64() != Some(0.0) {
                row["slant"] = slant.clone();
            }
            row
        };
        if alone {
            let old = rows.get_mut(slot.row)?;
            let upper = tilted(json!({ "height": first, "panels": old["panels"] }));
            old["height"] = second;
            old["panels"] = json!([id]);
            rows.as_array_mut()?.insert(slot.row, upper);
        } else {
            let cell = rows.get_mut(slot.row)?.get_mut("panels")?.get_mut(slot.at)?;
            let upper = tilted(json!({ "height": first, "panels": [cell.take()] }));
            *cell = json!({ "rows": [upper, { "height": second, "panels": [id] }] });
        }
        Some(all)
    }

    /// 自由な形のコマを切った2つの形。先に読むほうが先
    fn halves(&self, old: &PanelSpot, blade: &Blade) -> Option<[Polygon; 2]> {
        let usual = self.page.layout.gutter(&self.setup);
        let [x, y] = blade.on;
        // 左か上の側が、内側になる向き
        let (line, gap) = if blade.upright {
            ([[x, y], [x + blade.slope, y + 1.0]], usual.panels)
        } else {
            ([[x + 1.0, y + blade.slope], [x, y]], usual.rows)
        };
        let size = old.frame.bounds();
        let long = (size[2] - size[0]).max(size[3] - size[1]);
        // 線が短いと、遠くの点で誤差が出る
        let far = |p: Point| [x + (p[0] - x) * long, y + (p[1] - y) * long];
        let line = line.map(far);
        let low = old.frame.cut(line, gap / 2.0);
        let high = old.frame.cut([line[1], line[0]], gap / 2.0);
        let tidy = |p: Polygon| Polygon(p.0.into_iter().map(|p| p.map(|v| round(v, 1) as f32)).collect());
        let halves = if self.first_is_low(blade) { [low, high] } else { [high, low] }.map(tidy);
        halves.iter().all(|p| sound(&p.0)).then_some(halves)
    }

    /// 中のフキダシを、ページの上で動かさずに、切ったあとのコマに分ける
    fn moved_balloons(&self, old: &PanelSpot, id: &str, blade: &Blade, shapes: &[Polygon; 2]) -> Vec<Edit> {
        let second = |p: Point| {
            let (i, k) = if blade.upright { (0, 1) } else { (1, 0) };
            (p[i] < blade.at(p[k])) != self.first_is_low(blade)
        };
        // つないだフキダシは、先に書いたものと同じコマに入れる
        let goes = |id: &str| {
            let first = self.balloon(id).and_then(|b| self.balloon(&b.first));
            first.is_some_and(|b| second(b.center))
        };
        let mut edits = self.rebased(old, &shapes[0]);
        edits.retain(|e| !matches!(e, Edit::Set { target, .. } if target != &old.id && goes(target)));
        for b in self.balloons.iter().filter(|b| b.panel == old.id && goes(&b.id)) {
            edits.push(set(&b.id, [("panel", json!(id)), ("at", pair(shapes[1].ratio(b.center)))]));
            if let Some(tip) = b.tip {
                // 名前で指していた顔は、もとのコマに残る
                edits.push(set(&b.id, [("tail_to", pair(shapes[1].ratio(tip)))]));
            }
        }
        edits
    }
}

/// `ends` の間を `at` で分けた2つの大きさ。間に `gap` を空ける
fn halve(ends: [f32; 2], at: f32, gap: f32, per_mm: f32) -> Option<[Value; 2]> {
    let middle = (ends[0] + ends[1]) / 2.0;
    let at = if (at - middle).abs() <= HALF { middle } else { at };
    let digits = (-(per_mm * 0.2).log10()).ceil().clamp(0.0, 5.0) as i32;
    let sizes = [at - gap / 2.0 - ends[0], ends[1] - at - gap / 2.0];
    sizes.iter().all(|s| *s > 0.0).then(|| sizes.map(|s| number(s * per_mm, digits)))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::adjust::tests::{placed_in, project_in};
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
bleed = ["bottom", "left"]
[[balloon]]
id = "b1"
panel = "p1"
at = [0.75, 0.25]
text = "あ"
[[balloon]]
id = "b2"
panel = "p1"
at = [0.3, 0.8]
tail_to = [0.4, 0.6]
text = "い"
"#;

    fn read(source: &str) -> (Sheet, crate::compose::Arrangement) {
        let (a, sheet) = placed_in(&project_in(Path::new(".")), source);
        (sheet, a)
    }

    #[test]
    fn cutting_moves_nothing_else() {
        let (sheet, before) = read(PAGE);
        let frame = |id: &str| sheet.panel(id).unwrap().frame.bounds();
        let [l, t, r, b] = frame("p1");
        let (x, y) = ((l + r) / 2.0 + 8.0, (t + b) / 2.0 - 9.0);
        for (panel, line, rows) in [
            ("p1", [[x + 3.0, t + 9.0], [x - 3.0, b - 30.0]], "p1,p4,p2 p3"),
            ("p1", [[l + 20.0, y + 6.0], [r - 10.0, y]], "p1,p4,p2 p3"),
            ("p3", [[40.0, 200.0], [150.0, 201.0]], "p1,p2 p3 p4"),
            ("p3", [[40.0, 180.0], [40.0, 220.0]], "p1,p2 p3,p4"),
        ] {
            assert_eq!(sheet.crossed(line), Some(panel));
            let cut = sheet.cut_panel(panel, line).unwrap();
            assert_eq!(cut.id, "p4");
            let source = apply(PAGE, &cut.edits).unwrap();
            let (new, after) = read(&source);
            let found: Vec<_> = new.page.layout.rows.iter().map(|r| r.ids().join(",")).collect();
            assert_eq!(found.join(" "), rows, "{source}");
            assert!(after.diagnostics.is_empty(), "{:?}\n{source}", after.diagnostics);
            // ほかのコマは動かない
            for p in before.panels.iter().filter(|p| p.id != panel) {
                let now = after.panel(&p.id).unwrap().shape.frame.bounds();
                let same = p.shape.frame.bounds().iter().zip(now).all(|(a, b)| (a - b).abs() < 0.3);
                assert!(same, "{}: {:?} {now:?}\n{source}", p.id, p.shape.frame.bounds());
            }
            // フキダシとしっぽも動かない。線の向こうのものは、新しいコマに入る
            for (was, now) in before.balloons.iter().zip(&after.balloons) {
                let near = |a: Point, b: Point| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.3;
                assert!(near(was.center, now.center), "{} {:?} {:?}", was.id, was.center, now.center);
                assert!(was.tip.is_none() || near(was.tip.unwrap(), now.tip.unwrap()));
                let inside = after.panel(&now.panel).unwrap().shape.frame.contains(now.center);
                assert!(inside, "{} は {} の外", now.id, now.panel);
            }
            // 見せた形のとおりになる
            for (id, shape) in [panel, "p4"].iter().zip(&cut.shapes) {
                assert_eq!(after.panel(id).unwrap().shape.frame, *shape);
            }
            // 切り口は、引いた線のとおり
            let middle = [(line[0][0] + line[1][0]) / 2.0, (line[0][1] + line[1][1]) / 2.0];
            let border = new.borders.iter().map(|b| crate::adjust::distance(b.line, middle)).fold(f32::MAX, f32::min);
            assert!(border < 1.0, "{border}\n{source}");
        }
    }

    #[test]
    fn panels_can_be_cut_again_and_again_and_put_back() {
        let mut source = PAGE.to_owned();
        for (x, y, upright) in [(130.0, 80.0, false), (120.0, 40.0, true), (40.0, 90.0, false), (100.0, 205.0, true)] {
            let sheet = read(&source).0;
            let line = if upright { [[x, y - 9.0], [x, y + 9.0]] } else { [[x - 9.0, y], [x + 9.0, y]] };
            let cut = sheet.cut_panel(sheet.crossed(line).unwrap(), line).unwrap();
            source = apply(&source, &cut.edits).unwrap();
            let found = read(&source).1.diagnostics;
            assert!(found.is_empty(), "{found:?}\n{source}");
        }
        for id in ["p7", "p6", "p5", "p4"] {
            source = apply(&source, &read(&source).0.remove_panel(id).unwrap()).unwrap();
            let found = read(&source).1.diagnostics;
            assert!(found.is_empty(), "{found:?}\n{source}");
        }
        let (now, was) = (read(&source).0, read(PAGE).0);
        assert!(!source.contains("{ rows"), "入れ子が残る\n{source}");
        for p in &was.panels {
            let now = now.panel(&p.id).unwrap().frame.bounds();
            assert!(p.frame.bounds().iter().zip(now).all(|(a, b)| (a - b).abs() < 4.0), "{}\n{source}", p.id);
        }
    }

    #[test]
    fn free_shapes_are_cut_with_a_gap() {
        let source = "schema = 1\n[[panel]]\nid = \"p1\"\nborder = false\npolygon = [[20, 20], [120, 20], [120, 100], [20, 100]]\n";
        let sheet = read(source).0;
        let cut = sheet.cut_panel("p1", [[80.0, 10.0], [60.0, 110.0]]).unwrap();
        let after = read(&apply(source, &cut.edits).unwrap()).0;
        let (a, b) = (after.polygon("p1").unwrap(), after.polygon("p2").unwrap());
        // 右から読むので、右がもとのコマ
        assert!(a.iter().all(|p| p[0] > 60.0) && b.iter().all(|p| p[0] < 80.0), "{a:?} {b:?}");
        assert!(after.page.panels.iter().all(|p| !p.border));
        assert_eq!(sheet.cut_panel("p1", [[25.0, 10.0], [25.0, 110.0]]).map(|c| c.edits.len()), Some(2));
        assert!(sheet.cut_panel("p1", [[20.5, 10.0], [20.5, 110.0]]).is_none());
    }

    #[test]
    fn thin_slices_are_refused() {
        let sheet = read(PAGE).0;
        let [l, t, r, b] = sheet.panel("p1").unwrap().frame.bounds();
        assert!(sheet.cut_panel("p1", [[l + 6.0, t], [l + 6.0, b]]).is_none());
        assert!(sheet.cut_panel("p1", [[l, t + 6.0], [r, t + 6.0]]).is_none());
        assert!(sheet.cut_panel("p1", [[l, t], [l, t]]).is_none());
        assert_eq!(sheet.crossed([[1.0, 1.0], [5.0, 5.0]]), None);
    }
}
