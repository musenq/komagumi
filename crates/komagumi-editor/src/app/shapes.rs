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
        section(ui, icons::POLYGON, tr!("形状・配置", "Shape and placement"));
        if let Some(points) = sheet.polygon(id) {
            ui.weak(
                tr!("ページ上で頂点ハンドルをドラッグすると変形でき、辺の中点をドラッグすると頂点を追加できます。枠線をドラッグすると全体を移動できます", "On the page, drag a corner to reshape the panel, the middle of a side to add a corner, or the border to move the whole panel"),
            );
            let held = self.previewing(id, "polygon").and_then(|v| {
                let point = |p: &serde_json::Value| Some([p[0].as_f64()? as f32, p[1].as_f64()? as f32]);
                v.as_array()?.iter().map(point).collect::<Option<Vec<_>>>()
            });
            let mut points = held.unwrap_or_else(|| points.to_vec());
            let (mut changed, mut gone) = (false, None);
            egui::CollapsingHeader::new(tr!("頂点座標を数値で指定", "Corner coordinates"))
                .id_salt(("corners", id))
                .show(ui, |ui| {
                    ui.weak(tr!(
                        "ページ左上を原点 (0, 0) とした座標です",
                        "Measured from the top left of the page (0, 0)"
                    ));
                    let few = points.len() <= 3;
                    for (i, [x, y]) in points.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(format!("{}　X", i + 1));
                            changed |= amount(ui, x, -30.0..=1300.0, 0.2, "mm");
                            ui.label("Y");
                            changed |= amount(ui, y, -30.0..=1300.0, 0.2, "mm");
                            let about = if few {
                                tr!("頂点は3点未満にできません", "A panel needs at least three corners")
                            } else {
                                tr!("この頂点を削除", "Delete this corner")
                            };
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
            let about = tr!(
                "最下部に新しい段を追加して、そこへ組み戻します",
                "Adds a new row at the bottom and puts the panel back there"
            );
            if button(ui, icons::LAYOUT, tr!("通常の段組みに戻す", "Put back into rows")).on_hover_text(about).clicked()
            {
                act = Some(Act::IntoRow(id.to_owned()));
            }
        } else {
            act = self.swap_form(ui, id);
            let about = tr!(
                "このページの全コマを見た目を保ったまま自由な多角形に変換します。\
                         変換後は境界線ドラッグや隣接コマ追加は使えなくなります（「元に戻す」で戻せます）",
                "Turns every panel on this page into a free polygon without changing how it looks. After that you can no longer drag shared borders or add adjoining panels (you can undo this)"
            );
            if button(ui, icons::POLYGON, tr!("自由変形（多角形）に変換", "Convert to free polygons"))
                .on_hover_text(about)
                .clicked()
            {
                act = Some(Act::FreePanels);
            }
        }
        if sheet.stacks() {
            ui.horizontal(|ui| {
                ui.label(tr!("重なり順", "Stacking")).on_hover_text(
                    tr!("コマどうしが重なる場合の前後関係を設定します（飛び出し画像は常にコマ枠より前面に描画されます）", "Which panel is in front where panels overlap (breakout images are always drawn in front of panel borders)"),
                );
                for (front, name) in [(true, tr!("最前面へ", "Bring to front")), (false, tr!("最背面へ", "Send to back"))] {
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
