//! 選んだコマの境界の、角度と空白を変える。

use super::parts::slider;
use super::*;
use crate::look::{icon, icons};

/// つまみで選べる角度（度）と空白（mm）の上限
const MAX_ANGLE: f32 = 45.0;
const MAX_GAP: f32 = 30.0;

impl Work {
    /// 選んでいる境界。見ているページのものだけ
    pub(super) fn place(&self) -> Option<Place> {
        self.edge.as_ref().filter(|e| e.0 == self.selected).map(|e| e.1.clone())
    }

    pub(super) fn pick_border(&mut self, ctx: &egui::Context, place: Place) -> bool {
        if self.locked(self.selected) {
            return false;
        }
        let left = self.leave(ctx);
        if left {
            self.edge = Some((self.selected, place));
        }
        left
    }

    /// 選んでいる境界の今の形。動かしている間と、読み直すまでは、動かした先の形
    pub(super) fn border(&self) -> Option<Border> {
        let place = self.place()?;
        let moving = self.moving.as_ref().filter(|m| m.page == self.selected);
        moving
            .and_then(|m| m.sheet.border_after(m.drag.as_ref()?.edits.first()?, &place))
            .or_else(|| self.pages.get(&self.selected)?.placed.as_ref()?.0.border(&place).cloned())
    }

    /// つまみを動かしている間、絵で確かめる。段の並びをまとめて書き換えるので、古い配置からは作らない
    pub(super) fn change_border(&mut self, edit: impl Fn(&Sheet) -> Option<Edit>) {
        let Some(state) = self.pages.get(&self.selected).filter(|s| s.fresh() && !s.stale) else { return };
        let edit = match &self.moving {
            // つまみを動かし始めたときの配置を使い続け、その間の書き換えに気付けるようにする
            Some(m) if m.held.is_none() && !m.saved => edit(&m.sheet),
            Some(_) => None,
            None => state.placed.as_ref().and_then(|(sheet, _)| edit(sheet)),
        };
        if let Some(edit) = edit {
            self.preview(edit);
        }
    }

    pub(super) fn border_form(&mut self, ui: &mut egui::Ui, border: &Border) {
        let place = &border.place;
        let Some((sheet, _)) = self.pages.get(&self.selected).and_then(|s| s.placed.as_ref()) else { return };
        let usual = sheet.usual_gap(place);
        let sides = sheet.beside(place).map(|sides| sides.map(|ids| ids.join(tr!("、", ", "))));
        let (name, between) = match sides {
            // ページ全体を分ける段は、番号のほうが分かりやすい
            _ if place.between.is_none() && place.path.is_empty() => (
                tr!("段の境界", "Row border"),
                trf!("{}段目と{}段目の間", "between rows {} and {}", place.row + 1, place.row + 2),
            ),
            Some([one, other]) => {
                (tr!("コマの境界", "Panel border"), trf!("{one} と {other} の間", "between {one} and {other}"))
            }
            None => return,
        };
        ui.horizontal(|ui| {
            ui.label(icon(icons::COLUMNS).color(PICKED));
            ui.label(RichText::new(name).strong());
            ui.label(trf!("{}ページ {between}", "Page {}, {between}", self.selected));
        });
        ui.add_space(6.0);

        let mut angle = (border.tilt / border.span).atan().to_degrees();
        let most = angle.abs().max(MAX_ANGLE);
        let turned = ui.add(slider(&mut angle, -most..=most, 0.5, tr!("傾き", "Slant")).suffix("°"));
        if turned
            .on_hover_text(tr!(
                "右に動かすと「／」、左に動かすと「＼」方向に傾きます",
                "Move right to slant like /, left to slant like \\"
            ))
            .changed()
        {
            let tilt = angle.to_radians().tan() * border.span;
            self.change_border(|sheet| sheet.tilt_border(place, tilt));
        }
        let mut gap = border.gap;
        let spaced = ui.add(slider(&mut gap, 0.0..=border.gap.max(MAX_GAP), 0.5, tr!("間隔", "Gutter")).suffix("mm"));
        if spaced.on_hover_text(tr!("0mm にするとコマどうしが接します", "At 0 mm the panels touch")).changed()
        {
            self.change_border(|sheet| sheet.space_border(place, gap));
        }
        let mut act = None;
        ui.horizontal_wrapped(|ui| {
            if border.tilt != 0.0 && ui.button(tr!("水平・垂直に戻す", "Straighten")).clicked() {
                act = Some(Act::Straighten(place.clone()));
            }
            if (border.gap - usual).abs() > 0.05
                && ui.button(trf!("既定の間隔（{usual}mm）に戻す", "Reset to the default ({usual} mm)")).clicked()
            {
                act = Some(Act::UsualGap(place.clone()));
            }
        });
        ui.weak(tr!(
            "ページ上で境界線をドラッグすると位置を移動でき、端のハンドルをドラッグすると傾けられます",
            "Drag the border on the page to move it, or drag a handle at its end to slant it"
        ));
        self.settle_preview(ui);
        if let Some(act) = act {
            self.act(ui.ctx(), act);
        }
    }
}
