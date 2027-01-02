//! 1枚の絵を、見開きの2ページに続ける。

use serde_json::{Value, json};

use super::{PanelSpot, Sheet, set};
use crate::edit::Edit;
use crate::layout::{Line, Place, height_at, plan};
use crate::manuscript::Edge;
use crate::spread::{Joint, binding};

/// これより小さい食い違いは、そろっているとみなす（mm）
const SAME: f32 = 0.05;

/// 高さをそろえる辺
#[derive(Clone, Copy, PartialEq)]
enum Level {
    Upper,
    Lower,
}

impl Sheet {
    /// コマの絵がつながっている、向かいのページのコマ
    pub fn joint(&self, panel: &str) -> Option<&Joint> {
        self.panel(panel)?.joint.as_ref()
    }

    /// コマの絵を、向かいのページへ続けられる所にあるか
    pub fn can_join(&self, panel: &str) -> bool {
        let drawn = |p: &PanelSpot| p.fit.is_some() || p.waiting;
        self.panel(panel).is_some_and(|p| drawn(p) && p.joint.is_none() && self.beside_fold(p))
    }

    /// とじる側の端にある、段のコマか
    fn beside_fold(&self, p: &PanelSpot) -> bool {
        binding(&self.setup, self.page.number).is_some_and(|edge| self.outer_edges(&p.id).contains(&edge))
    }

    /// 谷間の横の位置
    fn fold(&self) -> Option<f32> {
        Some(if binding(&self.setup, self.page.number)? == Edge::Right { self.setup.size[0] } else { 0.0 })
    }

    /// 向かいのページ `owner` の `panel` の絵の続きを、このページに描く。隣り合うコマを選び、段の高さもそろえる。
    /// 続きを描くコマのIDと編集を返す
    pub fn join(&self, owner: &Self, panel: &str) -> Option<(String, Vec<Edit>)> {
        let from = owner.panel(panel).filter(|_| owner.can_join(panel))?;
        let [_, top, _, bottom] = from.frame.bounds();
        let shared = |p: &PanelSpot| {
            let [_, t, _, b] = p.frame.bounds();
            b.min(bottom) - t.max(top)
        };
        let beside = self.panels.iter().filter(|p| self.beside_fold(p));
        let target = beside.max_by(|a, b| shared(a).total_cmp(&shared(b)))?;

        let mut edits = vec![];
        if let (Some(slot), Some(fold)) = (owner.slots.get(panel), owner.fold()) {
            let wanted = [slot.lines[0], slot.lines[1]].map(|line| (height_at(line, fold), slope(line)));
            let rows = self.leveled(&target.id, wanted);
            if rows != self.rows {
                edits.push(set("layout", [("rows", rows)]));
            }
        }
        // 今の絵の顔を指すしっぽは、先の位置を残す
        let faces = self.page.panels.iter().find(|p| p.id == target.id).map(|p| &p.keepout);
        edits.extend(faces.into_iter().flatten().flat_map(|k| self.pin_tails(&target.id, &k.label)));
        // 外側の断ち切りも、向かいのコマにそろえる
        let mirrored = |e: &Edge| match e {
            Edge::Left => Edge::Right,
            Edge::Right => Edge::Left,
            e => *e,
        };
        let (fold, outer) = (binding(&self.setup, self.page.number), self.outer_edges(&target.id));
        let bleed = from.bleed.iter().map(mirrored).filter(|e| outer.contains(e) && Some(*e) != fold);
        let bleed: Vec<_> = bleed.map(Edge::name).collect();
        edits.push(set(
            &target.id,
            [
                ("continues", json!(panel)),
                ("image", Value::Null),
                ("art", Value::Null),
                ("focus", Value::Null),
                ("zoom", Value::Null),
                ("flip", Value::Null),
                ("keepout", Value::Null),
                ("bleed", if bleed.is_empty() { Value::Null } else { json!(bleed) }),
            ],
        ));
        Some((target.id.clone(), edits))
    }

    /// コマの上と下の辺を、谷間で `wanted`（高さと傾き）にそろえた段。動かせない辺は、そのままにする
    fn leveled(&self, panel: &str, wanted: [(f32, f32); 2]) -> Value {
        let mut sheet = self.clone();
        for (level, (height, slope)) in [Level::Upper, Level::Lower].into_iter().zip(wanted) {
            if let Some(next) = sheet.level(panel, level, height, slope) {
                sheet = next;
            }
        }
        sheet.rows
    }

    fn level(&self, panel: &str, level: Level, height: f32, wanted: f32) -> Option<Self> {
        let place = self.border_of(panel, level)?;
        let fold = self.fold()?;
        let line = |sheet: &Self| sheet.slots.get(panel).map(|s| s.lines[usize::from(level == Level::Lower)]);
        let mut sheet = self.clone();
        let border = sheet.border(&place)?;
        if (slope(line(&sheet)?) - wanted).abs() * border.span > SAME {
            sheet = sheet.with_edit(&sheet.tilt_border(&place, -wanted * border.span)?)?;
        }
        let by = height - height_at(line(&sheet)?, fold);
        if by.abs() > SAME {
            sheet = sheet.with_edit(&sheet.move_border(sheet.border(&place)?, [0.0, by])?.edits[0])?;
        }
        Some(sheet)
    }

    /// コマの上か下の辺を決めている、段の境界。ページの端の辺にはない
    fn border_of(&self, panel: &str, level: Level) -> Option<Place> {
        let slot = self.place(panel)?;
        let (mut path, mut row) = (slot.path.as_slice(), slot.row);
        loop {
            let last = self.page.layout.rows_at(path)?.len() - 1;
            match level {
                Level::Upper if row > 0 => return Some(Place { path: path.to_vec(), row: row - 1, between: None }),
                Level::Lower if row < last => return Some(Place { path: path.to_vec(), row, between: None }),
                _ => {
                    let ([outer, _], above) = path.split_last()?;
                    (path, row) = (above, *outer);
                }
            }
        }
    }

    /// 段だけを変えたあとの配置
    fn with_edit(&self, edit: &Edit) -> Option<Self> {
        let Edit::Set { values, .. } = edit else { return None };
        let rows = values.get("rows")?;
        let page = self.with_rows(rows)?;
        let plan = plan(&page, &self.setup);
        Some(Self { page, rows: rows.clone(), borders: plan.borders, slots: plan.slots, ..self.clone() })
    }
}

fn slope([a, b]: Line) -> f32 {
    (b[1] - a[1]) / (b[0] - a[0])
}
