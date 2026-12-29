use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Instant;

use eframe::egui::text_edit::TextEditState;
use eframe::egui::{self, Color32, Event, ImeEvent, Key, RichText};

use komagumi_render::Rendered;

use crate::page::Page;

type TextEditUndoer = egui::util::undoer::Undoer<(egui::text::CCursorRange, String)>;

const DPI: f32 = 110.0;
const LOG_LINES: usize = 2000;
/// 変換の途中で欄を移ったあと、前の欄の確定が届くのを待つ秒数
const LATE_COMMIT: f32 = 0.5;
/// 変換をやめるEscを余分に押しても、欄から外れないようにする。ほかはeguiの初めの設定と同じ
const FILTER: egui::EventFilter =
    egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: true };
const GUIDE: &[&str] = &[
    "「きょうはいいてんき」と打ち、スペースで変換、Enterで確定。二重に入ったり、消えたりしないか",
    "候補の一覧が、打っている文字のすぐ近くに出るか",
    "変換中の文節を←→で移り、Shift+←→で伸び縮みさせられるか。今の文節が見分けられるか",
    "変換中のBackspaceとEscが、確定済みの文字を消さないか",
    "確定のEnterで改行されず、次のEnterで改行されるか",
    "文の途中にカーソルを置いて打っても、その場所に入るか",
    "変換中に、もう1つのフキダシをクリックしても、文字がまざらないか",
    "確定のあと、Ctrl+Zで戻せるか",
    "1行の欄で、確定のEnterだけでは「決定」が増えないか",
];

pub struct App {
    page: Page,
    /// フキダシのIDとセリフ
    pub texts: Vec<(String, String)>,
    pub selected: usize,
    focus: bool,
    pub line: String,
    pub decided: Vec<String>,
    /// 変換中の文字
    pub preedit: String,
    /// 選ばれている欄
    focused: Option<egui::Id>,
    /// 変換の途中で欄を移った時刻（秒）
    left_at: Option<f32>,
    /// 変換を始める前の、元に戻す履歴
    undo: Option<(egui::Id, TextEditUndoer)>,
    drawn: Option<Drawn>,
    log: VecDeque<String>,
    started: Instant,
    shot: Option<PathBuf>,
    /// 記録を書き出し続けるファイル（動作の確認用）
    log_file: Option<PathBuf>,
    /// 最後に記録した、欄の中身
    noted: String,
}

struct Drawn {
    texts: Vec<(String, String)>,
    texture: egui::TextureHandle,
    balloons: Vec<(String, [f32; 4])>,
    ms: f32,
    error: Option<String>,
}

impl App {
    pub fn new() -> Self {
        Self {
            page: Page::new(),
            texts: vec![("b1".into(), String::new()), ("b2".into(), "もう1つの\nフキダシ".into())],
            selected: 0,
            focus: true,
            line: String::new(),
            decided: vec![],
            preedit: String::new(),
            focused: None,
            left_at: None,
            undo: None,
            drawn: None,
            log: VecDeque::new(),
            started: Instant::now(),
            shot: argument("--shot"),
            log_file: argument("--log"),
            noted: String::new(),
        }
    }

    /// 届いた入力を記録する。うまくいかないときに、原因がOS側かegui側かを見分けるため
    ///
    /// 変換の途中で欄を移ると、変換中の文字は前の欄に残る。そのあと届く確定は、移った先に二重に入るので捨てる
    pub fn receive(&mut self, events: &mut Vec<Event>) {
        let now = self.started.elapsed().as_secs_f32();
        events.retain(|event| {
            let mut late = false;
            let line = match event {
                Event::Ime(ImeEvent::Preedit { text, active_range_chars }) => {
                    if text.is_empty() {
                        late = self.is_late(now);
                    } else {
                        self.left_at = None;
                    }
                    self.preedit.clone_from(text);
                    format!("変換中 「{text}」 文節 {active_range_chars:?}")
                }
                Event::Ime(ImeEvent::Commit(text)) => {
                    late = self.is_late(now);
                    self.preedit.clear();
                    format!("確定 「{text}」")
                }
                Event::Ime(other) => format!("IME {other:?}"),
                Event::Text(text) => format!("文字 「{text}」"),
                Event::Key { key, pressed: true, repeat, modifiers, .. } => {
                    format!("キー {key:?}{}{}", if *repeat { " くり返し" } else { "" }, held(*modifiers))
                }
                Event::WindowFocused(on) => format!("画面 {}", if *on { "選ばれた" } else { "外れた" }),
                _ => return true,
            };
            let note = if late { "（欄を移ったあとなので捨てた）" } else { "" };
            self.log.push_back(format!("{now:8.3} {line}{note}"));
            !late
        });
        while self.log.len() > LOG_LINES {
            self.log.pop_front();
        }
    }

