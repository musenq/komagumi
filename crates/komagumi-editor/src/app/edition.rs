//! 日本語の作品の英語版。作る、切り替える、訳の進み具合、片方の版だけに出すフキダシ。

use komagumi_core::manuscript::Balloon;
use serde_json::{Value, json};

use super::parts::Act;
use super::sheet::chapter_field;
use super::*;
use crate::look::{button, section};
use crate::setting;

/// 日本語版と英語版で共通なもの
pub(super) fn shared_note() -> &'static str {
    tr!(
        "画像とコマ割りは日本語版と英語版で共通です。英語版で個別に調整できるのはセリフおよびフキダシの位置・サイズ・形・しっぽです",
        "Images and panel layout are shared between the Japanese and English editions. In the English edition, you can edit dialogue and each balloon's position, size, shape, and tail"
    )
}

/// 版の名前
fn name(edition: Option<Language>) -> &'static str {
    if edition.is_some() { tr!("英語版", "English edition") } else { tr!("日本語", "Japanese") }
}

/// 上の帯のボタンに出す、版の名前。窓が狭いときは縮める
fn button_name(edition: Option<Language>, short: bool) -> &'static str {
    match (short, edition.is_some()) {
        (false, _) => name(edition),
        (true, true) => tr!("英", "EN"),
        (true, false) => tr!("日", "JA"),
    }
}

/// 作品の設定に出す、英語版を作る所。作るなら `true`
pub(super) fn offer(ui: &mut egui::Ui, made: bool) -> bool {
    section(ui, icons::TRANSLATE, tr!("英語版", "English edition"));
    if made {
        ui.weak(tr!("英語版が有効です。ツールバーの「日本語」「英語版」で切り替えられます。英語タイトルやスタイルは英語版に切り替えてから「作品設定」で変更します", "English edition is enabled. Switch between \"Japanese\" and \"English edition\" in the toolbar. To edit the English title or styles, switch to the English edition and open Settings"));
        return false;
    }
    ui.weak(tr!(
        "画像とコマ割りを共有したまま、セリフだけを英語にした版を同じ作品内に作成できます",
        "Create an English edition inside this project. Images and layout stay shared; only dialogue and balloons differ"
    ));
    let make = button(ui, icons::TRANSLATE, tr!("英語版を作成", "Create an English edition"));
    make.on_hover_text(tr!(
        "日本語のセリフはそのまま保持されます（「元に戻す」で取り消せます）",
        "Keep Japanese text untouched (can be undone)"
    ))
    .clicked()
}

/// 何をつかむと、両方の版が変わるか
pub(super) fn is_shared(grip: &Grip) -> bool {
    !matches!(grip, Grip::Balloon(_) | Grip::Group(_) | Grip::Tail(_) | Grip::Size(..))
}

/// 訳したセリフの数と、全部の数。片方の版だけのフキダシと、セリフのないものは数えない
fn progress<'a>(pages: impl Iterator<Item = &'a Page>) -> [usize; 2] {
    let to_translate = |b: &&Balloon| b.original.as_ref().is_some_and(|t| !t.trim().is_empty());
    pages
        .flat_map(|p| &p.balloons)
        .filter(to_translate)
        .fold([0, 0], |[done, all], b| [done + usize::from(!b.untranslated), all + 1])
}

impl Work {
    /// 今見ている版として、作品を開く
    pub(super) fn project(&self) -> komagumi_core::Result<Project> {
        Project::open_as(&self.root, self.edition)
    }

    /// 今見ている版の、書き出し先
    pub(super) fn out(&self) -> PathBuf {
        let out = self.root.join("out");
        self.edition.map_or(out.clone(), |language| out.join(language.code()))
    }

    /// 英語版を作ってあるか。設定に書いていなくても、AIが訳したセリフがあれば `true`
    pub(super) fn has_edition(&self) -> bool {
        let setting = self.book.as_ref().and_then(|b| b.setting.as_ref());
        let pages = || self.pages.values().filter_map(|s| Some(&s.placed.as_ref()?.1));
        let split = |b: &Balloon| b.en.is_some() || b.only.is_some();
        self.edition.is_some()
            || setting.is_some_and(|s| s.book.en.is_some())
            || pages().any(|p| p.balloons.iter().chain(&p.unseen).any(split))
    }

    /// どの版を見るかを変える。選んでいるものは、そのまま選び直す
    pub(super) fn switch(&mut self, ctx: &egui::Context, edition: Option<Language>) -> bool {
        if self.edition == edition {
            return true;
        }
        let held = self.picked_id().map(str::to_owned);
        if !self.leave(ctx) {
            return false;
        }
        self.close_settings();
        (self.notice, self.told) = (None, None);
        (self.moving, self.pending, self.fixing) = (None, None, None);
        self.edition = edition;
        self.worker.tell(Request::Edition(edition));
        self.reread_book();
        self.select_all = false;
        self.pick_later = held.map(|id| (self.selected, vec![id]));
        true
    }

