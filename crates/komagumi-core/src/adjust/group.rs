//! 何個かのフキダシを、まとめて動かす、そろえる、消す。動かすときの吸い付き。

use super::{BalloonSpot, Sheet, pair, set};
use crate::edit::Edit;
use crate::layout::{Line, Point};

/// そろえ方
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    /// 左右の中央
    Center,
    Right,
    Top,
    /// 上下の中央
    Middle,
    Bottom,
}

/// 範囲の、左、中央、右（縦なら、上、中央、下）
fn stops([l, t, r, b]: [f32; 4], axis: usize) -> [f32; 3] {
    let (from, to) = if axis == 0 { (l, r) } else { (t, b) };
    [from, (from + to) / 2.0, to]
}

fn join(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// 2つの範囲の間の空き。重なっていれば0
fn apart(a: [f32; 4], b: [f32; 4]) -> f32 {
    let gap = |i: usize| (a[i] - b[i + 2]).max(b[i] - a[i + 2]).max(0.0);
    gap(0).hypot(gap(1))
}

impl Sheet {
    fn chosen<'a>(&'a self, ids: &'a [String]) -> impl Iterator<Item = &'a BalloonSpot> + Clone {
        self.balloons.iter().filter(|b| ids.contains(&b.id))
    }

    /// 全部のフキダシを囲む範囲
    pub fn rect_of_all(&self, ids: &[String]) -> Option<[f32; 4]> {
        self.chosen(ids).map(|b| b.rect).reduce(join)
    }

    /// 囲んだ範囲に、少しでも入っているフキダシ
    pub fn balloons_in(&self, area: [f32; 4]) -> Vec<String> {
        self.balloons.iter().filter(|b| apart(b.rect, area) == 0.0).map(|b| b.id.clone()).collect()
    }

    fn shifted(&self, b: &BalloonSpot, by: Point) -> Option<Edit> {
        let center = [b.center[0] + by[0], b.center[1] + by[1]];
        Some(set(&b.id, [("at", pair(self.frame(&b.panel)?.ratio(center)))]))
    }

    /// 同じだけ動かす
    pub(super) fn shift_all(&self, ids: &[String], by: Point) -> Option<Vec<Edit>> {
        let edits: Vec<_> = self.chosen(ids).map(|b| self.shifted(b, by)).collect::<Option<_>>()?;
        (!edits.is_empty()).then_some(edits)
    }

    /// 端か中央をそろえる。端は、一番外にあるものに合わせる
    pub fn align(&self, ids: &[String], to: Align) -> Option<Vec<Edit>> {
        let (axis, stop) = match to {
            Align::Left => (0, 0),
            Align::Center => (0, 1),
            Align::Right => (0, 2),
            Align::Top => (1, 0),
            Align::Middle => (1, 1),
            Align::Bottom => (1, 2),
        };
        let line = stops(self.rect_of_all(ids)?, axis)[stop];
        let move_to = |b: &BalloonSpot| {
            let mut by = [0.0; 2];
            by[axis] = line - stops(b.rect, axis)[stop];
            self.shifted(b, by)
        };
        self.chosen(ids).map(move_to).collect()
    }

    /// 間の空きを等しくする。両端のものは動かさない。3個からできる
    pub fn distribute(&self, ids: &[String], across: bool) -> Option<Vec<Edit>> {
        let axis = usize::from(!across);
        let mut list: Vec<_> = self.chosen(ids).collect();
        list.sort_by(|a, b| stops(a.rect, axis)[1].total_cmp(&stops(b.rect, axis)[1]));
        let ([first, .., last], count) = (&list[..], list.len()) else { return None };
        let size = |b: &BalloonSpot| b.rect[axis + 2] - b.rect[axis];
        let room = last.rect[axis + 2] - first.rect[axis] - list.iter().map(|b| size(b)).sum::<f32>();
        let gap = (count > 2).then(|| room / (count - 1) as f32)?;
        let mut next = first.rect[axis + 2] + gap;
        let between = list[1..count - 1].iter().map(|b| {
            let mut by = [0.0; 2];
            by[axis] = next - b.rect[axis];
            next += size(b) + gap;
            self.shifted(b, by)
        });
        between.collect()
    }

    pub fn remove_balloons(&self, ids: &[String]) -> Vec<Edit> {
        let gone: Vec<_> = self.chosen(ids).map(|b| b.id.as_str()).collect();
        let mut edits = self.disconnect(&gone);
        edits.extend(gone.iter().map(|id| Edit::Remove { target: (*id).to_owned() }));
        edits
    }

    /// `by`（mm）動かすとき、近くの線に吸い付けた長さと、吸い付いた線。`reach` は、吸い付く近さ（mm）
    ///
    /// 吸い付く先は、近くのフキダシの端と中央、入っているコマの中央、ページの余白の線
    pub fn snap(&self, ids: &[String], by: Point, reach: f32) -> (Point, Vec<Line>) {
        /// これより離れたフキダシには、そろえない（mm）
        const NEAR: f32 = 25.0;
        /// 同じ所とみなす違い（mm）
        const SAME: f32 = 0.05;
        let Some([l, t, r, b]) = self.rect_of_all(ids) else { return (by, vec![]) };
        let moved = |by: Point| [l + by[0], t + by[1], r + by[0], b + by[1]];
        let now = moved(by);
        // 範囲と、そのうちで吸い付く線（端、中央、端）
        let mut targets: Vec<([f32; 4], [bool; 3])> = vec![];
        let others = self.balloons.iter().filter(|o| !ids.contains(&o.id) && apart(o.rect, now) <= NEAR);
        targets.extend(others.map(|o| (o.rect, [true; 3])));
        let mut homes: Vec<_> = self.chosen(ids).map(|b| b.panel.as_str()).collect();
        homes.dedup();
        if let [home] = homes[..] {
            targets.extend(self.frame(home).map(|f| (f.bounds(), [false, true, false])));
        }
        let ([w, h], margin) = (self.setup.size, self.setup.margin);
        let inner = [margin.left, margin.top, w - margin.right, h - margin.bottom];
        targets.push((inner, [true, false, true]));

        let mut best = by;
        for axis in [0, 1] {
            let own = stops(now, axis);
            let gaps = targets.iter().flat_map(|(rect, on)| {
                let to = stops(*rect, axis);
                (0..3).filter(|i| on[*i]).map(move |i| to[i] - own[i])
            });
            let near = gaps.filter(|d| d.abs() <= reach).min_by(|a, b| a.abs().total_cmp(&b.abs()));
            best[axis] += near.unwrap_or(0.0);
        }
        // そろった所に、両方に届く線を引く
        let now = moved(best);
        let mut lines: Vec<Line> = vec![];
        for axis in [0, 1] {
            for (rect, on) in &targets {
                let (own, to, whole) = (stops(now, axis), stops(*rect, axis), join(now, *rect));
                for i in (0..3).filter(|i| on[*i] && (to[*i] - own[*i]).abs() <= SAME) {
                    lines.push(match axis {
                        0 => [[to[i], whole[1]], [to[i], whole[3]]],
                        _ => [[whole[0], to[i]], [whole[2], to[i]]],
                    });
                }
            }
        }
        (best, lines)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{placed_in, project_in};
    use super::*;
    use crate::edit::apply;

    const PAGE: &str = r#"schema = 1
[layout]
rows = [{ height = 1, panels = ["p1"] }, { height = 1, panels = ["p2"] }]
[[panel]]
id = "p1"
[[panel]]
id = "p2"
[[balloon]]
id = "a"
panel = "p1"
at = [0.8, 0.2]
text = "あ"
[[balloon]]
id = "b"
panel = "p1"
at = [0.6, 0.35]
text = "いいい、うううう"
connect_to = "a"
[[balloon]]
id = "c"
panel = "p1"
at = [0.2, 0.7]
tail_to = [0.1, 0.9]
text = "ううう"
"#;

    fn sheet(source: &str) -> Sheet {
        placed_in(&project_in(".".as_ref()), source).1
    }

    fn ids(list: &str) -> Vec<String> {
        list.chars().map(String::from).collect()
    }

    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.2, "{a} {b}");
    }

    #[test]
    fn many_are_moved_aligned_and_spread() {
        let s = sheet(PAGE);
        let rect = |s: &Sheet, id: &str| s.rect(id).unwrap();
        let moved = sheet(&apply(PAGE, &s.shift_all(&ids("ac"), [-10.0, 5.0]).unwrap()).unwrap());
        for (id, by) in [("a", -10.0), ("b", 0.0), ("c", -10.0)] {
            near(moved.balloon(id).unwrap().center[0], s.balloon(id).unwrap().center[0] + by);
        }
        let all = s.rect_of_all(&ids("abc")).unwrap();
        for (to, side) in [(Align::Left, 0), (Align::Top, 1), (Align::Right, 2), (Align::Bottom, 3)] {
            let lined = sheet(&apply(PAGE, &s.align(&ids("abc"), to).unwrap()).unwrap());
            ["a", "b", "c"].into_iter().for_each(|id| near(rect(&lined, id)[side], all[side]));
        }
        let spread = sheet(&apply(PAGE, &s.distribute(&ids("abc"), true).unwrap()).unwrap());
        // 右から a、b、c の順に並んでいる
        near(rect(&spread, "a")[0] - rect(&spread, "b")[2], rect(&spread, "b")[0] - rect(&spread, "c")[2]);
        near(rect(&spread, "a")[0], rect(&s, "a")[0]);
        assert_eq!(s.distribute(&ids("ab"), true), None);
        assert_eq!(s.align(&ids("x"), Align::Left), None);
    }

    #[test]
    fn many_are_found_and_removed() {
        let s = sheet(PAGE);
        let [l, t, ..] = s.rect("a").unwrap();
        assert_eq!(s.balloons_in([l - 1.0, t - 1.0, l + 1.0, t + 8.0]), ["a"]);
        assert_eq!(s.balloons_in([0.0, 0.0, 182.0, 257.0]).len(), 3);
        // つないだ相手が消えたら、つなぐのをやめる
        let rest = apply(PAGE, &s.remove_balloons(&ids("ac"))).unwrap();
        assert!(!rest.contains("connect_to") && sheet(&rest).balloons.len() == 1, "{rest}");
    }

    #[test]
    fn a_moved_balloon_sticks_to_lines_nearby() {
        let s = sheet(PAGE);
        let (a, c) = (s.balloon("a").unwrap().center, s.balloon("c").unwrap().center);
        // 上の端を、aの上の端の近くへ
        let by = [60.0, s.rect("a").unwrap()[1] - s.rect("c").unwrap()[1] + 0.8];
        let (stuck, lines) = s.snap(&ids("c"), by, 1.0);
        assert!((stuck[1] - by[1] + 0.8).abs() < 0.01, "{stuck:?} {by:?}");
        assert!(lines.iter().any(|l| l[0][1] == l[1][1]), "{lines:?}");
        // 遠ければ、そのまま
        let (free, lines) = s.snap(&ids("c"), [13.0, 3.3], 0.1);
        assert_eq!((free, lines), ([13.0, 3.3], vec![]));
        // コマの中央
        let middle = s.frame("p1").unwrap().at([0.5, 0.5]);
        let (stuck, _) = s.snap(&ids("c"), [middle[0] - c[0] + 0.5, 0.0], 1.0);
        near(c[0] + stuck[0], middle[0]);
        assert!(a[0] > middle[0]);
    }
}
