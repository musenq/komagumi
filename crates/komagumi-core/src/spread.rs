//! 見開き。向かい合うページと、1枚の絵を2ページに続けて描くコマ（`continues`）。

use serde_json::Value;

use crate::diagnostic::{Diagnostic, Rule};
use crate::edit::Edit;
use crate::layout::{self, PanelShape, Point, Polygon};
use crate::manuscript::{Direction, Edge, PageSetup, Panel, Side};
use crate::{Page, Project};

/// 2つのコマの辺が、谷間でこれより食い違っていたら知らせる（mm）
const STEP: f32 = 0.5;

/// 絵がつながっている、このページのコマと向かいのページのコマ
#[derive(Debug, Clone)]
pub struct Joint {
    /// このページのコマ
    pub panel: String,
    /// 向かいのページと、そのコマ
    pub page: u32,
    pub other: String,
    /// 続きを描くのが、このページのほうか
    pub continues: bool,
    /// 絵の書いてあるコマ
    pub source: Panel,
    /// 谷間のある側
    pub edge: Edge,
    /// 向かいのコマの形を、このページの上の位置で表したもの。谷間で切ってある
    pub clip: Polygon,
}

/// `page` と向かい合うページの番号。1人で置くページにはない
pub fn facing(setup: &PageSetup, page: u32) -> Option<u32> {
    if page == 0 {
        return None;
    }
    let first = if setup.direction == Direction::Rtl { Side::Right } else { Side::Left };
    // 1ページ目が、先に読む側にあれば1と2、あとに読む側なら2と3が向かい合う
    let paired = setup.first_side() == first;
    match (page % 2 == 1, paired) {
        (true, true) | (false, false) => page.checked_add(1),
        (false, true) => Some(page - 1),
        (true, false) => (page > 1).then(|| page - 1),
    }
}

/// `page` の、とじる側の辺。番号が分からなければ `None`
pub fn binding(setup: &PageSetup, page: u32) -> Option<Edge> {
    (page > 0).then(|| match setup.first_side().of(page) {
        Side::Left => Edge::Right,
        Side::Right => Edge::Left,
    })
}

/// 谷間から見て反対側にある、`edge` を谷間とするページの、左上までのずれ
fn offset(setup: &PageSetup, edge: Edge) -> f32 {
    if edge == Edge::Right { setup.size[0] } else { -setup.size[0] }
}

fn moved(shape: &Polygon, by: f32) -> Polygon {
    Polygon(shape.0.iter().map(|[x, y]| [x + by, *y]).collect())
}

/// 絵の続くコマの谷間の側を、断ち切りと同じように、紙の外まで延ばした原稿
pub fn opened(page: &Page, joints: &[Joint]) -> Page {
    let mut page = page.clone();
    for p in &mut page.panels {
        for joint in joints.iter().filter(|j| j.panel == p.id) {
            if !p.bleed.contains(&joint.edge) {
                p.bleed.push(joint.edge);
            }
        }
    }
    page
}

/// 向かいのページ。`continues` がどちらにもなければ、読まない
fn beside(project: &Project, page: &Page) -> Option<Page> {
    let number = facing(&project.book.page, page.number)?;
    let source = project.page_source(number).ok()?;
    let needed = source.contains("continues") || page.panels.iter().any(|p| p.continues.is_some());
    if needed { project.parse_page(number, &source).ok() } else { None }
}

/// 絵がつながっているコマと、つなげないときの理由。`other` は、ファイルの代わりに使う、向かいのページ
pub fn joints(project: &Project, page: &Page, other: Option<&Page>) -> (Vec<Joint>, Vec<Diagnostic>) {
    let setup = &project.book.page;
    let (mut found, mut wrong) = (vec![], vec![]);
    let read = if other.is_some() { None } else { beside(project, page) };
    let other = other.or(read.as_ref());
    for p in page.panels.iter().filter(|p| p.continues.is_some()) {
        match follow(project, page, p, other) {
            Ok(joint) => found.push(joint),
            Err((message, hint)) => {
                let values = [("continues".to_owned(), Value::Null)].into_iter().collect();
                wrong.push(
                    Diagnostic::new(Rule::SpreadBroken, &p.id, message, hint)
                        .fix(Edit::Set { target: p.id.clone(), values }),
                );
            }
        }
    }
    // 向かいのコマが、このページの絵の続きになっているもの。うまくつなげない理由は、向こうのページで知らせる
    let (Some(other), Some(edge)) = (other, binding(setup, page.number)) else { return (found, wrong) };
    for o in other.panels.iter().filter(|o| o.continues.is_some()) {
        let Ok(joint) = follow(project, other, o, Some(page)) else { continue };
        let shape = layout::panels(&with_edge(other, &o.id, joint.edge), setup, &mut vec![]).remove(&o.id);
        let Some(shape) = shape else { continue };
        found.push(Joint {
            panel: joint.other,
            page: other.number,
            other: o.id.clone(),
            continues: false,
            source: joint.source,
            edge,
            clip: halved(setup, edge, &shape.clip),
        });
    }
    (found, wrong)
}

