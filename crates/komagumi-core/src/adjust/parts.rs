//! コマとフキダシを足す、消す。ほかのコマの大きさは、隣どうしで分け合って変えない。

use serde_json::{Map, Value, json};

use super::borders::number;
use super::{BalloonSpot, MIN_PANEL, PanelSpot, Sheet, pair, rows_at, set};
use crate::edit::{Edit, round};
use crate::layout::{Slot, outer_edges};
use crate::manuscript::{Balloon, Edge, HEADER, Panel, Row, WHOLE_PAGE};
use crate::templates::Template;

/// 足すフキダシを置く場所の候補。コマに対する割合で、読む順に合わせて右か左から試す
const ACROSS: [f32; 3] = [0.75, 0.25, 0.5];
const DOWN: [f32; 3] = [0.25, 0.5, 0.75];
/// ほかのフキダシの中心から、これだけ離れていれば置ける（mm）
const APART: f32 = 25.0;
/// 足したばかりのフキダシの半径の目安（mm）。顔などの見せたい範囲から、このぶん離す
const RADIUS: f32 = 13.0;

/// 段の下の境目についての項目
const BELOW: [&str; 2] = ["slant", "gap_below"];

/// 足すものと、そのID
#[derive(Debug, Clone, PartialEq)]
pub struct Added {
    pub id: String,
    pub edits: Vec<Edit>,
}

impl Sheet {
    /// まだ使っていないID
    pub(super) fn new_id(&self, prefix: &str) -> String {
        (1..).map(|n| format!("{prefix}{n}")).find(|id| !self.used(id)).unwrap_or_default()
    }

    /// もう使っているIDか。この言葉の版には出していないフキダシも数える
    pub(super) fn used(&self, id: &str) -> bool {
        self.panel(id).is_some() || self.balloon(id).is_some() || self.page.unseen.iter().any(|b| b.id == id)
    }

    /// 段の中の、コマのある所
    pub(super) fn place(&self, panel: &str) -> Option<&Slot> {
        self.slots.get(panel)
    }

    /// ページの外側に面していて、断ち切りにできる辺
    pub fn outer_edges(&self, panel: &str) -> Vec<Edge> {
        outer_edges(&self.page.layout.rows, panel, self.rtl)
    }

    /// 段を `rows` に変えると、外側に面さなくなる辺の断ち切りを外す編集
    pub(super) fn inner_bleeds(&self, rows: &Value) -> Vec<Edit> {
        let Some(after) = self.with_rows(rows).map(|p| p.layout.rows) else { return vec![] };
        let placed: Vec<_> = after.iter().flat_map(Row::ids).collect();
        let panels = self.panels.iter().filter(|p| placed.contains(&p.id.as_str()));
        let edits = panels.filter_map(|p| {
            let outer = outer_edges(&after, &p.id, self.rtl);
            p.bleed.iter().any(|e| !outer.contains(e)).then(|| bleed(p, |e| outer.contains(&e)))
        });
        edits.collect()
    }

    /// `panel` の隣にコマを足す。上と下なら新しい段にする。大きさは `panel`（か、その段）の半分をもらう。
    /// 分けると小さくなりすぎるときと、段組みを使わないコマでは `None`
    pub fn add_panel(&self, panel: &str, side: Edge) -> Option<Added> {
        let Slot { path, row: i, at, .. } = self.place(panel)?;
        let (i, at) = (*i, *at);
        let [l, t, r, b] = self.panel(panel)?.frame.bounds();
        let beside = matches!(side, Edge::Left | Edge::Right);
        if (if beside { r - l } else { b - t }) < MIN_PANEL * 3.0 {
            return None;
        }
        let id = self.new_id("p");
        let mut all = self.rows.clone();
        let rows = rows_at(&mut all, path)?;
        if beside {
            let n = rows[i]["panels"].as_array()?.len();
            let row = &mut rows[i];
            // 読む順で後ろに入れるか
            let later = (side == Edge::Left) == self.rtl;
            if n > 1 || row.get("widths").is_some() {
                let mut widths = widths(row, n)?;
                let half = json!(round(widths[at].as_f64()? as f32 / 2.0, 4));
                widths[at] = half.clone();
                widths.insert(at, half);
                row["widths"] = widths.into();
            }
            self.open_gap(row, at, json!(0))?;
            row["panels"].as_array_mut()?.insert(at + usize::from(later), json!(id));
        } else {
            let below = side == Edge::Bottom;
            let half = json!(round(rows[i]["height"].as_f64()? as f32 / 2.0, 4));
            rows[i]["height"] = half.clone();
            let mut row = json!({ "height": half, "panels": [id] });
            // 傾きと空白は、もとからある境目に残す
            for key in BELOW {
                if let Some(value) = rows[i].as_object_mut().filter(|_| below).and_then(|r| r.remove(key)) {
                    row[key] = value;
                }
            }
            rows.as_array_mut()?.insert(i + usize::from(below), row);
        }
        let bleeds = self.inner_bleeds(&all);
        let mut edits = vec![add("panel", &[("id", json!(id))], None), set("layout", [("rows", all)])];
        edits.extend(bleeds);
        Some(Added { id, edits })
    }

