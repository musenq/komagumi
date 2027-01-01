//! フキダシを何個も選ぶ。まとめて動かす、そろえる、変える、消す。コピーと貼り付け。

use komagumi_core::adjust::{Align, Copied, Onto};
use komagumi_core::manuscript::{Balloon, Shape};
use serde_json::{Value, json};

use super::parts::{Act, set, slider};
use super::*;
use crate::look::{button, section, shapes, tool};

/// 何個かのフキダシに、同じことをする
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Many {
    Set(Vec<(&'static str, Value)>),
    Reshape(Shape),
    Clip(bool),
    Align(Align),
    /// 間の空きを等しくする。真なら横に
    Distribute(bool),
    Remove,
}

fn copy_note() -> &'static str {
    tr!(
        "コピー（Ctrl+C）。他のページや別作品にも Ctrl+V や右クリックで貼り付けられます",
        "Copy (Ctrl+C). Paste with Ctrl+V or right-click on any page or project"
    )
}
fn double_note() -> &'static str {
    tr!("少しずらした位置に複製（Ctrl+D）", "Duplicate slightly offset (Ctrl+D)")
}

/// 整列のボタン
fn aligns() -> [(Align, &'static str, &'static str); 6] {
    [
        (Align::Left, icons::ALIGN_LEFT, tr!("左揃え", "Align left")),
        (Align::Center, icons::ALIGN_CENTER_HORIZONTAL, tr!("左右中央揃え", "Center horizontally")),
        (Align::Right, icons::ALIGN_RIGHT, tr!("右揃え", "Align right")),
        (Align::Top, icons::ALIGN_TOP, tr!("上揃え", "Align top")),
        (Align::Middle, icons::ALIGN_CENTER_VERTICAL, tr!("上下中央揃え", "Center vertically")),
        (Align::Bottom, icons::ALIGN_BOTTOM, tr!("下揃え", "Align bottom")),
    ]
}

/// 全部で同じなら、その値
fn common<T: PartialEq>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.all(|v| v == first).then_some(first)
}

/// ほかの作品を開いても貼り付けられるように、画面全体で覚えておく
fn shelf() -> egui::Id {
    egui::Id::unique("copied balloons")
}

pub(super) fn copied(ctx: &egui::Context) -> Option<Copied> {
    ctx.data(|d| d.get_temp(shelf()))
}

impl Work {
    /// まとめて選んであるフキダシ。見ているページに、今もあるものだけ
    pub(super) fn group(&self) -> Vec<String> {
        let Some(page) = self.written().filter(|_| self.group.0 == self.selected) else { return vec![] };
        self.group.1.iter().filter(|id| page.balloons.iter().any(|b| b.id == **id)).cloned().collect()
    }

    /// 選んであるフキダシ。1個のときも含む
    pub(super) fn chosen(&self) -> Vec<String> {
        match self.editing.as_ref().filter(|e| e.page == self.selected) {
            Some(editing) => vec![editing.id.clone()],
            None => self.group(),
        }
    }

    /// これらのフキダシを選ぶ。1個なら、そのセリフを出す
    pub(super) fn choose_balloons(&mut self, ctx: &egui::Context, ids: Vec<String>) {
        if self.locked(self.selected) {
            return;
        }
        if let [id] = &ids[..] {
            let marks = self.pages.get(&self.selected).map(|s| s.marks.as_slice()).unwrap_or_default();
            if let Some(target) = marks.iter().find(|m| m.balloon() == Some(id)).map(|m| m.target.clone()) {
                self.edit(ctx, self.selected, &target);
                // 続けてキーで動かせるよう、セリフの欄は選ばない
                self.focus = false;
            }
        } else if self.leave(ctx) {
            self.group = (self.selected, ids);
        }
    }

    /// 選んだものに足すか、外す
    pub(super) fn toggle_balloon(&mut self, ctx: &egui::Context, id: &str) {
        let mut ids = self.chosen();
        match ids.iter().position(|i| i == id) {
            Some(at) => _ = ids.remove(at),
            None => ids.push(id.to_owned()),
        }
        self.choose_balloons(ctx, ids);
    }

    /// 囲んでいる範囲。[左, 上, 右, 下]
    pub(super) fn band(&self, ui: &egui::Ui) -> Option<[f32; 4]> {
        let from = self.band?;
        let to = on_page(self.view, ui.input(|i| i.pointer.latest_pos())?);
        let far = (to[0] - from[0]).hypot(to[1] - from[1]) * self.view.scaling >= SHAKE;
        far.then(|| [from[0].min(to[0]), from[1].min(to[1]), from[0].max(to[0]), from[1].max(to[1])])
    }

    /// 囲み終わったら、中のフキダシを選ぶ。前に選んだものは残す
    pub(super) fn follow_band(&mut self, ui: &egui::Ui) {
        if self.band.is_none() || ui.input(|i| i.pointer.primary_down()) {
            return;
        }
        let area = self.band(ui);
        self.band = None;
        let Some(area) = area else { return };
        let placed = self.pages.get(&self.selected).and_then(|s| s.placed.as_ref());
        let mut ids = self.chosen();
        let found = placed.map(|(sheet, _)| sheet.balloons_in(area)).unwrap_or_default();
        ids.extend(found.into_iter().filter(|id| !self.chosen().contains(id)));
        if !ids.is_empty() {
            self.choose_balloons(ui.ctx(), ids);
        }
    }

