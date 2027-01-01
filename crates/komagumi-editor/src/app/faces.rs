//! 顔や手など、隠したくない範囲を、ページの上で囲む。

use komagumi_core::adjust::Hold;
use serde_json::json;

use super::*;
use crate::look::{section, tool};

pub(super) const FACE: Color32 = Color32::from_rgb(0, 140, 120);

/// 書きかけの、範囲の名前
pub(super) struct Label {
    page: u32,
    panel: String,
    face: usize,
    /// 書き始める前の名前
    old: String,
    text: String,
}

impl Work {
    /// 新しい範囲を囲もうとしているコマ
    pub(super) fn framing(&self) -> Option<&str> {
        self.framing.as_deref().filter(|id| self.picked_id() == Some(id))
    }

    /// 書きかけの名前を保存する
    pub(super) fn save_label(&mut self) {
        let Some(Label { page, panel, face, old, text }) = self.label.take() else { return };
        let text = text.trim();
        if text == old {
            return;
        }
        let Some((sheet, base)) = self.pages.get(&page).filter(|s| !s.stale).and_then(|s| s.placed.as_ref()) else {
            return;
        };
        if sheet.faces(&panel).get(face).is_none_or(|f| f.label != old) {
            self.notice = Some(moving::changed().into());
            return;
        }
        match sheet.rename_face(&panel, face, text) {
            Some(edits) => {
                let base = base.clone();
                self.put(page, &base, edits);
            }
            None if text.is_empty() => {
                self.notice =
                    Some(tr!("保護領域の名前を空にはできません", "Protected area name cannot be empty").into())
            }
            None => {
                self.notice = Some(trf!(
                    "「{text}」はこのコマで既に使用されています。別の名前にしてください",
                    "\"{text}\" is already used in this panel. Choose another name"
                ))
            }
        }
    }

    /// 選んだコマの、範囲の一覧
    pub(super) fn face_list(&mut self, ui: &mut egui::Ui, panel: &str, ime: &mut Ime) -> Option<Act> {
        let (sheet, _) = self.pages.get(&self.selected)?.placed.as_ref()?;
        if !sheet.can_frame(panel) {
            return None;
        }
        let faces = sheet.faces(panel);
        section(ui, icons::SCAN_SMILEY, tr!("保護領域（顔など）", "Protected areas (faces, etc.)"));
        ui.weak(tr!(
            "顔や手などを囲んでおくと、フキダシが隠したりコマ端で切れたりしたときに警告します",
            "Mark faces or hands to get warned if a balloon covers them or a panel edge crops them"
        ));
        let framing = self.framing().is_some();
        ui.horizontal(|ui| {
            let frame =
                egui::Button::new((icon(icons::SELECTION_PLUS), tr!("範囲をドラッグで追加", "Drag to add an area")))
                    .selected(framing);
            if ui.add(frame).clicked() {
                self.framing = (!framing).then(|| panel.to_owned());
            }
            if framing && ui.button(tr!("キャンセル", "Cancel")).clicked() {
                self.framing = None;
            }
        });
        if framing {
            ui.colored_label(
                FACE,
                tr!(
                    "ページ上で保護したい範囲をドラッグして囲んでください",
                    "Drag a box on the page around the area to protect"
                ),
            );
        }
        let (mut act, mut done) = (None, false);
        for (i, face) in faces.iter().enumerate() {
            ui.horizontal(|ui| {
                let page = self.selected;
                let draft = self.label.as_mut().filter(|l| l.page == page && l.panel == panel && l.face == i);
                let mut text = draft.map_or_else(|| face.label.clone(), |l| l.text.clone());
                let id = egui::Id::unique(("face", page, panel, i));
                let field = egui::TextEdit::singleline(&mut text).id(id).desired_width(150.0).event_filter(FILTER);
                let field = ui.add(field).on_hover_text(tr!(
                    "フキダシの「しっぽの対象」で選択できる名前です",
                    "Available as a target under \"Tail points to\" on balloons"
                ));
                if field.changed() {
                    let old = face.label.clone();
                    self.label = Some(Label { page, panel: panel.to_owned(), face: i, old, text });
                }
                done |= field.lost_focus();
                ime.keep_undo(ui.ctx(), id);
                if tool(
                    ui,
                    icons::TRASH,
                    tr!(
                        "この保護領域を削除（画像自体は変わりません）",
                        "Delete this protected area (does not affect the image)"
                    ),
                    true,
                )
                .clicked()
                {
                    act = Some(Act::RemoveFace(panel.to_owned(), i, face.label.clone()));
                }
            });
        }
        if !faces.is_empty() {
            ui.weak(tr!(
                "ページ上で緑枠の辺をドラッグすると移動、角をドラッグするとサイズを変更できます",
                "Drag an edge of the green box on the page to move it, or a corner to resize it"
            ));
        }
        if done && self.label.is_some() {
            self.save(ui.ctx());
        }
        act
    }