    /// 段の `at` 番目の次に、境目を増やす。空白は、書いていないときの値にする
    pub(super) fn open_gap(&self, row: &mut Value, at: usize, lean: Value) -> Option<()> {
        let usual = number(self.page.layout.gutter(&self.setup).panels, 4);
        for (key, usual, new) in [("lean", json!(0), lean), ("gap_between", usual.clone(), usual)] {
            let row = row.as_object_mut()?;
            let mut list = row.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
            let same = new.as_f64() == usual.as_f64();
            if list.len() <= at && same {
                continue;
            }
            list.resize(list.len().max(at), usual);
            list.insert(at, new);
            row.insert(key.into(), list.into());
        }
        Some(())
    }

    /// 絵かフキダシの入っているコマの数
    pub fn filled(&self) -> usize {
        self.page.panels.iter().filter(|p| !self.blank(&p.id)).count()
    }

    /// 絵も、描く内容も、フキダシも入っていない、消してよいコマか
    fn blank(&self, panel: &str) -> bool {
        let drawn = |p: &Panel| p.image.is_some() || p.art.is_some() || p.cutout.is_some();
        let used = |p: &Panel| drawn(p) || p.continues.is_some() || !p.keepout.is_empty();
        // ほかの言葉の版だけで使うフキダシも、消えては困るので数える
        let page = &self.page;
        let inside = |b: &Balloon| {
            let moved = b.en.as_ref().and_then(|en| en.panel.as_ref());
            b.panel == panel || moved.is_some_and(|to| to == panel)
        };
        !page.panels.iter().any(|p| p.id == panel && used(p)) && !page.balloons.iter().chain(&page.unseen).any(inside)
    }

    /// ひな形に入れるコマ。読む順
    fn in_order(&self) -> Vec<String> {
        match self.slots.is_empty() {
            // 段のないページでは、自由な形のコマを段に戻す
            true => self.page.panels.iter().map(|p| p.id.clone()).collect(),
            false => self.page.layout.rows.iter().flat_map(Row::ids).map(str::to_owned).collect(),
        }
    }

    /// ひな形に入れるコマのうち、中身があって消せないものの数。これより少ないコマのひな形は使えない
    pub fn kept(&self) -> usize {
        self.in_order().iter().filter(|id| !self.blank(id)).count()
    }

    /// 段のコマを、読む順にひな形へ入れる。足りなければ足し、余れば、中身のないものをあとから消す。
    /// 中身のあるコマが入りきらなければ `None`。重ねた自由な形のコマは、そのまま残す
    pub fn use_template(&self, template: &Template) -> Option<Vec<Edit>> {
        let (free, mut ids) = (self.slots.is_empty(), self.in_order());
        let mut gone = vec![];
        while ids.len() > template.count {
            gone.push(ids.remove(ids.iter().rposition(|id| self.blank(id))?));
        }
        let mut edits = vec![];
        if free {
            edits.extend(ids.iter().map(|id| set(id, [("polygon", Value::Null)])));
        }
        let used: Vec<_> = self.page.panels.iter().map(|p| &p.id).chain(self.balloons.iter().map(|b| &b.id)).collect();
        let mut names = (1..).map(|n| format!("p{n}")).filter(|id| !used.contains(&id));
        while ids.len() < template.count {
            let id = names.next()?;
            edits.push(add("panel", &[("id", json!(id))], None));
            ids.push(id);
        }
        let rows = template.rows(&ids);
        edits.extend(self.inner_bleeds(&rows));
        edits.push(set("layout", [("rows", rows)]));
        edits.extend(gone.into_iter().map(|target| Edit::Remove { target }));
        Some(edits)
    }

