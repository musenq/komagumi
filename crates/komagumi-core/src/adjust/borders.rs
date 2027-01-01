//! コマの境界の、傾きと空白を変える。

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Sheet, rows_at, set};
use crate::edit::{Edit, round};
use crate::layout::{self, Border, Place, Point};
use crate::manuscript::Row;

/// 傾きや空白を変えて、コマの辺がこれより短くなるところでは止める（mm）
const SHORTEST: f32 = 5.0;
/// これより小さい傾きは、まっすぐにする（mm）
const STRAIGHT: f32 = 1.0;

/// 変えるもの
#[derive(Clone, Copy, PartialEq)]
enum What {
    Tilt,
    Gap,
}

impl Sheet {
    pub fn border(&self, place: &Place) -> Option<&Border> {
        self.borders.iter().find(|b| b.place == *place)
    }

    /// 境界の両側の場所にある、コマのID。左と右か、上と下
    pub fn beside(&self, place: &Place) -> Option<[Vec<&str>; 2]> {
        let rows = self.page.layout.rows_at(&place.path)?;
        let row = rows.get(place.row)?;
        Some(match place.between {
            Some([left, right]) => [row.panels.get(left)?.ids(), row.panels.get(right)?.ids()],
            None => [row.ids(), rows.get(place.row + 1)?.ids()],
        })
    }

    /// `edit` で段を変えたあとの境界
    pub fn border_after(&self, edit: &Edit, place: &Place) -> Option<Border> {
        let Edit::Set { target, values } = edit else { return None };
        let rows = values.get("rows").filter(|_| target == "layout")?;
        layout::borders(&self.with_rows(rows)?, &self.setup).into_iter().find(|b| b.place == *place)
    }

    /// 書いていないときの空白（mm）
    pub fn usual_gap(&self, place: &Place) -> f32 {
        let gutter = self.page.layout.gutter(&self.setup);
        if place.between.is_some() { gutter.panels } else { gutter.rows }
    }

    /// 境界を傾ける。`tilt` は `slant` か `lean` の値（mm）。コマがつぶれる手前で止まる
    pub fn tilt_border(&self, place: &Place, tilt: f32) -> Option<Edit> {
        self.change(self.border(place)?, What::Tilt, tilt)
    }

    /// 境界の空白を変える（mm）。コマがつぶれる手前で止まる
    pub fn space_border(&self, place: &Place, gap: f32) -> Option<Edit> {
        self.change(self.border(place)?, What::Gap, gap.max(0.0))
    }

    /// 境界の端を動かして傾ける。中央は動かさない
    pub(super) fn turn_border(&self, border: &Border, end: usize, by: Point) -> Option<Edit> {
        // 傾きは、中央から離れるほど大きなずれになる
        let along = usize::from(border.place.between.is_some());
        let arm = border.line.get(end)?[along] - border.pivot[along];
        let arm = arm.signum() * arm.abs().max(1.0);
        let tilt = border.tilt - by[1 - along] * border.span / arm;
        self.change(border, What::Tilt, if tilt.abs() < STRAIGHT { 0.0 } else { tilt })
    }

    fn change(&self, border: &Border, what: What, wanted: f32) -> Option<Edit> {
        let place = &border.place;
        let sides = |rows: &Value| -> Option<Vec<f32>> {
            let shapes = layout::panels(&self.with_rows(rows)?, &self.setup, &mut vec![]);
            let quads = shapes.values().filter_map(|s| s.frame.0.clone().try_into().ok());
            Some(quads.flat_map(layout::sides).collect())
        };
        let now = sides(&self.rows)?;
        // もともと短い辺は、それより短くしない
        let sound = |value| {
            let after = self.rows_with(place, what, value).as_ref().and_then(sides);
            after.is_some_and(|a| a.iter().zip(&now).all(|(a, now)| *a >= now.min(SHORTEST) - 0.01))
        };
        let mut value = wanted;
        if !sound(wanted) {
            let mut from = if what == What::Tilt { border.tilt } else { border.gap };
            for _ in 0..12 {
                let half = (from + value) / 2.0;
                *(if sound(half) { &mut from } else { &mut value }) = half;
            }
            value = from;
        }
        Some(set("layout", [("rows", self.rows_with(place, what, value)?)]))
    }