    /// コピー、切り取り、貼り付け、複製のキー。セリフの欄が受け取る前に調べる
    pub(super) fn clipboard_keys(&mut self, ctx: &egui::Context) {
        // ほかの欄で文字を打っているときは、その欄のもの
        let typing = ctx.egui_wants_keyboard_input();
        let own = self.editing.as_ref().map(field).filter(|id| ctx.memory(|m| m.has_focus(*id)));
        let marked =
            own.and_then(|id| TextEditState::load(ctx, id)?.cursor.char_range()).is_some_and(|r| !r.is_empty());
        let free = !typing || own.is_some();
        // 欄の中で文字を選んでいれば、その文字をコピーする
        let grab = free && !marked && !self.chosen().is_empty();
        let (mut copy, mut cut, mut paste) = (false, false, None);
        ctx.input_mut(|i| {
            let key = |i: &mut egui::InputState, key| i.consume_key(Modifiers::COMMAND, key);
            i.events.retain(|e| match e {
                Event::Copy if grab => {
                    copy = true;
                    false
                }
                Event::Cut if grab => {
                    cut = true;
                    false
                }
                Event::Paste(text) if free => match Copied::read(text) {
                    Some(found) => {
                        paste = Some(Some(found));
                        false
                    }
                    None => true,
                },
                _ => true,
            });
            copy |= grab && key(i, Key::C);
            cut |= grab && key(i, Key::X);
            if free && key(i, Key::V) {
                paste = Some(None);
            }
        });
        if copy || cut {
            self.copy_balloons(ctx);
            if cut {
                let ids = self.chosen();
                self.act(ctx, Act::Many(ids, Many::Remove));
            }
        }
        if let Some(text) = paste {
            // 覚えているものと同じなら、コマの大きさも分かるほうを使う
            let known = copied(ctx).filter(|known| text.as_ref().is_none_or(|t| t.text() == known.text()));
            if let Some(found) = known.or(text) {
                self.paste_balloons(ctx, found, None);
            }
        }
        if free && !self.chosen().is_empty() && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::D)) {
            self.double_balloons(ctx);
        }
    }

    fn copy_chosen(&mut self, ctx: &egui::Context) -> Option<Copied> {
        // 書きかけのセリフも入るように、先に保存する
        if !self.save(ctx) {
            return None;
        }
        let ids = self.chosen();
        let source = Project::open(&self.root).and_then(|p| p.page_source(self.selected)).ok()?;
        self.pages.get(&self.selected)?.placed.as_ref()?.0.copy(&source, &ids)
    }

    pub(super) fn copy_balloons(&mut self, ctx: &egui::Context) {
        let Some(copied) = self.copy_chosen(ctx) else { return };
        ctx.copy_text(copied.text());
        ctx.data_mut(|d| d.insert_temp(shelf(), copied));
    }

    /// 選んだフキダシの写しを、少しずらして足す
    pub(super) fn double_balloons(&mut self, ctx: &egui::Context) {
        if let Some(copied) = self.copy_chosen(ctx) {
            self.act(ctx, Act::Paste(copied, Onto::Same(None)));
        }
    }

    /// `at` はページ上の位置。省くと、選んだコマの中か、もとと同じ所
    pub(super) fn paste_balloons(&mut self, ctx: &egui::Context, copied: Copied, at: Option<[f32; 2]>) {
        let panel = self.picked_id().filter(|id| self.written().is_some_and(|p| p.panels.iter().any(|p| p.id == *id)));
        let onto = at.map_or(Onto::Same(panel.map(str::to_owned)), Onto::At);
        self.act(ctx, Act::Paste(copied, onto));
    }

    /// 貼り付けるボタン。コピーしたものがなければ押せない
    pub(super) fn paste_button(&mut self, ui: &mut egui::Ui, at: [f32; 2]) {
        let copied = copied(ui.ctx());
        let paste = egui::Button::new((icon(icons::CLIPBOARD), tr!("ここにフキダシを貼り付け", "Paste balloon here")));
        if ui.add_enabled(copied.is_some(), paste).clicked()
            && let Some(copied) = copied
        {
            ui.close();
            self.paste_balloons(ui.ctx(), copied, Some(at));
        }
    }

    /// コピーと複製のボタン
    pub(super) fn copy_buttons(&mut self, ui: &mut egui::Ui) {
        if button(ui, icons::COPY, tr!("コピー", "Copy")).on_hover_text(copy_note()).clicked() {
            ui.close();
            self.copy_balloons(ui.ctx());
        }
        if button(ui, icons::COPY_SIMPLE, tr!("複製", "Duplicate")).on_hover_text(double_note()).clicked() {
            ui.close();
            self.double_balloons(ui.ctx());
        }
    }

    /// 何個か選んであるときの、右の欄
    pub(super) fn group_form(&mut self, ui: &mut egui::Ui, ids: &[String]) {
        let Some(page) = self.written() else { return };
        let list: Vec<Balloon> = page.balloons.iter().filter(|b| ids.contains(&b.id)).cloned().collect();
        let mut many = None;
        ui.horizontal(|ui| {
            ui.label(icon(icons::CHATS_CIRCLE).color(PICKED));
            ui.label(RichText::new(trf!("フキダシ {}個を選択中", "Balloons selected: {}", list.len())).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, icons::TRASH, tr!("削除", "Delete"))
                    .on_hover_text(tr!("「元に戻す」で復元できます", "Delete selected balloons (can be undone)"))
                    .clicked()
                {
                    many = Some(Many::Remove);
                }
            });
        });
        ui.weak(tr!(
            "ドラッグまたは矢印キーでまとめて移動できます（Shift+クリックで選択の追加・解除）",
            "Drag or use arrow keys to move together (Shift+click to add or remove)"
        ));
        ui.horizontal(|ui| self.copy_buttons(ui));

        section(ui, icons::ALIGN_LEFT, tr!("整列・分布", "Align and distribute"));
        ui.horizontal(|ui| {
            for (align, code, about) in aligns() {
                if tool(ui, code, about, true).clicked() {
                    many = Some(Many::Align(align));
                }
            }
        });
        ui.horizontal(|ui| {
            for (across, code, name) in [
                (true, icons::ARROWS_OUT_LINE_HORIZONTAL, tr!("横に等間隔", "Space across")),
                (false, icons::ARROWS_OUT_LINE_VERTICAL, tr!("縦に等間隔", "Space down")),
            ] {
                let button = ui.add_enabled(list.len() > 2, egui::Button::new((icon(code), name)));
                if button
                    .on_disabled_hover_text(tr!(
                        "3個以上選択すると使用できます",
                        "Select 3 or more balloons to distribute"
                    ))
                    .clicked()
                {
                    many = Some(Many::Distribute(across));
                }
            }
        });

        section(ui, icons::SHAPES, tr!("形", "Shape"));
        if let Some(shape) = shapes(ui, common(list.iter().map(|b| b.shape))) {
            many = Some(Many::Reshape(shape));
        }
        let clipped = common(ids.iter().filter_map(|id| self.clipped(id)));
        ui.horizontal(|ui| {
            for (clip, code, name) in [
                (false, icons::ARROWS_OUT_SIMPLE, tr!("枠外にはみ出す", "Cross border")),
                (true, icons::CROP, tr!("枠内に収める", "Clip to panel")),
            ] {
                let on = clipped == Some(clip);
                if ui.add(egui::Button::selectable(on, (icon(code), name))).clicked() && !on {
                    many = Some(Many::Clip(clip));
                }
            }
        });

        section(ui, icons::TEXT_AA, tr!("文字", "Text"));
        let now = common(list.iter().map(|b| (b.style.as_str(), b.style_by_shape)));
        let shown = match now {
            Some((_, true)) => tr!("形に応じて自動", "by shape"),
            Some((style, false)) => style,
            None => tr!("（混在）", "(mixed)"),
        };
        let styles = self.book.as_ref().map(|b| b.styles.as_slice()).unwrap_or_default();
        egui::ComboBox::from_id_salt("styles").selected_text(trf!("スタイル：{shown}", "Style: {shown}")).show_ui(
            ui,
            |ui| {
                if ui.selectable_label(now.is_some_and(|n| n.1), tr!("形に応じて自動", "by shape")).clicked() {
                    many = Some(Many::Set(vec![("style", Value::Null)]));
                }
                for style in styles {
                    if ui.selectable_label(now == Some((style, false)), style).clicked() {
                        many = Some(Many::Set(vec![("style", json!(style))]));
                    }
                }
            },
        );
        let held = list.first().and_then(|b| self.previewing(&b.id, "font_scale")?.as_f64());
        let mut scale = held.map_or(list.first().map_or(1.0, |b| b.font_scale), |v| v as f32);
        if ui.add(slider(&mut scale, 0.5..=2.0, 0.05, tr!("文字倍率", "Text scale"))).changed() {
            let value = json!(komagumi_core::edit::round(scale, 2));
            self.preview_all(ids.iter().map(|id| set(id, vec![("font_scale", value.clone())])).collect());
        }
        self.settle_preview(ui);
        if let Some(many) = many {
            self.act(ui.ctx(), Act::Many(ids.to_vec(), many));
        }
    }

    /// 何個か選んであるときの、右クリックのメニュー
    pub(super) fn group_menu(&mut self, ui: &mut egui::Ui, ids: Vec<String>) {
        ui.weak(trf!("フキダシ {}個を選択中", "Balloons selected: {}", ids.len()));
        self.copy_buttons(ui);
        ui.separator();
        if button(ui, icons::TRASH, tr!("まとめて削除", "Delete selected")).clicked() {
            ui.close();
            self.act(ui.ctx(), Act::Many(ids, Many::Remove));
        }
    }
}