    /// 英語版を作り、その設定を出す
    pub(super) fn add_edition(&mut self, ctx: &egui::Context) {
        if self.change_setting(&setting::Change::AddEdition) && self.switch(ctx, Some(Language::En)) {
            self.open_settings(ctx, None);
            self.told = Some(
                tr!("英語版を作成しました。右パネルで英語タイトルを設定し、フキダシまたは「セリフ一覧」から翻訳を入力できます。ツールバーからいつでも日本語版に切り替えられます", "English edition created. Set the English title in the right panel, then translate directly in balloons or under Dialogue. Switch back to Japanese anytime from the toolbar")
                    .into(),
            );
        }
    }

    /// 版の切り替えに使う幅
    pub(super) fn edition_width(&self, ui: &egui::Ui, short: bool) -> f32 {
        if !self.has_edition() {
            return 0.0;
        }
        let (pad, gap) = (ui.spacing().button_padding.x, ui.spacing().item_spacing.x);
        let names = [None, Some(Language::En)].map(|e| tools::wide(ui, button_name(e, short)) + pad * 2.0 + gap);
        // 右に区切りの線が付く
        names.iter().sum::<f32>() + 6.0 + gap
    }

    /// 上の帯の、版の切り替え。英語版のある作品だけに出す
    pub(super) fn edition_buttons(&mut self, ui: &mut egui::Ui, short: bool) {
        if !self.has_edition() {
            return;
        }
        let mut to = self.edition;
        for (edition, about) in [
            (
                None,
                tr!(
                    "日本語版を表示・編集します（画像とコマ割りの変更は英語版にも反映されます）",
                    "View and edit the Japanese edition (image and layout changes also apply to the English edition)"
                ),
            ),
            (
                Some(Language::En),
                tr!(
                    "英語版を表示・編集します（日本語のセリフには影響しません）",
                    "View and edit the English edition (Japanese text is unaffected)"
                ),
            ),
        ] {
            let on = self.edition == edition;
            if ui.add(egui::Button::selectable(on, button_name(edition, short))).on_hover_text(about).clicked() {
                to = edition;
            }
        }
        ui.separator();
        self.switch(ui.ctx(), to);
    }

    /// 全部のページの、訳の進み具合
    pub(super) fn translated(&self) -> [usize; 2] {
        progress(self.pages.values().filter_map(|s| Some(&s.placed.as_ref()?.1)))
    }

    /// 英語版で、フキダシを選んでいないときの欄
    pub(super) fn edition_sheet(&mut self, ui: &mut egui::Ui, ime: &mut Ime) {
        if self.chapter.as_ref().is_some_and(|c| c.0 != self.selected) {
            self.save_chapter();
        }
        let Some(page) = self.written().cloned() else { return };
        ui.horizontal(|ui| {
            ui.label(icon(icons::TRANSLATE).color(PICKED));
            ui.label(RichText::new(trf!("{}ページ", "Page {}", self.selected)).strong());
            ui.label(tr!("英語版", "English edition"));
        });
        ui.add_space(4.0);
        let ([here, count], [done, all]) = (progress(std::iter::once(&page)), self.translated());
        ui.label(trf!(
            "翻訳済み：このページ {here}/{count}、全体 {done}/{all}",
            "Translated: {here}/{count} on this page, {done}/{all} total"
        ));
        let about = tr!(
            "全ページのセリフを日本語原文と並べて翻訳できます",
            "Translate dialogue across all pages alongside the Japanese original"
        );
        if button(ui, icons::CHATS, tr!("セリフ一覧で翻訳", "Translate in Dialogue")).on_hover_text(about).clicked()
        {
            self.open_lines(ui.ctx());
            return;
        }
        ui.add_space(4.0);
        if self.picked_id().is_some() || self.edge.is_some() {
            ui.weak(shared_note());
            let about = tr!(
                "日本語版に切り替えて選択中の要素を編集します（英語版にも反映されます）",
                "Switch to the Japanese edition to edit the selected item (changes also apply to the English edition)"
            );
            if button(ui, icons::LAYOUT, tr!("日本語版に切り替えて編集", "Edit in Japanese edition"))
                .on_hover_text(about)
                .clicked()
            {
                self.switch(ui.ctx(), None);
                return;
            }
        }
        if let Some(chapter) = &page.layout.chapter {
            ui.add_space(4.0);
            ui.label(tr!("話タイトル", "Chapter title")).on_hover_text(tr!(
                "英語版電子書籍の目次に表示されます（空欄にすると日本語版と同じになります）",
                "Shown in the English e-book's table of contents (leave blank to use the Japanese title)"
            ));
            let typed = self.chapter.as_ref().filter(|c| c.0 == self.selected).map(|c| c.1.as_str());
            let typed = chapter_field(ui, self.selected, typed.unwrap_or(chapter), ime);
            self.take_chapter(typed);
        }
        self.unseen_form(ui, &page);
        let act = self.order_list(ui, None);
        self.lock_form(ui);
        if let Some(act) = act {
            self.act(ui.ctx(), act);
        }
        section(ui, icons::CURSOR_CLICK, tr!("操作ガイド", "Tips"));
        for (code, text) in [
            (
                icons::CHAT_CIRCLE_TEXT,
                tr!(
                    "フキダシをクリックすると、原文を確認しながら翻訳できます",
                    "Click a balloon to translate it while viewing the original Japanese"
                ),
            ),
            (
                icons::ARROWS_OUT_CARDINAL,
                tr!(
                    "フキダシやしっぽは英語版のみ個別に位置調整できます（日本語版は動きません）",
                    "Adjust balloon and tail positions independently in the English edition (the Japanese edition stays unchanged)"
                ),
            ),
            (
                icons::CHAT_CIRCLE,
                tr!(
                    "英語版で追加したフキダシは英語版のみに表示されます",
                    "Balloons added here appear only in the English edition"
                ),
            ),
            (icons::LAYOUT, shared_note()),
        ] {
            ui.horizontal_top(|ui| {
                ui.label(icon(code).color(PICKED));
                ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
            });
        }
    }

