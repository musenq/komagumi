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
        section(ui, icons::POLYGON, "形状・配置");
        if let Some(points) = sheet.polygon(id) {
            ui.weak(
                "ページ上で頂点ハンドルをドラッグすると変形でき、辺の中点をドラッグすると頂点を追加できます。枠線をドラッグすると全体を移動できます",
            );
            let held = self.previewing(id, "polygon").and_then(|v| {
                let point = |p: &serde_json::Value| Some([p[0].as_f64()? as f32, p[1].as_f64()? as f32]);
                v.as_array()?.iter().map(point).collect::<Option<Vec<_>>>()
            });
            let mut points = held.unwrap_or_else(|| points.to_vec());
            let (mut changed, mut gone) = (false, None);
            egui::CollapsingHeader::new("頂点座標を数値で指定").id_salt(("corners", id)).show(ui, |ui| {
                ui.weak("ページ左上を原点 (0, 0) とした座標です");
                let few = points.len() <= 3;
                for (i, [x, y]) in points.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("{}　X", i + 1));
                        changed |= amount(ui, x, -30.0..=1300.0, 0.2, "mm");
                        ui.label("Y");
                        changed |= amount(ui, y, -30.0..=1300.0, 0.2, "mm");
                        let about = if few { "頂点は3点未満にできません" } else { "この頂点を削除" };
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
            let about = "最下部に新しい段を追加して、そこへ組み戻します";
            if button(ui, icons::LAYOUT, "通常の段組みに戻す").on_hover_text(about).clicked() {
                act = Some(Act::IntoRow(id.to_owned()));
            }
        } else {
            act = self.swap_form(ui, id);
            let about = "このページの全コマを見た目を保ったまま自由な多角形に変換します。\
                         変換後は境界線ドラッグや隣接コマ追加は使えなくなります（「元に戻す」で戻せます）";
            if button(ui, icons::POLYGON, "自由変形（多角形）に変換").on_hover_text(about).clicked() {
                act = Some(Act::FreePanels);
            }
        }
        if sheet.stacks() {
            ui.horizontal(|ui| {
                ui.label("重なり順").on_hover_text(
                    "コマどうしが重なる場合の前後関係を設定します（飛び出し画像は常にコマ枠より前面に描画されます）",
                );
                for (front, name) in [(true, "最前面へ"), (false, "最背面へ")] {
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
