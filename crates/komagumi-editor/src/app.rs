//! 画面。左にページの一覧、中央にページ、右にセリフ、下に検査結果を出す。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui::text_edit::TextEditState;
use eframe::egui::{self, Color32, Event, Key, Modifiers, Rect, RichText, ViewportCommand, pos2, vec2};
use komagumi_core::Diagnostic;
use komagumi_core::diagnostic::Severity;
use komagumi_core::edit::Edit;
use komagumi_core::history::{self, Neighbors, Step, Target};
use komagumi_core::manuscript::BOOK_FILE;
use komagumi_render::Rendered;

use crate::editing::{Editing, Problem, Synced};
use crate::fixing;
use crate::ime::{FILTER, Ime};
use crate::loader::{Book, Change, Draft, Kind, Mark, PageView, Picture, Update};
use crate::worker::{Request, Worker};

const ERROR: Color32 = Color32::from_rgb(200, 40, 40);
const WARNING: Color32 = Color32::from_rgb(170, 110, 0);
const CHANGED: Color32 = Color32::from_rgb(230, 120, 0);
const PICKED: Color32 = Color32::from_rgb(40, 110, 220);

/// 一覧の絵の幅
const THUMB: f32 = 96.0;
/// ページの周りの余白（mm）
const MARGIN: f32 = 4.0;
/// 大きい絵の解像度の範囲と刻み。拡大の途中で何度も描き直さないよう、粗く刻む
const DPI: [f32; 2] = [75.0, 400.0];
const DPI_STEP: f32 = 25.0;

#[derive(Default)]
pub struct App {
    work: Option<Work>,
    ime: Ime,
}

/// 開いている作品
struct Work {
    root: PathBuf,
    worker: Worker,
    book: Option<Book>,
    pages: BTreeMap<u32, PageState>,
    selected: u32,
    picture: Option<(u32, egui::TextureHandle)>,
    /// 最後に頼んだ大きい絵
    wanted: Option<(u32, f32)>,
    /// 検査結果で選んだもの（ページと対象）
    picked: Option<(u32, String)>,
    /// 中央に見えている範囲（ページ上のmm）
    visible: Rect,
    /// ページ全体が入る大きさにするか
    fit: bool,
    /// 一覧を、選んだページまで動かす
    reveal: bool,
    /// 書いているセリフ
    editing: Option<Editing>,
    /// 次に描くときに、セリフの欄を選ぶ
    focus: bool,
    /// 絵に入れてもらった書きかけ
    drafted: Option<Draft>,
    /// 最後にファイルを書き換えたときの頼みの番号。これより前に読んだページは、セリフを合わせるのに使わない
    since: u64,
    /// 変換が終わったら保存する
    save_later: bool,
    neighbors: Neighbors,
    /// 選んだ直し方。書きかけを保存したときは、検査し直すまで待つ
    fixing: Option<(u32, Edit)>,
    /// 元に戻せなかった理由など
    notice: Option<String>,
    /// 保存できないまま閉じようとした
    closing: bool,
}

#[derive(Default)]
struct PageState {
    size: [f32; 2],
    thumb: Option<egui::TextureHandle>,
    marks: Vec<Mark>,
    /// 前に見たときから変わった場所
    changes: Vec<Change>,
    /// 変わってから、まだ見ていない
    unseen: bool,
    /// 原稿を読めず、前の絵を出している
    stale: bool,
    diagnostics: Vec<Diagnostic>,
    /// 検査した原稿の版
    version: String,
    /// 検査する前に受け取っていた、最後の頼みの番号
    seen: u64,
}

impl PageState {
    fn count(&self, severity: Severity) -> usize {
        self.diagnostics.iter().filter(|d| d.severity == severity).count()
    }

    /// 検査結果の対象がある場所
    fn rect_of(&self, target: &str) -> Option<[f32; 4]> {
        self.marks.iter().find(|m| m.target == target).map(|m| m.rect)
    }
}

impl App {
    /// eguiに渡す前の入力を受け取る
    pub fn receive_input(&mut self, events: &mut Vec<Event>) {
        self.ime.receive(events);
    }

    pub fn open(&mut self, path: &Path, ctx: &egui::Context) {
        if self.work.as_mut().is_some_and(|w| !w.leave(ctx)) {
            return;
        }
        let root = root_of(path);
        let ctx = ctx.clone();
        let worker = Worker::new(root.clone(), move || ctx.request_repaint());
        self.work = Some(Work {
            root,
            worker,
            book: None,
            pages: BTreeMap::new(),
            selected: 0,
            picture: None,
            wanted: None,
            picked: None,
            visible: Rect::ZERO,
            fit: true,
            reveal: false,
            editing: None,
            focus: false,
            drafted: None,
            since: 0,
            save_later: false,
            neighbors: Neighbors::default(),
            fixing: None,
            notice: None,
            closing: false,
        });
    }

