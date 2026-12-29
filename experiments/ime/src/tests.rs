//! OSの代わりに、IMEから届くはずの入力を順に渡して、欄の中身を確かめる

use eframe::egui::{self, Event, ImeEvent, Key, Modifiers};

use crate::app::App;
use crate::page::Page;

struct Screen {
    ctx: egui::Context,
    app: App,
    ime: Option<egui::output::IMEOutput>,
    time: f64,
}

impl Screen {
    fn new() -> Self {
        let mut s = Self { ctx: egui::Context::default(), app: App::new(), ime: None, time: 0.0 };
        s.send(vec![]);
        s.send(vec![]);
        s
    }

    fn send(&mut self, mut events: Vec<Event>) {
        self.time += 0.05;
        self.app.receive(&mut events);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, [1150.0, 860.0].into())),
            events,
            time: Some(self.time),
            focused: true,
            ..Default::default()
        };
        let output = self.ctx.run_ui(input, |ui| self.app.show(ui));
        self.ime = output.platform_output.ime;
        output.drop_without_applying_deltas();
    }

    fn preedit(&mut self, text: &str) {
        let active_range_chars = Some(0..text.chars().count());
        self.send(vec![Event::Ime(ImeEvent::Preedit { text: text.into(), active_range_chars })]);
    }

    fn commit(&mut self, text: &str) {
        self.send(vec![Event::Ime(ImeEvent::Commit(text.into()))]);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        self.send(vec![event(true)]);
        self.send(vec![event(false)]);
    }

    fn text(&self) -> &str {
        &self.app.texts[self.app.selected].1
    }
}

#[test]
fn converted_text_goes_in_once() {
    let mut s = Screen::new();
    for t in ["k", "き", "きょう", "今日"] {
        s.preedit(t);
        assert_eq!(s.text(), t);
    }
    s.commit("今日");
    assert_eq!(s.text(), "今日");
    s.key(Key::Enter, Modifiers::NONE);
    s.preedit("は");
    s.commit("は");
    assert_eq!(s.text(), "今日\nは");
}

#[test]
fn cancelling_keeps_the_text_before() {
    let mut s = Screen::new();
    s.commit("今日");
    s.preedit("は");
    s.preedit("");
    assert_eq!(s.text(), "今日");
}

#[test]
fn text_goes_in_at_the_cursor() {
    let mut s = Screen::new();
    s.commit("今日晴れ");
    s.key(Key::ArrowLeft, Modifiers::NONE);
    s.key(Key::ArrowLeft, Modifiers::NONE);
    s.preedit("は");
    s.commit("は");
    assert_eq!(s.text(), "今日は晴れ");
}

#[test]
fn candidates_follow_the_cursor() {
    let mut s = Screen::new();
    s.commit("あ");
    let first = s.ime.as_ref().expect("IMEの位置").cursor_rect;
    s.commit("いう\nえ");
    let second = s.ime.as_ref().expect("IMEの位置").cursor_rect;
    assert!(second.min.y > first.min.y, "{first:?} {second:?}");
}

#[test]
fn switching_balloons_while_converting() {
    let mut s = Screen::new();
    s.commit("今日");
    s.preedit("は");
    s.app.select_for_test(1);
    s.send(vec![]);
    s.send(vec![]);
    // OSは、切り替えのあとで確定か取り消しを送ってくる
    s.preedit("");
    s.commit("は");
    let texts: Vec<_> = s.app.texts.iter().map(|t| t.1.as_str()).collect();
    assert_eq!(texts, ["今日は", "もう1つの\nフキダシ"]);
    // 移った先で、すぐ打ち始められる
    s.preedit("よ");
    s.commit("よ");
    assert_eq!(s.text(), "もう1つの\nフキダシよ");
}

#[test]
fn undo_after_converting() {
    let mut s = Screen::new();
    s.commit("今日");
    for _ in 0..3 {
        s.send(vec![]);
    }
    s.preedit("は");
    s.commit("は");
    s.key(Key::Z, Modifiers::COMMAND);
    assert!(!s.text().contains('は'), "{:?}", s.text());
}

#[test]
fn committing_does_not_decide() {
    let mut s = Screen::new();
    s.ctx.memory_mut(|m| m.request_focus(egui::Id::unique("line")));
    s.send(vec![]);
    s.preedit("雨");
    s.commit("雨");
    assert_eq!((s.app.line.as_str(), s.app.decided.len()), ("雨", 0));
    s.key(Key::Enter, Modifiers::NONE);
    assert_eq!(s.app.decided, ["雨"]);
}

#[test]
fn sample_page_draws() {
    let texts = [("b1".to_owned(), "今日は\nいい天気！".to_owned()), ("b2".to_owned(), String::new())];
    let p = Page::new().draw(&texts, 60.0).unwrap();
    assert_eq!(p.balloons.len(), 2);
}

#[test]
fn coming_back_after_switching_while_converting() {
    let mut s = Screen::new();
    s.commit("今日");
    s.preedit("は");
    s.app.select_for_test(1);
    s.send(vec![]);
    s.send(vec![]);
    s.app.select_for_test(0);
    s.send(vec![]);
    s.send(vec![]);
    s.preedit("あ");
    s.commit("雨");
    assert_eq!(s.text(), "今日は雨");
}

#[test]
fn undo_skips_text_being_converted() {
    let mut s = Screen::new();
    s.commit("今日");
    s.time += 3.0;
    s.send(vec![]);
    s.send(vec![]);
    // 候補を選ぶのに、数秒かかった
    s.preedit("はれ");
    s.time += 3.0;
    s.send(vec![]);
    s.send(vec![]);
    s.commit("晴れ");
    s.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(s.text(), "今日");
}

#[test]
fn escape_does_not_leave_the_field() {
    let mut s = Screen::new();
    s.preedit("ね");
    s.preedit("");
    s.key(Key::Escape, Modifiers::NONE);
    s.preedit("犬");
    s.commit("犬");
    assert_eq!(s.text(), "犬");
}
