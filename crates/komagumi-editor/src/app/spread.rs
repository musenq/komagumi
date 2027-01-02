//! 全部のページを見開きの形に並べて、流れを見る窓。

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use komagumi_core::manuscript::{Direction, Side};
use komagumi_core::overview::overview as lay_out;
use komagumi_core::{Project, scene};
use komagumi_render::overview::overview;

use super::output::pages_in;
use super::*;
use crate::look::button;

/// 画像に残すときの、長いほうの辺の大きさ（px）と、解像度の上限
const LONG_SIDE: f32 = 4000.0;
const MAX_DPI: f32 = 200.0;

/// 開いている窓
#[derive(Default)]
pub(super) struct Spread {
    /// 1ページ目を置く側。空なら作品の設定
    first: Option<Side>,
    /// 並べるページ。空なら全部
    only: String,
    /// 画像に残している途中
    saving: Option<Receiver<Result<PathBuf, String>>>,
    saved: Option<Result<PathBuf, String>>,
}

#[cfg(test)]
impl Spread {
    pub(super) fn kept(&self) -> bool {
        self.saved.as_ref().is_some_and(Result::is_ok)
    }
}

impl Work {
    pub(super) fn open_spread(&mut self, ctx: &egui::Context) {
        self.notice = None;
        self.told = None;
        if self.save(ctx) {
            self.spread = Some(Spread::default());
        }
    }

