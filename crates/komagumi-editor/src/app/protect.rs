//! ページの編集ロック。かけたページは、見るだけにする。

use komagumi_core::protect::set_locked;

use super::*;
use crate::look::section;

pub(super) fn locked_note() -> &'static str {
    tr!("このページは編集ロック中です。編集するにはロックを解除してください", "This page is locked. Unlock it to edit")
}

fn about_lock() -> &'static str {
    tr!(
        "完成済みページの誤編集や削除を防ぎます（AIによる変更もブロックされます）",
        "Protects a finished page from accidental edits and deletion (AI edits are blocked too)"
    )
}

/// 縮小したページの右下の鍵。押したら `true`
pub(super) fn badge(ui: &mut egui::Ui, page: u32, thumb: Rect, locked: bool) -> bool {
    let size = egui::Vec2::splat(24.0);
    let place = Rect::from_min_size(thumb.max - size, size);
    let about = if locked {
        tr!("編集ロック中（クリックで解除）", "Locked (click to unlock)").into()
    } else {
        trf!("編集をロック：{}", "Lock this page: {}", about_lock())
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
                locked_note().into()
            } else {
                trf!("{page}ページは編集ロック中のため変更できません", "Page {page} is locked and cannot be changed")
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
            ui.label(RichText::new(trf!("{}ページ", "Page {}", self.selected)).strong());
            ui.label(tr!("編集ロック中", "Locked"));
        });
        ui.add_space(4.0);
        ui.label(tr!(
            "完成済みページとして保護されており、編集・削除できません（AIによる変更もブロックされます）。",
            "This page is protected as finished. It cannot be edited or deleted, by you or by an AI."
        ));
        ui.weak(tr!("書き出しやページの並べ替えは可能です", "You can still export it and reorder pages"));
        ui.add_space(6.0);
        if ui.add(primary(icons::LOCK_OPEN, tr!("ロックを解除", "Unlock"))).clicked() {
            self.lock(ui.ctx(), self.selected, false);
        }
    }

    /// ロックをかけるボタン
    pub(super) fn lock_form(&mut self, ui: &mut egui::Ui) {
        section(ui, icons::LOCK, tr!("編集ロック", "Lock"));
        if button(ui, icons::LOCK, tr!("このページをロック", "Lock this page")).on_hover_text(about_lock()).clicked()
        {
            self.lock(ui.ctx(), self.selected, true);
        }
    }
}
