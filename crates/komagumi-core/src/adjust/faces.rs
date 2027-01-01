//! 見せたい範囲（`keepout`）を、ページの上で囲む、動かす、名前を変える、消す。

use serde_json::{Value, json};

use super::balloons::{SIDES, corners};
use super::{BalloonSpot, DIGITS, PanelSpot, Sheet, set};
use crate::edit::{Edit, round};
use crate::fit::Fit;
use crate::layout::Point;
use crate::manuscript::{Cutout, Keepout, Shape, TailTo};

/// これより小さい範囲にはしない（mm）
const LEAST: f32 = 2.0;

/// ページの上に見えている範囲。位置は [左, 上, 右, 下]（mm）
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    pub label: String,
    pub rect: [f32; 4],
    /// 枠から飛び出す人物のものか。そうでなければ、コマの絵のもの
    front: bool,
    /// 書いてある順番
    index: usize,
}

/// 範囲のつかみ方
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// 縁をつかんで、全体を動かす
    Whole,
    /// 角をつかんで、大きさを変える。左上から時計回り
    Corner(usize),
}

/// 絵のある範囲 [左, 上, 右, 下]
fn whole(fit: &Fit) -> [f32; 4] {
    fit.rect_to_page([0.0, 0.0, 1.0, 1.0])
}

/// ページ上の範囲を、画像に対する割合 [左, 上, 幅, 高さ] に変える
fn written(fit: &Fit, [l, t, r, b]: [f32; 4]) -> [f32; 4] {
    let (a, c) = (fit.to_image([l, t]), fit.to_image([r, b]));
    // 左右反転した絵では、左と右が入れ替わる
    let to = |v: f32| round(v, DIGITS) as f32;
    let (x, y) = (a[0].min(c[0]), a[1]);
    [to(x), to(y), to((a[0] - c[0]).abs()), to(c[1] - y)]
}

