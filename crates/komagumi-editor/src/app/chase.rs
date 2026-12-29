//! AIが直しているページを追いかける。

use super::*;

/// 追いかける相手。人が自分でほかのページへ移ったら、AIが次のページに進むまで連れ戻さない
pub(super) struct Chase {
    pub(super) on: bool,
    /// 移る先。手がふさがっている間と、足したばかりのページを読むまでは残る
    next: Option<u32>,
    /// AIが最後に直していたページ
    last: Option<u32>,
}

impl Chase {
    pub(super) fn new(on: bool) -> Self {
        Self { on, next: None, last: None }
    }

    /// AIの操作が変わったときに呼ぶ
    pub(super) fn notice(&mut self, activity: Option<&Activity>) {
        let Some(activity) = activity else {
            // 終わったあとで、急に移らない
            (self.next, self.last) = (None, None);
            return;
        };
        if let Some(page) = activity.page.filter(|_| activity.edits)
            && self.last != Some(page)
        {
            self.last = Some(page);
            self.next = self.on.then_some(page);
        }
    }
}

impl Work {
    /// `held` は、別の窓が出ているときや、変換しているとき
    pub(super) fn chase(&mut self, ui: &egui::Ui, held: bool) {
        let Some(page) = self.chase.next else { return };
        if page == self.selected {
            self.chase.next = None;
            return;
        }
        let ready = self.book.as_ref().is_some_and(|b| b.pages.contains(&page));
        if held || !ready || self.hands_full(ui) {
            return;
        }
        // AIが次々に移っても、前のページの強調は、人が見るまで残す
        let old = self.selected;
        let changes = self.pages.get_mut(&old).map(|s| std::mem::take(&mut s.changes)).unwrap_or_default();
        self.select(ui.ctx(), page);
        if let Some(state) = self.pages.get_mut(&old) {
            state.changes = changes;
        }
        if self.selected == page {
            self.chase.next = None;
        }
    }

    /// 人が何かをしている途中か
    fn hands_full(&self, ui: &egui::Ui) -> bool {
        let writing = self.editing.as_ref().is_some_and(|e| {
            // 選んだだけなら、この画面を離れてAIに頼んでいるときは移ってよい
            let typing = ui.input(|i| i.focused) && ui.memory(|m| m.has_focus(field(e)));
            e.dirty() || e.problem.is_some() || typing
        });
        writing
            || self.moving.is_some()
            || self.pending.is_some()
            || self.fixing.is_some()
            || self.pick_later.is_some()
            || egui::Popup::is_any_open(ui.ctx())
            || ui.input(|i| i.pointer.any_down())
    }
}
