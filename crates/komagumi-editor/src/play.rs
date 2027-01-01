//! 台本のとおりに画面を操作する。人の代わりに、本物の窓で動作を確かめるために使う。
//! マウスもキーボードも動かさず、この窓の中にだけ入力を渡す。

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{DroppedFile, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Vec2, pos2, vec2};
use komagumi_core::trf;

/// 1回の描画で行うこと。位置は、撮った画像の上の点
#[derive(Debug, Clone, PartialEq)]
enum Step {
    Move(Pos2),
    Button(Pos2, PointerButton, bool),
    Wheel(Pos2, Vec2),
    Text(String),
    Key(Key, Modifiers, bool),
    /// 押したままにするキー。マウスの操作の間だけ使う
    Hold(Modifiers),
    Drop(PathBuf),
    Wait,
    Shot(PathBuf),
}

/// 放り込んだことにするファイル
#[derive(Debug)]
struct Dropped(PathBuf);

impl DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

pub struct Play {
    steps: VecDeque<Step>,
    held: Modifiers,
}

impl Play {
    /// 台本を読む。1行に1つ、`click X Y`、`right X Y`、`drag X Y X Y`、
    /// `pull X Y X Y`（つかんで動かし、離さない）、`release X Y`、`move X Y`、`wheel X Y 量`、
    /// `text 文字`、`key Ctrl+Z`、`drop ファイル名`、`wait 回数`、
    /// `shot ファイル名`。
    /// マウスの操作は、`Shift+click X Y` のように、キーを押しながらにもできる
    pub fn read(script: &str) -> Result<Self, String> {
        let mut steps = VecDeque::new();
        for (i, line) in script.lines().enumerate() {
            let line = line.trim();
            if !line.is_empty() && !line.starts_with('#') {
                let read = one(line).ok_or_else(|| {
                    trf!("台本の{}行目を読めません：{line}", "Could not parse line {} of the script: {line}", i + 1)
                })?;
                steps.extend(read);
            }
        }
        Ok(Self { steps, held: Modifiers::NONE })
    }

    pub fn done(&self) -> bool {
        self.steps.is_empty()
    }

    /// 次の1つを入力に加える。画像に撮る番なら、保存先を返す
    pub fn feed(&mut self, raw: &mut RawInput, pixels_per_point: f32) -> Option<PathBuf> {
        // 窓の上にある本物のマウスに、じゃまされないようにする
        raw.events.retain(|e| {
            !matches!(
                e,
                Event::PointerMoved(_)
                    | Event::PointerButton { .. }
                    | Event::PointerGone
                    | Event::MouseMoved(_)
                    | Event::MouseWheel { .. }
                    | Event::WindowFocused(_)
                    | Event::ModifiersChanged(_)
            )
        });
        raw.focused = true;
        let at = |p: Pos2| (p.to_vec2() / pixels_per_point).to_pos2();
        match self.steps.pop_front()? {
            Step::Move(p) => raw.events.push(Event::PointerMoved(at(p))),
            Step::Button(p, button, pressed) => {
                raw.events.push(Event::PointerButton { pos: at(p), button, pressed, modifiers: self.held });
            }
            Step::Wheel(p, delta) => {
                raw.events.push(Event::PointerMoved(at(p)));
                raw.events.push(Event::MouseWheel {
                    unit: eframe::egui::MouseWheelUnit::Point,
                    delta,
                    phase: eframe::egui::TouchPhase::Move,
                    source: eframe::egui::MouseWheelSource::Wheel,
                    modifiers: self.held,
                });
            }
            Step::Text(text) => raw.events.push(Event::Text(text)),
            Step::Key(key, modifiers, pressed) => {
                let held = if pressed { modifiers } else { Modifiers::NONE };
                raw.events.push(Event::ModifiersChanged(held));
                raw.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
            }
            Step::Hold(modifiers) => {
                self.held = modifiers;
                raw.events.push(Event::ModifiersChanged(modifiers));
            }
            Step::Drop(path) => raw.dropped_files.push(Arc::new(Dropped(path))),
            Step::Wait => {}
            Step::Shot(path) => return Some(path),
        }
        None
    }
}

fn modifier(name: &str) -> Option<Modifiers> {
    match name {
        "Ctrl" => Some(Modifiers::CTRL | Modifiers::COMMAND),
        "Shift" => Some(Modifiers::SHIFT),
        "Alt" => Some(Modifiers::ALT),
        _ => None,
    }
}

