//! 全ページのセリフを並べて、読む、直す、探す、まとめて置き換える窓。

use std::sync::Arc;

use komagumi_core::edit::version;
use komagumi_core::lines::{find, replaced, replacing};
use komagumi_core::manuscript::{HEADER, WHOLE_PAGE};

use super::pour::Pour;
use super::*;
use crate::look::{button, shape_names};

/// ページの小さい絵と、フキダシの名前の幅
const THUMB: f32 = 84.0;
const NAME: f32 = 104.0;
/// 探した言葉の地の色
const FOUND: Color32 = Color32::from_rgb(255, 226, 120);

/// 開いている窓
#[derive(Default)]
pub(super) struct Lines {
    find: String,
    to: String,
    /// 書きかけのセリフ
    drafts: BTreeMap<(u32, String), Editing>,
    /// まだ訳していないものだけを出す
    rest: bool,
    /// 探す欄を選んだ
    ready: bool,
    /// 保存できないまま閉じようとした
    leaving: bool,
    pub(super) pour: Option<Pour>,
}

/// まとめて書き換えたページと、そのあとの版
pub(super) struct Batch {
    pub what: String,
    pub pages: Vec<(u32, String)>,
}

/// 一覧の1行
struct Row {
    page: u32,
    id: String,
    /// `p1/b1` の形
    target: String,
    text: String,
    /// 英語版で、もとの日本語のセリフ
    original: Option<String>,
    about: String,
    /// 編集ロック中のページなので、読むだけ
    locked: bool,
}

enum Do {
    Go(u32, String),
    Swap(u32, String, String),
    SwapAll,
    Back,
    Close,
}

#[cfg(test)]
impl Lines {
    pub(super) fn set_words(&mut self, find: &str, to: &str) {
        (self.find, self.to) = (find.into(), to.into());
    }

    pub(super) fn drafts_in_trouble(&self) -> bool {
        self.drafts.values().any(|d| d.problem.is_some())
    }
}

/// 欄の名前
fn field_of(page: u32, id: &str) -> egui::Id {
    egui::Id::unique(("line", page, id))
}

