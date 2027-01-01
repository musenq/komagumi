//! フキダシの順番、入れるコマ、大きさと、コマとフキダシの名前を変える。

use serde_json::{Value, json};

use super::borders::number;
use super::{BalloonSpot, Sheet, each_id, pair, set};
use crate::edit::Edit;
use crate::layout::Point;
use crate::manuscript::{HEADER, Shape, TailTo, WHOLE_PAGE};

/// これより小さいフキダシにはしない（mm）
const LEAST: f32 = 4.0;

/// 範囲の4つの角。左上から時計回り
pub(super) fn corners([l, t, r, b]: [f32; 4]) -> [Point; 4] {
    [[l, t], [r, t], [r, b], [l, b]]
}

/// 角の番号から、動かす辺（左、上、右、下の番号）
pub(super) const SIDES: [[usize; 2]; 4] = [[0, 1], [2, 1], [2, 3], [0, 3]];

impl Sheet {
    /// フキダシのID。読む順で、後のものほど手前に描く
    pub fn order(&self) -> impl Iterator<Item = &str> {
        self.balloons.iter().map(|b| b.id.as_str())
    }

    /// フキダシを、読む順の `to` 番目（0から）にする。もうそこにあれば `None`
    pub fn reorder(&self, id: &str, to: usize) -> Option<Edit> {
        let from = self.order().position(|b| b == id)?;
        let to = to.min(self.balloons.len() - 1);
        if to == from {
            return None;
        }
        let other = self.balloons[to].id.clone();
        let (before, after) = if to < from { (Some(other), None) } else { (None, Some(other)) };
        Some(Edit::Move { target: id.into(), before, after })
    }

    /// フキダシを入れられる所。コマのIDと、`header`、`page`
    pub fn homes(&self) -> Vec<&str> {
        let named = |id: &str| self.panel(id).is_some();
        let header = self.header.bounds()[3] > 0.0 && !named(HEADER);
        let others = [(header, HEADER), (!named(WHOLE_PAGE), WHOLE_PAGE)];
        let others = others.into_iter().filter_map(|(usable, name)| usable.then_some(name));
        self.panels.iter().map(|p| p.id.as_str()).chain(others).collect()
    }

    /// フキダシを、別のコマのものにする。見えている所がもうそのコマの中なら、動かさない。そうでなければ、空いた所へ移す。
    /// 読む順も、そのコマに合わせる
    pub fn rehome(&self, id: &str, panel: &str) -> Option<Vec<Edit>> {
        let b = self.balloon(id).filter(|b| b.panel != panel)?;
        let frame = self.frame(panel)?;
        // ページ全体を基準にするときは、どこにあってもよい
        let inside = panel == WHOLE_PAGE && self.panel(panel).is_none() || frame.contains(b.center);
        let center = match self.panel(panel) {
            _ if inside => b.center,
            Some(spot) => frame.at(self.free_spot(spot, Some(id))),
            None => frame.at([0.5, 0.5]),
        };
        let by = [center[0] - b.center[0], center[1] - b.center[1]];
        let mut edits = vec![set(id, [("panel", json!(panel)), ("at", pair(frame.ratio(center)))])];
        if let Some(tip) = b.tip {
            // 前のコマの顔を指していたら、位置で書き直す。離れた所へ移すときは、話す相手が変わるので消す
            let named = self.written(id).is_some_and(|b| matches!(b.tail_to, Some(TailTo::Keepout(_))));
            let tail = if named && !inside { Value::Null } else { pair(frame.ratio([tip[0] + by[0], tip[1] + by[1]])) };
            edits.push(set(id, [("tail_to", tail)]));
        }
        if self.panel(panel).is_none() && self.written(id).is_some_and(|b| b.clip) {
            edits.push(set(id, [("clip", Value::Null)]));
        }
        // 前後のコマのフキダシの間に入れる
        let rank = |panel: &str| self.rank(panel);
        let others: Vec<_> = self.balloons.iter().filter(|o| o.id != id).collect();
        let to = others.iter().rposition(|o| rank(&o.panel) <= rank(panel)).map_or(0, |i| i + 1);
        edits.extend(self.reorder(id, to));
        Some(edits)
    }

    fn written(&self, balloon: &str) -> Option<&crate::manuscript::Balloon> {
        self.page.balloons.iter().find(|b| b.id == balloon)
    }