    /// しっぽの相手を、範囲の名前から選ぶ
    pub(super) fn speaker(&self, ui: &mut egui::Ui, id: &str) -> Option<Act> {
        let (sheet, _) = self.pages.get(&self.selected)?.placed.as_ref()?;
        let (names, now) = sheet.speakers(id);
        if names.is_empty() {
            return None;
        }
        let shown = match &now {
            Some(name) => name.as_str(),
            None if sheet.tip(id).is_some() => tr!("手動指定", "manual"),
            None => tr!("なし", "none"),
        };
        let mut chosen = None;
        let menu = egui::ComboBox::from_id_salt("speaker")
            .selected_text(trf!("しっぽの対象：{shown}", "Tail points to: {shown}"));
        let menu = menu.show_ui(ui, |ui| {
            for name in &names {
                if ui.selectable_label(now.as_ref() == Some(name), name).clicked() && now.as_ref() != Some(name) {
                    chosen = Some(Act::Set(id.to_owned(), vec![("tail_to", json!(name))]));
                }
            }
        });
        let about = tr!(
            "コマの「保護領域」に付けた名前です。選択するとフキダシや画像を動かしてもしっぽが追従します",
            "Choose a protected area in this panel; the tail automatically tracks it when the balloon or image moves"
        );
        menu.response.on_hover_text(about);
        chosen
    }

    /// 選んだコマの範囲。動かしている間は、動かした先
    pub(super) fn shown_faces(&self) -> Vec<(String, [f32; 4])> {
        let moving = self.moving.as_ref().filter(|m| m.page == self.selected);
        let held = moving.and_then(|m| Some((&m.sheet, m.held.as_ref()?, m.drag.as_ref()?.by)));
        let Some(id) = self.picked_id() else { return vec![] };
        let placed = self.pages.get(&self.selected).filter(|s| !s.stale).and_then(|s| s.placed.as_ref());
        let Some(sheet) = held.map(|h| h.0).or(placed.map(|p| &p.0)) else { return vec![] };
        let mut faces: Vec<_> = sheet.faces(id).into_iter().map(|f| (f.label, f.rect)).collect();
        match held.map(|(_, (grip, from), by)| (grip, from, by)) {
            Some((Grip::Face(panel, face, hold), _, by)) => {
                if let (Some(rect), Some(shown)) = (sheet.moved_face(panel, *face, *hold, by), faces.get_mut(*face)) {
                    shown.1 = rect;
                }
            }
            Some((Grip::NewFace(_), [x, y], [dx, dy])) => {
                faces.push((String::new(), [x.min(x + dx), y.min(y + dy), x.max(x + dx), y.max(y + dy)]));
            }
            _ => {}
        }
        faces
    }
}

/// 範囲をつかめる所の、ポインターの形
pub(super) fn cursor(hold: Hold) -> CursorIcon {
    match hold {
        Hold::Whole => CursorIcon::Move,
        Hold::Corner(0 | 2) => CursorIcon::ResizeNwSe,
        Hold::Corner(_) => CursorIcon::ResizeNeSw,
    }
}
