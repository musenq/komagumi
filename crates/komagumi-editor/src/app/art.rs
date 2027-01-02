//! コマに描く内容の欄。絵がまだないときに、ネームとして書いておく。

use serde_json::{Value, json};

use super::parts::set;
use super::*;

/// 書きかけの、描く内容
pub(super) struct Written {
    page: u32,
    panel: String,
    /// 書き始める前の内容
    old: String,
    text: String,
}

impl Work {
    /// 書きかけの内容を保存する
    pub(super) fn save_art(&mut self) {
        let Some(Written { page, panel, old, text }) = self.art.take() else { return };
        let text = text.trim();
        if text == old.trim() {
            return;
        }
        let Some((_, base)) = self.pages.get(&page).filter(|s| !s.stale).and_then(|s| s.placed.as_ref()) else {
            return;
        };
        let now = base.panels.iter().find(|p| p.id == panel).map(|p| p.art.as_deref().unwrap_or_default());
        if now != Some(&old) {
            self.notice = Some(moving::changed().into());
            return;
        }
        let value = if text.is_empty() { Value::Null } else { json!(text) };
        let base = base.clone();
        self.put(page, &base, vec![set(&panel, vec![("art", value)])]);
    }

    /// 別のものを選んだら、書きかけを残さない
    pub(super) fn settle_art(&mut self) {
        let here = |a: &Written| a.page == self.selected && self.picked_id() == Some(&a.panel);
        if self.art.as_ref().is_some_and(|a| !here(a)) {
            self.save_art();
        }
    }

    pub(super) fn art_form(&mut self, ui: &mut egui::Ui, panel: &str, now: Option<&str>, drawn: bool, ime: &mut Ime) {
        ui.label(tr!("描く内容", "What to draw")).on_hover_text(tr!(
            "画像を用意する前に、このコマに描く内容を書いておけます。仕上がりや書き出しには出ません。「ガイド」の「描く内容」をオンにすると、画像のないコマに薄く表示します",
            "Describe the artwork before it exists. This never appears in the finished page or exports. Turn on \"Art descriptions\" under Guides to show it faintly in panels without an image"
        ));
        let page = self.selected;
        let draft = self.art.as_ref().filter(|a| a.page == page && a.panel == panel);
        let mut text = draft.map_or_else(|| now.unwrap_or_default().to_owned(), |a| a.text.clone());
        let id = egui::Id::unique(("art", page, panel));
        let hint = tr!("例：屋上。笑う少女、腰から上", "e.g., Rooftop. A girl laughing, waist up");
        let field = egui::TextEdit::multiline(&mut text).id(id).hint_text(hint).event_filter(FILTER);
        let field = ui.add(field.desired_rows(if drawn { 1 } else { 3 }).desired_width(f32::INFINITY));
        ime.keep_undo(ui.ctx(), id);
        if field.changed() {
            let old = self.art.take().filter(|a| a.page == page && a.panel == panel).map(|a| a.old);
            let old = old.unwrap_or_else(|| now.unwrap_or_default().to_owned());
            self.art = Some(Written { page, panel: panel.to_owned(), old, text });
        }
        if field.lost_focus() && self.art.is_some() {
            self.save(ui.ctx());
        }
    }
}
