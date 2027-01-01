//! 台本のセリフを、決めた行き先に入れる。

use serde_json::{Value, json};

use super::parts::add;
use super::{BalloonSpot, Sheet, pair, set};
use crate::check::read_before;
use crate::compose::measure;
use crate::edit::Edit;
use crate::font::Fonts;
use crate::manuscript::{Balloon, Language, Shape};
use crate::script::{Line, Spot};
use crate::{Error, Project, Result};

impl Sheet {
    /// 1ページ分のセリフを、行き先に入れる編集。なくなったコマやフキダシがあれば `None`
    pub fn pour(&self, project: &Project, lines: &[(&Line, &Spot)]) -> Result<Option<Vec<Edit>>> {
        let mut sheet = self.clone();
        let mut fonts = Fonts::default();
        // 書き換えて大きさの変わったフキダシを、足すものがよけられるようにする
        for (line, spot) in lines {
            let Some(id) = &spot.balloon else { continue };
            let Some(b) = self.page.balloons.iter().find(|b| b.id == *id) else { return Ok(None) };
            let shape = self.new_shape(b, line).unwrap_or(b.shape);
            let style = if b.style_by_shape { project.book.style_for(shape).into() } else { b.style.clone() };
            let mut b = Balloon { text: line.text.clone(), shape, style, ..b.clone() };
            if b.untranslated {
                // 訳すと、英語の組み方になる
                (b.untranslated, b.horizontal, b.size, b.wrap) = (false, true, None, None);
            }
            let radius = measure(project, &mut fonts, &b)?;
            if let Some(spot) = sheet.balloons.iter_mut().find(|b| b.id == *id) {
                (spot.radius, spot.rect) = (radius, around(spot.center, radius));
            }
        }
        let mut edits = vec![];
        for (line, spot) in lines {
            let edit = match &spot.balloon {
                Some(id) => self.rewrite(id, line),
                None => sheet.add_line(&spot.panel, line, measure(project, &mut fonts, &plain(project, line)?)?),
            };
            let Some(edit) = edit else { return Ok(None) };
            edits.push(edit);
        }
        Ok(Some(edits))
    }

    /// 台本の書き方に合わせて変える形。つないだものは、形を変えない
    fn new_shape(&self, b: &Balloon, line: &Line) -> Option<Shape> {
        let joined = b.connect_to.is_some() || self.balloons.iter().any(|o| o.connect_to.as_ref() == Some(&b.id));
        line.shape.filter(|shape| *shape != b.shape && !joined)
    }

    fn rewrite(&self, id: &str, line: &Line) -> Option<Edit> {
        let b = self.page.balloons.iter().find(|b| b.id == id)?;
        let mut values = vec![("text", json!(line.text))];
        if let Some(shape) = self.new_shape(b, line) {
            values.push(("shape", json!(shape.name())));
            if b.angle != 0.0 {
                values.push(("angle", Value::Null));
            }
        }
        Some(set(id, values))
    }

    /// 新しいフキダシを足す。続けて足すときに重ならないよう、置いた所を覚える
    fn add_line(&mut self, panel: &str, line: &Line, radius: [f32; 2]) -> Option<Edit> {
        let (id, order) = self.turn_in(panel);
        let at = self.clear_spot(panel, radius, line.shape != Some(Shape::None))?;
        let mut values = vec![("id", json!(id)), ("panel", json!(panel)), ("at", pair(at)), ("text", json!(line.text))];
        if let Some(shape) = line.shape {
            values.push(("shape", json!(shape.name())));
        }
        if let Some(name) = line.speaker.as_ref().filter(|name| self.faces_apart(panel, name)) {
            values.push(("tail_to", json!(name)));
        }
        let edit = add("balloon", &values, self.marker(order));
        let center = self.frame(panel)?.at(at);
        let rect = around(center, radius);
        let (first, panel, shape) = (id.clone(), panel.to_owned(), line.shape.unwrap_or(Shape::Ellipse));
        self.balloons.insert(
            order,
            BalloonSpot {
                id,
                panel,
                shape,
                center,
                radius,
                text: rect,
                rect,
                tip: None,
                connect_to: None,
                first,
                clip: None,
            },
        );
        Some(edit)
    }