    /// フキダシの大きさ [幅, 高さ]（mm）。文字だけの形にはない
    pub fn size(&self, id: &str) -> Option<[f32; 2]> {
        self.body(self.balloon(id)?).map(|[l, t, r, b]| [r - l, b - t])
    }

    /// 大きさを変えるときにつかむ角。左上から時計回り
    pub fn size_corners(&self, id: &str) -> Option<[Point; 4]> {
        self.body(self.balloon(id)?).map(corners)
    }

    fn body(&self, b: &BalloonSpot) -> Option<[f32; 4]> {
        let ([x, y], [rx, ry]) = (b.center, b.radius);
        (b.shape != Shape::None).then_some([x - rx, y - ry, x + rx, y + ry])
    }

    /// 角を動かして大きさを変えたあとの範囲。向かいの角は動かさない
    pub fn resized(&self, id: &str, corner: usize, by: Point) -> Option<[f32; 4]> {
        let mut rect = self.body(self.balloon(id)?)?;
        for (side, by) in SIDES.get(corner)?.iter().zip(by) {
            let moved = rect[*side] + by;
            rect[*side] = if *side < 2 { moved.min(rect[side + 2] - LEAST) } else { moved.max(rect[side - 2] + LEAST) };
        }
        Some(rect)
    }

    pub(super) fn resize(&self, id: &str, corner: usize, by: Point) -> Option<Edit> {
        let [l, t, r, b] = self.resized(id, corner, by)?;
        let at = self.frame(&self.balloon(id)?.panel)?.ratio([(l + r) / 2.0, (t + b) / 2.0]);
        Some(set(id, [("at", pair(at)), ("size", json!([number(r - l, 1), number(b - t, 1)]))]))
    }