    /// 欄の中身が変わったら記録する
    fn note(&mut self, ctx: &egui::Context) {
        let texts: Vec<_> = self.texts.iter().map(|(id, text)| format!("{id}{text:?}")).collect();
        let now = format!("{} 1行の欄{:?} 決定{:?}", texts.join(" "), self.line, self.decided);
        if now != self.noted {
            self.log.push_back(format!("{:8.3}   → {now}", self.started.elapsed().as_secs_f32()));
            self.noted = now;
        }
        if let Some(path) = &self.log_file
            && let Err(e) = std::fs::write(path, self.report(ctx))
        {
            eprintln!("{}: {e}", path.display());
        }
    }

    fn is_late(&self, now: f32) -> bool {
        self.left_at.is_some_and(|t| now - t < LATE_COMMIT)
    }

    /// 欄を移ったら、変換を打ち切る
    fn watch_focus(&mut self, ctx: &egui::Context) {
        let focused = ctx.memory(|m| m.focused());
        if focused == self.focused {
            return;
        }
        self.focused = focused;
        if !self.preedit.is_empty() {
            self.preedit.clear();
            self.left_at = Some(self.started.elapsed().as_secs_f32());
            self.log.push_back(format!("{:8.3} 変換の途中で欄を移った", self.started.elapsed().as_secs_f32()));
            ctx.memory_mut(|m| m.interrupt_ime());
        }
    }

    /// 変換中の文字が、元に戻す履歴に入らないようにする
    fn keep_undo(&mut self, ctx: &egui::Context, id: egui::Id) {
        let Some(mut state) = TextEditState::load(ctx, id) else { return };
        if self.preedit.is_empty() {
            if ctx.memory(|m| m.has_focus(id)) {
                self.undo = Some((id, state.undoer()));
            }
        } else if let Some((of, undoer)) = &self.undo
            && *of == id
        {
            state.set_undoer(undoer.clone());
            state.store(ctx, id);
        }
    }

    fn select(&mut self, index: usize) {
        self.selected = index;
        self.focus = true;
    }

    #[cfg(test)]
    pub fn select_for_test(&mut self, index: usize) {
        self.select(index);
    }

