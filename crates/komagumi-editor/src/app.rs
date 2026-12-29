//! 画面。左にページの一覧、中央にページ、下に検査結果を出す。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, Key, Rect, RichText, pos2, vec2};
use komagumi_core::Diagnostic;
use komagumi_core::diagnostic::Severity;
use komagumi_core::manuscript::BOOK_FILE;
use komagumi_render::Rendered;

use crate::loader::{Book, Change, Kind, Mark, PageView, Picture, Update};
use crate::worker::Worker;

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
    pub fn open(&mut self, path: &Path, ctx: &egui::Context) {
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
            Some(work) => work.show(ui),
            None => {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new("作品のフォルダを、ここにドラッグしてください").size(20.0));
                    });
                });
            }
        }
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
    fn show(&mut self, ui: &mut egui::Ui) {
        self.receive(ui.ctx());
        self.keys(ui);
        if let Some(error) = self.book.as_ref().and_then(|b| b.error.as_ref()) {
            egui::Panel::top("error").show(ui, |ui| {
                ui.colored_label(ERROR, error);
            });
        }
        egui::Panel::left("pages").resizable(false).exact_size(THUMB + 40.0).show(ui, |ui| self.list(ui));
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
                        self.select(near.copied().unwrap_or_default());
                    }
                    self.book = Some(book);
                }
                Update::Page(page) => self.receive_page(ctx, *page),
                Update::Picture(picture) => self.receive_picture(ctx, &picture),
            }
        }
    }

    fn receive_page(&mut self, ctx: &egui::Context, page: PageView) {
        let state = self.pages.entry(page.number).or_default();
        state.diagnostics = page.diagnostics;
        state.stale = page.drawn.is_none();
        let Some(drawn) = page.drawn else { return };
        state.size = drawn.size;
        state.marks = drawn.marks;
        // 見た目の変わらない書き換えでは、前の強調を残す
        if !drawn.changes.is_empty() {
            state.changes = drawn.changes;
            state.unseen = page.number != self.selected;
        }
        state.thumb = Some(texture(ctx, "thumb", &drawn.thumb));
        if let Some(picture) = drawn.picture {
            self.receive_picture(ctx, &picture);
        }
    }

    fn receive_picture(&mut self, ctx: &egui::Context, picture: &Picture) {
        if picture.page == self.selected {
            self.picture = Some((picture.page, texture(ctx, "page", &picture.image)));
        }
    }

    fn select(&mut self, page: u32) {
        if page == self.selected {
            return;
        }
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
    fn turn(&mut self, step: isize) {
        let Some(book) = &self.book else { return };
        let Some(at) = book.pages.iter().position(|n| *n == self.selected) else { return };
        if let Some(page) = at.checked_add_signed(step).and_then(|i| book.pages.get(i)) {
            self.select(*page);
        }
    }

    fn keys(&mut self, ui: &egui::Ui) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let rtl = self.book.as_ref().is_none_or(|b| b.rtl);
        // 右から左へ読む本では、左が次のページ
        let (next, back) = if rtl { (Key::ArrowLeft, Key::ArrowRight) } else { (Key::ArrowRight, Key::ArrowLeft) };
        let pressed = |keys: [Key; 3]| ui.input(|i| keys.iter().any(|k| i.key_pressed(*k)));
        if pressed([next, Key::ArrowDown, Key::PageDown]) {
            self.turn(1);
        }
        if pressed([back, Key::ArrowUp, Key::PageUp]) {
            self.turn(-1);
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
            self.select(number);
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
        let mut clicked = None;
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
                    }
                }
            }
        });
        if let Some((number, target)) = clicked {
            let same = self.picked.as_ref() == Some(&(number, target.clone()));
            self.select(number);
            self.picked = (!same).then_some((number, target));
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
            self.worker.look_at(self.selected, dpi);
        }
    }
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

        fn send(&mut self, events: Vec<Event>) {
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 860.0)));
            let input = RawInput { screen_rect, events, max_texture_side: Some(8192), ..Default::default() };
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
            let modifiers = Modifiers::NONE;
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

    #[test]
    fn result_leads_to_its_place() {
        let work = testing::Work::new("results");
        // 2ページだけに、小さすぎる文字の注意を出す
        work.write("pages/002.toml", &PAGE.replace("id = \"b2\"", "id = \"b2\"\nfont_scale = 0.4"));
        let mut s = Screen::new(&work);
        assert_eq!(page(&s.app, 2).diagnostics[0].target, "p2/b2");
        s.click(pos2(400.0, 750.0));
        assert_eq!(s.work().picked, Some((2, "p2/b2".into())));
        assert_eq!(s.work().selected, 2);
        assert!(page(&s.app, 2).rect_of("p2/b2").is_some());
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
