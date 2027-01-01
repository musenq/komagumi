//! ページを足す、動かす、消す。

use eframe::egui::containers::menu::MenuButton;
use komagumi_core::pages::{insert_page, move_page, remove_pages};
use komagumi_core::{Error, Project, starter};

use super::*;
use crate::look::{button, icons, tool, tool_of};

#[derive(Clone)]
pub(super) enum Order {
    /// 選んでいるページの次に足す
    Add,
    /// 選んでいるページを、前か後ろの相手と入れ替える
    Swap(u32),
    Remove,
    Undo,
    /// この版の並びにする
    To(String),
    /// 書いた原稿を、選んでいるページの次に足す
    Write(String),
}

/// 並びを変えた結果
struct Arranged {
    /// 今あるページ
    pages: Vec<u32>,
    /// 番号が変わったページ [前, 後]
    moved: Vec<[u32; 2]>,
    /// 次に見るページ
    to: u32,
}

/// 一覧の並び具合。ほかのページを選ぶと、前のページの下のボタンが消えて、続きが上へ詰まる。
/// 選んだページが画面の上で動かないように、詰まった分だけスクロールの位置を変える
#[derive(Default)]
pub(super) struct Shelf {
    /// 最後にボタンを出したページと、ボタンの行の高さ
    pub buttons: Option<(u32, f32)>,
    /// 最後のスクロールの位置
    pub offset: f32,
    /// 先頭に近くて、スクロールでは足りない分の空き。一覧からポインターが離れたら詰める
    pub above: f32,
}

impl Shelf {
    /// 空きを詰める速さ（1秒あたり）
    const SPEED: f32 = 240.0;

    /// 描く前に、スクロールの位置を決める
    pub fn hold(&mut self, ui: &egui::Ui, numbers: &[u32], selected: u32) -> egui::ScrollArea {
        let area = egui::ScrollArea::vertical().auto_shrink(false);
        if let Some((old, height)) = self.buttons.filter(|b| b.0 != selected) {
            let place = |n| numbers.iter().position(|m| *m == n);
            if place(old).zip(place(selected)).is_some_and(|(old, new)| old < new) {
                self.above += height;
            }
        }
        // 空きは、スクロールで隠れるなら、見えないうちになくす
        let hidden = self.above.min(self.offset.max(0.0));
        self.above -= hidden;
        let away = ui.ctx().pointer_latest_pos().is_none_or(|p| !ui.max_rect().contains(p));
        if self.above > 0.0 && away {
            self.above = (self.above - Self::SPEED * ui.input(|i| i.stable_dt.min(0.05))).max(0.0);
            ui.ctx().request_repaint();
        }
        if hidden > 0.0 { area.vertical_scroll_offset(self.offset - hidden) } else { area }
    }
}

impl Work {
    /// 一覧の上のボタン
    pub(super) fn order_buttons(&mut self, ui: &mut egui::Ui) -> Option<Order> {
        let mut chosen = None;
        let many = self.book.as_ref().is_some_and(|b| !b.pages.is_empty());
        ui.horizontal_wrapped(|ui| {
            let add = button(ui, icons::FILE_PLUS, tr!("ページ", "Page")).on_hover_text(tr!(
                "選択中のページの次に新しいページを追加します",
                "Add a new page after the selected one"
            ));
            if add.clicked() {
                chosen = Some(Order::Add);
            }
            if tool(ui, icons::SQUARES_FOUR, tr!("全ページを見開きで一覧表示します", "Show all pages as spreads"), many)
                .clicked()
            {
                self.open_spread(ui.ctx());
            }
            if let Some(note) = &self.order.undo {
                let undo = button(ui, icons::ARROW_COUNTER_CLOCKWISE, tr!("構成を戻す", "Undo pages"))
                    .on_hover_text(trf!("ページ操作を元に戻す：{note}", "Undo the last page change: {note}"));
                if undo.clicked() {
                    chosen = Some(Order::Undo);
                }
            }
        });
        chosen
    }

