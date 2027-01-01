//! 選んだものを、矢印キーで少しずつ動かす。続けて押したぶんは、1つの編集にまとめる。

use eframe::egui::{self, Key, Modifiers};
use komagumi_core::adjust::Grip;

use super::Work;

/// 1回で動かす長さ（mm）。Shiftを押していれば `FAR`
const STEP: f32 = 0.5;
const FAR: f32 = 5.0;
/// 最後に押してから、保存するまでの時間（秒）
const REST: f64 = 0.4;
const ARROWS: [(Key, [f32; 2]); 4] = [
    (Key::ArrowLeft, [-1.0, 0.0]),
    (Key::ArrowRight, [1.0, 0.0]),
    (Key::ArrowUp, [0.0, -1.0]),
    (Key::ArrowDown, [0.0, 1.0]),
];

/// 動かしている途中
pub(super) struct Nudge {
    grip: Grip,
    /// 初めの位置から動かした長さ（mm）
    by: [f32; 2],
    /// まだ絵に入れていない
    waiting: bool,
    /// 最後に押した時刻
    at: f64,
}

impl Work {
    /// 矢印キーで動かせるもの。フキダシ（何個か選んであれば、全部）か、自由な形のコマ
    fn nudged(&self) -> Option<Grip> {
        if self.locked(self.selected) {
            return None;
        }
        if let Some(e) = self.editing.as_ref().filter(|e| e.page == self.selected) {
            return Some(Grip::Balloon(e.id.clone()));
        }
        let group = self.group();
        if !group.is_empty() {
            return Some(Grip::Group(group));
        }
        let id = self.picked_id().filter(|_| self.edition.is_none())?;
        self.pages.get(&self.selected)?.placed.as_ref()?.0.polygon(id)?;
        Some(Grip::Outline(id.to_owned()))
    }

    /// 矢印キーを使ったら `true`
    pub(super) fn nudge(&mut self, ui: &egui::Ui) -> bool {
        let Some(grip) = self.nudged() else { return false };
        let (mut by, now) = ([0.0; 2], ui.input(|i| i.time));
        ui.input_mut(|i| {
            for (key, to) in ARROWS {
                for (modifiers, step) in [(Modifiers::SHIFT, FAR), (Modifiers::NONE, STEP)] {
                    let times = i.count_and_consume_key(modifiers, key) as f32;
                    by = [by[0] + to[0] * step * times, by[1] + to[1] * step * times];
                }
            }
        });
        if by == [0.0; 2] {
            return false;
        }
        if self.nudge.as_ref().is_none_or(|n| n.grip != grip) {
            // 書きかけのセリフと、前に動かしていたものを保存しておく
            if !self.save(ui.ctx()) {
                return true;
            }
            self.notice = None;
            self.nudge = Some(Nudge { grip, by: [0.0; 2], waiting: true, at: now });
        }
        if let Some(n) = &mut self.nudge {
            (n.by, n.waiting, n.at) = ([n.by[0] + by[0], n.by[1] + by[1]], true, now);
        }
        true
    }

    /// 動かした先を絵で見せ、キーを押し終わったら保存する
    pub(super) fn follow_nudge(&mut self, ui: &egui::Ui) {
        let Some(n) = &self.nudge else { return };
        let (grip, by) = (n.grip.clone(), n.by);
        let (now, held) = ui.input(|i| (i.time, ARROWS.iter().any(|(key, _)| i.key_down(*key))));
        let rested = !held && now - n.at >= REST;
        if n.waiting {
            // 前の変更を読み直すまで待つ
            let started = self.moving.as_ref().filter(|m| m.held.is_none() && !m.saved).map(|m| &m.sheet);
            let fresh = self.pages.get(&self.selected).filter(|s| s.fresh() && !s.stale);
            let sheet = started.or_else(|| Some(&fresh?.placed.as_ref()?.0));
            if let Some(drag) = sheet.and_then(|s| s.drag(&grip, [0.0; 2], by)) {
                self.preview_all(drag.edits);
                if let Some(n) = &mut self.nudge {
                    n.waiting = false;
                }
            } else if rested {
                self.nudge = None;
            }
        } else if rested {
            self.end_nudge();
            return;
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    }

    /// 動かしている途中のものがあれば、すぐに保存する
    pub(super) fn end_nudge(&mut self) {
        if self.nudge.take().is_some() {
            self.settle();
        }
    }
}
