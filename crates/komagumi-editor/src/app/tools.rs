//! 上の帯、ページの上の道具、右クリックのメニュー、ページに重ねるお知らせ。

use eframe::egui::containers::menu::{MenuButton, MenuConfig};

use super::edition::SHARED;
use super::*;
use crate::look::{button, icon, icons, primary, tool};

/// 1回押したときに、どれだけ大きくするか
const ZOOM_STEP: f32 = 1.25;

impl Work {
    pub(super) fn bar(&mut self, ui: &mut egui::Ui) {
        let Some(book) = &self.book else {
            ui.spinner();
            return;
        };
        let (title, empty, readable) = (book.title.clone(), book.pages.is_empty(), book.setting.is_some());
        let open = self.settings.is_some();
        let gear = egui::Button::new((icon(icons::GEAR), "作品設定")).selected(open);
        let gear = ui.add_enabled(readable || open, gear);
        let about = "判型・余白・コマ間隔・ページ番号・スタイルなど、作品全体の設定を変更します";
        if gear.on_hover_text(about).clicked() {
            if open { self.close_settings() } else { self.open_settings(ui.ctx(), None) }
        }
        let lines = ui.add_enabled(!empty, egui::Button::new((icon(icons::CHATS), "セリフ一覧")));
        let about = "全ページのセリフを一括で閲覧・編集・検索・置換します。台本流し込みもここから行えます（Ctrl+F）";
        if lines.on_hover_text(about).clicked() {
            self.open_lines(ui.ctx());
        }
        ui.separator();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let export = ui.add_enabled(!empty, primary(icons::EXPORT, "書き出し…"));
            if export.on_hover_text("PDF・EPUB・画像・PSDファイルに書き出します").clicked() {
                self.ask_export(ui.ctx());
            }
            ui.separator();
            self.follow_button(ui);
            ui.separator();
            // 右から並べるので、大きくするほうが先
            if tool(ui, icons::MAGNIFYING_GLASS_PLUS, "拡大（Ctrl+ホイール）", !empty).clicked() {
                self.zoom_view(ZOOM_STEP);
            }
            if tool(ui, icons::FRAME_CORNERS, "全体を表示（ページをダブルクリック）", !self.fit).clicked()
            {
                self.fit = true;
            }
            if tool(ui, icons::MAGNIFYING_GLASS_MINUS, "縮小", !empty).clicked() {
                self.zoom_view(1.0 / ZOOM_STEP);
            }
            ui.separator();
            let Neighbors { undo, redo } = if open { self.book_steps.clone() } else { self.neighbors.clone() };
            let steps = [
                (icons::ARROW_U_UP_RIGHT, "やり直す", redo, Step::Redo),
                (icons::ARROW_U_UP_LEFT, "元に戻す", undo, Step::Undo),
            ];
            for (code, name, note, step) in steps {
                // 書きかけは、保存してから戻す
                let writing = matches!(step, Step::Undo) && self.editing.as_ref().is_some_and(Editing::dirty);
                let note = if writing { Some("入力中のセリフ".into()) } else { note };
                let about = match &note {
                    Some(note) if open => format!("{name}（作品設定：{note}）"),
                    Some(note) => format!("{name}（{}ページ：{note}）", self.selected),
                    None => format!("{name}履歴はありません"),
                };
                if tool(ui, code, &about, note.is_some()).clicked() {
                    self.travel(ui.ctx(), step);
                }
            }
            let about = "編集履歴を表示し、過去の版へ戻します";
            if tool(ui, icons::CLOCK_COUNTER_CLOCKWISE, about, true).clicked() {
                self.open_past();
            }
            ui.separator();
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                self.edition_buttons(ui);
                let about = format!("{title}\n{}", self.root.display());
                let title = egui::Label::new(RichText::new(title).strong()).truncate();
                ui.add(title).on_hover_text(about);
                if let Some(activity) = &self.activity {
                    ui.spinner();
                    let page = activity.page.map(|n| format!("（{n}ページ）")).unwrap_or_default();
                    let text = RichText::new(format!("AI操作中：{}{page}", activity.what)).color(PICKED).strong();
                    ui.add(egui::Label::new(text).truncate())
                        .on_hover_text("AIが作品を参照・編集しています。同時編集しても互いの変更は保持されます");
                }
            });
        });
    }

    fn follow_button(&mut self, ui: &mut egui::Ui) {
        let on = self.chase.on;
        let follow = ui.add(egui::Button::selectable(on, (icon(icons::ROBOT), "AIに追従")));
        let follow = follow.on_hover_text(
            "AIが別ページの編集を始めると自動でそのページへ移動します（入力中・ドラッグ中は待機します）",
        );
        if follow.clicked() {
            self.chase = chase::Chase::new(!on);
            self.chase.notice(self.activity.as_ref());
        }
    }

    /// 見えている所の真ん中を動かさずに、大きさを変える
    fn zoom_view(&mut self, by: f32) {
        self.visible = Rect::from_center_size(self.visible.center(), self.visible.size() / by);
        self.fit = false;
    }

    /// ページの上の道具。前後のページへ移るものと、何かを足すもの
    pub(super) fn tools(&mut self, ui: &mut egui::Ui, window: Option<&eframe::Frame>) {
        let known = self.book.as_ref().is_some_and(|b| b.pages.contains(&self.selected));
        let (mut turn, mut act, mut images, mut cut, mut pair) = (None, None, false, false, false);
        let panel = self.chosen_panel();
        let (locked, english) = (self.locked(self.selected), self.edition.is_some());
        let ready = !locked && self.written().is_some_and(|p| !p.panels.is_empty());
        let middle: [f32; 2] = self.visible.center().into();
        ui.horizontal_wrapped(|ui| {
            if tool(ui, icons::CARET_UP, "前のページ", self.next_page(-1).is_some()).clicked() {
                turn = Some(-1);
            }
            ui.label(RichText::new(format!("{}ページ", self.selected)).strong());
            if tool(ui, icons::CARET_DOWN, "次のページ", self.next_page(1).is_some()).clicked() {
                turn = Some(1);
            }
            ui.separator();
            if locked {
                ui.label(icon(icons::LOCK).color(PICKED)).on_hover_text(protect::LOCKED);
            } else {
                ui.weak("追加");
            }
            ui.add_enabled_ui(ready, |ui| {
                let place = match &panel {
                    Some(id) => format!("コマ {id} にフキダシを追加します"),
                    None => "先頭のコマにフキダシを追加します（コマを選択するとそのコマに追加されます）".into(),
                };
                if button(ui, icons::CHAT_CIRCLE, "フキダシ").on_hover_text(place).clicked() {
                    let first = || self.written().and_then(|p| Some(p.panels.first()?.id.clone()));
                    act = panel.clone().or_else(first).map(Act::AddBalloon);
                }
                let about = "コマの上部余白に配置する横書きのタイトルを追加します";
                if button(ui, icons::TEXT_T, "タイトル").on_hover_text(about).clicked() {
                    act = Some(Act::AddTitle);
                }
            });
            // 絵とコマ割りは、日本語版で変える
            ui.add_enabled_ui(known && !locked && !english, |ui| {
                let menu = ui.menu_button((icon(icons::LAYOUT), "コマ"), |ui| {
                    if panel.is_some() {
                        ui.weak("選択中のコマに隣接して追加");
                        if let Some(edge) = look::edges(ui, "tool-add-panel", &[], &parts::ALL_EDGES) {
                            act = panel.clone().map(|id| Act::AddPanel(id, edge));
                            ui.close();
                        }
                    } else {
                        ui.weak("隣に追加するには、先に基準となるコマを選択してください");
                    }
                    ui.separator();
                    let about = "テンプレートからコマ割りを適用します（配置済みの画像やフキダシは保持されます）";
                    if button(ui, icons::SQUARES_FOUR, "コマ割りテンプレート…").on_hover_text(about).clicked() {
                        self.choosing = true;
                        ui.close();
                    }
                    let about = "既存のコマの上に自由配置のコマを重ねて追加します（頂点ドラッグで変形可能）";
                    if button(ui, icons::POLYGON, "重ねコマを追加").on_hover_text(about).clicked() {
                        act = Some(Act::AddFreePanel(middle));
                        ui.close();
                    }
                });
                let about = "コマの追加やコマ割りテンプレートの適用を行います";
                menu.response.on_hover_text(about).on_disabled_hover_text(SHARED);
            });
            let about = "画像ファイルを assets フォルダに追加します（コマ選択中ならそのコマに配置します）";
            let picture = ui.add_enabled(!english, egui::Button::new((icon(icons::IMAGE), "画像…")));
            images = picture.on_hover_text(about).on_disabled_hover_text(SHARED).clicked();
            ui.separator();
            let knife = egui::Button::new((icon(icons::KNIFE), "分割")).selected(self.cutting.is_some());
            let about = "ページ上にドラッグで線を引いてコマを分割します（縦・横・斜め対応）";
            let knife = ui.add_enabled(ready && !english, knife).on_hover_text(about);
            cut = knife.on_disabled_hover_text(SHARED).clicked();
            let about = "見開き2ページを並べて表示・編集します";
            let both = egui::Button::new((icon(icons::BOOK_OPEN), "見開き")).selected(self.paired);
            pair = ui.add_enabled(known, both).on_hover_text(about).clicked();
            let any = self.guides != Guides::default() || self.numbered;
            let look = egui::Button::new((icon(icons::EYE), "ガイド")).selected(any);
            let stay = MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            let (menu, _) = MenuButton::from_button(look).config(stay).ui(ui, |ui| {
                ui.weak("確認用のオーバーレイ表示です（書き出し画像には含まれません）");
                ui.checkbox(&mut self.guides.ids, "ID・保護領域").on_hover_text("コマとフキダシのIDおよび保護領域（keepout）を表示します");
                ui.checkbox(&mut self.guides.grid, "グリッド").on_hover_text("コマ内の相対座標（at）を0.1刻みのグリッドで表示します");
                ui.checkbox(&mut self.guides.safe, "安全領域")
                    .on_hover_text("印刷・製本時の安全領域（仕上がりから5mm、のど側10mm内側）を表示します。セリフや重要な絵はこの内側に配置します");
                ui.checkbox(&mut self.numbered, "読む順");
            });
            menu.on_hover_text("ID・グリッド・安全領域・読む順を重ねて表示します");
        });
        if let Some(step) = turn {
            self.turn(ui.ctx(), step);
        }
        if let Some(act) = act {
            self.act(ui.ctx(), act);
        }
        if pair {
            self.pair(!self.paired);
        }
        if cut {
            match self.cutting.take() {
                Some(_) => {}
                None => self.start_cutting(ui.ctx()),
            }
        }
        if images && let Some(files) = self.image_dialog(window).pick_files() {
            self.take_images(ui.ctx(), &files);
        }
    }

    /// 選んだコマか、選んだフキダシの入っているコマ
    pub(super) fn chosen_panel(&self) -> Option<String> {
        let (id, page) = (self.picked_id()?, self.written()?);
        let inside = page.balloons.iter().find(|b| b.id == id).map_or(id, |b| &b.panel);
        page.panels.iter().find(|p| p.id == inside).map(|p| p.id.clone())
    }

    /// 右クリックした所のメニュー。`at` はページ上の位置
    pub(super) fn menu(&mut self, ui: &mut egui::Ui, at: [f32; 2], window: Option<&eframe::Frame>) {
        if self.locked(self.selected) {
            ui.weak("編集ロック中です");
            if button(ui, icons::LOCK_OPEN, "ロックを解除").clicked() {
                ui.close();
                self.lock(ui.ctx(), self.selected, false);
            }
            if button(ui, icons::FRAME_CORNERS, "全体を表示").clicked() {
                self.fit = true;
                ui.close();
            }
            return;
        }
        let group = self.group();
        if !group.is_empty() {
            self.group_menu(ui, group);
            return;
        }
        let id = self.picked_id().map(str::to_owned);
        if self.editing.is_some() {
            self.copy_buttons(ui);
            ui.separator();
        } else {
            self.paste_button(ui, at);
        }
        let shared = self.edition.is_some();
        let Some(page) = self.written() else { return };
        let balloon = id.as_ref().and_then(|id| page.balloons.iter().find(|b| b.id == *id)).cloned();
        let panel = id.as_ref().and_then(|id| page.panels.iter().find(|p| p.id == *id)).cloned();
        let last = page.panels.len() < 2;
        let (mut act, mut choose, mut closer) = (None, None, None);
        if let Some(balloon) = balloon {
            let id = balloon.id.clone();
            ui.weak("形");
            if let Some(shape) = look::shapes(ui, balloon.shape) {
                act = Some(Act::Reshape(id.clone(), shape));
            }
            ui.separator();
            if let Some((name, tail)) = self.tail_change(&id)
                && button(ui, icons::CHAT_TEARDROP, name).clicked()
            {
                act = Some(tail);
            }
            if let Some(clipped) = self.clipped(&id) {
                let (code, name) = if clipped {
                    (icons::ARROWS_OUT_SIMPLE, "コマ枠からはみ出す")
                } else {
                    (icons::CROP, "コマ枠内に収める")
                };
                if button(ui, code, name).clicked() {
                    act = Some(Act::Clip(id.clone(), !clipped));
                }
            }
            act = balloons::order_menu(ui, page, &id).or(act);
            let name = if shared { "英語版から削除" } else { "このフキダシを削除" };
            if button(ui, icons::TRASH, name).clicked() {
                act = Some(Act::Remove(id));
            }
        } else if let Some(panel) = panel {
            let id = panel.id.clone();
            if button(ui, icons::CHAT_CIRCLE, "ここにフキダシを追加").clicked() {
                act = Some(Act::AddBalloonAt(id.clone(), at));
            }
            if button(ui, icons::MAGNIFYING_GLASS_PLUS, "このコマを拡大表示").clicked() {
                closer = Some(id.clone());
            }
            if !shared {
                for (code, name, upright) in [
                    (icons::SQUARE_SPLIT_HORIZONTAL, "ここで左右に分割", true),
                    (icons::SQUARE_SPLIT_VERTICAL, "ここで上下に分割", false),
                ] {
                    if button(ui, code, name).clicked() {
                        act = Some(Act::Cut(id.clone(), cutting::straight(at, upright)));
                    }
                }
                if button(ui, icons::POLYGON, "ここに重ねコマを追加").clicked() {
                    act = Some(Act::AddFreePanel(at));
                }
                if button(ui, icons::IMAGE, "画像を選択…").clicked() {
                    choose = Some(false);
                }
                if button(ui, icons::PERSON_ARMS_SPREAD, "飛び出し画像を選択…").clicked() {
                    choose = Some(true);
                }
                ui.separator();
                if ui
                    .add_enabled(!last, egui::Button::new((icon(icons::TRASH), "このコマを削除")))
                    .on_hover_text("コマ内のフキダシも同時に削除します（「元に戻す」で復元できます）")
                    .clicked()
                {
                    act = Some(Act::Remove(id));
                }
            }
        } else {
            if button(ui, icons::TEXT_T, "タイトルを追加").clicked() {
                act = Some(Act::AddTitle);
            }
            if !shared && button(ui, icons::POLYGON, "ここに重ねコマを追加").clicked() {
                act = Some(Act::AddFreePanel(at));
            }
            if button(ui, icons::FRAME_CORNERS, "全体を表示").clicked() {
                self.fit = true;
                ui.close();
            }
        }
        if let Some(rect) = closer.and_then(|id| self.pages.get(&self.selected)?.rect_of(&id)) {
            ui.close();
            self.visible = on_sheet(rect).expand(MARGIN);
            self.fit = false;
        }
        if let Some(act) = act {
            ui.close();
            self.act(ui.ctx(), act);
        }
        if let Some(cutout) = choose {
            ui.close();
            if let Some(file) = self.image_dialog(window).pick_file() {
                if cutout {
                    self.take_cutout(ui.ctx(), &file);
                } else {
                    self.take_images(ui.ctx(), &[file]);
                }
            }
        }
    }

    /// ページに重ねるお知らせ。帯に出すと、ほかのボタンが動いてしまう
    pub(super) fn messages(&mut self, ctx: &egui::Context, space: Rect) {
        let stale = self.pages.get(&self.selected).is_some_and(|s| s.stale);
        let changes = self.pages.get(&self.selected).filter(|s| !s.stale && !s.changes.is_empty()).map(|s| {
            let name = |c: &Change| match c.kind {
                Kind::Added => format!("{}（追加）", c.target),
                Kind::Changed => c.target.clone(),
                Kind::Removed => format!("{}（削除）", c.target),
            };
            format!("変更箇所：{}", s.changes.iter().map(name).collect::<Vec<_>>().join("、"))
        });
        self.cutting_guide(ctx, space);
        if self.notice.is_none() && self.told.is_none() && !stale && changes.is_none() {
            return;
        }
        let area = egui::Area::new(egui::Id::unique("messages")).order(egui::Order::Middle).constrain_to(space);
        let area = area.pivot(egui::Align2::CENTER_TOP).fixed_pos(space.center_top() + vec2(0.0, 8.0));
        area.show(ctx, |ui| {
            ui.set_max_width((space.width() - 24.0).clamp(160.0, 520.0));
            let close = "閉じる";
            if let Some(notice) = self.notice.clone()
                && message(ui, icons::WARNING, ERROR, &notice, Some(close))
            {
                self.notice = None;
            }
            if stale {
                message(ui, icons::WARNING, ERROR, "原稿を読み込めないため、前回のプレビューを表示しています", None);
            }
            if let Some(told) = self.told.clone()
                && message(ui, icons::CHECK_CIRCLE, DONE, &told, Some(close))
            {
                self.told = None;
            }
            if let Some(changes) = changes
                && message(ui, icons::SPARKLE, CHANGED, &changes, Some("ハイライトを解除"))
                && let Some(state) = self.pages.get_mut(&self.selected)
            {
                state.changes.clear();
            }
        });
    }
}

/// お知らせ1つ。右の印を押したら `true`
pub(super) fn message(ui: &mut egui::Ui, code: &str, color: Color32, text: &str, close: Option<&str>) -> bool {
    let frame = egui::Frame::popup(ui.style()).stroke(egui::Stroke::new(1.5, color));
    let inside = |ui: &mut egui::Ui| {
        ui.label(icon(code).color(color));
        // 閉じる印のぶんを空けて折り返す
        ui.scope(|ui| {
            ui.set_max_width((ui.available_width() - 36.0).max(80.0));
            ui.add(egui::Label::new(RichText::new(text).color(color)).wrap());
        });
        close.is_some_and(|about| tool(ui, icons::X, about, true).clicked())
    };
    frame.show(ui, |ui| ui.horizontal(inside).inner).inner
}