    /// コマを、中のフキダシと一緒に消す。空いた所は隣のコマ（段がなくなれば隣の段）に渡す。最後の1つは消せない
    pub fn remove_panel(&self, panel: &str) -> Option<Vec<Edit>> {
        self.panel(panel)?;
        if self.panels.len() < 2 {
            return None;
        }
        let remove = |id: &str| Edit::Remove { target: id.to_owned() };
        let gone: Vec<_> = self.balloons.iter().filter(|b| b.panel == panel).map(|b| b.id.as_str()).collect();
        let mut edits = self.disconnect(&gone);
        edits.extend(gone.iter().map(|id| remove(id)));
        if let Some(slot) = self.place(panel) {
            let (path, i, at) = (&slot.path, slot.row, slot.at);
            let mut all = self.rows.clone();
            let rows = rows_at(&mut all, path)?;
            let n = rows[i]["panels"].as_array()?.len();
            if n > 1 {
                let row = &mut rows[i];
                let mut widths = widths(row, n)?;
                give(&mut widths, at, |w| w)?;
                row["panels"].as_array_mut()?.remove(at);
                let row = row.as_object_mut()?;
                if n > 2 {
                    row.insert("widths".into(), widths.into());
                } else {
                    row.remove("widths");
                }
                for key in ["lean", "gap_between"] {
                    let Some(list) = row.get_mut(key).and_then(Value::as_array_mut) else { continue };
                    // 大きさを渡した相手との境目
                    let gone = at.saturating_sub(1);
                    if gone < list.len() {
                        list.remove(gone);
                    }
                    if list.is_empty() {
                        row.remove(key);
                    }
                }
                self.unfold(rows, i, slot.per_mm[1])?;
            } else {
                let rows = rows.as_array_mut()?;
                if rows.len() > 1 {
                    // 上の段が下へ広がるので、消える段の下の境目を引き継ぐ
                    if i > 0 && i + 1 < rows.len() {
                        for key in BELOW {
                            let value = rows[i].get(key).cloned();
                            let above = rows[i - 1].as_object_mut()?;
                            match value {
                                Some(value) => _ = above.insert(key.into(), value),
                                None => _ = above.remove(key),
                            }
                        }
                    }
                    give(rows, i, |r| &mut r["height"])?;
                } else {
                    rows.clear();
                }
            }
            flatten(&mut all, path)?;
            edits.push(set("layout", [("rows", all)]));
        }
        edits.push(remove(panel));
        Some(edits)
    }

    /// 段が、中を段に分けた1つの場所だけになったら、外の段に並べ直す。`per_mm` は、1mmぶんの外の `height`
    fn unfold(&self, rows: &mut Value, i: usize, per_mm: f32) -> Option<()> {
        let rows = rows.as_array_mut()?;
        let [cell] = rows[i]["panels"].as_array()?.as_slice() else { return Some(()) };
        let Some(mut inner) = cell.get("rows").and_then(Value::as_array).cloned().filter(|_| rows.len() > 1) else {
            return Some(());
        };
        let usual = self.page.layout.gutter(&self.setup).rows;
        let height = |row: &Value| row["height"].as_f64().map(|h| h as f32);
        let gap = |row: &Value| row.get("gap_below").and_then(Value::as_f64).map_or(usual, |g| g as f32);
        let gaps: f32 = inner[..inner.len() - 1].iter().map(gap).sum();
        let total: f32 = inner.iter().filter_map(height).sum();
        // 中の空白のぶんを除いた高さを、中の比で分ける
        let free = height(&rows[i])? - gaps * per_mm;
        for row in &mut inner {
            row["height"] = number(free * height(row)? / total, 4);
        }
        // 一番下の段の境目は、外の段のもの
        let last = inner.last_mut()?.as_object_mut()?;
        for key in BELOW {
            last.remove(key);
            if let Some(value) = rows[i].get(key) {
                last.insert(key.into(), value.clone());
            }
        }
        rows.splice(i..=i, inner);
        Some(())
    }

    /// `gone` が消えるか、つなげない形になるとき、残りのフキダシから、つなぐ指定を外す編集
    pub(super) fn disconnect(&self, gone: &[&str]) -> Vec<Edit> {
        let linked = |b: &&BalloonSpot| {
            !gone.contains(&b.id.as_str()) && b.connect_to.as_ref().is_some_and(|to| gone.contains(&to.as_str()))
        };
        self.balloons.iter().filter(linked).map(|b| set(&b.id, [("connect_to", Value::Null)])).collect()
    }