    /// 大きさ `radius` のものを置いたときに、ほかのフキダシ、顔、コマの外と重なるのが一番少ない所。
    /// 描き文字は、読む順に縛られないので `reads` を偽にする
    fn clear_spot(&self, panel: &str, radius: [f32; 2], reads: bool) -> Option<[f32; 2]> {
        const ACROSS: [f32; 5] = [0.8, 0.65, 0.5, 0.35, 0.2];
        const DOWN: [f32; 5] = [0.2, 0.35, 0.5, 0.65, 0.8];
        /// 重なりの重さ。セリフを隠すのが一番悪い
        const FACE: f32 = 0.5;
        const OUTSIDE: f32 = 0.3;
        /// ほかのフキダシとの間（mm）
        const GAP: f32 = 1.5;
        /// これより小さい差なら、先に読む所を選ぶ（mm²）
        const SAME: f32 = 1.0;
        let spot = self.panel(panel)?;
        let before = self.balloons.iter().filter(|b| b.panel == panel && b.shape != Shape::None);
        let before: Vec<_> = before.map(|b| (b.center, b.radius)).collect();
        let bad = |at: [f32; 2]| {
            let rect = around(spot.frame.at(at), radius);
            let whole = (rect[2] - rect[0]) * (rect[3] - rect[1]);
            let apart = around(spot.frame.at(at), radius.map(|r| r + GAP));
            let balloons: f32 = self.balloons.iter().map(|b| shared(apart, b.rect)).sum();
            let faces: f32 = spot.keepout.iter().map(|k| shared(rect, *k)).sum();
            let outside = whole - shared(rect, spot.frame.bounds());
            // 前のセリフより先に読まれる所には、ほかに空きがなければ置く
            let early = reads && before.iter().any(|b| read_before((spot.frame.at(at), radius), *b, self.rtl));
            balloons + faces * FACE + outside * OUTSIDE + if early { whole * OUTSIDE } else { 0.0 }
        };
        let spots = DOWN.into_iter().flat_map(|y| ACROSS.map(|x| [if self.rtl { x } else { 1.0 - x }, y]));
        spots.reduce(|best, at| if bad(at) < bad(best) - SAME { at } else { best })
    }

    /// 話す人の名前の付いた範囲があり、ほかの人もいるか。1人だけなら、しっぽは要らない
    fn faces_apart(&self, panel: &str, name: &str) -> bool {
        let Some(panel) = self.page.panels.iter().find(|p| p.id == panel) else { return false };
        panel.keepouts().count() > 1 && panel.keepouts().filter(|k| k.label == name).count() == 1
    }
}

/// 足すフキダシ。位置は、まだ決めていない
fn plain(project: &Project, line: &Line) -> Result<Balloon> {
    let shape = line.shape.unwrap_or(Shape::Ellipse);
    let style = project.book.style_for(shape);
    let values =
        json!({ "id": "", "panel": "", "at": [0, 0], "text": line.text, "shape": shape.name(), "style": style });
    let read = serde_json::from_value::<Balloon>(values);
    let balloon = read.map_err(|e| Error::Invalid { path: tr!("台本", "script").into(), message: e.to_string() })?;
    Ok(Balloon { horizontal: project.book.language == Language::En, ..balloon })
}

fn around([x, y]: [f32; 2], [w, h]: [f32; 2]) -> [f32; 4] {
    [x - w, y - h, x + w, y + h]
}

/// 重なった広さ
fn shared(a: [f32; 4], b: [f32; 4]) -> f32 {
    (a[2].min(b[2]) - a[0].max(b[0])).max(0.0) * (a[3].min(b[3]) - a[1].max(b[1])).max(0.0)
}