    pub(super) fn with_rows(&self, rows: &Value) -> Option<crate::Page> {
        let mut page = self.page.clone();
        page.layout.rows = Vec::<Row>::deserialize(rows).ok()?;
        Some(page)
    }

    /// 1つの境界だけを変えた `layout.rows`。いつもと同じ値は書かない
    fn rows_with(&self, place: &Place, what: What, value: f32) -> Option<Value> {
        let usual = number(if what == What::Tilt { 0.0 } else { self.usual_gap(place) }, 4);
        let same = |v: &Value| v.as_f64() == usual.as_f64();
        let value = number(value, 1);
        let mut rows = self.rows.clone();
        let row = rows_at(&mut rows, &place.path)?.get_mut(place.row)?.as_object_mut()?;
        let (key, value) = match (place.between, what) {
            (None, What::Tilt) => ("slant", value),
            (None, What::Gap) => ("gap_below", value),
            (Some(pair), _) => {
                let key = if what == What::Tilt { "lean" } else { "gap_between" };
                let mut list = row.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
                // 境界の番号は、読む順で数える
                let at = pair[0].min(pair[1]);
                list.resize(list.len().max(at + 1), usual.clone());
                list[at] = value;
                list.truncate(list.iter().rposition(|v| !same(v)).map_or(0, |last| last + 1));
                (key, if list.is_empty() { usual.clone() } else { list.into() })
            }
        };
        if same(&value) {
            row.remove(key);
        } else {
            row.insert(key.into(), value);
        }
        Some(rows)
    }
}