impl Sheet {
    fn fit_of<'a>(&self, panel: &'a PanelSpot, front: bool) -> Option<&'a Fit> {
        if front { panel.cutout.as_ref().map(|c| &c.fit) } else { panel.fit.as_ref() }
    }

    /// 書いてある範囲
    fn listed(&self, panel: &str, front: bool) -> &[Keepout] {
        let panel = self.page.panels.iter().find(|p| p.id == panel);
        let list =
            if front { panel.and_then(|p| p.cutout.as_ref()).map(|c| &c.keepout) } else { panel.map(|p| &p.keepout) };
        list.map(Vec::as_slice).unwrap_or_default()
    }

    /// コマの、見せたい範囲。コマの絵のもの、飛び出す人物のものの順
    pub fn faces(&self, panel: &str) -> Vec<Face> {
        let Some(spot) = self.panel(panel) else { return vec![] };
        let of = |front: bool| {
            let fit = self.fit_of(spot, front);
            self.listed(panel, front).iter().enumerate().filter_map(move |(index, k)| {
                Some(Face { label: k.label.clone(), rect: fit?.rect_to_page(k.rect), front, index })
            })
        };
        of(false).chain(of(true)).collect()
    }

    /// 範囲を囲める絵が、コマにあるか
    pub fn can_frame(&self, panel: &str) -> bool {
        self.panel(panel).is_some_and(|p| p.fit.is_some() || p.cutout.is_some())
    }

    /// 囲み始められる所か。コマの絵か、飛び出した人物の上
    pub fn on_picture(&self, panel: &str, p: Point) -> bool {
        self.panel(panel).is_some_and(|s| {
            s.fit.is_some() && s.clip.contains(p) || s.cutout.as_ref().is_some_and(|c| c.clip.contains(p))
        })
    }

    /// `p` にある範囲の角か縁。`reach` は、つかめる近さ（mm）
    pub(super) fn hold_face(&self, panel: &str, p: Point, reach: f32) -> Option<(usize, Hold)> {
        let faces = self.faces(panel);
        let near = |a: Point| (a[0] - p[0]).hypot(a[1] - p[1]) <= reach * 1.5;
        let corner = faces
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, f)| corners(f.rect).iter().position(|c| near(*c)).map(|c| (i, Hold::Corner(c))));
        corner.or_else(|| {
            let on_edge = |f: &Face| {
                let c = corners(f.rect);
                (0..4).any(|i| super::distance([c[i], c[(i + 1) % 4]], p) <= reach)
            };
            faces.iter().rposition(on_edge).map(|i| (i, Hold::Whole))
        })
    }

    /// 範囲を `by` だけ動かしたあとの位置。絵の端で止まる
    pub fn moved_face(&self, panel: &str, face: usize, hold: Hold, by: Point) -> Option<[f32; 4]> {
        let spot = self.panel(panel)?;
        let Face { rect, front, .. } = self.faces(panel).into_iter().nth(face)?;
        let limit = whole(self.fit_of(spot, front)?);
        Some(match hold {
            Hold::Whole => {
                let by = [0, 1].map(|i| {
                    let (low, high) = (limit[i] - rect[i], limit[i + 2] - rect[i + 2]);
                    by[i].clamp(low.min(0.0), high.max(0.0))
                });
                [rect[0] + by[0], rect[1] + by[1], rect[2] + by[0], rect[3] + by[1]]
            }
            Hold::Corner(corner) => {
                let mut out = rect;
                let [x, y] = SIDES[corner];
                for (side, by) in [(x, by[0]), (y, by[1])] {
                    let i = side % 2;
                    // 反対側の辺を越えず、小さくなりすぎない所まで
                    out[side] = if side < 2 {
                        (rect[side] + by).max(limit[i]).min(rect[i + 2] - LEAST)
                    } else {
                        (rect[side] + by).min(limit[i + 2]).max(rect[i] + LEAST)
                    };
                }
                out
            }
        })
    }

    pub(super) fn move_face(&self, panel: &str, face: usize, hold: Hold, by: Point) -> Option<Edit> {
        let rect = self.moved_face(panel, face, hold, by)?;
        let Face { front, index, .. } = self.faces(panel).into_iter().nth(face)?;
        let rect = written(self.fit_of(self.panel(panel)?, front)?, rect);
        let mut list = self.listed(panel, front).to_vec();
        list.get_mut(index)?.rect = rect;
        self.write(panel, front, list)
    }

    /// `from` から `to` まで囲んだ範囲を足す。小さすぎれば `None`
    pub fn add_face(&self, panel: &str, from: Point, to: Point) -> Option<Edit> {
        let spot = self.panel(panel)?;
        let drawn = [from[0].min(to[0]), from[1].min(to[1]), from[0].max(to[0]), from[1].max(to[1])];
        let middle = [(drawn[0] + drawn[2]) / 2.0, (drawn[1] + drawn[3]) / 2.0];
        // 手前に描いてある人物の上なら、その人物のもの。人物を動かしても付いていく
        let front = spot.fit.is_none() || spot.cutout.as_ref().is_some_and(|c| c.covers(middle));
        let fit = self.fit_of(spot, front)?;
        let (image, seen) = (whole(fit), if front { &spot.cutout.as_ref()?.clip } else { &spot.clip }.bounds());
        let low = |i: usize| drawn[i].max(image[i]).max(seen[i]);
        let high = |i: usize| drawn[i].min(image[i]).min(seen[i]);
        let rect = [low(0), low(1), high(2), high(3)];
        if rect[2] - rect[0] < LEAST || rect[3] - rect[1] < LEAST {
            return None;
        }
        let taken = |label: &String| self.faces_named(panel, label) > 0;
        // 名前を付けるまでの、仮の名前
        let first = tr!("顔", "face");
        let numbered = (2..).map(|n| format!("{first}{n}"));
        let label = std::iter::once(first.to_owned()).chain(numbered).find(|l| !taken(l))?;
        let mut list = self.listed(panel, front).to_vec();
        list.push(Keepout { label, rect: written(fit, rect) });
        self.write(panel, front, list)
    }

    fn faces_named(&self, panel: &str, label: &str) -> usize {
        [false, true].iter().flat_map(|front| self.listed(panel, *front)).filter(|k| k.label == label).count()
    }

    fn write(&self, panel: &str, front: bool, list: Vec<Keepout>) -> Option<Edit> {
        if front {
            let written = &self.panel(panel)?.cutout.as_ref()?.written;
            return Some(set(panel, [("cutout", Cutout { keepout: list, ..written.clone() }.value())]));
        }
        let one = |k: Keepout| json!({ "label": k.label, "rect": k.rect.map(|v| round(v, 4)) });
        let value = if list.is_empty() { Value::Null } else { list.into_iter().map(one).collect() };
        Some(set(panel, [("keepout", value)]))
    }

    /// 名前を変える。その名前を指すしっぽも、一緒に変える。空の名前と、もうある名前にはできない
    pub fn rename_face(&self, panel: &str, face: usize, label: &str) -> Option<Vec<Edit>> {
        let Face { label: old, front, index, .. } = self.faces(panel).into_iter().nth(face)?;
        if label.is_empty() || (label != old && self.faces_named(panel, label) > 0) {
            return None;
        }
        let mut list = self.listed(panel, front).to_vec();
        list.get_mut(index)?.label = label.to_owned();
        let mut edits = vec![self.write(panel, front, list)?];
        edits.extend(self.tails_to(panel, &old).map(|b| set(&b.id, [("tail_to", json!(label))])));
        Some(edits)
    }

    /// 消す。その名前を指すしっぽは、今の先の位置のまま残す
    pub fn remove_face(&self, panel: &str, face: usize) -> Option<Vec<Edit>> {
        let Face { label, front, index, .. } = self.faces(panel).into_iter().nth(face)?;
        let mut list = self.listed(panel, front).to_vec();
        list.remove(index);
        let mut edits = vec![self.write(panel, front, list)?];
        edits.extend(self.pin_tails(panel, &label));
        Some(edits)
    }

    /// 飛び出す人物を替えるか外すときに、その範囲を指すしっぽを、今の先の位置のまま残す
    pub fn leave_cutout(&self, panel: &str) -> Vec<Edit> {
        self.listed(panel, true).iter().flat_map(|k| self.pin_tails(panel, &k.label)).collect()
    }

    fn tails_to<'a>(&'a self, panel: &'a str, label: &'a str) -> impl Iterator<Item = &'a BalloonSpot> {
        let named = move |b: &&BalloonSpot| {
            let written = self.page.balloons.iter().find(|o| o.id == b.id);
            matches!(written.and_then(|o| o.tail_to.as_ref()), Some(TailTo::Keepout(to)) if *to == label)
        };
        self.balloons.iter().filter(move |b| b.panel == panel).filter(named)
    }

    pub(super) fn pin_tails(&self, panel: &str, label: &str) -> Vec<Edit> {
        let pin = |b: &BalloonSpot| b.tip.and_then(|tip| self.tail_at(b, tip)).unwrap_or(Value::Null);
        self.tails_to(panel, label).map(|b| set(&b.id, [("tail_to", pin(b))])).collect()
    }

    /// しっぽの相手に選べる名前と、今選んでいる名前。文字だけのものには、しっぽがない
    pub fn speakers(&self, balloon: &str) -> (Vec<String>, Option<String>) {
        let Some(b) = self.balloon(balloon).filter(|b| b.shape != Shape::None) else { return (vec![], None) };
        let faces = self.faces(&b.panel).into_iter().map(|f| f.label);
        let mut names: Vec<_> = faces.filter(|l| self.faces_named(&b.panel, l) == 1).collect();
        // 向かいのページから続く絵の顔
        let joint = self.joint(&b.panel).filter(|j| j.continues);
        names.extend(joint.into_iter().flat_map(|j| &j.source.keepout).map(|k| k.label.clone()));
        let written = self.page.balloons.iter().find(|o| o.id == balloon).and_then(|o| o.tail_to.as_ref());
        let now = if let Some(TailTo::Keepout(label)) = written { Some(label.clone()) } else { None };
        (names, now)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{placed_in, project_in};
    use super::super::{Grip, Sheet};
    use super::*;
    use crate::edit::apply;

    /// 左右反転したコマの絵と、枠の上へ飛び出す人物
    fn work(name: &str) -> (std::path::PathBuf, String) {
        let root = std::env::temp_dir().join(format!("komagumi-faces-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        image::RgbImage::new(1500, 1500).save(root.join("a.png")).unwrap();
        let figure = |x, y| image::Rgba([9, 9, 9, if (100..300).contains(&x) && y > 50 { 255 } else { 0 }]);
        image::RgbaImage::from_fn(400, 600, figure).save(root.join("c.png")).unwrap();
        let source = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"p1\"] }, { height = 1, panels = [\"p2\"] }]\n\
             [[panel]]\nid = \"p1\"\n[[panel]]\nid = \"p2\"\nimage = \"a.png\"\nflip = true # 反転\n\
             cutout = { image = \"c.png\", edges = [\"top\"], at = [0.2, 0.4], height = 1.2 }\n\
             [[balloon]]\nid = \"b1\"\npanel = \"p2\"\nat = [0.7, 0.2]\ntext = \"やあ\"\n";
        (root, source.into())
    }

    fn near(a: [f32; 4], b: [f32; 4]) {
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.3), "{a:?} {b:?}");
    }

    #[test]
    fn faces_are_framed_moved_and_resized_on_the_page() {
        let (root, source) = work("frame");
        let project = project_in(&root);
        let sheet = |s: &str| -> Sheet { placed_in(&project, s).1 };
        let first = sheet(&source);
        assert!(first.can_frame("p2") && !first.can_frame("p1") && first.faces("p2").is_empty());
        let [l, t, r, _] = first.panel("p2").unwrap().clip.bounds();
        let drawn = [l + 90.0, t + 50.0, l + 110.0, t + 75.0];
        // どの向きに囲んでもよい
        let edit = first.add_face("p2", [drawn[2], drawn[1]], [drawn[0], drawn[3]]).unwrap();
        let source = apply(&source, &[edit]).unwrap();
        assert!(source.contains("keepout = [") && source.contains("# 反転"), "{source}");
        let s = sheet(&source);
        assert_eq!(s.faces("p2")[0].label, "顔");
        near(s.faces("p2")[0].rect, drawn);
        assert!(s.add_face("p2", [l + 90.0, t + 50.0], [l + 91.0, t + 51.0]).is_none(), "小さすぎる");

        // 縁で動かし、角で大きさを変える。中は、絵をつかむ
        let grab = |s: &Sheet, p: Point| s.grab(p, 1.0, Some("p2"), None).unwrap();
        let edge = [drawn[0], drawn[1] + 12.0];
        let grip = grab(&s, edge);
        assert_eq!(grip, Grip::Face("p2".into(), 0, Hold::Whole));
        assert_eq!(grab(&s, [drawn[0] + 10.0, drawn[1] + 12.0]), Grip::Image("p2".into()));
        let moved = s.drag(&grip, edge, [edge[0] + 10.0, edge[1] - 5.0]).unwrap();
        let s2 = sheet(&apply(&source, &moved.edits).unwrap());
        near(s2.faces("p2")[0].rect, [drawn[0] + 10.0, drawn[1] - 5.0, drawn[2] + 10.0, drawn[3] - 5.0]);
        let corner = [drawn[2], drawn[3]];
        let grip = grab(&s, corner);
        assert_eq!(grip, Grip::Face("p2".into(), 0, Hold::Corner(2)));
        let wide = s.drag(&grip, corner, [corner[0] + 6.0, corner[1] + 3.0]).unwrap();
        near(
            sheet(&apply(&source, &wide.edits).unwrap()).faces("p2")[0].rect,
            [drawn[0], drawn[1], drawn[2] + 6.0, drawn[3] + 3.0],
        );
        // 絵の端と、反対側の角で止まる
        let far = s.moved_face("p2", 0, Hold::Whole, [500.0, 0.0]).unwrap();
        assert!((far[2] - r).abs() < 1.0 && (far[2] - far[0] - 20.0).abs() < 0.3, "{far:?}");
        let small = s.moved_face("p2", 0, Hold::Corner(2), [-500.0, -500.0]).unwrap();
        assert!((small[2] - small[0] - LEAST).abs() < 0.01, "{small:?}");

        // 枠の外に出た人物の顔は、人物のものになる
        let c = s.cutout_rect("p2").unwrap();
        let head = [(c[0] + c[2]) / 2.0, c[1] + 6.0];
        assert!(head[1] < t && s.on_picture("p2", head));
        let edit = s.add_face("p2", [head[0] - 4.0, head[1] - 4.0], [head[0] + 4.0, head[1] + 4.0]).unwrap();
        let s = sheet(&apply(&source, &[edit]).unwrap());
        assert_eq!(
            s.faces("p2").iter().map(|f| (f.label.as_str(), f.front)).collect::<Vec<_>>(),
            [("顔", false), ("顔2", true)]
        );
        near(s.faces("p2")[1].rect, [head[0] - 4.0, head[1] - 4.0, head[0] + 4.0, head[1] + 4.0]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn tails_follow_names_and_stay_when_a_face_is_gone() {
        let (root, source) = work("names");
        let project = project_in(&root);
        let faces = "keepout = [{ label = \"顔\", rect = [0.4, 0.4, 0.1, 0.1] }, { label = \"手\", rect = [0.6, 0.7, 0.1, 0.1] }]\n";
        let source = source.replace("image = \"a.png\"\n", &format!("image = \"a.png\"\n{faces}"));
        let source = source + "tail_to = \"顔\"\n";
        let (a, s) = placed_in(&project, &source);
        assert_eq!(s.speakers("b1"), (vec!["顔".into(), "手".into()], Some("顔".into())));
        assert!(s.rename_face("p2", 0, "手").is_none() && s.rename_face("p2", 0, "").is_none());
        let renamed = apply(&source, &s.rename_face("p2", 0, "少女").unwrap()).unwrap();
        assert!(renamed.contains("tail_to = \"少女\""), "{renamed}");
        assert_eq!(placed_in(&project, &renamed).0.balloons[0].tip, a.balloons[0].tip);
        // 消しても、しっぽの先は動かない
        let removed = apply(&source, &s.remove_face("p2", 0).unwrap()).unwrap();
        let (b, s) = placed_in(&project, &removed);
        let (was, now) = (a.balloons[0].tip.unwrap(), b.balloons[0].tip.unwrap());
        assert!((was[0] - now[0]).hypot(was[1] - now[1]) < 0.3, "{was:?} {now:?}");
        assert_eq!(s.speakers("b1"), (vec!["手".into()], None));
        assert!(!apply(&removed, &s.remove_face("p2", 0).unwrap()).unwrap().contains("keepout"));

        // 人物を外すときも同じ
        let face = ", keepout = [{ label = \"少年\", rect = [0.3, 0.1, 0.3, 0.2] }] }";
        let source = source.replace("height = 1.2 }", &format!("height = 1.2{face}")).replace("\"顔\"\n", "\"少年\"\n");
        let (a, s) = placed_in(&project, &source);
        let mut edits = s.leave_cutout("p2");
        edits.push(set("p2", [("cutout", Value::Null)]));
        let (b, _) = placed_in(&project, &apply(&source, &edits).unwrap());
        let (was, now) = (a.balloons[0].tip.unwrap(), b.balloons[0].tip.unwrap());
        assert!((was[0] - now[0]).hypot(was[1] - now[1]) < 0.3, "{was:?} {now:?}");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
