//! 上の帯、ページの上の道具、右クリックのメニュー、ページに重ねるお知らせ。

use eframe::egui::containers::menu::{MenuButton, MenuConfig};

use super::edition::shared_note;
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
        let gear = egui::Button::new((icon(icons::GEAR), tr!("作品設定", "Settings"))).selected(open);
        let gear = ui.add_enabled(readable || open, gear);
        let about = tr!(
            "判型・余白・コマ間隔・ページ番号・スタイルなど、作品全体の設定を変更します",
            "Change settings for the whole project: page size, margins, gutters, page numbers, styles"
        );
        if gear.on_hover_text(about).clicked() {
            if open { self.close_settings() } else { self.open_settings(ui.ctx(), None) }
        }
        let lines = ui.add_enabled(!empty, egui::Button::new((icon(icons::CHATS), tr!("セリフ一覧", "Dialogue"))));
        let about = tr!(
            "全ページのセリフを一括で閲覧・編集・検索・置換します。台本流し込みもここから行えます（Ctrl+F）",
            "Read, edit, search, and replace the dialogue on every page. You can also import a script here (Ctrl+F)"
        );
        if lines.on_hover_text(about).clicked() {
            self.open_lines(ui.ctx());
        }
        ui.separator();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let export = ui.add_enabled(!empty, primary(icons::EXPORT, tr!("書き出し…", "Export...")));
            if export.on_hover_text(tr!("PDF・EPUB・画像・PSDファイルに書き出します", "Export to PDF, EPUB, images, or PSD")).clicked() {
                self.ask_export(ui.ctx());
            }
            ui.separator();
            self.follow_button(ui);
            ui.separator();
            // 右から並べるので、大きくするほうが先
            if tool(ui, icons::MAGNIFYING_GLASS_PLUS, tr!("拡大（Ctrl+ホイール）", "Zoom in (Ctrl+wheel)"), !empty).clicked() {
                self.zoom_view(ZOOM_STEP);
            }
            if tool(ui, icons::FRAME_CORNERS, tr!("全体を表示（ページをダブルクリック）", "Fit page (double-click the page)"), !self.fit).clicked()
            {
                self.fit = true;
            }
            if tool(ui, icons::MAGNIFYING_GLASS_MINUS, tr!("縮小", "Zoom out"), !empty).clicked() {
                self.zoom_view(1.0 / ZOOM_STEP);
            }
            ui.separator();
            let Neighbors { undo, redo } = if open { self.book_steps.clone() } else { self.neighbors.clone() };
            let steps = [
                (icons::ARROW_U_UP_RIGHT, tr!("やり直す", "Redo"), redo, Step::Redo),
                (icons::ARROW_U_UP_LEFT, tr!("元に戻す", "Undo"), undo, Step::Undo),
            ];
            for (code, name, note, step) in steps {
                // 書きかけは、保存してから戻す
                let writing = matches!(step, Step::Undo) && self.editing.as_ref().is_some_and(Editing::dirty);
                let note = if writing { Some(tr!("入力中のセリフ", "text being typed").into()) } else { note };
                let about = match &note {
                    Some(note) if open => trf!("{name}（作品設定：{note}）", "{name} (settings: {note})"),
                    Some(note) => trf!("{name}（{}ページ：{note}）", "{name} (page {}: {note})", self.selected),
                    None => trf!("{name}履歴はありません", "{name}: nothing in the history"),
                };
                if tool(ui, code, &about, note.is_some()).clicked() {
                    self.travel(ui.ctx(), step);
                }
            }
            let about = tr!("編集履歴を表示し、過去の版へ戻します", "Show the edit history and go back to an earlier version");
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
                    let page = activity.page.map(|n| trf!("（{n}ページ）", " (page {n})")).unwrap_or_default();
                    let text = RichText::new(trf!("AI操作中：{}{page}", "AI at work: {}{page}", activity.what)).color(PICKED).strong();
                    ui.add(egui::Label::new(text).truncate())
                        .on_hover_text(tr!("AIが作品を参照・編集しています。同時編集しても互いの変更は保持されます", "An AI is reading or editing this project. You can keep editing; neither side's changes are lost"));
                }
            });
        });
    }

    fn follow_button(&mut self, ui: &mut egui::Ui) {
        let on = self.chase.on;
        let follow = ui.add(egui::Button::selectable(on, (icon(icons::ROBOT), tr!("AIに追従", "Follow AI"))));
        let follow = follow.on_hover_text(tr!(
            "AIが別ページの編集を始めると自動でそのページへ移動します（入力中・ドラッグ中は待機します）",
            "Jump to the page the AI starts editing (waits while you are typing or dragging)"
        ));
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
            if tool(ui, icons::CARET_UP, tr!("前のページ", "Previous page"), self.next_page(-1).is_some()).clicked() {
                turn = Some(-1);
            }
            ui.label(RichText::new(trf!("{}ページ", "Page {}", self.selected)).strong());
            if tool(ui, icons::CARET_DOWN, tr!("次のページ", "Next page"), self.next_page(1).is_some()).clicked() {
                turn = Some(1);
            }
            ui.separator();
            if locked {
                ui.label(icon(icons::LOCK).color(PICKED)).on_hover_text(protect::locked_note());
            } else {
                ui.weak(tr!("追加", "Add"));
            }
            ui.add_enabled_ui(ready, |ui| {
                let place = match &panel {
                    Some(id) => trf!("コマ {id} にフキダシを追加します", "Add a balloon to panel {id}"),
                    None => tr!("先頭のコマにフキダシを追加します（コマを選択するとそのコマに追加されます）", "Add a balloon to the first panel (select a panel to add it there instead)").into(),
                };
                if button(ui, icons::CHAT_CIRCLE, tr!("フキダシ", "Balloon")).on_hover_text(place).clicked() {
                    let first = || self.written().and_then(|p| Some(p.panels.first()?.id.clone()));
                    act = panel.clone().or_else(first).map(Act::AddBalloon);
                }
                let about = tr!("コマの上部余白に配置する横書きのタイトルを追加します", "Add a horizontal title in the space above the panels");
                if button(ui, icons::TEXT_T, tr!("タイトル", "Title")).on_hover_text(about).clicked() {
                    act = Some(Act::AddTitle);
                }
            });
            // 絵とコマ割りは、日本語版で変える
            ui.add_enabled_ui(known && !locked && !english, |ui| {
                let menu = ui.menu_button((icon(icons::LAYOUT), tr!("コマ", "Panel")), |ui| {
                    if panel.is_some() {
                        ui.weak(tr!("選択中のコマに隣接して追加", "Add next to the selected panel"));
                        if let Some(edge) = look::edges(ui, "tool-add-panel", &[], &parts::ALL_EDGES) {
                            act = panel.clone().map(|id| Act::AddPanel(id, edge));
                            ui.close();
                        }
                    } else {
                        ui.weak(tr!("隣に追加するには、先に基準となるコマを選択してください", "To add a panel next to another, select that panel first"));
                    }
                    ui.separator();
                    let about = tr!("テンプレートからコマ割りを適用します（配置済みの画像やフキダシは保持されます）", "Apply a layout from a template (images and balloons already placed are kept)");
                    if button(ui, icons::SQUARES_FOUR, tr!("コマ割りテンプレート…", "Layout templates...")).on_hover_text(about).clicked() {
                        self.choosing = true;
                        ui.close();
                    }
                    let about = tr!("既存のコマの上に自由配置のコマを重ねて追加します（頂点ドラッグで変形可能）", "Add a free-form panel on top of the others (drag its corners to reshape it)");
                    if button(ui, icons::POLYGON, tr!("重ねコマを追加", "Add inset panel")).on_hover_text(about).clicked() {
                        act = Some(Act::AddFreePanel(middle));
                        ui.close();
                    }
                });
                let about = tr!("コマの追加やコマ割りテンプレートの適用を行います", "Add panels or apply a layout template");
                menu.response.on_hover_text(about).on_disabled_hover_text(shared_note());
            });
            let about = tr!("画像ファイルを assets フォルダに追加します（コマ選択中ならそのコマに配置します）", "Add image files to the assets folder (and place one in the selected panel, if any)");
            let picture = ui.add_enabled(!english, egui::Button::new((icon(icons::IMAGE), tr!("画像…", "Image..."))));
            images = picture.on_hover_text(about).on_disabled_hover_text(shared_note()).clicked();
            ui.separator();
            let knife = egui::Button::new((icon(icons::KNIFE), tr!("分割", "Split"))).selected(self.cutting.is_some());
            let about = tr!("ページ上にドラッグで線を引いてコマを分割します（縦・横・斜め対応）", "Drag a line across the page to split a panel (vertical, horizontal, or slanted)");
            let knife = ui.add_enabled(ready && !english, knife).on_hover_text(about);
            cut = knife.on_disabled_hover_text(shared_note()).clicked();
            let about = tr!("見開き2ページを並べて表示・編集します", "Show and edit two facing pages side by side");
            let both = egui::Button::new((icon(icons::BOOK_OPEN), tr!("見開き", "Spread"))).selected(self.paired);
            pair = ui.add_enabled(known, both).on_hover_text(about).clicked();
            let any = self.guides != Guides::default() || self.numbered;
            let look = egui::Button::new((icon(icons::EYE), tr!("ガイド", "Guides"))).selected(any);
            let stay = MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            let (menu, _) = MenuButton::from_button(look).config(stay).ui(ui, |ui| {
                ui.weak(tr!("確認用のオーバーレイ表示です（書き出し画像には含まれません）", "Overlays for checking only (never exported)"));
                ui.checkbox(&mut self.guides.ids, tr!("ID・保護領域", "IDs and protected areas")).on_hover_text(tr!("コマとフキダシのIDおよび保護領域（keepout）を表示します", "Show the IDs of panels and balloons, and the protected areas (keepout)"));
                ui.checkbox(&mut self.guides.grid, tr!("グリッド", "Grid")).on_hover_text(tr!("コマ内の相対座標（at）を0.1刻みのグリッドで表示します", "Show the position inside each panel (at) as a grid in steps of 0.1"));
                ui.checkbox(&mut self.guides.safe, tr!("安全領域", "Safe area"))
                    .on_hover_text(tr!("印刷・製本時の安全領域（仕上がりから5mm、のど側10mm内側）を表示します。セリフや重要な絵はこの内側に配置します", "Show the safe area for printing and binding (5 mm inside the trim, 10 mm on the spine side). Keep text and important art inside it"));
                ui.checkbox(&mut self.numbered, tr!("読む順", "Reading order"));
            });
            menu.on_hover_text(tr!("ID・グリッド・安全領域・読む順を重ねて表示します", "Overlay IDs, grid, safe area, and reading order"));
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
            ui.weak(tr!("編集ロック中です", "This page is locked"));
            if button(ui, icons::LOCK_OPEN, tr!("ロックを解除", "Unlock")).clicked() {
                ui.close();
                self.lock(ui.ctx(), self.selected, false);
            }
            if button(ui, icons::FRAME_CORNERS, tr!("全体を表示", "Fit page")).clicked() {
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
            ui.weak(tr!("形", "Shape"));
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
                    (icons::ARROWS_OUT_SIMPLE, tr!("コマ枠からはみ出す", "Let it cross the panel border"))
                } else {
                    (icons::CROP, tr!("コマ枠内に収める", "Clip to the panel"))
                };
                if button(ui, code, name).clicked() {
                    act = Some(Act::Clip(id.clone(), !clipped));
                }
            }
            act = balloons::order_menu(ui, page, &id).or(act);
            let name = if shared {
                tr!("英語版から削除", "Remove from the English edition")
            } else {
                tr!("このフキダシを削除", "Delete this balloon")
            };
            if button(ui, icons::TRASH, name).clicked() {
                act = Some(Act::Remove(id));
            }
        } else if let Some(panel) = panel {
            let id = panel.id.clone();
            if button(ui, icons::CHAT_CIRCLE, tr!("ここにフキダシを追加", "Add a balloon here")).clicked() {
                act = Some(Act::AddBalloonAt(id.clone(), at));
            }
            if button(ui, icons::MAGNIFYING_GLASS_PLUS, tr!("このコマを拡大表示", "Zoom to this panel")).clicked()
            {
                closer = Some(id.clone());
            }
            if !shared {
                for (code, name, upright) in [
                    (icons::SQUARE_SPLIT_HORIZONTAL, tr!("ここで左右に分割", "Split here into left and right"), true),
                    (icons::SQUARE_SPLIT_VERTICAL, tr!("ここで上下に分割", "Split here into top and bottom"), false),
                ] {
                    if button(ui, code, name).clicked() {
                        act = Some(Act::Cut(id.clone(), cutting::straight(at, upright)));
                    }
                }
                if button(ui, icons::POLYGON, tr!("ここに重ねコマを追加", "Add an inset panel here")).clicked()
                {
                    act = Some(Act::AddFreePanel(at));
                }
                if button(ui, icons::IMAGE, tr!("画像を選択…", "Choose an image...")).clicked() {
                    choose = Some(false);
                }
                if button(ui, icons::PERSON_ARMS_SPREAD, tr!("飛び出し画像を選択…", "Choose a breakout image..."))
                    .clicked()
                {
                    choose = Some(true);
                }
                ui.separator();
                if ui
                    .add_enabled(
                        !last,
                        egui::Button::new((icon(icons::TRASH), tr!("このコマを削除", "Delete this panel"))),
                    )
                    .on_hover_text(tr!(
                        "コマ内のフキダシも同時に削除します（「元に戻す」で復元できます）",
                        "Also deletes the balloons in it (Undo brings them back)"
                    ))
                    .clicked()
                {
                    act = Some(Act::Remove(id));
                }
            }
        } else {
            if button(ui, icons::TEXT_T, tr!("タイトルを追加", "Add a title")).clicked() {
                act = Some(Act::AddTitle);
            }
            if !shared && button(ui, icons::POLYGON, tr!("ここに重ねコマを追加", "Add an inset panel here")).clicked()
            {
                act = Some(Act::AddFreePanel(at));
            }
            if button(ui, icons::FRAME_CORNERS, tr!("全体を表示", "Fit page")).clicked() {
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
                Kind::Added => trf!("{}（追加）", "{} (added)", c.target),
                Kind::Changed => c.target.clone(),
                Kind::Removed => trf!("{}（削除）", "{} (deleted)", c.target),
            };
            trf!("変更箇所：{}", "Changed: {}", s.changes.iter().map(name).collect::<Vec<_>>().join(tr!("、", ", ")))
        });
        self.cutting_guide(ctx, space);
        if self.notice.is_none() && self.told.is_none() && !stale && changes.is_none() {
            return;
        }
        let area = egui::Area::new(egui::Id::unique("messages")).order(egui::Order::Middle).constrain_to(space);
        let area = area.pivot(egui::Align2::CENTER_TOP).fixed_pos(space.center_top() + vec2(0.0, 8.0));
        area.show(ctx, |ui| {
            ui.set_max_width((space.width() - 24.0).clamp(160.0, 520.0));
            let close = tr!("閉じる", "Close");
            if let Some(notice) = self.notice.clone()
                && message(ui, icons::WARNING, ERROR, &notice, Some(close))
            {
                self.notice = None;
            }
            if stale {
                message(
                    ui,
                    icons::WARNING,
                    ERROR,
                    tr!(
                        "原稿を読み込めないため、前回のプレビューを表示しています",
                        "The manuscript cannot be read, so the last preview is shown"
                    ),
                    None,
                );
            }
            if let Some(told) = self.told.clone()
                && message(ui, icons::CHECK_CIRCLE, DONE, &told, Some(close))
            {
                self.told = None;
            }
            if let Some(changes) = changes
                && message(ui, icons::SPARKLE, CHANGED, &changes, Some(tr!("ハイライトを解除", "Clear highlights")))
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
