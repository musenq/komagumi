//! ページの原稿（TOML）を、そのまま書く窓。全文の書き換えと、書いた原稿からページを足すのに使う。

use komagumi_core::edit::{ApplyError, replace_page, version};
use komagumi_core::{Project, format_guide};

use super::pages::Order;
use super::*;
use crate::look::{button, primary};

/// 開いている窓
pub(super) struct Source {
    page: u32,
    /// 読んだときの原稿。ファイルがこれと違えば、ほかで書き換えられている
    base: String,
    text: String,
    /// 読めるか調べた原稿と、読めない理由
    checked: Option<(String, Option<String>)>,
    /// 書き方を出しているか
    guide: bool,
    /// 保存できなかった理由
    problem: Option<String>,
    /// 書いている間に、ほかで書き換えられた。今の原稿
    newer: Option<String>,
    /// 書きかけのまま閉じようとした
    leaving: bool,
}

impl Source {
    fn dirty(&self) -> bool {
        self.text != self.base
    }

    #[cfg(test)]
    pub(super) fn set_text(&mut self, text: &str) {
        self.text = text.into();
    }
}

enum Do {
    Save,
    Add,
    Load,
    Close,
}

impl Work {
    /// 書きかけの原稿があるか
    pub(super) fn source_dirty(&self) -> bool {
        self.source.as_ref().is_some_and(Source::dirty)
    }

    pub(super) fn open_source(&mut self, ctx: &egui::Context) {
        self.notice = None;
        self.told = None;
        if !self.save(ctx) {
            return;
        }
        let page = self.selected;
        // 読めない原稿も、ここで直せるように、中身だけを読む
        match std::fs::read_to_string(Target::Page(page).path(&self.root)) {
            Ok(base) => {
                let text = base.clone();
                let (checked, problem, newer) = (None, None, None);
                self.source = Some(Source { page, base, text, checked, guide: false, problem, newer, leaving: false });
            }
            Err(e) => {
                self.notice = Some(trf!("{page}ページの原稿を読めません: {e}", "Could not read page {page}: {e}"))
            }
        }
    }