    /// 選んだフキダシの、もとのセリフ
    pub(super) fn original(&self, ui: &mut egui::Ui) {
        let Some(editing) = self.editing.as_ref().filter(|_| self.edition.is_some()) else { return };
        let page = self.pages.get(&editing.page).and_then(|s| s.placed.as_ref()).map(|p| &p.1);
        let Some(b) = page.and_then(|p| p.balloons.iter().find(|b| b.id == editing.id)) else { return };
        match &b.original {
            Some(text) => {
                ui.group(|ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(text).size(16.0));
                });
            }
            None => {
                _ = ui
                    .weak(tr!("英語版のみに表示されるフキダシです", "This balloon appears only in the English edition"))
            }
        }
    }

    /// どの版に出すか
    pub(super) fn only_form(&self, ui: &mut egui::Ui, b: &Balloon) -> Option<Act> {
        if !self.has_edition() {
            return None;
        }
        let mut act = None;
        let choices = [
            (None, tr!("両方", "Both")),
            (Some(Language::Ja), tr!("日本語版のみ", "Japanese only")),
            (Some(Language::En), tr!("英語版のみ", "English only")),
        ];
        let now = choices.iter().find(|c| c.0 == b.only).map_or("", |c| c.1);
        let menu = egui::ComboBox::from_id_salt("only").selected_text(trf!("表示する版：{now}", "Show in: {now}"));
        let menu = menu.show_ui(ui, |ui| {
            for (only, name) in choices {
                if ui.selectable_label(only == b.only, name).clicked() && only != b.only {
                    act = Some(shown_in(b, only));
                }
            }
        });
        menu.response.on_hover_text(tr!("描き文字や注釈など、片方の版にのみ表示したい場合に使用します。非表示にしたフキダシはページ設定パネルから再表示できます", "Show sound effects or notes in one edition only. Hidden balloons can be restored from page settings"));
        act
    }

    /// この版に出していないフキダシの一覧。出すように戻せる
    pub(super) fn unseen_form(&mut self, ui: &mut egui::Ui, page: &Page) {
        if page.unseen.is_empty() {
            return;
        }
        let other = if self.edition.is_some() {
            tr!("日本語版", "the Japanese edition")
        } else {
            tr!("英語版", "the English edition")
        };
        section(ui, icons::EYE_SLASH, &trf!("{other}のみに表示中のフキダシ", "Balloons only in {other}"));
        let mut act = None;
        for b in &page.unseen {
            ui.horizontal(|ui| {
                if ui.button(tr!("両方に表示", "Show in both")).clicked() {
                    act = Some(shown_in(b, None));
                }
                let text = b.text.trim().lines().next().unwrap_or_default();
                ui.add(egui::Label::new(format!("{}　{text}", b.id)).truncate());
            });
        }
        if let Some(act) = act {
            self.act(ui.ctx(), act);
        }
    }
}

/// 出す版を変える編集。英語版だけだったセリフは、訳したものとして残す
fn shown_in(b: &Balloon, only: Option<Language>) -> Act {
    let mut values = vec![("only", only.map_or(Value::Null, |l| json!(l.code())))];
    if b.only == Some(Language::En) {
        values.push(("en", json!({ "text": b.text })));
    }
    Act::Set(b.id.clone(), values)
}

/// 英語版で足すものに、絵とコマを含めない
pub(super) fn refuses(act: &Act, page: &Page) -> bool {
    let panel = |id: &str| page.panels.iter().any(|p| p.id == id);
    match act {
        Act::Set(id, _) | Act::Remove(id) | Act::Rename(id, _) => id == "layout" || panel(id),
        Act::AddPanel(..)
        | Act::RemoveFace(..)
        | Act::Straighten(_)
        | Act::UsualGap(_)
        | Act::FreePanels
        | Act::IntoRow(_)
        | Act::Shape(..)
        | Act::AddFreePanel(_)
        | Act::Stack(..)
        | Act::Swap(..)
        | Act::Cut(..)
        | Act::Template(_)
        | Act::Join(..) => true,
        _ => false,
    }
}

pub(super) fn refusal() -> String {
    trf!(
        "{}。ツールバーで「日本語」に切り替えると変更できます",
        "{}. Switch to \"Japanese\" in the toolbar to change this",
        shared_note()
    )
}
