//! 日本語入力で、eguiの入力欄に足りない所を補う。理由と確かめ方は `experiments/ime/README.md`

use std::time::{Duration, Instant};

use eframe::egui::text::CCursorRange;
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{Context, Event, EventFilter, Id, ImeEvent, util::undoer::Undoer};

/// 変換の途中で欄を移ったあと、前の欄の確定が届くのを待つ時間
const LATE: Duration = Duration::from_millis(500);

/// 変換をやめるEscを余分に押しても、欄から外れないようにする。ほかはeguiの初めの設定と同じ
pub const FILTER: EventFilter =
    EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: true };

#[derive(Default)]
pub struct Ime {
    /// 変換中の文字
    preedit: String,
    /// 選ばれている欄
    focused: Option<Id>,
    /// 変換の途中で欄を移った時刻
    left: Option<Instant>,
    /// 変換を始める前の、元に戻す履歴
    undo: Option<(Id, Undoer<(CCursorRange, String)>)>,
}

impl Ime {
    pub fn converting(&self) -> bool {
        !self.preedit.is_empty()
    }

    /// eguiに渡す前の入力を受け取る。
    ///
    /// 変換の途中で欄を移ると、変換中の文字は前の欄に残る。そのあと届く確定は、移った先に二重に入るので捨てる
    pub fn receive(&mut self, events: &mut Vec<Event>) {
        events.retain(|event| {
            let late = self.left.is_some_and(|at| at.elapsed() < LATE);
            match event {
                Event::Ime(ImeEvent::Preedit { text, .. }) => {
                    self.preedit.clone_from(text);
                    if text.is_empty() {
                        return !late;
                    }
                    self.left = None;
                    true
                }
                Event::Ime(ImeEvent::Commit(_)) => {
                    self.preedit.clear();
                    !late
                }
                _ => true,
            }
        });
    }

    /// 欄を移ったら、変換を打ち切る。画面を描いたあとに呼ぶ
    pub fn watch_focus(&mut self, ctx: &Context) {
        let focused = ctx.memory(|m| m.focused());
        if focused != self.focused && self.converting() {
            self.preedit.clear();
            self.left = Some(Instant::now());
            ctx.memory_mut(|m| m.interrupt_ime());
        }
        self.focused = focused;
    }

    /// 変換中の文字が、元に戻す履歴に入らないようにする。欄を描いたあとに呼ぶ
    pub fn keep_undo(&mut self, ctx: &Context, id: Id) {
        let Some(mut state) = TextEditState::load(ctx, id) else { return };
        if !self.converting() {
            self.undo = ctx.memory(|m| m.has_focus(id)).then(|| (id, state.undoer()));
        } else if let Some((_, undoer)) = self.undo.as_ref().filter(|u| u.0 == id) {
            state.set_undoer(undoer.clone());
            state.store(ctx, id);
        }
    }
}