    /// 選んでいるページの下のボタン
    pub(super) fn page_buttons(ui: &mut egui::Ui, numbers: &[u32], number: u32, locked: bool) -> Option<Order> {
        let mut chosen = None;
        let at = numbers.iter().position(|n| *n == number);
        let next = |step| at.and_then(|i| i.checked_add_signed(step)).and_then(|i| numbers.get(i)).copied();
        ui.horizontal_wrapped(|ui| {
            // はじめの幅の一覧で、4つが1段に収まるように詰める
            let gap = 2.0;
            let width = ((ui.available_width() - gap * 3.0) / 4.0).floor().clamp(23.0, 28.0);
            ui.spacing_mut().item_spacing.x = gap;
            ui.spacing_mut().button_padding.x = 2.0;
            let moves = [
                (icons::ARROW_UP, tr!("1つ前へ移動", "Move up"), next(-1)),
                (icons::ARROW_DOWN, tr!("1つ後ろへ移動", "Move down"), next(1)),
            ];
            for (code, about, to) in moves {
                if tool_of(ui, width, code, about, to.is_some()).clicked() {
                    chosen = to.map(Order::Swap);
                }
            }
            // 2ページなら、上の矢印で足りる
            if numbers.len() > 2 {
                let look = egui::Button::new(icon(icons::ARROWS_DOWN_UP)).min_size(vec2(width, 28.0));
                let (menu, _) = MenuButton::from_button(look).ui(ui, |ui| {
                    ui.weak(tr!("移動先を選択", "Move to"));
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        for to in numbers.iter().copied().filter(|n| *n != number) {
                            if ui.button(trf!("{to}ページ目へ", "Page {to}")).clicked() {
                                chosen = Some(Order::Swap(to));
                                ui.close();
                            }
                        }
                    });
                });
                menu.on_hover_text(tr!("任意のページ位置へ移動", "Move to another position"));
            }
            let about = if locked {
                tr!("編集ロック中のため削除できません", "This page is locked and cannot be deleted")
            } else {
                tr!(
                    "このページを削除（「構成を戻す」で復元できます）",
                    "Delete this page (\"Undo pages\" brings it back)"
                )
            };
            if tool_of(ui, width, icons::TRASH, about, !locked).clicked() {
                chosen = Some(Order::Remove);
            }
        });
        chosen
    }

    pub(super) fn rearrange(&mut self, ctx: &egui::Context, order: Order) {
        if !self.leave(ctx) {
            return;
        }
        self.told = None;
        match self.try_rearrange(order) {
            Ok(done) => self.renumbered(done),
            Err(e) => self.notice = Some(e),
        }
    }

    fn try_rearrange(&self, order: Order) -> Result<Arranged, String> {
        let text = |e: Error| e.to_string();
        let project = Project::open(&self.root).map_err(text)?;
        let here = self.selected;
        let (done, to) = match order.clone() {
            Order::Add | Order::Write(_) if !project.page_numbers().map_err(text)?.contains(&here) => {
                let source = if let Order::Write(text) = &order { text } else { starter::page(project.book.language) };
                let page = project.create_page(None, source).map_err(text)?;
                return Ok(Arranged { pages: project.page_numbers().map_err(text)?, moved: vec![], to: page });
            }
            Order::Add => (insert_page(&project, here, starter::page(project.book.language)), here + 1),
            Order::Write(text) => (insert_page(&project, here, &text), here + 1),
            Order::Swap(to) => (move_page(&project, here, to, None), to),
            Order::Remove => {
                // AIが直したばかりの、まだ見ていない内容を消さない
                let seen = self.pages.get(&here).filter(|s| s.fresh() && !s.version.is_empty());
                (remove_pages(&project, &[here], seen.map(|s| s.version.as_str())), here)
            }
            Order::Undo | Order::To(_) => {
                let step = if let Order::To(version) = &order { Step::To(version) } else { Step::Undo };
                history::travel(&self.root, Target::Pages, None, step).map_err(|e| e.to_string())?;
                let pages = project.page_numbers().map_err(text)?;
                // どのページが動いたかは分からないので、全部読み直す
                let moved = self.pages.keys().map(|n| [*n, 0]).collect();
                return Ok(Arranged { pages, moved, to: here });
            }
        };
        let done = done.map_err(|e| e.to_string())?;
        Ok(Arranged { pages: done.pages, moved: done.renumbered, to })
    }

    /// 番号の変わったページの絵を付け替え、全部のページを読み直す
    fn renumbered(&mut self, Arranged { pages, moved, to }: Arranged) {
        let to = pages.iter().copied().min_by_key(|n| n.abs_diff(to)).unwrap_or_default();
        self.drafted = None;
        let since = self.worker.tell(Request::Restart);
        let mut old = std::mem::take(&mut self.pages);
        let mut taken: Vec<_> = moved.iter().filter_map(|[from, to]| Some((*to, old.remove(from)?))).collect();
        // 足したページと入れ替わった番号に、前の絵を残さない
        taken.extend(old.into_iter().filter(|(n, _)| !moved.iter().any(|m| m[1] == *n)));
        self.pages = taken.into_iter().filter(|(n, _)| pages.contains(n)).collect();
        for state in self.pages.values_mut() {
            state.since = since;
            state.changes.clear();
        }
        if let Some(book) = &mut self.book {
            book.pages = pages;
        }
        self.pictures.clear();
        self.wanted = None;
        self.selected = 0;
        self.go(to);
    }
}