/// 台本の1行
fn one(line: &str) -> Option<Vec<Step>> {
    let (name, rest) = line.split_once(' ')?;
    if let Some((held, name)) = name.split_once('+') {
        let mut steps = vec![Step::Hold(modifier(held)?)];
        steps.extend(one(&format!("{name} {rest}"))?);
        steps.push(Step::Hold(Modifiers::NONE));
        return Some(steps);
    }
    let numbers: Vec<f32> = rest.split_whitespace().map_while(|n| n.parse().ok()).collect();
    let press = |p: Pos2, button| {
        vec![Step::Move(p), Step::Wait, Step::Button(p, button, true), Step::Button(p, button, false), Step::Wait]
    };
    Some(match (name, numbers.as_slice()) {
        ("click", &[x, y]) => press(pos2(x, y), PointerButton::Primary),
        ("right", &[x, y]) => press(pos2(x, y), PointerButton::Secondary),
        ("move", &[x, y]) => vec![Step::Move(pos2(x, y)), Step::Wait],
        ("wheel", &[x, y, by]) => vec![Step::Wheel(pos2(x, y), vec2(0.0, by)), Step::Wait],
        ("release", &[x, y]) => vec![Step::Button(pos2(x, y), PointerButton::Primary, false), Step::Wait],
        ("drag", &[x, y, to_x, to_y]) => {
            let mut steps = one(&format!("pull {x} {y} {to_x} {to_y}"))?;
            steps.extend(one(&format!("release {to_x} {to_y}"))?);
            steps
        }
        ("pull", &[x, y, to_x, to_y]) => {
            let (from, to) = (pos2(x, y), pos2(to_x, to_y));
            let mut steps = vec![Step::Move(from), Step::Wait, Step::Button(from, PointerButton::Primary, true)];
            steps.extend((1..=12).map(|i| Step::Move(from.lerp(to, i as f32 / 12.0))));
            steps.push(Step::Wait);
            steps
        }
        ("wait", &[times]) => vec![Step::Wait; times as usize],
        ("text", _) => vec![Step::Text(rest.to_owned())],
        ("drop", _) => vec![Step::Drop(PathBuf::from(rest)), Step::Wait],
        ("shot", _) => vec![Step::Shot(PathBuf::from(rest))],
        ("key", _) => {
            let (mut modifiers, mut key) = (Modifiers::NONE, None);
            for part in rest.split('+') {
                match modifier(part) {
                    Some(held) => modifiers |= held,
                    None => key = Some(Key::from_name(part)?),
                }
            }
            let key = key?;
            vec![Step::Key(key, modifiers, true), Step::Key(key, modifiers, false), Step::Wait]
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_becomes_input_for_the_window() {
        let mut play = Play::read("# 説明\nclick 10 20\n\nkey Ctrl+Z\nshot a.png\n").unwrap();
        let (mut events, mut shots) = (vec![], vec![]);
        while !play.done() {
            let mut raw = RawInput { events: vec![Event::PointerGone], ..Default::default() };
            shots.extend(play.feed(&mut raw, 2.0));
            events.extend(raw.events);
        }
        assert_eq!(events[0], Event::PointerMoved(pos2(5.0, 10.0)));
        assert!(matches!(events[1], Event::PointerButton { pressed: true, .. }));
        assert!(events.iter().any(|e| matches!(e, Event::Key { key: Key::Z, modifiers, .. } if modifiers.ctrl)));
        assert!(!events.contains(&Event::PointerGone));
        assert_eq!(shots, [PathBuf::from("a.png")]);
    }

    #[test]
    fn keys_are_held_while_the_mouse_is_used() {
        let mut play = Play::read("Shift+click 10 20\nclick 10 20").unwrap();
        let mut held = vec![];
        while !play.done() {
            let mut raw = RawInput::default();
            play.feed(&mut raw, 1.0);
            held.extend(raw.events.iter().filter_map(|e| match e {
                Event::PointerButton { modifiers, .. } => Some(modifiers.shift),
                _ => None,
            }));
        }
        assert_eq!(held, [true, true, false, false]);
    }

    #[test]
    fn a_line_that_cannot_be_read_is_named() {
        let error = Play::read("click 1 2\nclick あ").err().unwrap();
        assert!(error.contains("2行目"), "{error}");
    }
}