    /// フキダシを消す
    pub fn remove_balloon(&self, id: &str) -> Vec<Edit> {
        let mut edits = self.disconnect(&[id]);
        edits.push(Edit::Remove { target: id.to_owned() });
        edits
    }

    /// フキダシを、ほかとつながっていない1つにする
    pub fn separate(&self, id: &str) -> Vec<Edit> {
        let mut edits = self.disconnect(&[id]);
        if self.balloon(id).is_some_and(|b| b.connect_to.is_some()) {
            edits.push(set(id, [("connect_to", Value::Null)]));
        }
        edits
    }

    /// つなぐ相手に選べるフキダシ。書いた順。たどると自分に戻ってくるものは選べない
    pub fn partners(&self, id: &str) -> Vec<&str> {
        let leads_back = |b: &BalloonSpot| {
            let mut next = Some(b);
            for _ in 0..self.balloons.len() {
                match next {
                    Some(b) if b.id == id => return true,
                    Some(b) => next = b.connect_to.as_deref().and_then(|to| self.balloon(to)),
                    None => break,
                }
            }
            false
        };
        self.balloons.iter().filter(|b| b.shape.joins() && !leads_back(b)).map(|b| b.id.as_str()).collect()
    }

    /// 題名などの文字を、ページに直接足す。コマの上に空きがあれば、その中央に横書きで置く
    pub fn add_title(&self, text: &str) -> Option<Added> {
        /// 文字を置ける空きの高さと、紙の端から離す長さ（mm）
        const LEAST: f32 = 8.0;
        let height = self.whole.bounds()[3];
        let top = self.panels.iter().map(|p| p.clip.bounds()[1]).fold(height, f32::min);
        let y = if top >= LEAST { (top / 2.0).max(LEAST.min(top - 3.0)) } else { LEAST };
        let id = self.new_id("t");
        // コマの上を基準にすると、あとで余白や空きを変えても、間に収まったままになる
        let named = |name: &str| self.panels.iter().any(|p| p.id == name);
        let room = self.header.bounds()[3] >= LEAST && !named(HEADER);
        let (panel, area) = if room { (HEADER, &self.header) } else { (WHOLE_PAGE, &self.whole) };
        let values = [
            ("id", json!(id)),
            ("panel", json!(panel)),
            ("shape", json!("none")),
            ("horizontal", json!(true)),
            ("at", pair(area.ratio([(area.bounds()[0] + area.bounds()[2]) / 2.0, y]))),
            ("text", json!(text)),
        ];
        let before = self.balloons.first().map(|b| ("before", &b.id));
        Some(Added { edits: vec![add("balloon", &values, before)], id })
    }

    /// 読む順で何番目のコマか。段組みにないものは最後
    pub(super) fn rank(&self, panel: &str) -> usize {
        self.page.layout.rows.iter().flat_map(Row::ids).position(|id| id == panel).unwrap_or(usize::MAX)
    }

    /// コマの中で、ほかのフキダシと見せたい範囲から一番離れた所。`except` のフキダシは数えない
    pub(super) fn free_spot(&self, spot: &PanelSpot, except: Option<&str>) -> [f32; 2] {
        let frame = &spot.frame;
        let across = ACROSS.map(|x| if self.rtl { x } else { 1.0 - x });
        let near = |at: [f32; 2]| {
            let [x, y] = frame.at(at);
            let others = self.balloons.iter().filter(|b| except != Some(&b.id));
            let balloons = others.map(|b| (b.center[0] - x).hypot(b.center[1] - y));
            let keepouts = spot
                .keepout
                .iter()
                .map(|[l, t, r, b]| (x - x.clamp(*l, r.max(*l))).hypot(y - y.clamp(*t, b.max(*t))) + APART - RADIUS);
            balloons.chain(keepouts).fold(APART, f32::min)
        };
        let spots = DOWN.into_iter().flat_map(|y| across.map(|x| [x, y]));
        // 同じくらい空いているなら、先に読む所を選ぶ
        spots.reduce(|best, spot| if near(spot) > near(best) { spot } else { best }).unwrap_or([0.5, 0.5])
    }

    /// コマにフキダシを足す。ほかのフキダシと重なりにくい所に置き、読む順に合う場所に書く
    pub fn add_balloon(&self, panel: &str, text: &str) -> Option<Added> {
        let (id, order) = self.turn_in(panel);
        let at = self.free_spot(self.panel(panel)?, None);
        let values = [("id", json!(id)), ("panel", json!(panel)), ("at", pair(at)), ("text", json!(text))];
        Some(Added { edits: vec![add("balloon", &values, self.marker(order))], id })
    }