/// 丸めた数。整数なら、小数点を付けずに書く
pub(super) fn number(value: f32, digits: i32) -> Value {
    let value = round(value, digits);
    if value.fract() == 0.0 { json!(value as i64) } else { json!(value) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adjust::Grip;
    use crate::diagnostic::Rule;
    use crate::edit::apply;
    use crate::manuscript::{parse_book, parse_page};
    use crate::{Project, arrange};

    const PAGE: &str = r#"schema = 1
[layout]
rows = [
  { height = 3, panels = ["p1", "p2", "p3"] },   # 上の段
  { height = 2, panels = ["p4"] },
]
[[panel]]
id = "p1"
[[panel]]
id = "p2"
[[panel]]
id = "p3"
[[panel]]
id = "p4"
"#;

    fn sheet(source: &str) -> Sheet {
        let project = Project { root: ".".into(), book: parse_book("schema = 1", "b").unwrap() };
        let page = parse_page(source, "p", &project.book).unwrap();
        let a = arrange(&project, &page).unwrap();
        // 空白を限りなく広げるので、広すぎるという注意は出てよい
        assert!(a.diagnostics.iter().all(|d| d.rule == Rule::GapOrder), "{:?}", a.diagnostics);
        Sheet::new(&a, &page, &project.book.page, source)
    }

    /// 1段目の境界
    fn at(between: Option<[usize; 2]>) -> Place {
        Place { between, ..Place::default() }
    }

    fn rows(source: &str, edit: Option<Edit>) -> (String, String) {
        let source = apply(source, &[edit.unwrap()]).unwrap();
        let first = source.lines().find(|l| l.contains("p1")).unwrap().trim().to_owned();
        (source, first)
    }

    #[test]
    fn only_the_chosen_border_is_written() {
        let s = sheet(PAGE);
        // 右から読むので、2つ目の境界は左にあり、p3 と p2 の間
        let (second, below) = (at(Some([2, 1])), at(None));
        assert_eq!(s.beside(&second), Some([vec!["p3"], vec!["p2"]]));
        for (edit, expected) in [
            (
                s.space_border(&second, 0.0),
                r#"{ height = 3, panels = ["p1", "p2", "p3"], gap_between = [3, 0] },   # 上の段"#,
            ),
            (s.tilt_border(&second, 6.04), r#"{ height = 3, panels = ["p1", "p2", "p3"], lean = [0, 6] },   # 上の段"#),
            (
                s.space_border(&below, 12.0),
                r#"{ height = 3, panels = ["p1", "p2", "p3"], gap_below = 12 },   # 上の段"#,
            ),
            (s.tilt_border(&below, -8.0), r#"{ height = 3, panels = ["p1", "p2", "p3"], slant = -8 },   # 上の段"#),
        ] {
            let after = s.border_after(
                edit.as_ref().unwrap(),
                if expected.contains("[0") || expected.contains("[3") { &second } else { &below },
            );
            let (source, row) = rows(PAGE, edit);
            assert_eq!(row, expected);
            let changed = sheet(&source);
            assert_eq!(after.as_ref(), changed.border(&after.as_ref().unwrap().place));
            // いつもの値に戻すと、書いたものが消える
            for place in [second.clone(), below.clone()] {
                let source = rows(&source, changed.space_border(&place, changed.usual_gap(&place))).0;
                let back = rows(&source, sheet(&source).tilt_border(&place, 0.0)).0;
                if after.as_ref().unwrap().place == place {
                    assert_eq!(back, PAGE);
                }
            }
        }
    }

    #[test]
    fn end_of_a_border_follows_the_pointer() {
        // 段が傾いていて、線が段の途中で終わるときも
        let slanted = PAGE.replace("] },   #", "], slant = 20 },   #");
        for source in [PAGE, &slanted] {
            let s = sheet(source);
            for (place, by) in [(at(None), [0.0, 9.0]), (at(Some([1, 0])), [7.0, 0.0])] {
                for end in [0, 1] {
                    let border = s.border(&place).unwrap();
                    let from = border.line[end];
                    assert!(!matches!(s.grab(from, 1.0, None, None), Some(Grip::End(..))));
                    let grip = s.grab(from, 1.0, None, Some(&place)).unwrap();
                    assert_eq!(grip, Grip::End(border.clone(), end));
                    let drag = s.drag(&grip, from, [from[0] + by[0], from[1] + by[1]]).unwrap();
                    let moved = sheet(&apply(source, &drag.edits).unwrap());
                    let moved = moved.border(&place).unwrap();
                    let along = usize::from(place.between.is_some());
                    // 同じ高さ（か横の位置）で、ポインターのぶんだけ動く。中央は動かない
                    let [a, b] = moved.line;
                    let t = (from[along] - a[along]) / (b[along] - a[along]);
                    let to = a[1 - along] + (b[1 - along] - a[1 - along]) * t;
                    assert!((to - from[1 - along] - by[1 - along]).abs() < 0.1, "{place:?} {end}: {from:?} {to}");
                    assert_eq!(moved.pivot, border.pivot);
                }
            }
        }
    }

    #[test]
    fn panels_are_never_collapsed() {
        let s = sheet(PAGE);
        for place in [at(None), at(Some([1, 0])), at(Some([2, 1]))] {
            for far in [-900.0, 900.0] {
                // `sheet` の中で、つぶれたコマの注意がないことを確かめている
                let tilted = sheet(&rows(PAGE, s.tilt_border(&place, far)).0);
                let tilt = tilted.border(&place).unwrap().tilt;
                assert!(tilt.abs() > 40.0 && tilt.signum() == f32::signum(far), "{place:?} {tilt}");
            }
            let spaced = sheet(&rows(PAGE, s.space_border(&place, 900.0)).0);
            assert!(spaced.border(&place).unwrap().gap > 60.0);
            assert_eq!(sheet(&rows(PAGE, s.space_border(&place, -5.0)).0).border(&place).unwrap().gap, 0.0);
        }
        // わずかな傾きは、まっすぐにする
        let border = s.border(&at(None)).unwrap();
        let nearly = s.drag(&Grip::End(border.clone(), 0), [0.0, 0.0], [0.0, 0.4]).unwrap();
        assert!(!rows(PAGE, Some(nearly.edits[0].clone())).0.contains("slant"));
    }
}