    pub(super) fn show_source(&mut self, ctx: &egui::Context, ime: &mut Ime, window: Option<&eframe::Frame>) {
        let (root, edition) = (self.root.clone(), self.edition);
        let Some(source) = &mut self.source else { return };
        if source.checked.as_ref().is_none_or(|c| c.0 != source.text) {
            let read = Project::open_as(&root, edition).and_then(|p| p.parse_page(source.page, &source.text));
            source.checked = Some((source.text.clone(), read.err().map(|e| e.to_string())));
        }
        let wrong = source.checked.as_ref().and_then(|c| c.1.clone());
        let mut chosen = None;
        let screen = ctx.content_rect().size();
        let shown = egui::Modal::new(egui::Id::unique("source")).show(ctx, |ui| {
            ui.set_width((screen.x - 80.0).min(if source.guide { 1300.0 } else { 820.0 }));
            ui.horizontal(|ui| {
                ui.label(RichText::new(trf!("{}ページの原稿（TOML）", "Page {} source (TOML)", source.page)).strong().size(18.0));
                let guide = egui::Button::selectable(source.guide, (icon(icons::BOOK_OPEN), tr!("フォーマット解説", "Format guide")));
                if ui.add(guide).on_hover_text(tr!("原稿フォーマットの解説を横に表示します", "Show the manuscript format guide alongside the editor")).clicked() {
                    source.guide = !source.guide;
                }
                let about = tr!("TOMLファイルを読み込んでエディタに展開します（保存するまでページは変更されません）", "Load a TOML file into the editor (the page stays unchanged until you save)");
                if button(ui, icons::FOLDER_OPEN, tr!("ファイルから読み込み…", "Load file...")).on_hover_text(about).clicked() {
                    chosen = Some(Do::Load);
                }
            });
            let height = (screen.y - 260.0).max(160.0);
            let field = egui::Id::unique(("source", source.page));
            ui.columns(if source.guide { 2 } else { 1 }, |columns| {
                egui::ScrollArea::both().id_salt("source").max_height(height).auto_shrink(false).show(
                    &mut columns[0],
                    |ui| {
                        let edit = egui::TextEdit::multiline(&mut source.text)
                            .id(field)
                            .font(egui::TextStyle::Monospace)
                            .desired_rows(24)
                            .desired_width(f32::INFINITY)
                            .event_filter(FILTER);
                        if ui.add(edit).changed() {
                            source.leaving = false;
                        }
                    },
                );
                if let Some(side) = columns.get_mut(1) {
                    egui::ScrollArea::both().id_salt("guide").max_height(height).auto_shrink(false).show(side, |ui| {
                        ui.add(egui::Label::new(RichText::new(format_guide()).monospace().size(12.0)).wrap());
                    });
                }
            });
            ime.keep_undo(ui.ctx(), field);
            let about = |ui: &mut egui::Ui, text: &str| {
                egui::ScrollArea::vertical().id_salt("wrong").max_height(76.0).show(ui, |ui| {
                    ui.colored_label(ERROR, text);
                });
            };
            if let Some(now) = source.newer.clone() {
                about(ui, tr!("編集中にAIまたは他のアプリがこのページを更新しました", "An AI or another app modified this page while you were editing"));
                ui.horizontal(|ui| {
                    if ui.button(tr!("最新の原稿を再読み込み（編集内容は破棄）", "Reload latest (discard my edits)")).clicked() {
                        (source.text, source.base, source.newer) = (now.clone(), now.clone(), None);
                    }
                    if ui.button(tr!("自分の編集で上書き保存", "Overwrite with my edits")).clicked() {
                        (source.base, source.newer) = (now, None);
                        chosen = Some(Do::Save);
                    }
                });
            } else if let Some(problem) = source.problem.as_ref().or(wrong.as_ref()) {
                about(ui, problem);
            } else if source.leaving {
                about(ui, tr!("未保存の変更があります。もう一度閉じると変更を破棄します", "You have unsaved changes. Close again to discard them"));
            } else {
                ui.weak(tr!("構文エラーはありません。保存するとプレビューと検査結果が即座に更新されます", "No syntax errors. Save to update the preview and check results"));
            }
            ui.horizontal(|ui| {
                let able = wrong.is_none() && source.dirty() && source.newer.is_none();
                if ui.add_enabled(able, primary(icons::FLOPPY_DISK, tr!("このページに保存", "Save to this page"))).clicked() {
                    chosen = Some(Do::Save);
                }
                let add = egui::Button::new((icon(icons::FILE_PLUS), tr!("次ページとして追加", "Add as next page")));
                let about = tr!("このページは変更せず、上の原稿を新しい次ページとして追加します（そのまま押すとページ複製になります）", "Keep this page unchanged and insert the source above as the next page (duplicates the page if unedited)");
                if ui.add_enabled(wrong.is_none(), add).on_hover_text(about).clicked() {
                    chosen = Some(Do::Add);
                }
                if ui.button(tr!("閉じる", "Close")).clicked() {
                    chosen = Some(Do::Close);
                }
            });
        });
        // 窓の外を押しただけでは閉じない
        if shown.should_close() && !shown.backdrop_response.clicked() && !ime.converting() && chosen.is_none() {
            chosen = Some(Do::Close);
        }
        match chosen {
            Some(Do::Save) => self.save_source(),
            Some(Do::Add) => {
                let text = source.text.clone();
                let page = source.page;
                self.source = None;
                self.go(page);
                self.rearrange(ctx, Order::Write(text));
            }
            Some(Do::Load) => {
                let mut dialog = rfd::FileDialog::new()
                    .set_title(tr!("原稿を選ぶ", "Choose manuscript file"))
                    .add_filter(tr!("原稿", "Manuscript"), &["toml"]);
                if let Some(window) = window {
                    dialog = dialog.set_parent(window);
                }
                if let Some(file) = dialog.pick_file() {
                    source.problem = None;
                    match std::fs::read_to_string(&file) {
                        Ok(text) => source.text = text,
                        Err(e) => {
                            source.problem =
                                Some(trf!("{} を読めません: {e}", "Could not read {}: {e}", file.display()))
                        }
                    }
                }
            }
            Some(Do::Close) if source.dirty() && !source.leaving => {
                (source.leaving, source.problem) = (true, None);
            }
            Some(Do::Close) => self.source = None,
            None => {}
        }
    }

    fn save_source(&mut self) {
        let Some(source) = &mut self.source else { return };
        let page = source.page;
        let done = Project::open_as(&self.root, self.edition)
            .map_err(ApplyError::from)
            .and_then(|project| replace_page(&project, page, &version(&source.base), &source.text, false));
        source.problem = None;
        match done {
            Ok(()) => {
                self.source = None;
                // 全文を書き換えたので、全部を「変わった場所」として強調しないよう、初めから読み直す
                self.reread_book();
            }
            Err(ApplyError::Stale { current, .. }) => source.newer = Some(current),
            Err(ApplyError::Failed(e)) => source.problem = Some(e.to_string()),
        }
    }
}
