//! 何も選んでいないときの、ページの欄。このページだけの設定と、読む順。

use komagumi_core::scene::Color;
use serde_json::{Value, json};

use super::parts::{amount, set};
use super::setup::{color, hex, number, swatch};
use super::*;
use crate::look::{button, section};

const LAYOUT: &str = "layout";

/// 話の名前の欄。書いたものと、書き終えたか
pub(super) fn chapter_field(ui: &mut egui::Ui, page: u32, now: &str, ime: &mut Ime) -> (Option<String>, bool) {
    let id = egui::Id::unique(("chapter", page));
    let mut text = now.to_owned();
    let field = egui::TextEdit::singleline(&mut text).id(id).desired_width(150.0).event_filter(FILTER);
    let field = ui.add(field.hint_text("第1話 はじまり"));
    ime.keep_undo(ui.ctx(), id);
    (field.changed().then_some(text), field.lost_focus())
}

impl Work {
    /// 書きかけの、話の名前を保存する
    pub(super) fn save_chapter(&mut self) {
        let Some((page, text)) = self.chapter.take() else { return };
        let Some((_, base)) = self.pages.get(&page).filter(|s| !s.stale).and_then(|s| s.placed.as_ref()) else {
            return;
        };
        let text = text.trim();
        if text != base.layout.chapter.as_deref().unwrap_or_default() {
            let value = if text.is_empty() { Value::Null } else { json!(text) };
            let base = base.clone();
            self.put(page, &base, vec![set(LAYOUT, vec![("chapter", value)])]);
        }
    }

    /// 話の名前の欄に書いたものを覚え、書き終えたら保存する
    pub(super) fn take_chapter(&mut self, (text, left): (Option<String>, bool)) {
        if let Some(text) = text {
            self.chapter = Some((self.selected, text));
        }
        if left {
            self.save_chapter();
        }
    }

    pub(super) fn sheet_form(&mut self, ui: &mut egui::Ui, ime: &mut Ime) {
        // ほかのページへ移ったら、書きかけを残さない
        if self.chapter.as_ref().is_some_and(|c| c.0 != self.selected) {
            self.save_chapter();
        }
        let Some(page) = self.written().cloned() else { return };
        let Some(setup) = self.book.as_ref().and_then(|b| b.setting.as_ref()).map(|s| s.book.page.clone()) else {
            return;
        };
        ui.horizontal(|ui| {
            ui.label(icon(icons::FILE).color(PICKED));
            ui.label(RichText::new(format!("{}ページ", self.selected)).strong());
            ui.weak("このページだけの設定");
        });
        ui.add_space(4.0);
        let layout = &page.layout;
        let (mut act, mut edit) = (None, None);
        let typed = self.chapter.as_ref().filter(|c| c.0 == self.selected).map(|c| c.1.clone());
        let mut named = None;
        let held = |key: &str| self.previewing(LAYOUT, key);
        egui::Grid::new("sheet").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
            ui.label("コマの上の空き").on_hover_text("1段目のコマの上に、余白のほかに空ける高さです。題名を置けます");
            let mut top = held("top").and_then(Value::as_f64).map_or(layout.top, |v| v as f32);
            let most = (setup.size[1] - setup.margin.top - setup.margin.bottom - 30.0).max(1.0);
            if amount(ui, &mut top, 0.0..=most, 0.3, "mm") {
                let value = if top > 0.0 { number(top, 1) } else { Value::Null };
                edit = Some(vec![("top", value)]);
            }
            ui.end_row();

            let usual = setup.gutter;
            let gaps = [
                ("rows", "段と段の間", layout.gutter.rows, usual.rows),
                ("panels", "横のコマとの間", layout.gutter.panels, usual.panels),
            ];
            for (key, name, own, usual) in gaps {
                ui.label(name);
                ui.horizontal(|ui| {
                    let now = match held("gutter") {
                        Some(all) => all.get(key).and_then(Value::as_f64).map(|v| v as f32),
                        None => own,
                    };
                    let with = |value: Option<f32>| {
                        let mut all = serde_json::Map::new();
                        for (k, _, own, _) in gaps {
                            if let Some(v) = if k == key { value } else { own } {
                                all.insert(k.to_owned(), number(v, 1));
                            }
                        }
                        vec![("gutter", if all.is_empty() { Value::Null } else { all.into() })]
                    };
                    let mut value = now.unwrap_or(usual);
                    if amount(ui, &mut value, 0.0..=60.0, 0.2, "mm") {
                        edit = Some(with(Some(value)));
                    }
                    if now.is_some() {
                        if ui.button("作品の設定に戻す").on_hover_text(format!("{usual}mm に戻します")).clicked()
                        {
                            act = Some(Act::Set(LAYOUT.into(), with(None)));
                        }
                    } else {
                        ui.weak("（作品の設定）");
                    }
                });
                ui.end_row();
            }

            ui.label("紙の色");
            ui.horizontal(|ui| {
                let now = held("background_color").map_or(layout.background_color, color);
                let mut own = now.is_some();
                let Color(mut value) = now.unwrap_or(setup.background_color);
                if ui.add_enabled_ui(own, |ui| swatch(ui, &mut value).changed()).inner {
                    edit = Some(vec![("background_color", hex(Color(value)))]);
                }
                let about = "付けないと、作品の設定の紙の色になります";
                if ui.checkbox(&mut own, "別の色にする").on_hover_text(about).changed() {
                    let value = if own { hex(setup.background_color) } else { Value::Null };
                    act = Some(Act::Set(LAYOUT.into(), vec![("background_color", value)]));
                }
            });
            ui.end_row();

            ui.label("話の名前")
                .on_hover_text("ここから始まる話の名前です。電子書籍の目次に入ります。続きのページには書きません");
            let now = typed.as_deref().or(layout.chapter.as_deref()).unwrap_or_default();
            named = Some(chapter_field(ui, self.selected, now, ime));
            ui.end_row();
        });
        if let Some(typed) = named {
            self.take_chapter(typed);
        }
        let numbered = setup.page_number.as_ref().is_some_and(|n| n.setup().is_some());
        let mut shown = layout.page_number;
        let about = if numbered {
            "外すと、このページだけ番号を入れません。番号は数えたままです"
        } else {
            "「作品の設定」でページ番号を入れると、ページごとに消せます"
        };
        let number = ui.add_enabled(numbered, egui::Checkbox::new(&mut shown, "このページにページ番号を入れる"));
        if number.on_hover_text(about).on_disabled_hover_text(about).changed() {
            let value = if shown { Value::Null } else { json!(false) };
            act = Some(Act::Set(LAYOUT.into(), vec![("page_number", value)]));
        }
        let about = "段や縦長のコマの並べ方を、見本から選びます。入れた絵とフキダシは、そのまま残ります";
        if button(ui, icons::SQUARES_FOUR, "コマ割りのひな形…").on_hover_text(about).clicked() {
            self.choosing = true;
        }
        let about = "原稿（TOML）の全文を、そのまま書き換えます。写して、次のページにすることもできます";
        let write = button(ui, icons::FILE_CODE, "原稿を直接書く…").on_hover_text(about).clicked();
        act = self.order_list(ui, None).or(act);
        self.unseen_form(ui, &page);
        self.lock_form(ui);
        if let Some(values) = edit {
            self.preview(set(LAYOUT, values));
        }
        self.settle_preview(ui);
        if let Some(act) = act {
            self.act(ui.ctx(), act);
        }
        if write {
            self.open_source(ui.ctx());
        }
        section(ui, icons::CURSOR_CLICK, "使い方");
    }
}
