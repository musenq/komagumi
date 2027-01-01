//! 編集の履歴を見て、選んだ版に戻す窓。

use std::time::{Duration, Instant};

use komagumi_core::history::Entry;

use super::pages::Order;
use super::*;

/// 一覧を読み直す間隔。AIの編集も、開いたまま見えるようにする
const INTERVAL: Duration = Duration::from_millis(700);
/// 一度に出す数。多すぎると、どれが新しいか分かりにくい
const MOST: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Show {
    Page,
    Book,
    Pages,
    All,
}

/// 開いている履歴の窓
pub(super) struct Past {
    show: Show,
    /// 読んだ一覧と、いつ、どのページで読んだか
    list: Option<(Instant, u32, Vec<Entry>)>,
}

impl Work {
    pub(super) fn open_past(&mut self) {
        let show = if self.settings.is_some() { Show::Book } else { Show::Page };
        self.past = if self.past.is_some() { None } else { Some(Past { show, list: None }) };
    }

    /// 選んだ版にする
    fn return_to(&mut self, ctx: &egui::Context, entry: &Entry) {
        let Ok(target) = entry.target.parse::<Target>() else { return };
        self.notice = None;
        self.told = None;
        if target == Target::Pages {
            self.rearrange(ctx, Order::To(entry.version.clone()));
            return;
        }
        if matches!(target, Target::Page(n) if self.refuse(n)) || !self.save(ctx) {
            return;
        }
        self.moving = None;
        let done = history::travel(&self.root, target, None, Step::To(&entry.version));
        self.notice = done.err().map(|e| e.to_string());
        match target {
            Target::Page(n) => self.rescan(n),
            _ => self.reread_book(),
        }
    }

    pub(super) fn show_past(&mut self, ctx: &egui::Context) {
        let Some(past) = &mut self.past else { return };
        let selected = self.selected;
        if past.list.as_ref().is_none_or(|l| l.0.elapsed() > INTERVAL || l.1 != selected) {
            let target = match past.show {
                Show::Page => Some(Target::Page(selected)),
                Show::Book => Some(Target::Book),
                Show::Pages => Some(Target::Pages),
                Show::All => None,
            };
            past.list = Some((Instant::now(), selected, history::list(&self.root, target)));
        }
        let (mut open, mut chosen) = (true, None);
        let window = egui::Window::new("編集履歴").id(egui::Id::unique("past")).open(&mut open);
        let corner = ctx.content_rect().right_top() + vec2(-16.0, 100.0);
        window.default_size([440.0, 420.0]).pivot(egui::Align2::RIGHT_TOP).default_pos(corner).show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                let names = [
                    (Show::Page, format!("{selected}ページ")),
                    (Show::Book, "作品設定".into()),
                    (Show::Pages, "ページ構成".into()),
                    (Show::All, "すべて".into()),
                ];
                for (show, name) in names {
                    if ui.selectable_label(past.show == show, name).clicked() && past.show != show {
                        past.show = show;
                        past.list = None;
                    }
                }
            });
            ui.weak("新しい順に表示しています。過去の版へ戻しても他の履歴は消えないため、いつでも切り替えられます");
            ui.separator();
            let list = past.list.as_ref().map(|l| l.2.as_slice()).unwrap_or_default();
            if list.is_empty() {
                ui.label("履歴はまだありません。編集または書き出しを行うと記録されます");
            }
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for entry in list.iter().take(MOST) {
                    ui.horizontal(|ui| {
                        let about = "この版の状態へ戻します";
                        let back = egui::Button::new("この版へ戻す");
                        if ui.add_enabled(!entry.current, back).on_hover_text(about).clicked() {
                            chosen = Some(entry.clone());
                        }
                        let place = match entry.target.as_str() {
                            _ if past.show != Show::All => String::new(),
                            "book" => "作品設定：".into(),
                            "pages" => "ページ構成：".into(),
                            n => format!("{n}ページ："),
                        };
                        let state = match (entry.current, entry.undone) {
                            (true, _) => "（現在）",
                            (_, true) => "（取り消し済み）",
                            _ => "",
                        };
                        let text = RichText::new(format!("{}　{place}{}{state}", entry.ago, entry.note));
                        let text = if entry.current {
                            text.strong().color(PICKED)
                        } else if entry.undone {
                            text.weak()
                        } else {
                            text
                        };
                        ui.add(egui::Label::new(text).truncate()).on_hover_text(&entry.note);
                    });
                }
            });
        });
        if let Some(entry) = chosen {
            if let Some(past) = &mut self.past {
                past.list = None;
            }
            self.return_to(ctx, &entry);
        }
        if !open {
            self.past = None;
        } else {
            ctx.request_repaint_after(INTERVAL);
        }
    }
}
