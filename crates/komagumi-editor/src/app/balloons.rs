//! フキダシの大きさ、1行の字数、入れるコマ、読む順と、名前（ID）の変更。

use komagumi_core::manuscript::{Balloon, HEADER, Shape, TailTo, WHOLE_PAGE};
use serde_json::{Value, json};

use super::parts::{amount, set};
use super::*;
use crate::look::{button, section, tool};

/// 書いていない `tail_gap` を、自分で決め始めるときの値（mm）
const GAP: f32 = 2.0;
/// 字数を決め始めるときの値
const WRAP: u32 = 8;

/// 書きかけの、新しい名前（ID）
pub(super) struct Renaming {
    page: u32,
    id: String,
    text: String,
    /// まだ欄を選んでいない
    fresh: bool,
}

/// セリフの1行目
fn line(text: &str) -> &str {
    text.trim().lines().next().unwrap_or_default()
}

/// 入れる所の名前
fn home(id: &str, panels: &[String]) -> String {
    match id {
        HEADER if !panels.iter().any(|p| p == id) => tr!("コマ上部（ヘッダー）", "Above the panels (header)").into(),
        WHOLE_PAGE if !panels.iter().any(|p| p == id) => tr!("ページ全体", "Whole page").into(),
        id => trf!("コマ {id}", "Panel {id}"),
    }
}