    fn redraw(&mut self, ctx: &egui::Context) {
        if self.drawn.as_ref().is_some_and(|d| d.texts == self.texts) {
            return;
        }
        let start = Instant::now();
        let result = self.page.draw(&self.texts, DPI);
        let ms = start.elapsed().as_secs_f32() * 1000.0;
        match result {
            Ok(p) => {
                let size = [p.image.width as usize, p.image.height as usize];
                let image = egui::ColorImage::from_rgb(size, &p.image.rgb);
                let texture = ctx.load_texture("page", image, egui::TextureOptions::LINEAR);
                self.drawn = Some(Drawn { texts: self.texts.clone(), texture, balloons: p.balloons, ms, error: None });
            }
            Err(message) => {
                if let Some(d) = &mut self.drawn {
                    d.texts.clone_from(&self.texts);
                    d.error = Some(message);
                }
            }
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.redraw(ui.ctx());
        egui::Panel::right("edit").default_size(520.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.edit(ui));
        });
        egui::CentralPanel::default().show(ui, |ui| self.preview(ui));
        self.watch_focus(ui.ctx());
        self.note(ui.ctx());
    }

    fn preview(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.drawn else { return };
        ui.label(format!("書き出しと同じ描画（{:.0}ミリ秒）。フキダシをクリックすると選べます", d.ms));
        if let Some(e) = &d.error {
            ui.colored_label(Color32::RED, e);
        }
        let image = egui::Image::new(&d.texture).shrink_to_fit().sense(egui::Sense::click());
        let response = ui.add(image);
        let page = response.rect;
        let on_screen =
            |[l, t, r, b]: [f32; 4]| egui::Rect::from_min_max(page.lerp_inside([l, t]), page.lerp_inside([r, b]));
        let mut clicked = None;
        for (id, area) in &d.balloons {
            let index = self.texts.iter().position(|t| t.0 == *id);
            let rect = on_screen(*area);
            if index == Some(self.selected) {
                let stroke = egui::Stroke::new(2.0, Color32::from_rgb(40, 120, 220));
                ui.painter().rect_stroke(rect.expand(3.0), 2.0, stroke, egui::StrokeKind::Outside);
            }
            if response.clicked() && response.interact_pointer_pos().is_some_and(|p| rect.contains(p)) {
                clicked = index;
            }
        }
        if let Some(index) = clicked {
            self.select(index);
        }
    }

    fn edit(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.heading("セリフ");
            for i in 0..self.texts.len() {
                if ui.selectable_label(i == self.selected, &self.texts[i].0).clicked() {
                    self.select(i);
                }
            }
            if !self.preedit.is_empty() {
                ui.colored_label(Color32::from_rgb(200, 90, 0), format!("変換中：{}", self.preedit));
            }
        });
        let (id, text) = &mut self.texts[self.selected];
        // 元に戻す履歴がまざらないよう、フキダシごとに別の欄にする
        let field = egui::TextEdit::multiline(text)
            .id(egui::Id::unique(("text", id.as_str())))
            .font(egui::FontId::proportional(20.0))
            .desired_rows(5)
            .event_filter(FILTER)
            .desired_width(f32::INFINITY);
        let response = ui.add(field);
        if std::mem::take(&mut self.focus) {
            response.request_focus();
        }
        self.keep_undo(ui.ctx(), response.id);

        ui.add_space(10.0);
        ui.label(RichText::new("1行の欄（Enterで決定）").strong());
        let field = egui::TextEdit::singleline(&mut self.line)
            .event_filter(FILTER)
            .id(egui::Id::unique("line"))
            .font(egui::FontId::proportional(20.0))
            .desired_width(f32::INFINITY);
        let response = ui.add(field);
        if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.decided.push(std::mem::take(&mut self.line));
            response.request_focus();
        }
        self.keep_undo(ui.ctx(), response.id);
        ui.label(format!("決定 {}回：{}", self.decided.len(), self.decided.join(" ／ ")));

        ui.add_space(10.0);
        ui.label(RichText::new("試すこと").strong());
        for (i, line) in GUIDE.iter().enumerate() {
            ui.label(format!("{}. {line}", i + 1));
        }

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("届いた入力（新しい順）").strong());
            if ui.button("記録をコピー").clicked() {
                ui.ctx().copy_text(self.report(ui.ctx()));
            }
            if ui.button("記録を消す").clicked() {
                self.log.clear();
            }
        });
        for line in self.log.iter().rev().take(30) {
            ui.label(RichText::new(line).size(12.0));
        }
    }

    fn report(&self, ctx: &egui::Context) -> String {
        let log: Vec<_> = self.log.iter().map(String::as_str).collect();
        format!(
            "OS {} / 拡大率 {} / egui 0.38.1\nセリフ {:?}\n1行の欄 {:?} 決定 {:?}\n\n{}\n",
            std::env::consts::OS,
            ctx.pixels_per_point(),
            self.texts,
            self.line,
            self.decided,
            log.join("\n")
        )
    }
}

fn argument(name: &str) -> Option<PathBuf> {
    std::env::args_os().skip_while(|a| a != name).nth(1).map(PathBuf::from)
}

fn held(m: egui::Modifiers) -> String {
    [(m.ctrl, " +Ctrl"), (m.shift, " +Shift"), (m.alt, " +Alt")].iter().filter(|k| k.0).map(|k| k.1).collect()
}

/// 開いてすぐの画面を画像に保存して閉じる（動作の確認用）
fn shoot(ctx: &egui::Context, path: &Path) {
    if ctx.cumulative_frame_nr() == 10 {
        let (path, to_close) = (path.to_owned(), ctx.clone());
        ctx.request_screenshot(move |image| {
            let [width, height] = image.resolution().map(|v| v as u32);
            let rgb = image.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
            if let Err(e) = (Rendered { width, height, dpi: 96.0, rgb }).save_png(&path) {
                eprintln!("{e}");
            }
            to_close.send_viewport_cmd(egui::ViewportCommand::Close);
        });
    }
    ctx.request_repaint();
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _: &egui::Context, raw: &mut egui::RawInput) {
        self.receive(&mut raw.events);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.show(ui);
        if let Some(path) = &self.shot {
            shoot(ui.ctx(), path);
        }
    }
}
