//! 向かい合う2ページを並べて見る。1枚の絵を、2ページに続ける。

use komagumi_core::manuscript::Edge;
use komagumi_core::spread::{binding, facing};
use serde_json::Value;

use super::parts::Act;
use super::*;
use crate::look::{button, icons};

/// 2ページに続く絵の欄で決めたこと
#[derive(Default)]
pub(super) struct Chosen {
    /// 変更と、それを使うページ
    pub act: Option<(u32, Act)>,
    /// 移って選ぶコマ
    pub go: Option<(u32, String)>,
}

/// ページの上の位置 `p` が、横に `by` ずらして並べたページの中にあるか
pub(super) fn inside([w, h]: [f32; 2], by: f32, [x, y]: [f32; 2]) -> bool {
    (by..by + w).contains(&x) && (0.0..h).contains(&y)
}

/// 選んだものに出ている印か。向かいのページの上にはみ出していても、つかめるようにする
pub(super) fn is_handle(grip: &Grip) -> bool {
    matches!(grip, Grip::Tail(_) | Grip::Size(..) | Grip::Vertex(..) | Grip::End(..) | Grip::Face(..))
}

impl Work {
    /// 向かいのページ。作品にないページなら空
    pub(super) fn facing(&self) -> Option<u32> {
        let book = self.book.as_ref()?;
        facing(&book.setting.as_ref()?.book.page, self.selected).filter(|n| book.pages.contains(n))
    }

    /// 並べて見ている向かいのページと、その左上の横の位置（mm）
    pub(super) fn beside(&self) -> Option<(u32, f32)> {
        let page = self.facing().filter(|_| self.paired)?;
        let setup = &self.book.as_ref()?.setting.as_ref()?.book.page;
        let width = setup.size[0];
        Some((page, if binding(setup, self.selected)? == Edge::Right { width } else { -width }))
    }

    pub(super) fn pair(&mut self, on: bool) {
        if self.paired != on {
            self.paired = on;
            self.fit = true;
            self.trim_pictures();
        }
    }

    /// 見えなくなったページの大きい絵を捨てる。あとで戻ったときに、古い絵を出さない
    pub(super) fn trim_pictures(&mut self) {
        let shown = [Some(self.selected), self.beside().map(|b| b.0)];
        self.pictures.retain(|n, _| shown.contains(&Some(*n)));
    }

    /// 向かいのページの上を押したら、見えている所を動かさずに、そちらを直せるようにする
    pub(super) fn cross(&mut self, ctx: &egui::Context, pos: Pos2) {
        let Some((page, by)) = self.beside() else { return };
        let at = on_page(self.view, pos);
        let size = |n| self.pages.get(&n).map(|s: &PageState| s.size);
        if self.framing().is_some() || !size(page).is_some_and(|size| inside(size, by, at)) {
            return;
        }
        let placed = self.pages.get(&self.selected).and_then(|s| s.placed.as_ref());
        let near = REACH / self.view.scaling;
        let grip = placed.and_then(|(sheet, _)| sheet.grab(at, near, self.picked_id(), self.place().as_ref()));
        if grip.as_ref().is_some_and(is_handle) {
            return;
        }
        let cutting = self.cutting.is_some();
        if self.leave(ctx) {
            self.step_over(page);
            self.cutting = cutting.then(Default::default);
        }
    }

    /// `page` へ移る。並べて見ている相手なら、見えている所は動かさない
    pub(super) fn step_over(&mut self, page: u32) {
        let beside = self.beside().filter(|b| b.0 == page);
        let (fit, visible) = (self.fit, self.visible);
        self.go(page);
        if let Some((_, by)) = beside {
            self.fit = fit;
            self.visible = visible.translate(vec2(-by, 0.0));
            self.view = self.view * TSTransform::from_translation(vec2(by, 0.0));
        }
    }

    /// 前後のページ。並べて見ているときは、前後の見開き
    pub(super) fn next_page(&self, step: isize) -> Option<u32> {
        let pages = &self.book.as_ref()?.pages;
        let shown = [self.selected, self.beside().map_or(self.selected, |b| b.0)];
        if step > 0 {
            pages.iter().copied().find(|n| shown.iter().all(|s| n > s))
        } else {
            pages.iter().copied().rfind(|n| shown.iter().all(|s| n < s))
        }
    }

    /// 2ページに続く絵の欄。決めたことを返す
    pub(super) fn joint_form(&self, ui: &mut egui::Ui, id: &str, continues: Option<&str>) -> Chosen {
        let Some((sheet, _)) = self.pages.get(&self.selected).and_then(|s| s.placed.as_ref()) else {
            return Chosen::default();
        };
        let mut chosen = Chosen::default();
        let stop = |panel: &str| Act::Set(panel.into(), vec![("continues", Value::Null)]);
        match (sheet.joint(id), continues) {
            (Some(joint), None) => {
                ui.label(trf!(
                    "{}ページの {} と見開き連結中",
                    "Continues into {1} on page {0}",
                    joint.page,
                    joint.other
                ));
                let about = tr!(
                    "向かいのページのコマを空に戻します（このコマの画像は保持されます）",
                    "Empties the panel on the facing page (the image in this panel is kept)"
                );
                if button(ui, icons::X, tr!("見開き連結を解除", "Stop continuing")).on_hover_text(about).clicked()
                {
                    chosen.act = Some((joint.page, stop(&joint.other)));
                }
            }
            (joint, Some(owner)) => {
                let Some(joint) = joint else {
                    ui.colored_label(
                        ERROR,
                        trf!(
                            "連結元のコマ {owner} が向かいのページに見つかりません",
                            "Panel {owner}, which this one continues, is not on the facing page"
                        ),
                    );
                    if button(ui, icons::X, tr!("見開き連結を解除", "Stop continuing")).clicked() {
                        chosen.act = Some((self.selected, stop(id)));
                    }
                    return chosen;
                };
                ui.label(trf!("{}ページの {owner} から見開き連結中", "Continued from {owner} on page {}", joint.page));
                ui.weak(tr!(
                    "表示位置・拡大率・保護領域は連結元のコマで調整します",
                    "Adjust the position, zoom, and protected areas in the panel it continues from"
                ));
                ui.horizontal_wrapped(|ui| {
                    if button(ui, icons::IMAGE, tr!("連結元のコマを選択", "Select that panel")).clicked() {
                        chosen.go = Some((joint.page, owner.to_owned()));
                    }
                    if button(ui, icons::X, tr!("見開き連結を解除", "Stop continuing")).clicked() {
                        chosen.act = Some((self.selected, stop(id)));
                    }
                });
            }
            (None, None) if sheet.can_join(id) => {
                let other = self.facing();
                let about = tr!(
                    "1枚の画像を見開き2ページにまたがらせて表示します。\
                             向かいのページの隣接するコマが連結先になり、段の高さもそろいます",
                    "Show one image across both pages of a spread. The adjoining panel on the facing page takes the other half, and the row heights are matched"
                );
                let join =
                    egui::Button::new((icon(icons::BOOK_OPEN), tr!("見開きで連結", "Continue across the spread")));
                let join = ui.add_enabled(other.is_some(), join).on_hover_text(about);
                let join = join.on_disabled_hover_text(tr!(
                    "向かい合うページがありません。左上の「ページ」ボタンから追加できます",
                    "There is no facing page. Add one with the \"Page\" button at the top left"
                ));
                if join.clicked() {
                    chosen.act = other.map(|n| (n, Act::Join(self.selected, id.to_owned())));
                }
            }
            (None, None) => {}
        }
        chosen
    }
}