    /// `window` は、フォルダを選ぶ窓を重ねる相手
    pub fn show(&mut self, ui: &mut egui::Ui, window: Option<&eframe::Frame>) {
        let dropped = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()));
        let mut open = dropped;
        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("作品を開く…").clicked() {
                    let mut dialog = rfd::FileDialog::new().set_title("作品のフォルダを選ぶ");
                    if let Some(window) = window {
                        dialog = dialog.set_parent(window);
                    }
                    if let Some(near) = self.work.as_ref().and_then(|w| w.root.parent()) {
                        dialog = dialog.set_directory(near);
                    }
                    open = dialog.pick_folder().or(open.take());
                }
                if let Some(work) = &mut self.work {
                    work.bar(ui);
                }
            });
            ui.add_space(4.0);
        });
        if let Some(path) = open {
            self.open(&path, ui.ctx());
        }
        match &mut self.work {
            Some(work) => {
                work.show(ui, &mut self.ime);
                work.close(ui.ctx());
            }
            None => {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new("作品のフォルダを、ここにドラッグしてください").size(20.0));
                    });
                });
            }
        }
        self.ime.watch_focus(ui.ctx());
    }

    /// 開いたページの絵が全部届いたか
    pub fn ready(&self) -> bool {
        self.work.as_ref().is_none_or(|w| {
            let settled = |b: &Book| b.pages.iter().all(|n| w.pages.contains_key(n));
            w.book.as_ref().is_some_and(settled) && (w.pages.is_empty() || w.picture.is_some())
        })
    }
}

/// フォルダの中のファイルやページを渡されたときも、作品のフォルダを探す
fn root_of(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    path.ancestors().find(|p| p.join(BOOK_FILE).exists()).unwrap_or(&path).to_owned()
}

impl Work {
    fn show(&mut self, ui: &mut egui::Ui, ime: &mut Ime) {
        self.receive(ui.ctx());
        self.keys(ui, ime);
        // AIに頼もうと別のアプリへ移ったときに、今のセリフがファイルに入っているようにする
        self.save_later |= ui.input(|i| i.events.contains(&Event::WindowFocused(false)));
        if self.save_later && !ime.converting() {
            self.save_later = false;
            self.save(ui.ctx());
        }
        if let Some(error) = self.book.as_ref().and_then(|b| b.error.as_ref()) {
            egui::Panel::top("error").show(ui, |ui| {
                ui.colored_label(ERROR, error);
            });
        }
        egui::Panel::left("pages").resizable(false).exact_size(THUMB + 40.0).show(ui, |ui| self.list(ui));
        egui::Panel::right("text").resizable(true).default_size(260.0).show(ui, |ui| self.words(ui, ime));
        egui::Panel::bottom("check").resizable(true).default_size(150.0).show(ui, |ui| self.results(ui));
        egui::CentralPanel::default().show(ui, |ui| self.page(ui));
    }

    fn receive(&mut self, ctx: &egui::Context) {
        let updates: Vec<_> = self.worker.updates().collect();
        for update in updates {
            match update {
                Update::Book(book) => {
                    self.pages.retain(|n, _| book.pages.contains(n));
                    if !book.pages.contains(&self.selected) {
                        // 消えたページの近くへ移る
                        let near = book.pages.iter().min_by_key(|n| n.abs_diff(self.selected));
                        self.go(near.copied().unwrap_or_default());
                    }
                    self.book = Some(book);
                }
                Update::Page(page) => {
                    self.receive_page(ctx, *page);
                    self.fix_now();
                }
                Update::Picture(picture) => self.receive_picture(ctx, &picture),
                Update::History(page, neighbors) => {
                    if page == self.selected {
                        self.neighbors = neighbors;
                    }
                }
            }
        }
    }

    fn receive_page(&mut self, ctx: &egui::Context, page: PageView) {
        let state = self.pages.entry(page.number).or_default();
        state.diagnostics = page.diagnostics;
        state.version = page.version;
        state.seen = page.seen;
        state.stale = page.drawn.is_none();
        let Some(drawn) = page.drawn else { return };
        state.size = drawn.size;
        state.marks = drawn.marks;
        // 見た目の変わらない書き換えでは、前の強調を残す
        if !drawn.changes.is_empty() {
            state.changes = drawn.changes;
            state.unseen = page.number != self.selected;
        }
        if let Some(thumb) = &drawn.thumb {
            state.thumb = Some(texture(ctx, "thumb", thumb));
        }
        if let Some(picture) = drawn.picture {
            self.receive_picture(ctx, &picture);
        }
        if page.seen >= self.since {
            self.sync(ctx, page.number);
        }
    }

    fn receive_picture(&mut self, ctx: &egui::Context, picture: &Picture) {
        if picture.page == self.selected {
            self.picture = Some((picture.page, texture(ctx, "page", &picture.image)));
        }
    }

    /// 書いているセリフを、読み直したファイルに合わせる
    fn sync(&mut self, ctx: &egui::Context, page: u32) {
        let Some(editing) = self.editing.as_mut().filter(|e| e.page == page) else { return };
        let marks = &self.pages[&page].marks;
        let file = marks.iter().find(|m| m.balloon() == Some(&editing.id)).and_then(|m| m.text.as_deref());
        match editing.sync(file) {
            Synced::Same => {}
            Synced::Replaced => forget_typing(ctx, editing),
            Synced::Closed => {
                self.editing = None;
                self.picked = None;
            }
        }
    }

    /// フキダシを選んで、セリフを書けるようにする
    fn edit(&mut self, ctx: &egui::Context, page: u32, target: &str) {
        let find = |w: &Self| w.pages.get(&page)?.marks.iter().find(|m| m.target == target).cloned();
        let Some(id) = find(self).and_then(|m| m.balloon().map(str::to_owned)) else { return };
        self.focus = true;
        if self.editing.as_ref().is_some_and(|e| e.page == page && e.id == id) {
            return;
        }
        if !self.leave(ctx) {
            return;
        }
        let Some(text) = find(self).and_then(|m| m.text) else { return };
        let editing = Editing::new(page, id, text);
        forget_typing(ctx, &editing);
        self.editing = Some(editing);
        self.picked = Some((page, target.to_owned()));
    }