    pub(super) fn show_spread(&mut self, ctx: &egui::Context) {
        let Some(spread) = &mut self.spread else { return };
        if let Some(news) = &spread.saving {
            match news.try_recv() {
                Ok(done) => (spread.saving, spread.saved) = (None, Some(done)),
                Err(TryRecvError::Disconnected) => {
                    (spread.saving, spread.saved) =
                        (None, Some(Err(tr!("途中で止まりました", "Saving stopped unexpectedly").into())));
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        let all = self.book.as_ref().map(|b| b.pages.clone()).unwrap_or_default();
        let setup = self.book.as_ref().and_then(|b| b.setting.as_ref()).map(|s| &s.book.page);
        let size = self.pages.values().map(|s| s.size).find(|s| s[0] > 0.0);
        let size = setup.map(|s| s.size).or(size).unwrap_or([182.0, 257.0]);
        let direction = setup.map_or(Direction::Rtl, |s| s.direction);
        let usual = setup.map_or(Side::Left, |s| s.first_side());
        let pages = if spread.only.trim().is_empty() { Ok(all.clone()) } else { pages_in(&spread.only, &all) };
        let (mut close, mut go, mut save) = (false, None, false);
        let screen = ctx.content_rect().size();
        let shown = egui::Modal::new(egui::Id::unique("spread")).show(ctx, |ui| {
            ui.set_width(screen.x - 80.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr!("見開き一覧", "Spreads")).strong().size(18.0));
                ui.add_space(8.0);
                let sides = [
                    (None, tr!("作品設定に従う", "From Settings")),
                    (Some(Side::Right), tr!("右ページ開始", "Right")),
                    (Some(Side::Left), tr!("左ページ開始", "Left")),
                ];
                let now = sides.iter().find(|s| s.0 == spread.first).map_or("", |s| s.1);
                let menu =
                    egui::ComboBox::from_id_salt("first").selected_text(trf!("1ページ目：{now}", "Page 1: {now}"));
                let menu = menu.show_ui(ui, |ui| {
                    for (side, name) in sides {
                        ui.selectable_value(&mut spread.first, side, name);
                    }
                });
                menu.response.on_hover_text(tr!(
                    "1ページ目を見開きの左右どちらに配置するかを、このプレビュー内のみ変更します",
                    "Choose which side of the spread page 1 starts on (preview only)"
                ));
                ui.label(tr!("表示ページ", "Pages"));
                let only =
                    egui::TextEdit::singleline(&mut spread.only).desired_width(110.0).hint_text(tr!("すべて", "All"));
                ui.add(only).on_hover_text(tr!(
                    "1-4, 7 のように指定すると、該当ページのみ表示します",
                    "Enter a range like 1-4, 7 to show only those pages"
                ));
                let saving = spread.saving.is_some();
                let about = tr!(
                    "この見開き一覧を out/overview.png として保存します",
                    "Save this spread overview as out/overview.png"
                );
                let able = !saving && pages.as_ref().is_ok_and(|p| !p.is_empty());
                let keep = egui::Button::new((icon(icons::FLOPPY_DISK), tr!("画像として保存", "Save as image")));
                save = ui.add_enabled(able, keep).on_hover_text(about).clicked();
                if saving {
                    ui.spinner();
                }
                close = button(ui, icons::X, tr!("閉じる", "Close")).clicked();
            });
            match &spread.saved {
                Some(Ok(path)) => _ = ui.colored_label(DONE, trf!("{} に保存しました", "Saved to {}", path.display())),
                Some(Err(e)) => _ = ui.colored_label(ERROR, trf!("保存できませんでした：{e}", "Could not save: {e}")),
                None => {
                    _ = ui.weak(tr!(
                        "ページ全体の構成やめくりを確認できます。ページをクリックするとそのページへ移動します",
                        "Review pacing and page turns across the whole project. Click any page to jump to it"
                    ))
                }
            }
            let pages = match &pages {
                Ok(pages) => pages,
                Err(e) => {
                    ui.colored_label(ERROR, e);
                    return;
                }
            };
            let Ok(plan) = lay_out(pages, size, direction, spread.first.unwrap_or(usual)) else { return };
            let space = vec2(ui.available_width(), (screen.y - 190.0).max(120.0));
            let scale = (space.x / plan.scene.size[0]).min(space.y / plan.scene.size[1]);
            let (area, _) = ui.allocate_exact_size(space, egui::Sense::hover());
            let whole = Rect::from_center_size(area.center(), egui::Vec2::from(plan.scene.size) * scale);
            let scene::Color([r, g, b]) = scene::Color::gray(190);
            ui.painter().rect_filled(whole, 4.0, Color32::from_rgb(r, g, b));
            for (n, at) in &plan.pages {
                let rect =
                    Rect::from_min_size(whole.min + egui::Vec2::from(*at) * scale, egui::Vec2::from(size) * scale);
                let response = ui.interact(rect, ui.scope_id().with(("page", *n)), egui::Sense::click());
                match self.pages.get(n).and_then(|s| s.thumb.as_ref()) {
                    Some(thumb) => egui::Image::new(thumb).paint_at(ui, rect),
                    None => _ = ui.painter().rect_filled(rect, 0.0, Color32::WHITE),
                }
                if *n == self.selected || response.hovered() {
                    let color = if *n == self.selected { PICKED } else { Color32::DARK_GRAY };
                    ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(2.0, color), egui::StrokeKind::Outside);
                }
                let font = egui::FontId::proportional((10.0 * scale).clamp(10.0, 18.0));
                let below = rect.center_bottom() + vec2(0.0, 9.0 * scale);
                ui.painter().text(below, egui::Align2::CENTER_CENTER, n.to_string(), font, Color32::BLACK);
                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    go = Some(*n);
                }
            }
        });
        if save && let Ok(pages) = pages {
            let (sender, news) = channel();
            let (root, edition, first, ctx) = (self.root.clone(), self.edition, spread.first, ctx.clone());
            // ネームを見ているときは、描く内容も一緒に残す
            let guides = Guides { art: self.guides.art, ..Guides::default() };
            (spread.saving, spread.saved) = (Some(news), None);
            std::thread::spawn(move || {
                // 窓を閉じていれば、受け取る相手がいない
                let _ = sender.send(keep((root, edition), &pages, first, guides));
                ctx.request_repaint();
            });
        }
        if let Some(page) = go {
            self.spread = None;
            self.select(ctx, page);
        } else if close || shown.should_close() {
            self.spread = None;
        }
    }
}

/// 並べた絵を、書き出し先の `overview.png` に残す
fn keep(
    (root, edition): (PathBuf, Option<Language>),
    pages: &[u32],
    first: Option<Side>,
    guides: Guides,
) -> Result<PathBuf, String> {
    let project = Project::open_as(root, edition).map_err(|e| e.to_string())?;
    let folder = project.out();
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let dpi = |[w, h]: [f32; 2]| (LONG_SIDE / w.max(h) * 25.4).min(MAX_DPI);
    let done = overview(&project, pages, first, guides, dpi).map_err(|e| e.to_string())?;
    let path = folder.join("overview.png");
    done.image.save_png(&path).map_err(|e| e.to_string())?;
    Ok(path)
}