/// 探した言葉に地の色を付けて、文字を並べる
fn marked(ui: &egui::Ui, text: &str, query: &str, width: f32) -> Arc<egui::Galley> {
    let plain = egui::TextFormat {
        font_id: egui::FontId::proportional(15.0),
        color: ui.visuals().text_color(),
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    let mut at = 0;
    for range in find(text, query) {
        job.append(&text[at..range.start], 0.0, plain.clone());
        job.append(&text[range.clone()], 0.0, egui::TextFormat { background: FOUND, ..plain.clone() });
        at = range.end;
    }
    job.append(&text[at..], 0.0, plain);
    ui.fonts_mut(|f| f.layout_job(job))
}

impl Work {
    pub(super) fn open_lines(&mut self, ctx: &egui::Context) {
        self.notice = None;
        self.told = None;
        if self.leave(ctx) {
            // もう戻せないものは、出さない
            let held = |(page, version): &(u32, String)| self.pages.get(page).is_some_and(|s| s.version == *version);
            self.batch = self.batch.take().filter(|b| b.pages.iter().any(held));
            self.lines = Some(Lines::default());
        }
    }

    /// 書きかけを全部保存する。保存できないものが残れば `false`
    pub(super) fn save_lines(&mut self) -> bool {
        let keys: Vec<_> = self.lines.iter().flat_map(|l| l.drafts.keys().cloned()).collect();
        keys.into_iter().fold(true, |saved, (page, id)| self.save_line(page, &id) && saved)
    }

    fn save_line(&mut self, page: u32, id: &str) -> bool {
        let key = (page, id.to_owned());
        let Some(draft) = self.lines.as_mut().and_then(|l| l.drafts.get_mut(&key)) else { return true };
        if !draft.dirty() && draft.problem.is_none() {
            return true;
        }
        let saved = draft.save(&self.root, self.edition).is_ok();
        if saved {
            self.rescan(page);
        }
        saved
    }

    /// 読み直したファイルに、書きかけを合わせる。ファイルと同じになったものは忘れる
    fn sync_lines(&mut self, ctx: &egui::Context) {
        let Some(lines) = &mut self.lines else { return };
        lines.drafts.retain(|(page, id), draft| {
            let Some(state) = self.pages.get(page) else { return false };
            if !state.fresh() || state.stale {
                return true;
            }
            let now = state.placed.as_ref().and_then(|p| p.1.balloons.iter().find(|b| b.id == *id));
            draft.sync(now.map(|b| b.words()));
            draft.dirty() || draft.problem.is_some() || ctx.memory(|m| m.has_focus(field_of(*page, id)))
        });
    }

    /// 窓に並べるセリフ。探す言葉があれば、それを含むものと、書きかけのもの
    fn rows(&self, Lines { find: query, drafts, rest, .. }: &Lines) -> Vec<Row> {
        let mut rows = vec![];
        for (page, state) in &self.pages {
            let Some((_, written)) = &state.placed else { continue };
            for b in &written.balloons {
                let draft = drafts.contains_key(&(*page, b.id.clone()));
                // 英語版では、もとのセリフの言葉でも探せる
                let has = |text: &str| !find(text, query).is_empty();
                if !query.is_empty() && !draft && !has(b.words()) && !b.original.as_deref().is_some_and(has) {
                    continue;
                }
                if *rest && !draft && !b.untranslated {
                    continue;
                }
                let shape = shape_names().into_iter().find(|s| s.0 == b.shape).map_or("", |s| s.1);
                let home = match b.panel.as_str() {
                    HEADER => tr!("コマの上", "Header"),
                    WHOLE_PAGE => tr!("ページ", "Page"),
                    id => id,
                };
                rows.push(Row {
                    page: *page,
                    id: b.id.clone(),
                    target: format!("{}/{}", b.panel, b.id),
                    text: b.words().to_owned(),
                    original: b.original.clone(),
                    about: format!("{home}　{shape}"),
                    locked: written.locked,
                });
            }
        }
        rows
    }

    pub(super) fn show_lines(&mut self, ctx: &egui::Context, ime: &mut Ime) {
        if self.lines.as_ref().is_some_and(|l| l.pour.is_some()) {
            self.show_pour(ctx, ime);
            return;
        }
        self.sync_lines(ctx);
        let Some(mut lines) = self.lines.take() else { return };
        let rows = self.rows(&lines);
        let translated = self.edition.map(|_| self.translated());
        let (mut chosen, mut left, mut dropped) = (None, vec![], vec![]);
        let screen = ctx.content_rect().size();
        let ready = self.pages.values().all(PageState::fresh);
        let shown = egui::Modal::new(egui::Id::unique("lines")).show(ctx, |ui| {
            ui.set_width((screen.x - 80.0).min(860.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("セリフ一覧", "Dialogue")).strong().size(18.0));
                let about = tr!("台本テキストを貼り付けて、フキダシにまとめて流し込みます", "Paste a script to import dialogue into balloons at once");
                if button(ui, icons::ARTICLE, tr!("台本流し込み…", "Import script...")).on_hover_text(about).clicked() {
                    lines.pour = Some(Pour::default());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if button(ui, icons::X, tr!("閉じる", "Close")).clicked() {
                        chosen = Some(Do::Close);
                    }
                });
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(icon(icons::MAGNIFYING_GLASS));
                let mut field = |ui: &mut egui::Ui, name: &str, text: &mut String, hint: &str| {
                    let id = egui::Id::unique(("lines", name));
                    let field = egui::TextEdit::singleline(text).id(id).desired_width(190.0).event_filter(FILTER);
                    let field = ui.add(field.hint_text(hint));
                    if field.has_focus() {
                        ime.keep_undo(ui.ctx(), id);
                    }
                    field
                };
                let about = tr!("ルビと改行を無視して検索します（ルビ付きの語句はルビごと置換されます）", "Ignores ruby and line breaks when searching (replacing a word with ruby replaces its ruby too)");
                let first = field(ui, "find", &mut lines.find, tr!("検索", "Find")).on_hover_text(about);
                if !std::mem::replace(&mut lines.ready, true) {
                    first.request_focus();
                }
                ui.label("→");
                field(ui, "to", &mut lines.to, tr!("置換後", "Replace with"));
                if !lines.find.is_empty() {
                    let count: usize =
                        rows.iter().filter(|r| !r.locked).map(|r| find(&r.text, &lines.find).len()).sum();
                    let all = egui::Button::new((icon(icons::SWAP), trf!("{count}か所をすべて置換", "Replace all ({count})")));
                    let able = count > 0 && ready && lines.find != lines.to;
                    let about = tr!("全ページを一括置換します（直後ならまとめて元に戻せます）", "Replace across all pages at once (can be undone immediately afterward)");
                    if ui.add_enabled(able, all).on_hover_text(about).clicked() {
                        chosen = Some(Do::SwapAll);
                    }
                }
            });
            if let Some([done, all]) = translated {
                ui.horizontal(|ui| {
                    ui.label(trf!("翻訳済み {done}/{all}", "Translated: {done}/{all}"));
                    ui.checkbox(&mut lines.rest, tr!("未翻訳のみ表示", "Untranslated only"));
                });
            }
            if let Some(batch) = &self.batch {
                ui.horizontal_wrapped(|ui| {
                    ui.label(icon(icons::CHECK_CIRCLE).color(DONE));
                    ui.colored_label(DONE, &batch.what);
                    let back = button(ui, icons::ARROW_U_UP_LEFT, tr!("まとめて元に戻す", "Undo all"));
                    if back.on_hover_text(tr!("一括処理の後に個別編集されたページはスキップします", "Skip pages edited individually since this batch change")).clicked()
                    {
                        chosen = Some(Do::Back);
                    }
                });
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(ERROR, notice);
            }
            if lines.leaving {
                ui.colored_label(ERROR, tr!("未保存のセリフがあります。もう一度閉じると変更を破棄します", "Some text is unsaved. Close again to discard changes"));
            }
            ui.separator();
            if rows.is_empty() {
                ui.weak(if lines.find.is_empty() && lines.rest {
                    tr!("すべて翻訳済みです", "All lines are translated")
                } else if lines.find.is_empty() {
                    tr!("セリフがありません", "No dialogue yet")
                } else {
                    tr!("一致するセリフが見つかりません", "No matches")
                });
            }
            // お知らせが出ても、窓の大きさを変えない
            let told = [self.batch.is_some(), self.notice.is_some(), lines.leaving, translated.is_some()];
            let told = told.into_iter().filter(|t| *t).count() as f32 * 32.0;
            let height = (screen.y - 210.0 - told).max(160.0);
            let list = egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height);
            list.auto_shrink(false).show(ui, |ui| {
                for page in rows.chunk_by(|a, b| a.page == b.page) {
                    let (number, state) = (page[0].page, &self.pages[&page[0].page]);
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(THUMB);
                            ui.label(RichText::new(trf!("{number}ページ", "Page {number}")).strong());
                            if let Some(thumb) = &state.thumb {
                                let [w, h] = state.size;
                                ui.add(egui::Image::new(thumb).fit_to_exact_size(vec2(THUMB, THUMB * h / w)));
                            }
                        });
                        ui.vertical(|ui| {
                            if page[0].locked {
                                ui.horizontal(|ui| {
                                    ui.label(icon(icons::LOCK).color(PICKED));
                                    ui.weak(tr!("編集ロック中のため閲覧のみ可能です（一括置換の対象外）", "Locked - read-only (skipped by Replace all)"));
                                });
                            }
                            if state.stale {
                                ui.colored_label(
                                    ERROR,
                                    tr!("原稿を読み込めないため前回の内容を表示しています。エラーを修正すると編集できます", "Could not load this page; showing the last valid version. Fix the errors to edit it"),
                                );
                            }
                            for row in page {
                                ui.horizontal_top(|ui| {
                                    let name = ui.vertical(|ui| {
                                        ui.set_width(NAME);
                                        let name = egui::Button::new(&row.id).frame(false);
                                        let name = ui.add(name).on_hover_cursor(CursorIcon::PointingHand);
                                        ui.label(RichText::new(&row.about).weak().size(11.0));
                                        name.on_hover_text(tr!("クリックしてページ上でこのフキダシを選択します", "Select this balloon on the page"))
                                    });
                                    if name.inner.clicked() {
                                        chosen = Some(Do::Go(row.page, row.target.clone()));
                                    }
                                    let key = (row.page, row.id.clone());
                                    let draft = lines.drafts.get(&key);
                                    let mut text = draft.map_or_else(|| row.text.clone(), |d| d.text.clone());
                                    let hit =
                                        !row.locked && !lines.find.is_empty() && !find(&text, &lines.find).is_empty();
                                    let side = if hit { 104.0 } else { 0.0 };
                                    ui.vertical(|ui| {
                                        ui.set_width(ui.available_width() - side - 16.0);
                                        if let Some(original) = &row.original {
                                            ui.label(original);
                                        }
                                        let id = field_of(row.page, &row.id);
                                        let query = lines.find.clone();
                                        let mut layout = |ui: &egui::Ui, text: &dyn egui::TextBuffer, width: f32| {
                                            marked(ui, text.as_str(), &query, width)
                                        };
                                        let edit = egui::TextEdit::multiline(&mut text)
                                            .id(id)
                                            .desired_rows(1)
                                            .desired_width(f32::INFINITY)
                                            .event_filter(FILTER)
                                            .interactive(!row.locked)
                                            .layouter(&mut layout);
                                        let edit = ui.add(edit);
                                        if edit.has_focus() {
                                            ime.keep_undo(ui.ctx(), id);
                                        }
                                        if edit.changed() {
                                            let new = || Editing::new(row.page, row.id.clone(), row.text.clone());
                                            lines.drafts.entry(key.clone()).or_insert_with(new).text = text;
                                            lines.leaving = false;
                                        }
                                        let mut save = edit.lost_focus();
                                        if let Some(draft) = lines.drafts.get_mut(&key) {
                                            let (again, drop) = trouble(ui, draft);
                                            save |= again;
                                            if drop {
                                                dropped.push(key.clone());
                                            }
                                        }
                                        if save {
                                            left.push(key.clone());
                                        }
                                    });
                                    if hit {
                                        let swap = ui.add_enabled(ready, egui::Button::new(tr!("置換", "Replace")));
                                        if swap.on_hover_text(tr!("このセリフ内のみ置換します", "Replace in this balloon only")).clicked() {
                                            let now = lines.drafts.get(&key).map_or(&row.text, |d| &d.text).clone();
                                            chosen = Some(Do::Swap(row.page, row.id.clone(), now));
                                        }
                                    }
                                });
                                ui.add_space(2.0);
                            }
                        });
                    });
                    ui.separator();
                }
                ui.weak(tr!("入力欄の外をクリックすると自動保存されます（1欄＝1フキダシ）", "Each field corresponds to one balloon. Click outside a field to save automatically"));
            });
        });
        let closing = shown.should_close() && !shown.backdrop_response.clicked() && !ime.converting();
        for key in dropped {
            lines.drafts.remove(&key);
        }
        self.lines = Some(lines);
        for (page, id) in left {
            self.save_line(page, &id);
        }
        match chosen.or_else(|| closing.then_some(Do::Close)) {
            Some(Do::Go(page, target)) => {
                if self.save_lines() {
                    self.lines = None;
                    self.pick_result(ctx, page, target);
                }
            }
            Some(Do::Swap(page, id, now)) => self.swap_line(page, id, &now),
            Some(Do::SwapAll) => self.swap_all(),
            Some(Do::Back) => self.undo_batch(),
            Some(Do::Close) => {
                let leaving = self.lines.as_ref().is_some_and(|l| l.leaving);
                if self.save_lines() || leaving {
                    self.lines = None;
                    self.notice = None;
                } else if let Some(lines) = &mut self.lines {
                    lines.leaving = true;
                }
            }
            None => {}
        }
    }

    /// 1つのフキダシの中で置き換える
    fn swap_line(&mut self, page: u32, id: String, now: &str) {
        let Some(lines) = &mut self.lines else { return };
        let Some((text, _)) = replaced(now, &lines.find, &lines.to) else { return };
        let draft =
            lines.drafts.entry((page, id.clone())).or_insert_with(|| Editing::new(page, id.clone(), now.into()));
        draft.text = text;
        self.save_line(page, &id);
    }

    fn swap_all(&mut self) {
        self.notice = None;
        let Some((query, to)) = self.lines.as_ref().map(|l| (l.find.clone(), l.to.clone())) else { return };
        // 書きかけは、保存してから置き換える。読み直すまでは、ボタンを押せない
        if self.lines.as_ref().is_some_and(|l| l.drafts.values().any(Editing::dirty)) {
            self.save_lines();
            return;
        }
        let written =
            self.pages.iter().filter(|(_, s)| !s.stale).filter_map(|(n, s)| Some((*n, s.placed.as_ref()?.1.clone())));
        let written = written.filter(|(_, page)| !page.locked);
        let plans: Vec<_> = written
            .map(|(n, page)| {
                let (changes, edits) = replacing(&page, &query, &to);
                (n, page, changes.iter().map(|c| c.count).sum::<usize>(), edits)
            })
            .filter(|p| !p.3.is_empty())
            .collect();
        let (mut count, mut done) = (0, vec![]);
        for (page, base, found, edits) in plans {
            if self.put(page, &base, edits) {
                count += found;
                done.push(page);
            } else {
                break;
            }
        }
        let what = if to.is_empty() {
            trf!("「{query}」{count}か所を削除しました", "Deleted \"{query}\" ({count}x)")
        } else {
            trf!("「{query}」{count}か所を「{to}」に置換しました", "Replaced \"{query}\" with \"{to}\" ({count}x)")
        };
        self.batched(what, done);
    }

    /// まとめて書き換えたことを覚える
    pub(super) fn batched(&mut self, what: String, pages: Vec<u32>) {
        let read =
            |page: u32| Some((page, version(&std::fs::read_to_string(Target::Page(page).path(&self.root)).ok()?)));
        let pages: Vec<_> = pages.into_iter().filter_map(read).collect();
        if !pages.is_empty() {
            self.batch = Some(Batch { what, pages });
        }
    }

    /// まとめて書き換えたページを、書き換える前に戻す。そのあとで変わったページには触らない
    fn undo_batch(&mut self) {
        self.notice = None;
        if !self.save_lines() {
            return;
        }
        let Some(batch) = self.batch.take() else { return };
        let mut kept = vec![];
        for (page, version) in batch.pages {
            if history::travel(&self.root, Target::Page(page), Some(&version), Step::Undo).is_ok() {
                self.rescan(page);
            } else {
                kept.push(page.to_string());
            }
        }
        if !kept.is_empty() {
            let pages = kept.join(tr!("、", ", "));
            self.notice = Some(trf!(
                "{pages}ページはその後に変更されたためスキップしました。ページを開いて「元に戻す」から操作してください",
                "Skipped pages modified since then: {pages}. Open each page and use Undo instead"
            ));
        }
    }
}