    /// コマに足すフキダシのIDと、読む順で何番目に入れるか
    pub(super) fn turn_in(&self, panel: &str) -> (String, usize) {
        let before = self.balloons.iter().rposition(|b| self.rank(&b.panel) <= self.rank(panel));
        (self.new_id("b"), before.map_or(0, |i| i + 1))
    }

    /// 読む順で `order` 番目に入れるときの、目印にするフキダシ
    pub(super) fn marker(&self, order: usize) -> Option<(&'static str, &String)> {
        match order.checked_sub(1) {
            Some(i) => self.balloons.get(i).map(|b| ("after", &b.id)),
            None => self.balloons.first().map(|b| ("before", &b.id)),
        }
    }
}

/// 書いてある幅の比。省略してあれば等分
pub(super) fn widths(row: &Value, count: usize) -> Option<Vec<Value>> {
    match row.get("widths") {
        Some(w) => w.as_array().filter(|w| w.len() == count).cloned(),
        None => Some(vec![json!(1); count]),
    }
}

/// `at` 番目を除き、その大きさを隣に渡す
fn give(list: &mut Vec<Value>, at: usize, size: impl Fn(&mut Value) -> &mut Value) -> Option<()> {
    let taken = size(list.get_mut(at)?).as_f64()?;
    list.remove(at);
    let next = size(list.get_mut(at.saturating_sub(1))?);
    *next = json!(round((next.as_f64()? + taken) as f32, 4));
    Some(())
}

/// 1つのコマだけが残った入れ子をなくす。`path` は、コマを消した所
fn flatten(rows: &mut Value, path: &[[usize; 2]]) -> Option<()> {
    let only = |rows: &Value| {
        let [row] = rows.as_array()?.as_slice() else { return None };
        let [cell] = row["panels"].as_array()?.as_slice() else { return None };
        Some(cell.clone())
    };
    match path.split_last() {
        Some(([row, at], above)) => {
            if let Some(cell) = only(rows_at(rows, path)?) {
                rows_at(rows, above)?[*row]["panels"][*at] = cell;
                flatten(rows, above)?;
            }
        }
        // ページに1つだけの場所が段に分かれていれば、それをページの段にする
        None => {
            if let Some(inner) = only(rows).and_then(|cell| cell.get("rows").cloned()) {
                *rows = inner;
            }
        }
    }
    Some(())
}

/// 断ち切りの辺のうち、`keep` のものだけを残す
pub(super) fn bleed(p: &PanelSpot, keep: impl Fn(Edge) -> bool) -> Edit {
    let kept: Vec<_> = p.bleed.iter().filter(|e| keep(**e)).map(|e| e.name()).collect();
    set(&p.id, [("bleed", if kept.is_empty() { Value::Null } else { json!(kept) })])
}

