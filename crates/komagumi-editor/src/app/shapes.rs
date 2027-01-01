//! コマを自由な形にする。角を動かす、足す、消す。重なる順。

use super::parts::amount;
use super::*;
use crate::look::{button, section, tool};

impl Work {
    /// コマの形の欄。すぐ使う変更と、確かめている途中の変更
    pub(super) fn shape_form(&self, ui: &mut egui::Ui, id: &str) -> (Option<Act>, Option<Edit>) {
        let Some((sheet, _)) = self.pages.get(&self.selected).and_then(|s| s.placed.as_ref()) else {
            return (None, None);
        };
        let (mut act, mut edit) = (None, None);
        section(ui, icons::POLYGON, "形と場所");
        if let Some(points) = sheet.polygon(id) {
            ui.weak(
                "ページの上で、角の丸い印をドラッグすると形が変わり、辺の途中の小さい印をドラッグすると角が増えます。線をドラッグすると、全体が動きます",
            );
            let held = self.previewing(id, "polygon").and_then(|v| {
                let point = |p: &serde_json::Value| Some([p[0].as_f64()? as f32, p[1].as_f64()? as f32]);
                v.as_array()?.iter().map(point).collect::<Option<Vec<_>>>()
            });
            let mut points = held.unwrap_or_else(|| points.to_vec());
            let (mut changed, mut gone) = (false, None);
            egui::CollapsingHeader::new("角の位置を数で決める").id_salt(("corners", id)).show(ui, |ui| {
                ui.weak("紙の左上からの長さです");
                let few = points.len() <= 3;
                for (i, [x, y]) in points.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("{}　横", i + 1));
                        changed |= amount(ui, x, -30.0..=1300.0, 0.2, "mm");
                        ui.label("縦");
                        changed |= amount(ui, y, -30.0..=1300.0, 0.2, "mm");
                        let about = if few { "角は3つより減らせません" } else { "この角を消します" };
                        if tool(ui, icons::TRASH, about, !few).clicked() {
                            gone = Some(i);
                        }
                    });
                }
            });
            if let Some(i) = gone {
                points.remove(i);
                act = Some(Act::Shape(id.to_owned(), points));
            } else if changed {
                edit = sheet.shape_panel(id, &points);
            }
            let about = "一番下に段を足して、そこに入れます";
            if button(ui, icons::LAYOUT, "段組みに戻す").on_hover_text(about).clicked() {
                act = Some(Act::IntoRow(id.to_owned()));
            }
        } else {
            act = self.swap_form(ui, id);
            let about = "このページのコマを全部、見た目を変えずに、角を動かせる形にします。\
                         そのあとは、コマの境界のドラッグと、隣にコマを足すことは使えません。「元に戻す」で戻せます";
            if button(ui, icons::POLYGON, "角を動かせる形にする").on_hover_text(about).clicked() {
                act = Some(Act::FreePanels);
            }
        }
        if sheet.stacks() {
            ui.horizontal(|ui| {
                ui.label("重なり").on_hover_text(
                    "コマどうしが重なる所で、どちらを手前にするかです。飛び出した人物は、いつもコマより手前に出ます",
                );
                for (front, name) in [(true, "一番手前へ"), (false, "一番奥へ")] {
                    let usable = sheet.stack(id, front).is_some();
                    if ui.add_enabled(usable, egui::Button::new(name)).clicked() {
                        act = Some(Act::Stack(id.to_owned(), front));
                    }
                }
            });
        }
        (act, edit)
    }

    /// 選んだ自由な形のコマの角。動かしている間は、動かした先
    pub(super) fn outline(&self) -> Option<Vec<[f32; 2]>> {
        let id = self.picked_id()?;
        if let Some(m) = self.moving.as_ref().filter(|m| m.page == self.selected)
            && let (Some((grip, _)), Some(drag)) = (&m.held, &m.drag)
        {
            match grip {
                Grip::Vertex(panel, at, new) if panel == id => return m.sheet.bent(id, *at, *new, drag.by),
                Grip::Outline(panel) if panel == id => return m.sheet.moved_shape(id, drag.by),
                _ => {}
            }
        }
        let state = self.pages.get(&self.selected).filter(|s| !s.stale)?;
        state.placed.as_ref()?.0.polygon(id).map(<[_]>::to_vec)
    }
}
