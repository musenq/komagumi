//! ページの編集ロック。かけたページは、見るだけにする。

use komagumi_core::protect::set_locked;

use super::*;
use crate::look::section;

pub(super) const LOCKED: &str = "このページは編集ロック中です。直すときは、ロックを外します";
const ABOUT: &str = "仕上がったページを、誤って変えたり消したりしないようにします。AIも変えられなくなります";

/// 縮小したページの右下の鍵。押したら `true`
pub(super) fn badge(ui: &mut egui::Ui, page: u32, thumb: Rect, locked: bool) -> bool {
    let size = egui::Vec2::splat(24.0);
    let place = Rect::from_min_size(thumb.max - size, size);
    let about = if locked {
        "編集ロック中です。押すと外します".into()
    } else {
        format!("編集をロックします。{ABOUT}")
    };
    let response = ui.interact(place, egui::Id::unique(("lock", page)), egui::Sense::click());
    let (fill, color, code) = match (locked, response.hovered()) {
        (true, _) => (PICKED, Color32::WHITE, icons::LOCK),
        (false, true) => (Color32::WHITE, PICKED, icons::LOCK_OPEN),
        (false, false) => (Color32::from_white_alpha(225), Color32::DARK_GRAY, icons::LOCK_OPEN),
    };
    ui.painter().rect_filled(place, 4.0, fill);
    let text = egui::WidgetText::from(icon(code).color(color));
    let text = text.into_galley(ui, None, f32::INFINITY, egui::TextStyle::Button);
    ui.painter().galley(place.center() - text.size() / 2.0, text, color);
    response.on_hover_text(about).on_hover_cursor(CursorIcon::PointingHand).clicked()
}

impl Work {
    pub(super) fn locked(&self, page: u32) -> bool {
        self.pages.get(&page).and_then(|s| s.placed.as_ref()).is_some_and(|(_, page)| page.locked)
    }

    /// ロック中なら、そのことを知らせて `true`
    pub(super) fn refuse(&mut self, page: u32) -> bool {
        let locked = self.locked(page);
        if locked {
            self.notice = Some(if page == self.selected {
                LOCKED.into()
            } else {
                format!("{page}ページは編集ロック中なので、変えられません")
            });
        }
        locked
    }

    /// ロックをかけるか、外す
    pub(super) fn lock(&mut self, ctx: &egui::Context, number: u32, on: bool) {
        // 書きかけを保存してからかける。保存できなければ、かけない
        if !self.leave(ctx) {
            return;
        }
        (self.notice, self.told) = (None, None);
        let project = Project::open(&self.root).map_err(|e| e.to_string());
        match project.and_then(|p| set_locked(&p, number, on).map_err(|e| e.to_string())) {
            Ok(_) => {
                if let Some((_, page)) = self.pages.get_mut(&number).and_then(|s| s.placed.as_mut()) {
                    page.locked = on;
                }
            }
            Err(e) => self.notice = Some(e),
        }
        self.rescan(number);
    }

    /// 選んだあとで、ほかからロックされたら、選ぶのをやめる。保存していないセリフは残す
    pub(super) fn drop_hold(&mut self, ctx: &egui::Context) {
        let writing = self.editing.as_ref().is_some_and(|e| e.dirty() || e.problem.is_some());
        let held = self.editing.is_some() || self.cutting.is_some() || self.edge.is_some() || !self.group.1.is_empty();
        if held && !writing && self.locked(self.selected) {
            self.leave(ctx);
        }
    }

    /// ロック中のページの、右の欄
    pub(super) fn locked_form(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(icon(icons::LOCK).color(PICKED));
            ui.label(RichText::new(format!("{}ページ", self.selected)).strong());
            ui.label("編集ロック中");
        });
        ui.add_space(4.0);
        ui.label("仕上がったページとして、変えたり消したりできないようにしてあります。AIも変えられません。");
        ui.weak("書き出しと、ページの並べ替えはできます");
        ui.add_space(6.0);
        if ui.add(primary(icons::LOCK_OPEN, "ロックを外す")).clicked() {
            self.lock(ui.ctx(), self.selected, false);
        }
    }

    /// ロックをかけるボタン
    pub(super) fn lock_form(&mut self, ui: &mut egui::Ui) {
        section(ui, icons::LOCK, "編集ロック");
        if button(ui, icons::LOCK, "このページの編集をロックする").on_hover_text(ABOUT).clicked() {
            self.lock(ui.ctx(), self.selected, true);
        }
    }
}