    /// コマかフキダシの名前（ID）を変える。指している所も、一緒に書き直す。使えない名前なら、その理由を返す
    pub fn rename(&self, id: &str, name: &str) -> Result<Vec<Edit>, String> {
        let name = name.trim();
        if name.is_empty() || name.contains(|c: char| c == '/' || c.is_whitespace() || c.is_control()) {
            return Err(tr!(
                "IDに空白や / は使用できません。p1 や b1 のような短い名前を指定してください",
                "An ID cannot be empty or contain spaces or /. Use a short name such as p1 or b1"
            )
            .into());
        }
        if [WHOLE_PAGE, HEADER, "layout"].contains(&name) {
            return Err(trf!(
                "「{name}」は予約語のため使用できません。別の名前にしてください",
                "\"{name}\" is a reserved word. Choose another name"
            ));
        }
        if name != id && self.used(name) {
            return Err(trf!(
                "「{name}」はこのページで既に使用されています。別の名前にしてください",
                "\"{name}\" is already used on this page. Choose another name"
            ));
        }
        if name == id {
            return Ok(vec![]);
        }
        let mut edits = vec![];
        if self.panel(id).is_some() {
            let inside = self.balloons.iter().filter(|b| b.panel == id);
            edits.extend(inside.map(|b| set(&b.id, [("panel", json!(name))])));
            let mut rows = self.rows.clone();
            each_id(&mut rows, &mut |place| {
                if *place == id {
                    *place = json!(name);
                }
            });
            if rows != self.rows {
                edits.push(set("layout", [("rows", rows)]));
            }
        } else {
            let linked = self.balloons.iter().filter(|b| b.connect_to.as_deref() == Some(id));
            edits.extend(linked.map(|b| set(&b.id, [("connect_to", json!(name))])));
        }
        edits.push(set(id, [("id", json!(name))]));
        Ok(edits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adjust::Grip;
    use crate::adjust::tests::{placed_in, project_in};
    use crate::edit::apply;

    const PAGE: &str = r#"schema = 1
[layout]
top = 20
rows = [{ height = 1, panels = ["p1", "p2"] }]  # 1段
[[panel]]
id = "p1"
[[panel]]
id = "p2"
[[balloon]]
id = "b1"
panel = "p1"
at = [0.5, 0.3]
tail_to = [0.5, 0.6]
clip = true
text = "あ"
[[balloon]]
id = "b2"
panel = "p1"
at = [0.5, 0.7]
text = "い"
[[balloon]]
id = "b3"
panel = "p2"
at = [0.5, 0.5]
connect_to = "b2"
text = "う"
"#;

    fn sheet(source: &str) -> Sheet {
        placed_in(&project_in(".".as_ref()), source).1
    }

    fn order(source: &str) -> String {
        sheet(source).order().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn balloons_are_put_in_any_order() {
        let s = sheet(PAGE);
        for (id, to, expected) in
            [("b3", 0, "b3 b1 b2"), ("b1", 1, "b2 b1 b3"), ("b1", 9, "b2 b3 b1"), ("b2", 0, "b2 b1 b3")]
        {
            assert_eq!(order(&apply(PAGE, &[s.reorder(id, to).unwrap()]).unwrap()), expected);
        }
        assert!(s.reorder("b1", 0).is_none() && s.reorder("none", 0).is_none());
    }

    #[test]
    fn a_balloon_moves_to_another_panel() {
        let s = sheet(PAGE);
        assert_eq!(s.homes(), ["p1", "p2", "header", "page"]);
        // 離れたコマへは、しっぽと一緒に移り、読む順も後ろになる
        let moved = apply(PAGE, &s.rehome("b1", "p2").unwrap()).unwrap();
        let after = sheet(&moved);
        let b = after.balloon("b1").unwrap();
        assert!(after.panel("p2").unwrap().frame.contains(b.center));
        let shift = |s: &Sheet| {
            let b = s.balloon("b1").unwrap();
            [b.tip.unwrap()[0] - b.center[0], b.tip.unwrap()[1] - b.center[1]]
        };
        assert!(shift(&after).iter().zip(shift(&s)).all(|(a, b)| (a - b).abs() < 0.3));
        assert_eq!(order(&moved), "b2 b3 b1");
        // ページを基準にすると、見た目の位置は変わらない。枠で切る指定は使えないので外れる
        let loose = apply(PAGE, &s.rehome("b1", "page").unwrap()).unwrap();
        let (was, now) = (s.balloon("b1").unwrap(), sheet(&loose));
        let now = now.balloon("b1").unwrap();
        assert!((was.center[0] - now.center[0]).abs() < 0.2 && (was.center[1] - now.center[1]).abs() < 0.2);
        assert!(!loose.contains("clip"));
        assert!(s.rehome("b1", "p1").is_none() && s.rehome("b1", "p9").is_none());
    }

    #[test]
    fn corners_change_the_size_and_keep_the_opposite_one() {
        let s = sheet(PAGE);
        let old = s.size_corners("b2").unwrap();
        let from = old[2];
        let grip = s.grab(from, 1.0, Some("b2"), None).unwrap();
        assert_eq!(grip, Grip::Size("b2".into(), 2));
        assert_ne!(s.grab(from, 1.0, None, None), Some(grip.clone()));
        let edit = s.drag(&grip, from, [from[0] + 10.0, from[1] + 5.0]).unwrap().edits.remove(0);
        let new = sheet(&apply(PAGE, &[edit]).unwrap()).size_corners("b2").unwrap();
        for (a, b) in [(new[0], old[0]), (new[2], [from[0] + 10.0, from[1] + 5.0])] {
            assert!((a[0] - b[0]).abs() < 0.2 && (a[1] - b[1]).abs() < 0.2, "{a:?} {b:?}");
        }
        // 裏返しにはならない
        let [l, t, r, b] = s.resized("b2", 2, [-500.0, -500.0]).unwrap();
        assert!((r - l - LEAST).abs() < 0.01 && (b - t - LEAST).abs() < 0.01);
    }

    #[test]
    fn renaming_keeps_the_page_readable() {
        let s = sheet(PAGE);
        let panel = apply(PAGE, &s.rename("p1", "左").unwrap()).unwrap();
        let after = sheet(&panel);
        assert!(after.panel("左").is_some() && after.balloon("b2").unwrap().panel == "左" && panel.contains("# 1段"));
        let balloon = sheet(&apply(PAGE, &s.rename("b2", "b9").unwrap()).unwrap());
        assert_eq!(balloon.balloon("b3").unwrap().connect_to.as_deref(), Some("b9"));
        for bad in ["", "a b", "a/b", "page", "layout", "b1", "p2"] {
            assert!(s.rename("p1", bad).is_err(), "{bad}");
        }
        assert!(s.rename("p1", "p1").unwrap().is_empty());
    }
}