    /// 保存する。保存できず、決めてもらうことが残ったら `false`
    fn save(&mut self, ctx: &egui::Context) -> bool {
        let Some(editing) = &mut self.editing else { return true };
        if !editing.dirty() && editing.problem.is_none() {
            return true;
        }
        if editing.save(&self.root).is_err() {
            return false;
        }
        self.closing = false;
        forget_typing(ctx, editing);
        // 読み直すまでの間に選び直しても、保存したセリフから始められるようにする
        let state = self.pages.get_mut(&editing.page);
        if let Some(mark) = state.and_then(|s| s.marks.iter_mut().find(|m| m.balloon() == Some(&editing.id))) {
            mark.text = Some(editing.text.clone());
        }
        self.rescan();
        true
    }

    /// ファイルを書き換えたあとに呼ぶ
    fn rescan(&mut self) {
        self.drafted = None;
        self.worker.tell(Request::Draft(None));
        self.since = self.worker.tell(Request::Rescan);
    }

    /// 保存して、欄を閉じる
    fn leave(&mut self, ctx: &egui::Context) -> bool {
        let saved = self.save(ctx);
        if saved {
            self.editing = None;
            self.picked = None;
        }
        saved
    }

    /// 閉じる前に保存する。保存できないときは、1度だけ引き止める
    fn close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing && !self.save(ctx) {
            self.closing = true;
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
    }

    /// 見ているページを、AIの編集も含めて1つ戻すか、やり直す
    fn travel(&mut self, ctx: &egui::Context, step: Step) {
        if !self.save(ctx) {
            return;
        }
        let done = history::travel(&self.root, Target::Page(self.selected), None, step);
        self.notice = done.err().map(|e| e.to_string());
        self.rescan();
    }

    /// 検査結果の候補を使って直す
    fn fix(&mut self, ctx: &egui::Context, page: u32, edit: Edit) {
        self.notice = None;
        if self.save(ctx) {
            self.fixing = Some((page, edit));
            self.fix_now();
        }
    }

    /// 選んだ直し方を使う。今の原稿を検査した結果に、同じ候補がまだあるときだけ直す
    fn fix_now(&mut self) {
        let Some((page, edit)) = &self.fixing else { return };
        let Some(state) = self.pages.get(page).filter(|s| s.seen >= self.since) else { return };
        let done = if state.diagnostics.iter().any(|d| d.fixes.contains(edit)) {
            fixing::apply(&self.root, *page, &state.version, edit)
        } else {
            Err(fixing::CHANGED.into())
        };
        self.notice = done.err();
        self.fixing = None;
        self.rescan();
    }

    /// ページを移る。保存できないセリフがあれば、そこに残る
    fn select(&mut self, ctx: &egui::Context, page: u32) {
        if page != self.selected && self.leave(ctx) {
            self.go(page);
        }
    }

    fn go(&mut self, page: u32) {
        if page == self.selected {
            return;
        }
        self.neighbors = Neighbors::default();
        self.notice = None;
        // 見終わったページの強調は消す
        if let Some(old) = self.pages.get_mut(&self.selected) {
            old.changes.clear();
        }
        self.selected = page;
        self.reveal = true;
        self.fit = true;
        if let Some(state) = self.pages.get_mut(&page) {
            state.unseen = false;
        }
    }

    /// 前後のページへ移る
    fn turn(&mut self, ctx: &egui::Context, step: isize) {
        let Some(book) = &self.book else { return };
        let Some(at) = book.pages.iter().position(|n| *n == self.selected) else { return };
        if let Some(page) = at.checked_add_signed(step).and_then(|i| book.pages.get(i)) {
            self.select(ctx, *page);
        }
    }

    fn keys(&mut self, ui: &egui::Ui, ime: &Ime) {
        let ctx = ui.ctx();
        if ime.converting() {
            return;
        }
        // 書きかけがあるうちは、打った文字を欄の中で戻す。なければページの編集を戻す
        let (undo, redo) = match self.editing.as_ref().filter(|e| ctx.memory(|m| m.has_focus(field(e)))) {
            Some(e) => (!e.dirty(), !e.dirty() && !can_retype(ctx, e)),
            None => (true, true),
        };
        let key = |m, k| ui.input_mut(|i| i.consume_key(m, k));
        if redo && (key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || key(Modifiers::COMMAND, Key::Y)) {
            self.travel(ctx, Step::Redo);
        } else if undo && !ui.input(|i| i.modifiers.shift) && key(Modifiers::COMMAND, Key::Z) {
            self.travel(ctx, Step::Undo);
        } else if key(Modifiers::COMMAND, Key::S) {
            self.save(ctx);
        }
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let rtl = self.book.as_ref().is_none_or(|b| b.rtl);
        // 右から左へ読む本では、左が次のページ
        let (next, back) = if rtl { (Key::ArrowLeft, Key::ArrowRight) } else { (Key::ArrowRight, Key::ArrowLeft) };
        let pressed = |keys: [Key; 3]| ui.input(|i| keys.iter().any(|k| i.key_pressed(*k)));
        if pressed([next, Key::ArrowDown, Key::PageDown]) {
            self.turn(ctx, 1);
        }
        if pressed([back, Key::ArrowUp, Key::PageUp]) {
            self.turn(ctx, -1);
        }
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        let Some(book) = &self.book else {
            ui.spinner();
            return;
        };
        ui.label(RichText::new(&book.title).strong()).on_hover_text(self.root.display().to_string());
        ui.separator();
        ui.label(format!("{}ページ", self.selected));
        if ui.add_enabled(!self.fit, egui::Button::new("全体を表示")).clicked() {
            self.fit = true;
        }
        let Neighbors { undo, redo } = self.neighbors.clone();
        for (name, note, step) in [("元に戻す", undo, Step::Undo), ("やり直す", redo, Step::Redo)] {
            // 書きかけは、保存してから戻す
            let writing = matches!(step, Step::Undo) && self.editing.as_ref().is_some_and(Editing::dirty);
            let button = ui.add_enabled(note.is_some() || writing, egui::Button::new(name));
            let note = if writing { "書きかけのセリフ".into() } else { note.unwrap_or_default() };
            if button.on_hover_text(format!("{}ページ：{note}", self.selected)).clicked() {
                self.travel(ui.ctx(), step);
            }
        }
        if let Some(notice) = &self.notice {
            ui.colored_label(ERROR, notice);
        }
        let Some(state) = self.pages.get_mut(&self.selected) else { return };
        if state.stale {
            ui.colored_label(ERROR, "原稿を読めないので、前の絵を出しています");
        } else if !state.changes.is_empty() {
            let names: Vec<_> = state
                .changes
                .iter()
                .map(|c| match c.kind {
                    Kind::Added => format!("{}（新しい）", c.target),
                    Kind::Changed => c.target.clone(),
                    Kind::Removed => format!("{}（消えた）", c.target),
                })
                .collect();
            if ui.button("強調を消す").clicked() {
                state.changes.clear();
            }
            ui.add(
                egui::Label::new(RichText::new(format!("変わった場所：{}", names.join("、"))).color(CHANGED))
                    .truncate(),
            );
        }
    }