/// 1つのコマの1つの辺を、断ち切りにした原稿
fn with_edge(page: &Page, panel: &str, edge: Edge) -> Page {
    let mut page = page.clone();
    for p in page.panels.iter_mut().filter(|p| p.id == panel && !p.bleed.contains(&edge)) {
        p.bleed.push(edge);
    }
    page
}

/// `edge` を谷間とするページから見た、向かいのコマの形。谷間で切る
fn halved(setup: &PageSetup, edge: Edge, shape: &Polygon) -> Polygon {
    let shape = moved(shape, offset(setup, edge));
    let [w, h] = setup.size;
    let fold = if edge == Edge::Right { [[w, 0.0], [w, h]] } else { [[0.0, h], [0.0, 0.0]] };
    // 谷間の、向こう側だけを残す
    shape.cut([fold[1], fold[0]], 0.0)
}

/// `p` が続ける、向かいのページのコマを探す。つなげなければ、理由と直し方
fn follow(project: &Project, page: &Page, p: &Panel, other: Option<&Page>) -> Result<Joint, (String, String)> {
    let setup = &project.book.page;
    let id = p.continues.as_deref().unwrap_or_default();
    let stop = tr!(
        "見開き連結を解除する場合は continues を削除し、別の画像を image に指定してください",
        "To stop continuing across the spread, remove continues and specify an image with image"
    );
    let (Some(number), Some(edge)) = (facing(setup, page.number), binding(setup, page.number)) else {
        return Err((
            trf!(
                "{}ページには見開きで向かい合うページがないため、画像を連結できません",
                "Page {} has no facing page, so the image cannot continue across the spread",
                page.number
            ),
            trf!(
                "見開きの組み合わせは作品設定の first_side で決まります。{stop}",
                "Spread pairing is controlled by first_side in the project settings. {stop}"
            ),
        ));
    };
    let Some(other) = other else {
        return Err((
            trf!(
                "向かいの{number}ページが存在しないか読み込めないため、画像を連結できません",
                "Facing page {number} does not exist or cannot be read, so the image cannot continue across the spread"
            ),
            stop.into(),
        ));
    };
    let source = other.panels.iter().find(|o| o.id == id);
    // 絵がまだなくても、描く内容が決まっていれば、1枚の絵としてつなぐ
    let ready = |s: &Panel| s.image.is_some() || s.art.is_some();
    let Some(source) = source.filter(|s| ready(s)) else {
        let drawn: Vec<_> = other.panels.iter().filter(|o| ready(o)).map(|o| o.id.as_str()).collect();
        let what = if source.is_some() {
            tr!("に画像が設定されていません", "has no image")
        } else {
            tr!("が見つかりません", "was not found")
        };
        let known = if drawn.is_empty() { tr!("なし", "none").into() } else { drawn.join(", ") };
        return Err((
            trf!(
                "continues で指定された向かいの{number}ページのコマ「{id}」{what}（画像のあるコマ: {known}）",
                "Panel \"{id}\" on facing page {number} (set in continues) {what} (panels with images: {known})"
            ),
            trf!(
                "continues に{number}ページの画像があるコマのIDを指定してください。{stop}",
                "Set continues to the ID of a panel with an image on page {number}. {stop}"
            ),
        ));
    };
    let first = page.panels.iter().find(|o| o.continues == p.continues);
    if let Some(first) = first.filter(|o| o.id != p.id) {
        return Err((
            trf!(
                "{number}ページの「{id}」は既にコマ「{}」と連結されています",
                "Panel \"{id}\" on page {number} is already continued by panel \"{}\"",
                first.id
            ),
            stop.into(),
        ));
    }
    let across = binding(setup, number).unwrap_or(edge);
    let side = |e: Edge| if e == Edge::Left { tr!("左", "left") } else { tr!("右", "right") };
    for (owner, panel, edge) in [(page, p, edge), (other, source, across)] {
        let rtl = setup.direction == Direction::Rtl;
        if panel.polygon.is_none() && !layout::outer_edges(&owner.layout.rows, &panel.id, rtl).contains(&edge) {
            return Err((
                trf!(
                    "{}ページの「{}」はのど側（{}端）に接していないため、見開きで連結できません",
                    "Panel \"{1}\" on page {0} does not touch the spine side ({2} edge) and cannot continue across the spread",
                    owner.number,
                    panel.id,
                    side(edge)
                ),
                trf!(
                    "段の中で{}端に配置されたコマを使用してください。{stop}",
                    "Use a panel at the {} edge of its row. {stop}",
                    side(edge)
                ),
            ));
        }
    }
    let shape = layout::panels(&with_edge(other, id, across), setup, &mut vec![]).remove(id);
    let clip = shape.map(|s| halved(setup, edge, &s.clip)).unwrap_or(Polygon(vec![]));
    Ok(Joint {
        panel: p.id.clone(),
        page: number,
        other: id.into(),
        continues: true,
        source: source.clone(),
        edge,
        clip,
    })
}