pub(super) fn add(kind: &str, values: &[(&str, Value)], place: Option<(&str, &String)>) -> Edit {
    let map: Map<String, Value> = values.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect();
    let (panel, balloon) = if kind == "panel" { (Some(map), None) } else { (None, Some(map)) };
    let at = |name| place.filter(|p| p.0 == name).map(|p| p.1.clone());
    Edit::Add { panel, balloon, before: at("before"), after: at("after") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::apply;
    use crate::manuscript::{Cell, Page, parse_book, parse_page};
    use crate::{Project, arrange};

    const PAGE: &str = r#"schema = 1
[layout]
rows = [
  { height = 3, panels = ["p1", "p2"], widths = [2, 1], slant = 8, lean = [6] },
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
text = "あ"
[[balloon]]
id = "b2"
panel = "p3"
at = [0.5, 0.5]
text = "い"
"#;

    fn read(source: &str) -> (Sheet, Page, Project) {
        let project = Project { root: ".".into(), book: parse_book("schema = 1", "b").unwrap() };
        let page = parse_page(source, "p", &project.book).unwrap();
        let a = arrange(&project, &page).unwrap();
        (Sheet::new(&a, &page, &project.book.page, source), page, project)
    }

    /// 編集して読み直し、段を `高さ[コマ:幅]` の形で返す
    fn rows(source: &str, edits: &[Edit]) -> (String, Page) {
        let page = read(&apply(source, edits).unwrap()).1;
        let row = |r: &crate::manuscript::Row| {
            let widths = r.widths.as_ref().map(|w| format!("{w:?}")).unwrap_or_default();
            format!("{}{}{widths}/{}{:?}", r.height, r.ids().join(","), r.slant, r.lean)
        };
        (page.layout.rows.iter().map(row).collect::<Vec<_>>().join(" "), page)
    }

    #[test]
    fn panels_are_added_on_the_side_that_was_asked() {
        let sheet = read(PAGE).0;
        for (panel, side, expected) in [
            // 右から読むので、左は後ろになる
            ("p1", Edge::Left, "3p1,p4,p2[1.0, 1.0, 1.0]/8[0.0, 6.0] 2p3/0[]"),
            ("p1", Edge::Right, "3p4,p1,p2[1.0, 1.0, 1.0]/8[0.0, 6.0] 2p3/0[]"),
            ("p2", Edge::Left, "3p1,p2,p4[2.0, 0.5, 0.5]/8[6.0] 2p3/0[]"),
            ("p3", Edge::Right, "3p1,p2[2.0, 1.0]/8[6.0] 2p4,p3/0[]"),
            ("p2", Edge::Bottom, "1.5p1,p2[2.0, 1.0]/0[6.0] 1.5p4/8[] 2p3/0[]"),
            ("p3", Edge::Top, "3p1,p2[2.0, 1.0]/8[6.0] 1p4/0[] 1p3/0[]"),
        ] {
            let added = sheet.add_panel(panel, side).unwrap();
            assert_eq!(added.id, "p4");
            assert_eq!(rows(PAGE, &added.edits).0, expected, "{panel} {side:?}");
        }
    }

    #[test]
    fn bleed_is_kept_only_on_outer_edges() {
        let sheet = read(PAGE).0;
        assert_eq!(sheet.outer_edges("p1"), [Edge::Top, Edge::Right]);
        assert_eq!(sheet.outer_edges("p2"), [Edge::Top, Edge::Left]);
        assert_eq!(sheet.outer_edges("p3"), [Edge::Bottom, Edge::Right, Edge::Left]);
        for (panel, side) in [("p2", Edge::Top), ("p1", Edge::Right), ("p3", Edge::Bottom)] {
            let source = apply(PAGE, &sheet.add_panel(panel, side).unwrap().edits).unwrap();
            let (_, page, project) = read(&source);
            let found = arrange(&project, &page).unwrap().diagnostics;
            assert!(found.iter().all(|d| d.rule != crate::diagnostic::Rule::BleedInner), "{found:?}");
        }
    }

    #[test]
    fn a_title_goes_above_the_panels_and_can_be_dragged() {
        use crate::adjust::Grip;
        let roomy = PAGE.replace("bleed = [\"top\", \"right\"]\n", "").replace("[layout]", "[layout]\ntop = 10");
        for source in [roomy.as_str(), PAGE] {
            let added = read(source).0.add_title("題名").unwrap();
            assert_eq!(added.id, "t1");
            let titled = apply(source, &added.edits).unwrap();
            let (sheet, page, project) = read(&titled);
            assert_eq!((page.balloons[0].id.as_str(), page.balloons[0].panel.as_str()), ("t1", "header"));
            let found = arrange(&project, &page).unwrap().diagnostics;
            assert!(found.is_empty(), "{found:?}");
            // 幅は余白を除いた156mm、高さは上の余白と空きの合計
            let high = 14.0 + page.layout.top;
            let drag = sheet.drag(&Grip::Balloon("t1".into()), [0.0, 0.0], [15.6, high / 10.0]).unwrap();
            let moved = read(&apply(&titled, &drag.edits).unwrap()).1.balloons[0].at;
            let from = page.balloons[0].at;
            assert!((moved[0] - from[0] - 0.1).abs() < 0.002 && (moved[1] - from[1] - 0.1).abs() < 0.002);
        }
    }

    #[test]
    fn removed_panel_gives_its_space_to_the_next() {
        let sheet = read(PAGE).0;
        let (left, page) = rows(PAGE, &sheet.remove_panel("p1").unwrap());
        assert_eq!(left, "3p2/8[] 2p3/0[]");
        // 中のフキダシも消える
        assert_eq!(page.balloons.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["b2"]);
        assert_eq!(rows(PAGE, &sheet.remove_panel("p3").unwrap()).0, "5p1,p2[2.0, 1.0]/8[6.0]");
        // 足してから消すと、元の大きさに戻る
        let added = sheet.add_panel("p1", Edge::Left).unwrap();
        let source = apply(PAGE, &added.edits).unwrap();
        let back = read(&source).0.remove_panel(&added.id).unwrap();
        assert_eq!(rows(&source, &back).0, rows(PAGE, &[]).0);
        // 段を足してから消しても、下の境目の傾きと空白が残る
        let spaced = PAGE.replace("slant = 8,", "slant = 8, gap_below = 12, gap_between = [0],");
        let sheet = read(&spaced).0;
        for (side, gaps) in [(Edge::Left, "[3.0, 0.0]"), (Edge::Right, "[3.0, 0.0]"), (Edge::Bottom, "[]")] {
            let added = sheet.add_panel("p1", side).unwrap();
            let source = apply(&spaced, &added.edits).unwrap();
            let (sheet, page, _) = read(&source);
            let new = page.layout.rows.iter().find(|r| r.ids().contains(&added.id.as_str())).unwrap();
            assert_eq!((new.gap_below, format!("{:?}", new.gap_between)), (Some(12.0), gaps.into()), "{side:?}");
            let page = rows(&source, &sheet.remove_panel(&added.id).unwrap()).1;
            let row = &page.layout.rows[0];
            assert_eq!((row.slant, row.gap_below, &row.gap_between[..]), (8.0, Some(12.0), &[0.0][..]), "{side:?}");
        }
        // 最後の1つは消せない
        let one = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"p1\"] }]\n[[panel]]\nid = \"p1\"\n";
        assert_eq!(read(one).0.remove_panel("p1"), None);
    }

    #[test]
    fn joined_balloons_are_separated_when_one_goes_away() {
        let source = PAGE.replace("text = \"い\"", "text = \"い\"\nconnect_to = \"b1\"");
        let sheet = read(&source).0;
        let left = |edits: &[Edit]| {
            let page = rows(&source, edits).1;
            page.balloons.iter().map(|b| (b.id.clone(), b.connect_to.clone())).collect::<Vec<_>>()
        };
        assert_eq!(left(&sheet.remove_balloon("b1")), [("b2".into(), None)]);
        assert_eq!(left(&sheet.remove_balloon("b2")), [("b1".into(), None)]);
        assert_eq!(left(&sheet.remove_panel("p1").unwrap()), [("b2".into(), None)]);
        for id in ["b1", "b2"] {
            assert_eq!(left(&sheet.separate(id)), [("b1".into(), None), ("b2".into(), None)], "{id}");
        }
        // 輪になる相手は選べない
        assert!(sheet.partners("b1").is_empty());
        assert_eq!(sheet.partners("b2"), ["b1"]);
    }

    #[test]
    fn balloon_is_added_in_reading_order_and_apart_from_others() {
        let sheet = read(PAGE).0;
        for (panel, order) in [("p1", ["b1", "b3", "b2"]), ("p2", ["b1", "b3", "b2"]), ("p3", ["b1", "b2", "b3"])] {
            let added = sheet.add_balloon(panel, "セリフ").unwrap();
            let page = rows(PAGE, &added.edits).1;
            assert_eq!(page.balloons.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), order, "{panel}");
            let new = page.balloons.iter().find(|b| b.id == added.id).unwrap();
            assert_eq!((new.panel.as_str(), new.text.as_str()), (panel, "セリフ"));
            assert_ne!(new.at, [0.5, 0.5]);
        }
        // 見せたい範囲（コマの上半分）も避ける
        let mut shown = sheet.clone();
        let [l, t, r, b] = shown.panels[0].frame.bounds();
        shown.panels[0].keepout = vec![[l, t, r, (t + b) / 2.0]];
        assert_eq!(rows(PAGE, &shown.add_balloon("p1", "え").unwrap().edits).1.balloons[1].at, [0.75, 0.75]);
        // b1 のある右上は避ける
        let at = rows(PAGE, &sheet.add_balloon("p1", "え").unwrap().edits).1.balloons[1].at;
        assert_eq!(at, [0.25, 0.25]);
    }

    /// 右に縦長のコマ、左に2つを積んだページ
    const TALL: &str = r#"schema = 1
[layout]
rows = [
  { height = 2, panels = ["p1", { rows = [{ height = 1, panels = ["p2"] }, { height = 2, panels = ["p3"] }] }], slant = 8 },
  { height = 1, panels = ["p4"] },
]
[[panel]]
id = "p1"
bleed = ["top", "right"]
[[panel]]
id = "p2"
bleed = ["top", "left"]
[[panel]]
id = "p3"
[[panel]]
id = "p4"
"#;

    /// 段を、入れ子はかっこで囲んで返す
    fn nest(rows: &[Row]) -> String {
        let cell = |c: &Cell| match c {
            Cell::Panel(id) => id.clone(),
            Cell::Rows(stack) => format!("({})", nest(&stack.rows)),
        };
        let row = |r: &Row| format!("{}:{}", r.height, r.panels.iter().map(cell).collect::<Vec<_>>().join(","));
        rows.iter().map(row).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn stacked_panels_are_added_removed_and_swapped() {
        let sheet = read(TALL).0;
        let after = |edits: Option<Vec<Edit>>| {
            let source = apply(TALL, &edits.unwrap()).unwrap();
            let (_, page, project) = read(&source);
            let found = arrange(&project, &page).unwrap().diagnostics;
            assert!(found.is_empty(), "{found:?}\n{source}");
            (nest(&page.layout.rows), source)
        };
        assert_eq!(sheet.outer_edges("p3"), [Edge::Left]);
        for (panel, side, expected) in [
            ("p1", Edge::Left, "2:p1,p5,(1:p2 2:p3) 1:p4"),
            ("p2", Edge::Right, "2:p1,(1:p5,p2 2:p3) 1:p4"),
            ("p3", Edge::Bottom, "2:p1,(1:p2 1:p3 1:p5) 1:p4"),
            ("p1", Edge::Top, "1:p5 1:p1,(1:p2 2:p3) 1:p4"),
        ] {
            assert_eq!(after(sheet.add_panel(panel, side).map(|a| a.edits)).0, expected, "{panel} {side:?}");
        }
        for (panel, expected) in [
            ("p2", "2:p1,p3 1:p4"),
            ("p3", "2:p1,p2 1:p4"),
            ("p4", "3:p1,(1:p2 2:p3)"),
            ("p1", "0.6398:p2 1.2795:p3 1:p4"),
        ] {
            let (rows, source) = after(sheet.remove_panel(panel));
            assert_eq!(rows, expected, "{panel}");
            // 段の下の境目は、そのまま残る
            assert!(panel == "p4" || source.contains("slant = 8"), "{source}");
        }
        for (panel, side, expected) in [
            ("p1", Edge::Left, Some("p3")),
            ("p2", Edge::Right, Some("p1")),
            ("p2", Edge::Bottom, Some("p3")),
            ("p3", Edge::Bottom, Some("p4")),
            ("p3", Edge::Left, None),
            ("p2", Edge::Top, None),
        ] {
            assert_eq!(sheet.neighbor(panel, side), expected, "{panel} {side:?}");
        }
        assert_eq!(after(sheet.swap("p2", Edge::Right)).0, "2:p2,(1:p1 2:p3) 1:p4");
        let renamed = after(sheet.rename("p3", "tall").ok()).0;
        assert_eq!(renamed, "2:p1,(1:p2 2:tall) 1:p4");
    }

    #[test]
    fn borders_of_stacked_panels_can_be_moved() {
        use crate::adjust::Grip;
        let sheet = read(TALL).0;
        let inner = sheet.borders.iter().find(|b| !b.place.path.is_empty()).unwrap().clone();
        assert_eq!(sheet.beside(&inner.place), Some([vec!["p2"], vec!["p3"]]));
        let middle = [0, 1].map(|i| (inner.line[0][i] + inner.line[1][i]) / 2.0);
        assert_eq!(sheet.grab(middle, 1.0, None, None), Some(Grip::Border(inner.clone())));
        let drag = sheet.drag(&Grip::Border(inner.clone()), middle, [middle[0], middle[1] + 10.0]).unwrap();
        let (moved, page, _) = read(&apply(TALL, &drag.edits).unwrap());
        assert!((moved.border(&inner.place).unwrap().line[0][1] - inner.line[0][1] - 10.0).abs() < 0.2);
        assert_eq!(page.layout.rows[0].height, 2.0);
        for edit in [sheet.tilt_border(&inner.place, 5.0), sheet.space_border(&inner.place, 0.0)] {
            let source = apply(TALL, &[edit.unwrap()]).unwrap();
            let expected = ["[\"p2\"], slant = 5 }", "[\"p2\"], gap_below = 0 }"];
            assert!(expected.iter().any(|e| source.contains(e)), "{source}");
        }
    }
}