impl Work {
    /// 大きさ。数で決めるか、文字に合わせる
    pub(super) fn size_form(&self, ui: &mut egui::Ui, b: &Balloon, act: &mut Option<Act>) -> Option<Edit> {
        let (sheet, _) = self.pages.get(&self.selected)?.placed.as_ref()?;
        let now = sheet.size(&b.id)?;
        let held = self.previewing(&b.id, "size").and_then(|v| Some([v[0].as_f64()? as f32, v[1].as_f64()? as f32]));
        let mut size = held.unwrap_or(now.map(|v| (v * 10.0).round() / 10.0));
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(tr!("サイズ", "Size")).on_hover_text(tr!(
                "ページ上でフキダシの角ハンドルをドラッグしても変更できます",
                "You can also drag the corner handles of the balloon on the page"
            ));
            changed |= amount(ui, &mut size[0], 4.0..=300.0, 0.2, "mm");
            ui.label("×");
            changed |= amount(ui, &mut size[1], 4.0..=300.0, 0.2, "mm");
            if b.size.is_some() {
                let about = tr!("文字量に応じた自動サイズに戻します", "Go back to a size that fits the text");
                if ui.button(tr!("自動", "Auto")).on_hover_text(about).clicked() {
                    *act = Some(Act::Set(b.id.clone(), vec![("size", Value::Null)]));
                }
            } else {
                ui.weak(tr!("（自動）", "(auto)"));
            }
        });
        changed.then(|| set(&b.id, vec![("size", json!(size.map(|v| komagumi_core::edit::round(v, 1))))]))
    }

    /// 1行の字数
    pub(super) fn wrap_form(&self, ui: &mut egui::Ui, b: &Balloon, act: &mut Option<Act>) -> Option<Edit> {
        let mut edit = None;
        ui.horizontal(|ui| {
            let about = tr!(
                "長いセリフの自動折り返し設定です（セリフ内の手動改行は常に反映されます）",
                "How long text wraps (line breaks you type are always kept)"
            );
            let (auto, never, own) =
                (tr!("自動", "Auto"), tr!("折り返さない", "Don't wrap"), tr!("文字数を指定", "Set length"));
            let shown = match b.wrap {
                None => auto,
                Some(0) => never,
                Some(_) => own,
            };
            let menu = egui::ComboBox::from_id_salt("wrap").selected_text(trf!("折り返し：{shown}", "Wrap: {shown}"));
            let menu = menu.show_ui(ui, |ui| {
                for (name, value) in [(auto, Value::Null), (never, json!(0)), (own, json!(WRAP))] {
                    if ui.selectable_label(name == shown, name).clicked() && name != shown {
                        *act = Some(Act::Set(b.id.clone(), vec![("wrap", value)]));
                    }
                }
            });
            menu.response.on_hover_text(about);
            if let Some(n) = b.wrap.filter(|n| *n > 0) {
                let held = self.previewing(&b.id, "wrap").and_then(Value::as_u64);
                let mut n = held.unwrap_or(n.into());
                let drag = egui::DragValue::new(&mut n).range(1..=60).speed(0.05).suffix(tr!("字", " chars"));
                if ui.add(drag.update_while_editing(false)).changed() {
                    edit = Some(set(&b.id, vec![("wrap", json!(n))]));
                }
            }
        });
        edit
    }

    /// しっぽの先と、指している顔の間
    pub(super) fn gap_form(&self, ui: &mut egui::Ui, b: &Balloon, act: &mut Option<Act>) -> Option<Edit> {
        if !matches!(b.tail_to, Some(TailTo::Keepout(_))) {
            return None;
        }
        let mut edit = None;
        ui.horizontal(|ui| {
            let mut own = b.tail_gap.is_some();
            let about = tr!("しっぽの先端と保護領域の間隔を指定します（オフの場合は対象サイズから自動算出されます）", "Set the space between the tip of the tail and the protected area (when off, it follows the size of the target)");
            if ui.checkbox(&mut own, tr!("対象との間隔を指定", "Set gap to target")).on_hover_text(about).changed() {
                let value = if own { json!(GAP) } else { Value::Null };
                *act = Some(Act::Set(b.id.clone(), vec![("tail_gap", value)]));
            }
            if let Some(gap) = b.tail_gap {
                let held = self.previewing(&b.id, "tail_gap").and_then(Value::as_f64);
                let mut gap = held.map_or(gap, |v| v as f32);
                if amount(ui, &mut gap, 0.0..=30.0, 0.1, "mm") {
                    edit = Some(set(&b.id, vec![("tail_gap", json!(komagumi_core::edit::round(gap, 1)))]));
                }
            }
        });
        edit
    }

    /// 入れるコマを選ぶ
    pub(super) fn home_form(&self, ui: &mut egui::Ui, b: &Balloon) -> Option<Act> {
        let (sheet, page) = self.pages.get(&self.selected)?.placed.as_ref()?;
        let panels: Vec<_> = page.panels.iter().map(|p| p.id.clone()).collect();
        let mut chosen = None;
        let menu = egui::ComboBox::from_id_salt("home").selected_text(trf!(
            "配置先：{}",
            "Placed in: {}",
            home(&b.panel, &panels)
        ));
        let menu = menu.show_ui(ui, |ui| {
            for id in sheet.homes() {
                if ui.selectable_label(id == b.panel, home(id, &panels)).clicked() && id != b.panel {
                    chosen = Some(Act::Rehome(b.id.clone(), id.to_owned()));
                }
            }
        });
        menu.response.on_hover_text(
            tr!("位置の基準となるコマを選択します。別のコマを選ぶとそのコマの空き領域へ移動し、読む順も合わせて調整されます", "Choose the panel this balloon belongs to. Choosing another panel moves the balloon to a free spot there and adjusts the reading order"),
        );
        chosen
    }

    /// 読む順の一覧。ドラッグで並べ替える。`now` は選んでいるフキダシ
    pub(super) fn order_list(&mut self, ui: &mut egui::Ui, now: Option<&str>) -> Option<Act> {
        let page = self.written()?;
        let list: Vec<_> = page.balloons.iter().map(|b| (b.id.clone(), line(&b.text).to_owned())).collect();
        if list.len() < 2 {
            return None;
        }
        section(ui, icons::LIST_NUMBERS, tr!("読む順・重なり順", "Reading order and stacking"));
        ui.weak(tr!(
            "上から順に読みます。下にある要素ほど前面に表示されます（ドラッグで並べ替え可能）",
            "Read from top to bottom. Items lower in the list are drawn in front (drag to reorder)"
        ));
        if self.edition.is_some() {
            ui.weak(tr!(
                "順番は共通のため、変更すると日本語版にも反映されます",
                "The order is shared, so changing it also changes the Japanese edition"
            ));
        }
        let (mut act, mut clicked) = (None, None);
        if let Some(at) = now.and_then(|id| list.iter().position(|l| l.0 == id)) {
            ui.horizontal(|ui| {
                if ui.add_enabled(at > 0, egui::Button::new((icon(icons::ARROW_UP), tr!("前へ", "Earlier")))).clicked()
                {
                    act = Some(Act::Order(list[at].0.clone(), at - 1));
                }
                let last = at + 1 == list.len();
                if ui.add_enabled(!last, egui::Button::new((icon(icons::ARROW_DOWN), tr!("後ろへ", "Later")))).clicked()
                {
                    act = Some(Act::Order(list[at].0.clone(), at + 1));
                }
            });
        }
        let mut rows = vec![];
        for (i, (id, text)) in list.iter().enumerate() {
            let name = format!("{}　{id}　{text}", i + 1);
            let row = egui::Button::selectable(now == Some(id), name).truncate().sense(egui::Sense::click_and_drag());
            // 右に何か置くと、名前が左にそろう
            let row = row.right_text("");
            let row = ui.add_sized([ui.available_width(), 24.0], row).on_hover_cursor(CursorIcon::Grab);
            if row.clicked() {
                clicked = Some(id.clone());
            }
            rows.push(row);
        }
        if let Some((from, y)) = rows.iter().enumerate().find_map(|(i, r)| {
            let held = r.dragged() || r.drag_stopped();
            held.then(|| r.interact_pointer_pos()).flatten().map(|p| (i, p.y))
        }) {
            let to = rows.iter().enumerate().filter(|(i, r)| *i != from && r.rect.center().y < y).count();
            // 入る所に線を出す
            let edge = if to > from { rows[to].rect.bottom() } else { rows[to].rect.top() };
            let line = egui::Stroke::new(3.0, PICKED);
            if to != from {
                ui.painter().hline(rows[from].rect.x_range(), edge, line);
            }
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            if rows[from].drag_stopped() && to != from {
                act = Some(Act::Order(list[from].0.clone(), to));
            }
        }
        if let Some(id) = clicked {
            let marks = self.pages.get(&self.selected).map(|s| s.marks.as_slice()).unwrap_or_default();
            if let Some(target) = marks.iter().find(|m| m.balloon() == Some(&id)).map(|m| m.target.clone()) {
                self.edit(ui.ctx(), self.selected, &target);
            }
        }
        act
    }

    pub(super) fn start_renaming(&mut self, id: &str) {
        self.renaming = Some(Renaming { page: self.selected, id: id.to_owned(), text: id.to_owned(), fresh: true });
    }

    /// 名前（ID）の横の、変えるボタン
    pub(super) fn rename_button(&mut self, ui: &mut egui::Ui, id: &str) {
        if tool(
            ui,
            icons::TAG,
            tr!(
                "IDを変更（AIへの指示や原稿で使われる識別名）",
                "Change the ID (the name used in the manuscript and when talking to an AI)"
            ),
            true,
        )
        .clicked()
        {
            self.start_renaming(id);
        }
    }

    pub(super) fn rename_form(&mut self, ui: &mut egui::Ui, id: &str, ime: &mut Ime) -> Option<Act> {
        let Renaming { text, fresh, .. } = self.renaming.as_mut().filter(|r| r.page == self.selected && r.id == id)?;
        let (mut done, mut cancel) = (false, false);
        ui.horizontal(|ui| {
            ui.label(tr!("新しいID", "New ID"));
            let field = egui::Id::unique("new id of a part");
            let edit = egui::TextEdit::singleline(text).id(field).desired_width(80.0).event_filter(FILTER);
            let edit = ui.add(edit);
            if std::mem::take(fresh) {
                edit.request_focus();
            }
            ime.keep_undo(ui.ctx(), field);
            done = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            done |= ui.button(tr!("変更", "Change")).clicked();
            cancel = ui.button(tr!("キャンセル", "Cancel")).clicked();
        });
        let text = text.trim().to_owned();
        if cancel {
            self.renaming = None;
        }
        done.then(|| Act::Rename(id.to_owned(), text))
    }

    /// ページ上の、読む順の番号を出す所
    pub(super) fn order_marks(&self) -> Vec<(String, [f32; 2])> {
        let Some((sheet, _)) = self.pages.get(&self.selected).and_then(|s| s.placed.as_ref()) else { return vec![] };
        // 紙の外まで延びているものも、見える所に出す
        let shown = |r: [f32; 4]| [r[0].max(3.0), r[1].max(3.0)];
        let marks = sheet.order().enumerate();
        marks.filter_map(|(i, id)| sheet.seen_rect(id).map(|r| ((i + 1).to_string(), shown(r)))).collect()
    }

    /// フキダシの順番、入れる所
    pub(super) fn place_form(&mut self, ui: &mut egui::Ui, b: &Balloon) -> Option<Act> {
        section(ui, icons::LAYOUT, tr!("配置先・表示版", "Placement and edition"));
        let home = self.home_form(ui, b);
        let only = self.only_form(ui, b);
        self.order_list(ui, Some(&b.id)).or(only).or(home)
    }

    /// 角をつかんで大きさを変えられるフキダシの、角の位置
    pub(super) fn size_knobs(&self) -> Option<[[f32; 2]; 4]> {
        let editing = self.editing.as_ref().filter(|e| e.page == self.selected)?;
        let state = self.pages.get(&self.selected).filter(|s| !s.stale)?;
        let (sheet, page) = state.placed.as_ref()?;
        page.balloons.iter().find(|b| b.id == editing.id).filter(|b| b.shape != Shape::None)?;
        sheet.size_corners(&editing.id)
    }

    /// 隣のコマと入れ替えるボタン。入れ替える相手がいる側だけ押せる
    pub(super) fn swap_form(&self, ui: &mut egui::Ui, id: &str) -> Option<Act> {
        let (sheet, _) = self.pages.get(&self.selected)?.placed.as_ref()?;
        let usable = parts::ALL_EDGES.into_iter().filter(|e| sheet.neighbor(id, *e).is_some()).collect::<Vec<_>>();
        if usable.is_empty() {
            return None;
        }
        ui.label(tr!("隣のコマと入れ替え", "Swap with a neighbor")).on_hover_text(tr!(
            "コマ枠のサイズはそのままに、中の画像とフキダシを入れ替えます",
            "Swap the images and balloons; the panel sizes stay the same"
        ));
        look::edges(ui, "swap", &[], &usable).map(|edge| Act::Swap(id.to_owned(), edge))
    }
}

/// 右クリックのメニューに出す、順番を変えるボタン
pub(super) fn order_menu(ui: &mut egui::Ui, page: &Page, id: &str) -> Option<Act> {
    let (at, count) = (page.balloons.iter().position(|b| b.id == id)?, page.balloons.len());
    let mut act = None;
    if at > 0 && button(ui, icons::ARROW_UP, tr!("読む順を1つ前へ（背面へ）", "Read earlier (send back)")).clicked()
    {
        act = Some(Act::Order(id.to_owned(), at - 1));
    }
    if at + 1 < count
        && button(ui, icons::ARROW_DOWN, tr!("読む順を1つ後ろへ（前面へ）", "Read later (bring forward)")).clicked()
    {
        act = Some(Act::Order(id.to_owned(), at + 1));
    }
    act
}