impl Joint {
    /// 2つのコマを合わせた範囲。`own` は、このページのコマの形
    pub fn whole(&self, own: &Polygon, width: f32) -> Polygon {
        let [l, t, r, b] = own.bounds();
        let (l, r) = if self.edge == Edge::Right { (l, r.min(width)) } else { (l.max(0.0), r) };
        let [ol, ot, or, ob] = self.clip.bounds();
        let [l, t, r, b] = [l.min(ol), t.min(ot), r.max(or), b.max(ob)];
        Polygon(vec![[l, t], [r, t], [r, b], [l, b]])
    }

    /// 2つのコマを合わせた形。谷間で食い違う所は、埋めて考える
    pub(crate) fn outline(&self, own: &Polygon, [width, height]: Point) -> Polygon {
        let fold = self.fold(width);
        let line = [[fold, 0.0], [fold, height]];
        let line = if self.edge == Edge::Right { line } else { [line[1], line[0]] };
        // 谷間の外へ延ばした所を除く
        let own = own.cut(line, 0.0);
        Polygon(layout::hull(&own.0.into_iter().chain(self.clip.0.iter().copied()).collect::<Vec<_>>()))
    }

    /// 範囲 [左, 上, 右, 下] が、2つのコマを合わせた所からはみ出していないか
    pub(crate) fn holds(&self, own: &Polygon, width: f32, [l, t, r, b]: [f32; 4]) -> bool {
        let here = |[x, _]: Point| if self.edge == Edge::Right { x <= width } else { x >= 0.0 };
        let inside = |p: Point| if here(p) { own.contains(p) } else { self.clip.contains(p) };
        [[l, t], [r, t], [r, b], [l, b]].into_iter().all(inside)
    }

    /// 谷間の横の位置
    pub(crate) fn fold(&self, width: f32) -> f32 {
        if self.edge == Edge::Right { width } else { 0.0 }
    }

    /// 谷間での、上の辺と下の辺の食い違い（mm）。正の値なら、このページのほうが下
    pub(crate) fn steps(&self, own: &PanelShape, width: f32) -> Option<[f32; 2]> {
        let fold = self.fold(width);
        let ends = |shape: &Polygon| ends_at(shape, fold);
        let (mine, other) = (ends(&own.clip)?, ends(&self.clip)?);
        let steps = [mine[0] - other[0], mine[1] - other[1]];
        steps.iter().any(|s| s.abs() > STEP).then_some(steps)
    }
}

/// 横の位置が `x` の縦の線が、形を通る範囲の上と下
pub(crate) fn ends_at(shape: &Polygon, x: f32) -> Option<[f32; 2]> {
    const NEAR: f32 = 0.01;
    let n = shape.0.len();
    let crossed = (0..n).flat_map(|i| {
        let (a, b) = (shape.0[i], shape.0[(i + 1) % n]);
        let (low, high) = (a[0].min(b[0]), a[0].max(b[0]));
        if x < low - NEAR || x > high + NEAR {
            vec![]
        } else if high - low < NEAR {
            vec![a[1], b[1]]
        } else {
            vec![layout::height_at([a, b], x.clamp(low, high))]
        }
    });
    let (top, bottom) = crossed.fold((f32::MAX, f32::MIN), |(t, b), y| (t.min(y), b.max(y)));
    (top <= bottom).then_some([top, bottom])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manuscript::parse_book;

    #[test]
    fn pages_face_each_other_as_in_a_book() {
        let setup = |more: &str| parse_book(&format!("schema = 1\n[page]\n{more}"), "b").unwrap().page;
        // 右から読む本は、1ページ目が左に1人で始まり、2（右）と3（左）が向かい合う
        let usual = setup("");
        assert_eq!([0, 1, 2, 3, 4, 5].map(|n| facing(&usual, n)), [None, None, Some(3), Some(2), Some(5), Some(4)]);
        assert_eq!((binding(&usual, 2), binding(&usual, 3)), (Some(Edge::Left), Some(Edge::Right)));
        let paired = setup("first_side = \"right\"");
        assert_eq!([1, 2, 3, 4].map(|n| facing(&paired, n)), [Some(2), Some(1), Some(4), Some(3)]);
        let ltr = setup("direction = \"ltr\"");
        assert_eq!([1, 2, 3].map(|n| facing(&ltr, n)), [None, Some(3), Some(2)]);
        assert_eq!(binding(&ltr, 2), Some(Edge::Right));
    }

    #[test]
    fn ends_are_measured_on_slanted_shapes() {
        let shape = Polygon(vec![[0.0, 0.0], [10.0, 2.0], [10.0, 8.0], [0.0, 10.0]]);
        assert_eq!(ends_at(&shape, 5.0), Some([1.0, 9.0]));
        assert_eq!(ends_at(&shape, 10.0), Some([2.0, 8.0]));
        assert_eq!(ends_at(&shape, 12.0), None);
    }
}