    fn list(&mut self, ui: &mut egui::Ui) {
        let numbers = self.book.as_ref().map(|b| b.pages.clone()).unwrap_or_default();
        let mut clicked = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.add_space(6.0);
            for number in numbers {
                let state = self.pages.get(&number);
                let selected = number == self.selected;
                let [w, h] = state.map(|s| s.size).filter(|s| s[0] > 0.0).unwrap_or([182.0, 257.0]);
                let size = vec2(THUMB, THUMB * h / w);
                let response = ui
                    .vertical(|ui| {
                        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                        match state.and_then(|s| s.thumb.as_ref()) {
                            Some(thumb) => egui::Image::new(thumb).paint_at(ui, rect),
                            None => _ = ui.painter().rect_filled(rect, 0.0, Color32::WHITE),
                        }
                        let stroke = match (selected, response.hovered()) {
                            (true, _) => egui::Stroke::new(3.0, PICKED),
                            (_, true) => egui::Stroke::new(2.0, Color32::GRAY),
                            _ => egui::Stroke::new(1.0, Color32::LIGHT_GRAY),
                        };
                        ui.painter().rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Outside);
                        if state.is_some_and(|s| s.unseen) {
                            let badge = Rect::from_min_size(rect.min, vec2(36.0, 20.0));
                            ui.painter().rect_filled(badge, 0.0, CHANGED);
                            let font = egui::FontId::proportional(13.0);
                            ui.painter().text(
                                badge.center(),
                                egui::Align2::CENTER_CENTER,
                                "変更",
                                font,
                                Color32::WHITE,
                            );
                        }
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(number.to_string()).strong());
                            let Some(state) = state else { return };
                            for (severity, color, name) in
                                [(Severity::Error, ERROR, "エラー"), (Severity::Warning, WARNING, "注意")]
                            {
                                let count = state.count(severity);
                                if count > 0 {
                                    ui.colored_label(color, format!("{name}{count}"));
                                }
                            }
                        });
                        response
                    })
                    .inner;
                ui.add_space(6.0);
                if selected && self.reveal {
                    response.scroll_to_me(None);
                    self.reveal = false;
                }
                if response.clicked() {
                    clicked = Some(number);
                }
            }
        });
        if let Some(number) = clicked {
            self.select(ui.ctx(), number);
        }
    }

    fn results(&mut self, ui: &mut egui::Ui) {
        let count = |s| self.pages.values().map(|p| p.count(s)).sum::<usize>();
        let (errors, warnings) = (count(Severity::Error), count(Severity::Warning));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("検査結果").strong());
            ui.label(format!("エラー {errors}件、注意 {warnings}件"));
        });
        let (mut clicked, mut chosen) = (None, None);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            // エラーを先に出す
            for severity in [Severity::Error, Severity::Warning] {
                for (number, state) in &self.pages {
                    for d in state.diagnostics.iter().filter(|d| d.severity == severity) {
                        let picked = self.picked.as_ref().is_some_and(|(n, t)| n == number && *t == d.target);
                        let (name, color) = match severity {
                            Severity::Error => ("エラー", ERROR),
                            Severity::Warning => ("注意　", WARNING),
                        };
                        ui.horizontal_top(|ui| {
                            ui.colored_label(color, name);
                            // 選ぶまでは1行にする
                            let message =
                                if picked { &d.message } else { d.message.lines().next().unwrap_or_default() };
                            let mut text = format!("{number}ページ {}　{}", d.target, message.trim_end());
                            if picked {
                                text += &format!("\n直し方：{}", d.hint);
                            }
                            if ui.add(egui::Button::selectable(picked, text).wrap()).clicked() {
                                clicked = Some((*number, d.target.clone()));
                            }
                        });
                        if picked && !d.fixes.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.add_space(48.0);
                                for fix in &d.fixes {
                                    let button = ui.button(fixing::label(fix));
                                    if button.on_hover_text("押すとすぐに直します。「元に戻す」で戻せます").clicked()
                                    {
                                        chosen = Some((*number, fix.clone()));
                                    }
                                }
                            });
                        }
                    }
                }
            }
        });
        if let Some((number, edit)) = chosen {
            self.fix(ui.ctx(), number, edit);
        }
        if let Some((number, target)) = clicked {
            let same = self.picked.as_ref() == Some(&(number, target.clone()));
            if self.leave(ui.ctx()) {
                self.go(number);
                self.edit(ui.ctx(), number, &target);
                self.picked = (!same).then_some((number, target));
                if same {
                    self.editing = None;
                }
            }
        }
    }

    /// 選んだフキダシのセリフ
    fn words(&mut self, ui: &mut egui::Ui, ime: &mut Ime) {
        ui.add_space(4.0);
        ui.label(RichText::new("セリフ").strong());
        let Some(editing) = &mut self.editing else {
            ui.weak("フキダシをクリックすると、ここでセリフを直せます");
            return;
        };
        ui.label(format!("{}ページ {}", editing.page, editing.id));
        let id = field(editing);
        let text = egui::TextEdit::multiline(&mut editing.text)
            .id(id)
            .font(egui::FontId::proportional(18.0))
            .desired_rows(6)
            .desired_width(f32::INFINITY)
            .event_filter(FILTER);
        let response = ui.add(text);
        if std::mem::take(&mut self.focus) {
            response.request_focus();
        }
        ime.keep_undo(ui.ctx(), id);

        let draft = Draft { page: editing.page, id: editing.id.clone(), text: editing.text.clone() };
        let draft = editing.dirty().then_some(draft);
        if self.drafted != draft {
            self.worker.tell(Request::Draft(draft.clone()));
            self.drafted = draft;
        }

        let (mut save, mut undo_all) = (response.lost_focus(), false);
        match editing.problem.clone() {
            Some(Problem::Changed(file)) => {
                ui.colored_label(
                    ERROR,
                    "書いている間に、AIかほかのアプリが同じセリフを書き換えました。どちらを残しますか",
                );
                ui.group(|ui| ui.label(if file.is_empty() { "（空）" } else { &file }));
                ui.horizontal_wrapped(|ui| {
                    undo_all = ui.button("上の文にする").clicked();
                    if ui.button("自分の文で上書き").clicked() {
                        editing.insist();
                        save = true;
                    }
                });
            }
            Some(Problem::Gone) => {
                ui.colored_label(
                    ERROR,
                    "書いている間に、このフキダシが消されました。要る文はコピーしてから、捨ててください",
                );
                undo_all = ui.button("書きかけを捨てる").clicked();
            }
            Some(Problem::Failed(reason)) => {
                ui.colored_label(ERROR, format!("保存できません：{reason}"));
                ui.horizontal_wrapped(|ui| {
                    save |= ui.button("もう一度保存する").clicked();
                    undo_all = ui.button("書きかけを捨てる").clicked();
                });
            }
            None if editing.dirty() => {
                ui.horizontal_wrapped(|ui| {
                    save |= ui.button("保存").on_hover_text("ほかの場所をクリックしても保存します").clicked();
                    undo_all = ui.button("書きかけを捨てる").clicked();
                });
            }
            None => _ = ui.weak("保存してあります"),
        }
        if self.closing {
            ui.colored_label(ERROR, "もう一度閉じると、書きかけを捨てて終わります");
        }
        ui.add_space(6.0);
        ui.weak("ルビは ｜漢字《かんじ》 と書きます");
        if undo_all {
            editing.discard();
            self.closing = false;
            forget_typing(ui.ctx(), editing);
            self.rescan();
        } else if save {
            self.save(ui.ctx());
        }
    }

    fn page(&mut self, ui: &mut egui::Ui) {
        let Some(state) = self.pages.get(&self.selected) else {
            let message = match &self.book {
                Some(b) if b.pages.is_empty() && b.error.is_none() => "この作品には、まだページがありません",
                Some(b) if b.pages.is_empty() => "",
                _ => "読み込んでいます…",
            };
            ui.centered_and_justified(|ui| ui.label(message));
            return;
        };
        let Some(thumb) = &state.thumb else {
            ui.centered_and_justified(|ui| ui.label("このページは読めません。下の検査結果を見てください"));
            return;
        };
        let [w, h] = state.size;
        let sheet = Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h));
        if self.fit {
            self.visible = sheet.expand(MARGIN);
        }
        let texture = match &self.picture {
            Some((page, texture)) if *page == self.selected => texture,
            _ => thumb,
        };
        let space = ui.available_size();
        let picked = self.picked.as_ref().filter(|p| p.0 == self.selected).and_then(|p| state.rect_of(&p.1));
        let scene = egui::Scene::new().zoom_range(0.2..=60.0).max_inner_size([w, h]);
        let mut hovered = None;
        let mut response = scene
            .show(ui, &mut self.visible, |ui| {
                // 1画面ピクセルぶんの長さ（mm）。枠の太さを拡大率によらず同じにする
                let px = 1.0 / ui.ctx().layer_transform_to_global(ui.layer_id()).map_or(1.0, |t| t.scaling);
                ui.allocate_rect(sheet, egui::Sense::hover());
                let painter = ui.painter().clone().with_clip_rect(Rect::EVERYTHING);
                egui::Image::new(texture).paint_at(ui, sheet);
                painter.rect_stroke(sheet, 0.0, egui::Stroke::new(px, Color32::GRAY), egui::StrokeKind::Outside);
                let frame = |rect: [f32; 4], color, width: f32| {
                    let rect = on_sheet(rect).intersect(sheet).expand(2.0 * px);
                    painter.rect_stroke(
                        rect,
                        2.0 * px,
                        egui::Stroke::new(width * px, color),
                        egui::StrokeKind::Outside,
                    );
                };
                for change in &state.changes {
                    frame(change.rect, CHANGED, if change.kind == Kind::Removed { 1.0 } else { 3.0 });
                }
                if let Some(rect) = picked {
                    frame(rect, PICKED, 3.0);
                }
                let pointer = ui
                    .ctx()
                    .pointer_latest_pos()
                    .and_then(|p| Some(ui.ctx().layer_transform_from_global(ui.layer_id())? * p));
                // 後のものほど上に描いてある
                let pointer = pointer.filter(|p| ui.clip_rect().contains(*p));
                hovered = pointer.and_then(|p| state.marks.iter().rev().find(|m| on_sheet(m.rect).contains(p)));
                if let Some(mark) = hovered {
                    frame(mark.rect, Color32::from_black_alpha(90), 1.0);
                }
            })
            .response;
        let clicked = response.clicked().then(|| hovered.map(|m| m.target.clone()));
        if response.double_clicked() {
            self.fit = true;
        } else if response.changed() {
            self.fit = false;
        }
        if let Some(mark) = hovered {
            let text = match &mark.text {
                Some(text) => format!("{}ページ {}\n{text}", self.selected, mark.target),
                None => format!("{}ページ {}", self.selected, mark.target),
            };
            response = response.on_hover_text_at_pointer(text);
        }
        let _ = response;

        // 画面のピクセルに合う解像度で描いてもらう
        let scale = (space.x / self.visible.width()).min(space.y / self.visible.height());
        let dpi = scale * ui.ctx().pixels_per_point() * 25.4;
        let limit = ui.input(|i| i.max_texture_side) as f32 / w.max(h) * 25.4;
        let dpi = ((dpi / DPI_STEP).ceil() * DPI_STEP).clamp(DPI[0], DPI[1]).min(limit.floor());
        if self.wanted != Some((self.selected, dpi)) {
            self.wanted = Some((self.selected, dpi));
            self.worker.tell(Request::Look(self.selected, dpi));
        }
        match clicked {
            Some(Some(target)) if target.contains('/') => self.edit(ui.ctx(), self.selected, &target),
            Some(_) => _ = self.leave(ui.ctx()),
            None => {}
        }
    }
}

