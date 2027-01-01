//! 線を引いてコマを切る操作と、コマ割りのひな形を選ぶ窓。

use komagumi_core::adjust::Cut;
use komagumi_core::templates;

use super::parts::Act;
use super::tools::message;
use super::*;
use crate::look::{button, icons};

/// ひな形の見本の幅と、横に並べる数
const THUMB: f32 = 84.0;
const ACROSS: usize = 7;
/// 押した所で切るときの、線の長さの半分（mm）。まっすぐな線にする
const SHORT: f32 = 10.0;

/// 線を引いてコマを切っている間
#[derive(Default)]
pub(super) struct Cutting {
    /// 引き始めた所（ページ上の位置）
    from: Option<[f32; 2]>,
}

/// 引いている線と、切ったあとの形
pub(super) struct Stroke {
    pub line: Line,
    pub cut: Option<Cut>,
}

/// `at` を通る、縦か横のまっすぐな線
pub(super) fn straight([x, y]: [f32; 2], upright: bool) -> Line {
    if upright { [[x, y - SHORT], [x, y + SHORT]] } else { [[x - SHORT, y], [x + SHORT, y]] }
}

impl Work {
    pub(super) fn start_cutting(&mut self, ctx: &egui::Context) {
        if self.leave(ctx) {
            self.told = None;
            self.cutting = Some(Cutting::default());
        }
    }

    /// 切っている間の案内。コマを隠さないよう、下の端に出す
    pub(super) fn cutting_guide(&mut self, ctx: &egui::Context, space: Rect) {
        if self.cutting.is_none() {
            return;
        }
        let area = egui::Area::new(egui::Id::unique("cutting")).order(egui::Order::Middle).constrain_to(space);
        let area = area.pivot(egui::Align2::CENTER_BOTTOM).fixed_pos(space.center_bottom() - vec2(0.0, 4.0));
        area.show(ctx, |ui| {
            ui.set_max_width((space.width() - 24.0).clamp(160.0, 520.0));
            let about = tr!(
                "コマの端から端へドラッグして線を引くと分割されます（Escで終了）",
                "Drag a line from one edge of a panel to another to split it (Esc to finish)"
            );
            if message(ui, icons::KNIFE, PICKED, about, Some(tr!("終了", "Done"))) {
                self.cutting = None;
            }
        });
    }

    /// 線を引き始める。切っている間でなければ `false`
    pub(super) fn press_blade(&mut self, from: [f32; 2]) -> bool {
        let Some(cutting) = &mut self.cutting else { return false };
        cutting.from = Some(from);
        true
    }

    /// 引いている線を求め、離したら切る
    pub(super) fn follow_blade(&mut self, ui: &egui::Ui) -> Option<Stroke> {
        let from = self.cutting.as_ref()?.from?;
        let (pos, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
        let to = on_page(self.view, pos?);
        let line = [from, to];
        let far = (to[0] - from[0]).hypot(to[1] - from[1]) * self.view.scaling >= SHAKE;
        let sheet = self.pages.get(&self.selected).and_then(|s| s.placed.as_ref()).map(|p| &p.0);
        let panel = sheet.filter(|_| far).and_then(|s| s.crossed(line)).map(str::to_owned);
        if down {
            let cut = panel.and_then(|id| sheet?.cut_panel(&id, line));
            return far.then_some(Stroke { line, cut });
        }
        self.cutting = Some(Cutting::default());
        if let Some(panel) = panel {
            self.act(ui.ctx(), Act::Cut(panel, line));
        }
        None
    }

    /// ひな形の窓
    pub(super) fn show_templates(&mut self, ctx: &egui::Context) {
        if !self.choosing {
            return;
        }
        let setup = self.book.as_ref().and_then(|b| b.setting.as_ref()).map(|s| s.book.page.clone());
        let filled = self.pages.get(&self.selected).and_then(|s| s.placed.as_ref()).map(|p| p.0.filled());
        let (Some(setup), Some(filled)) = (setup, filled) else {
            self.choosing = false;
            return;
        };
        let (mut close, mut chosen) = (false, None);
        let scale = THUMB / setup.size[0];
        let size = egui::Vec2::from(setup.size) * scale;
        let height = (ctx.content_rect().height() - 190.0).max(160.0);
        let shown = egui::Modal::new(egui::Id::unique("templates")).show(ctx, |ui| {
            ui.set_width((THUMB + 12.0) * ACROSS as f32 + 24.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(trf!("{}ページのコマ割りテンプレート", "Layout templates for page {}", self.selected)).strong().size(18.0));
                close = button(ui, icons::X, tr!("閉じる", "Close")).clicked();
            });
            ui.weak(
                tr!("クリックすると現在のコマを読む順に当てはめます。不足するコマは追加され、余った空のコマは削除されます", "Click a template to fit the current panels into it in reading order. Missing panels are added, and leftover empty panels are removed"),
            );
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let all = templates::all();
                    let numbered: Vec<_> = all.iter().enumerate().collect();
                    for group in numbered.chunk_by(|a, b| a.1.count == b.1.count) {
                        let count = group[0].1.count;
                        ui.add_space(4.0);
                        ui.strong(trf!("{count}コマ", "Panels: {count}"));
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
                            for (i, template) in group {
                                let able = count >= filled;
                                let sense = if able { egui::Sense::click() } else { egui::Sense::hover() };
                                let (rect, response) = ui.allocate_exact_size(size, sense);
                                let ink = if able { Color32::BLACK } else { Color32::LIGHT_GRAY };
                                let painter = ui.painter();
                                painter.rect_filled(rect, 0.0, Color32::WHITE);
                                let edge =
                                    if able && response.hovered() { (3.0, PICKED) } else { (1.0, Color32::GRAY) };
                                painter.rect_stroke(rect, 0.0, edge, egui::StrokeKind::Outside);
                                for (n, shape) in template.shapes(&setup).iter().enumerate() {
                                    let points =
                                        shape.0.iter().map(|p| rect.min + egui::Vec2::from(*p) * scale).collect();
                                    painter.add(egui::Shape::closed_line(points, (1.0, ink)));
                                    let middle = rect.min + egui::Vec2::from(shape.at([0.5, 0.5])) * scale;
                                    let font = egui::FontId::proportional(11.0);
                                    painter.text(middle, egui::Align2::CENTER_CENTER, n + 1, font, ink);
                                }
                                let response = response.on_hover_text(if able {
                                    template.name.to_owned()
                                } else {
                                    trf!("画像やフキダシの入ったコマが{filled}個あるため、{count}コマには変更できません", "Too few panels: {filled} panels already hold images or balloons, and this template has {count}"
                                    )
                                });
                                if able && response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    chosen = Some(*i);
                                }
                            }
                        });
                    }
                });
        });
        if let Some(at) = chosen {
            self.choosing = false;
            if self.leave(ctx) {
                self.act(ctx, Act::Template(at));
            }
        } else if close || shown.should_close() {
            self.choosing = false;
        }
    }
}
