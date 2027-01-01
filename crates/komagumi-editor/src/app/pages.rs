//! ページを足す、動かす、消す。

use komagumi_core::pages::{insert_page, move_page, remove_pages};
use komagumi_core::{Error, Project, starter};

use super::*;
use crate::look::{button, icons, tool};

#[derive(Clone, Copy)]
pub(super) enum Order {
    /// 選んでいるページの次に足す
    Add,
    /// 選んでいるページを、前か後ろの相手と入れ替える
    Swap(u32),
    Remove,
    Undo,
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

impl Work {
    /// 一覧の上のボタン
    pub(super) fn order_buttons(&self, ui: &mut egui::Ui) -> Option<Order> {
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            let add =
                button(ui, icons::FILE_PLUS, "ページ").on_hover_text("選んでいるページの次に、新しいページを足します");
            if add.clicked() {
                chosen = Some(Order::Add);
            }
            if let Some(note) = &self.order.undo {
                let undo =
                    button(ui, icons::ARROW_COUNTER_CLOCKWISE, "並びを戻す").on_hover_text(format!("元に戻す：{note}"));
                if undo.clicked() {
                    chosen = Some(Order::Undo);
                }
            }
        });
        chosen
    }

    /// 選んでいるページの下のボタン
    pub(super) fn page_buttons(ui: &mut egui::Ui, numbers: &[u32], number: u32) -> Option<Order> {
        let mut chosen = None;
        let at = numbers.iter().position(|n| *n == number);
        let next = |step| at.and_then(|i| i.checked_add_signed(step)).and_then(|i| numbers.get(i)).copied();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let moves = [
                (icons::ARROW_UP, "このページを、1つ前へ動かす", next(-1)),
                (icons::ARROW_DOWN, "このページを、1つ後ろへ動かす", next(1)),
            ];
            for (code, about, to) in moves {
                if tool(ui, code, about, to.is_some()).clicked() {
                    chosen = to.map(Order::Swap);
                }
            }
            if tool(ui, icons::TRASH, "このページを消します。「並びを戻す」で戻せます", true).clicked()
            {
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
        let (done, to) = match order {
            Order::Add if !project.page_numbers().map_err(text)?.contains(&here) => {
                let page = project.create_page(None, starter::PAGE).map_err(text)?;
                return Ok(Arranged { pages: project.page_numbers().map_err(text)?, moved: vec![], to: page });
            }
            Order::Add => (insert_page(&project, here, starter::PAGE), here + 1),
            Order::Swap(to) => (move_page(&project, here, to, None), to),
            Order::Remove => {
                // AIが直したばかりの、まだ見ていない内容を消さない
                let seen = self.pages.get(&here).filter(|s| s.fresh() && !s.version.is_empty());
                (remove_pages(&project, &[here], seen.map(|s| s.version.as_str())), here)
            }
            Order::Undo => {
                history::travel(&self.root, Target::Pages, None, Step::Undo).map_err(|e| e.to_string())?;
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
        self.picture = None;
        self.wanted = None;
        self.selected = 0;
        self.go(to);
    }
}