/// セリフの欄の名前。元に戻す履歴がまざらないよう、フキダシごとに分ける
fn field(editing: &Editing) -> egui::Id {
    egui::Id::unique(("text", editing.page, editing.id.as_str()))
}

/// 欄の中の「元に戻す」を空にする。保存したあとは、ページの履歴のほうで戻す
fn forget_typing(ctx: &egui::Context, editing: &Editing) {
    if let Some(mut state) = TextEditState::load(ctx, field(editing)) {
        state.clear_undoer();
        state.store(ctx, field(editing));
    }
}

/// 欄の中で、やり直せる文字があるか
fn can_retype(ctx: &egui::Context, editing: &Editing) -> bool {
    let state = TextEditState::load(ctx, field(editing));
    state.and_then(|s| Some(s.undoer().has_redo(&(s.cursor.char_range()?, editing.text.clone())))).unwrap_or(false)
}

fn on_sheet([l, t, r, b]: [f32; 4]) -> Rect {
    Rect::from_min_max(pos2(l, t), pos2(r, b))
}

fn texture(ctx: &egui::Context, name: &str, image: &Rendered) -> egui::TextureHandle {
    let size = [image.width as usize, image.height as usize];
    ctx.load_texture(name, egui::ColorImage::from_rgb(size, &image.rgb), egui::TextureOptions::LINEAR)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput};

    use super::*;
    use crate::testing::{self, PAGE};

    /// 窓を開かずに画面を動かす
    struct Screen {
        ctx: egui::Context,
        app: App,
    }

    impl Screen {
        fn new(work: &testing::Work) -> Self {
            let mut s = Self { ctx: egui::Context::default(), app: App::default() };
            s.app.open(&work.0, &s.ctx);
            s.until(App::ready);
            s
        }

        fn send(&mut self, mut events: Vec<Event>) {
            self.app.receive_input(&mut events);
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 860.0)));
            let input =
                RawInput { screen_rect, events, max_texture_side: Some(8192), focused: true, ..Default::default() };
            self.ctx.run_ui(input, |ui| self.app.show(ui, None)).drop_without_applying_deltas();
        }

        fn until(&mut self, done: impl Fn(&App) -> bool) {
            let start = Instant::now();
            while !done(&self.app) {
                assert!(start.elapsed() < Duration::from_secs(20), "いつまでも終わらない");
                self.send(vec![]);
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn key(&mut self, key: Key) {
            self.key_with(key, Modifiers::NONE);
        }

        fn key_with(&mut self, key: Key, modifiers: Modifiers) {
            for pressed in [true, false] {
                self.send(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
            }
        }

        fn click(&mut self, pos: Pos2) {
            self.send(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let (button, modifiers) = (PointerButton::Primary, Modifiers::NONE);
                self.send(vec![Event::PointerButton { pos, button, pressed, modifiers }]);
            }
        }

        /// フキダシを選ぶ。欄が選ばれるまで進める
        fn edit(&mut self, page: u32, target: &str) {
            self.app.work.as_mut().unwrap().edit(&self.ctx, page, target);
            self.send(vec![]);
            self.send(vec![]);
        }

        fn write(&mut self, text: &str) {
            self.send(vec![Event::Text(text.into())]);
        }

        fn editing(&self) -> &Editing {
            self.work().editing.as_ref().unwrap()
        }

        fn work(&self) -> &Work {
            self.app.work.as_ref().unwrap()
        }
    }

    fn page(app: &App, number: u32) -> &PageState {
        &app.work.as_ref().unwrap().pages[&number]
    }

    #[test]
    fn keys_turn_pages() {
        let work = testing::Work::new("keys");
        let mut s = Screen::new(&work);
        assert_eq!(s.work().selected, 1);
        // 右から左へ読む本
        s.key(Key::ArrowLeft);
        assert_eq!(s.work().selected, 2);
        s.key(Key::ArrowLeft);
        assert_eq!(s.work().selected, 2);
        s.key(Key::ArrowRight);
        assert_eq!(s.work().selected, 1);
        s.key(Key::PageDown);
        s.until(|a| a.work.as_ref().unwrap().picture.as_ref().is_some_and(|p| p.0 == 2));
    }

    #[test]
    fn changes_stay_until_the_page_is_seen() {
        let work = testing::Work::new("unseen");
        let mut s = Screen::new(&work);
        work.write("pages/002.toml", &PAGE.replace("こんにちは", "こんばんは"));
        s.until(|a| page(a, 2).unseen);
        assert_eq!(page(&s.app, 2).changes.len(), 1);
        assert!(page(&s.app, 1).changes.is_empty());
        // 見ると「変更」は消えるが、強調は見ている間残る
        s.key(Key::ArrowLeft);
        assert!(!page(&s.app, 2).unseen && page(&s.app, 2).changes.len() == 1);
        s.key(Key::ArrowRight);
        assert!(page(&s.app, 2).changes.is_empty());
        // 見ているページの変更は、すぐ強調する
        work.write("pages/001.toml", &PAGE.replace("おはよう", "やあ"));
        s.until(|a| !page(a, 1).changes.is_empty());
        assert!(!page(&s.app, 1).unseen);
    }

    #[test]
    fn broken_page_keeps_the_last_picture() {
        let work = testing::Work::new("stale");
        let mut s = Screen::new(&work);
        work.write("pages/001.toml", "schema = ");
        s.until(|a| page(a, 1).stale);
        assert!(page(&s.app, 1).thumb.is_some() && page(&s.app, 1).count(Severity::Error) == 1);
        work.write("pages/001.toml", PAGE);
        s.until(|a| !page(a, 1).stale);
        assert!(page(&s.app, 1).diagnostics.is_empty());
    }

    fn file(work: &testing::Work, number: u32) -> String {
        std::fs::read_to_string(work.0.join(format!("pages/00{number}.toml"))).unwrap()
    }

    fn target_text(app: &App, number: u32, target: &str) -> String {
        page(app, number).marks.iter().find(|m| m.target == target).unwrap().text.clone().unwrap()
    }

    #[test]
    fn text_is_saved_when_the_field_is_left() {
        let work = testing::Work::new("write");
        let mut s = Screen::new(&work);
        s.edit(1, "p1/b1");
        s.write("！");
        assert_eq!(s.editing().text, "おはよう！");
        assert_eq!(file(&work, 1), PAGE);
        // 別のフキダシへ
        s.edit(1, "p2/b2");
        assert!(file(&work, 1).contains("おはよう！"));
        s.write("？");
        // ページを移る
        s.app.work.as_mut().unwrap().select(&s.ctx, 2);
        assert!(file(&work, 1).contains("こんにちは？") && s.work().selected == 2);
        s.until(|a| target_text(a, 1, "p2/b2") == "こんにちは？");
        // 自分で書いたものは、変わった場所にしない
        assert!(page(&s.app, 1).changes.is_empty() && !page(&s.app, 1).unseen);
        // ほかのアプリへ移る
        s.edit(2, "p1/b1");
        s.write("〜");
        s.send(vec![Event::WindowFocused(false)]);
        assert!(file(&work, 2).contains("おはよう〜"));
        s.write("ん");
        s.key_with(Key::S, Modifiers::COMMAND);
        assert!(file(&work, 2).contains("おはよう〜ん"));
    }

    #[test]
    fn undo_covers_typing_and_edits_by_others() {
        let work = testing::Work::new("undo");
        let mut s = Screen::new(&work);
        s.edit(1, "p1/b1");
        s.write("！");
        s.key_with(Key::S, Modifiers::COMMAND);
        s.until(|a| target_text(a, 1, "p1/b1") == "おはよう！");
        // AIが、別のフキダシを直した
        let by_ai = file(&work, 1).replace("こんにちは", "こんばんは");
        work.write("pages/001.toml", &by_ai);
        s.until(|a| target_text(a, 1, "p2/b2") == "こんばんは");
        // 欄が選ばれていても、書きかけがなければページを戻す
        s.key_with(Key::Z, Modifiers::COMMAND);
        s.until(|a| target_text(a, 1, "p2/b2") == "こんにちは");
        assert_eq!(s.editing().text, "おはよう！");
        s.key_with(Key::Z, Modifiers::COMMAND);
        s.until(|a| a.work.as_ref().unwrap().editing.as_ref().unwrap().text == "おはよう");
        assert!(!s.editing().dirty());
        s.key_with(Key::Y, Modifiers::COMMAND);
        s.key_with(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
        s.until(|a| target_text(a, 1, "p2/b2") == "こんばんは");
        assert_eq!(file(&work, 1), by_ai);
    }

    #[test]
    fn edits_by_others_while_writing() {
        let work = testing::Work::new("both");
        let mut s = Screen::new(&work);
        s.edit(1, "p1/b1");
        s.write("！");
        // 別のフキダシなら、両方残る
        work.write("pages/001.toml", &PAGE.replace("こんにちは", "こんばんは"));
        s.until(|a| target_text(a, 1, "p2/b2") == "こんばんは");
        assert!(s.editing().problem.is_none() && s.editing().dirty());
        // 同じフキダシなら、決めるまで離れない
        work.write("pages/001.toml", &PAGE.replace("おはよう", "AIの文"));
        s.until(|a| a.work.as_ref().unwrap().editing.as_ref().unwrap().problem.is_some());
        s.app.work.as_mut().unwrap().select(&s.ctx, 2);
        assert_eq!((s.work().selected, s.editing().text.as_str()), (1, "おはよう！"));
        assert!(file(&work, 1).contains("AIの文"));
        // 相手の文にすると、続けて書ける
        let ctx = s.ctx.clone();
        let w = s.app.work.as_mut().unwrap();
        w.editing.as_mut().unwrap().discard();
        assert!(w.leave(&ctx));
        assert!(file(&work, 1).contains("AIの文"));
    }

    #[test]
    fn converting_text_does_not_move_to_the_next_field() {
        use eframe::egui::ImeEvent;
        let work = testing::Work::new("ime");
        let mut s = Screen::new(&work);
        s.edit(1, "p1/b1");
        let preedit = |text: &str| Event::Ime(ImeEvent::Preedit { text: text.into(), active_range_chars: None });
        s.send(vec![preedit("ね")]);
        // 変換中は、ほかのアプリへ移っても待つ
        s.send(vec![Event::WindowFocused(false)]);
        assert_eq!(file(&work, 1), PAGE);
        s.edit(1, "p2/b2");
        s.send(vec![preedit(""), Event::Ime(ImeEvent::Commit("ね".into()))]);
        assert_eq!(s.editing().text, "こんにちは");
        assert!(file(&work, 1).contains("おはようね"));
        s.send(vec![preedit("犬")]);
        s.send(vec![preedit(""), Event::Ime(ImeEvent::Commit("犬".into()))]);
        assert_eq!(s.editing().text, "こんにちは犬");
    }

    #[test]
    fn saved_text_is_not_replaced_by_an_older_reading() {
        let work = testing::Work::new("order");
        let mut s = Screen::new(&work);
        s.edit(1, "p1/b1");
        for (i, c) in ["一", "二", "三", "四", "五"].iter().enumerate() {
            s.write(c);
            s.key_with(Key::S, Modifiers::COMMAND);
            assert_eq!(s.editing().text.chars().count(), 5 + i);
            assert!(s.editing().problem.is_none());
        }
        // 途中で読んだ古いページが届いても、欄の文は変わらない
        for _ in 0..80 {
            s.send(vec![]);
            assert_eq!(s.editing().text, "おはよう一二三四五");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(s.editing().text, "おはよう一二三四五");
        assert!(!s.editing().dirty() && page(&s.app, 1).changes.is_empty());
    }

    #[test]
    fn result_leads_to_its_place() {
        let work = testing::Work::new("results");
        // 2ページだけに、小さすぎる文字の注意を出す
        work.write("pages/002.toml", &PAGE.replace("id = \"b2\"", "id = \"b2\"\nfont_scale = 0.4"));
        let mut s = Screen::new(&work);
        assert_eq!(page(&s.app, 2).diagnostics[0].target, "p2/b2");
        s.click(pos2(400.0, 750.0));
        assert_eq!(s.work().picked, Some((2, "p2/b2".into())));
        assert_eq!((s.work().selected, s.editing().text.as_str()), (2, "こんにちは"));
        assert!(page(&s.app, 2).rect_of("p2/b2").is_some());
    }

    #[test]
    fn chosen_fix_is_applied_after_the_text_is_saved() {
        let work = testing::Work::new("fix");
        work.write("pages/001.toml", &PAGE.replace("id = \"b2\"", "id = \"b2\"\nfont_scale = 0.4"));
        let mut s = Screen::new(&work);
        let fix = page(&s.app, 1).diagnostics[0].fixes[0].clone();
        s.edit(1, "p1/b1");
        s.write("！");
        let ctx = s.ctx.clone();
        s.app.work.as_mut().unwrap().fix(&ctx, 1, fix.clone());
        s.until(|a| page(a, 1).diagnostics.is_empty());
        let saved = file(&work, 1);
        assert!(saved.contains("おはよう！") && !saved.contains("font_scale = 0.4"), "{saved}");
        assert_eq!(s.work().notice, None);
        // 直した場所は強調する
        s.until(|a| page(a, 1).changes.iter().any(|c| c.target == "p2/b2"));
        // もう候補にない直し方は使わない
        s.app.work.as_mut().unwrap().fix(&ctx, 1, fix);
        assert_eq!(file(&work, 1), saved);
        assert!(s.work().notice.is_some());
        // 直したぶんだけを戻せる
        s.key_with(Key::Z, Modifiers::COMMAND);
        s.until(|a| !page(a, 1).diagnostics.is_empty());
        assert!(file(&work, 1).contains("おはよう！"));
    }

    #[test]
    fn work_is_found_from_a_file_inside() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/sample");
        for inside in ["", "komagumi.toml", "pages", "pages/001.toml"] {
            assert!(root_of(&sample.join(inside)).join(BOOK_FILE).exists(), "{inside}");
        }
        assert_eq!(root_of(Path::new("/ない/フォルダ")).file_name().unwrap(), "フォルダ");
    }
}
