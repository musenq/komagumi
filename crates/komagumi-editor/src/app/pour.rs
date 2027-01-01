//! 台本の文章を、フキダシに流し込む窓。

use komagumi_core::script::{self, Line, PageMark, Spot, assign, missing};
use komagumi_core::templates::new_page;

use super::output::pages_in;
use super::*;
use crate::look::{button, primary, shape_names};

/// 流し込む前の、台本と行き先
#[derive(Default)]
pub(super) struct Pour {
    text: String,
    /// 空行までを1つのセリフにする
    blocks: bool,
    /// 今あるセリフも書き換える
    replace: bool,
    /// 流し込むページ。空なら、台本に合わせる
    only: String,
    /// 人が決めた行き先。`None` は、入れないもの
    own: BTreeMap<usize, Option<Spot>>,
    /// 欄を選んだ
    ready: bool,
    problem: Option<String>,
}

#[cfg(test)]
impl Pour {
    pub(super) fn set_text(&mut self, text: &str) {
        self.text = text.into();
    }
}

enum Do {
    Pour,
    AddPages(Vec<usize>),
    Back,
}

/// セリフと行き先
struct Plan {
    lines: Vec<Line>,
    skipped: Vec<String>,
    spots: Vec<Option<Spot>>,
    /// 足りないページの、コマの数
    missing: Vec<usize>,
}

impl Work {
    fn plan(&self, pour: &Pour) -> Result<Plan, String> {
        let script = script::read(&pour.text, pour.blocks);
        let all: Vec<u32> = self.pages.keys().copied().collect();
        let marked = |mark: fn(&PageMark) -> bool| script.lines.iter().any(|l| mark(&l.page));
        let pages = if !pour.only.trim().is_empty() {
            pages_in(&pour.only, &all)?
        } else if marked(|p| matches!(p, PageMark::Number(_))) {
            all.clone()
        } else if marked(|p| matches!(p, PageMark::Nth(_))) {
            all.iter().copied().filter(|n| *n >= self.selected).collect()
        } else {
            vec![self.selected]
        };
        let written: Vec<_> = pages.iter().filter_map(|n| Some(&self.pages.get(n)?.placed.as_ref()?.1)).collect();
        let mut spots = assign(&script.lines, &written, pour.replace);
        for (i, own) in &pour.own {
            if let Some(spot) = spots.get_mut(*i) {
                spot.clone_from(own);
            }
        }
        let missing = missing(&script.lines, &pages, all.last().copied().unwrap_or_default());
        Ok(Plan { lines: script.lines, skipped: script.skipped, spots, missing })
    }

    pub(super) fn show_pour(&mut self, ctx: &egui::Context, ime: &mut Ime) {
        let Some(mut pour) = self.lines.as_mut().and_then(|l| l.pour.take()) else { return };
        let plan = self.plan(&pour);
        let ready = self.pages.values().all(PageState::fresh);
        let mut chosen = None;
        let screen = ctx.content_rect().size();
        let shown = egui::Modal::new(egui::Id::unique("pour")).show(ctx, |ui| {
            ui.set_width((screen.x - 80.0).min(1180.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("台本流し込み", "Import script")).strong().size(18.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if button(ui, icons::ARROW_LEFT, tr!("セリフ一覧へ戻る", "Back to Dialogue")).clicked() {
                        chosen = Some(Do::Back);
                    }
                });
            });
            let height = (screen.y - 250.0).max(160.0);
            ui.columns(2, |columns| {
                let changed = script_form(&mut columns[0], ime, &mut pour, self.language(), self.selected, height);
                if changed {
                    (pour.own, pour.problem) = (BTreeMap::new(), None);
                }
                match &plan {
                    Ok(plan) => self.preview_form(&mut columns[1], plan, &mut pour, height, &mut chosen),
                    Err(e) => _ = columns[1].colored_label(ERROR, e),
                }
            });
            if let Some(problem) = &pour.problem {
                ui.colored_label(ERROR, problem);
            }
            ui.horizontal(|ui| {
                let count = plan.as_ref().map_or(0, |p| p.spots.iter().flatten().count());
                let pour = primary(icons::CHECK_CIRCLE, &trf!("{count}件のセリフを流し込む", "Import lines ({count})"));
                let about = tr!("直後であればまとめて元に戻せます", "Can be undone all at once right afterward");
                if ui.add_enabled(count > 0 && ready, pour).on_hover_text(about).clicked() {
                    chosen = Some(Do::Pour);
                }
                if ui.button(tr!("キャンセル", "Cancel")).clicked() {
                    chosen = Some(Do::Back);
                }
            });
        });
        if shown.should_close() && !shown.backdrop_response.clicked() && !ime.converting() {
            chosen = Some(Do::Back);
        }
        let mut keep = true;
        match (chosen, plan) {
            (Some(Do::Back), _) => keep = false,
            (Some(Do::AddPages(counts)), _) => pour.problem = self.add_pages(&counts).err(),
            (Some(Do::Pour), Ok(plan)) => match self.pour(&plan) {
                Ok(()) => keep = false,
                Err(e) => pour.problem = Some(e),
            },
            _ => {}
        }
        if let Some(lines) = self.lines.as_mut().filter(|_| keep) {
            lines.pour = Some(pour);
        }
    }

    /// 行き先の一覧。人が変えられる
    fn preview_form(&self, ui: &mut egui::Ui, plan: &Plan, pour: &mut Pour, height: f32, chosen: &mut Option<Do>) {
        let lost = plan.spots.iter().enumerate().filter(|(i, s)| s.is_none() && !pour.own.contains_key(i)).count();
        ui.label(RichText::new(tr!("割り当て先プレビュー", "Assignment preview")).strong());
        if plan.lines.is_empty() {
            ui.weak(tr!(
                "左側に台本を貼り付けると、各セリフの割り当て先が表示されます",
                "Paste a script on the left to see where each line goes"
            ));
        }
        if !plan.missing.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    WARNING,
                    trf!("ページが{}ページ不足しています", "Pages missing: {}", plan.missing.len()),
                );
                let about = tr!(
                    "台本のコマ数に合わせたコマ割りで末尾にページを追加します（コマ割りは後から変更できます）",
                    "Append pages matching the script's panel counts (layouts can be changed later)"
                );
                if button(ui, icons::FILE_PLUS, tr!("不足ページを追加", "Add missing pages"))
                    .on_hover_text(about)
                    .clicked()
                {
                    *chosen = Some(Do::AddPages(plan.missing.clone()));
                }
            });
        } else if lost > 0 {
            ui.colored_label(
                WARNING,
                trf!(
                    "割り当て先が決まっていないセリフが{lost}件あります。ページとコマを選択してください",
                    "Unassigned lines: {lost}. Choose a page and panel for each"
                ),
            );
        }
        let homes = |page: u32| {
            let written = self.pages.get(&page).and_then(|s| s.placed.as_ref());
            written.map(|p| script::panels(&p.1)).unwrap_or_default()
        };
        egui::ScrollArea::vertical().id_salt("spots").max_height(height - 26.0).min_scrolled_height(height - 26.0).auto_shrink(false).show(ui, |ui| {
            for (i, (line, spot)) in plan.lines.iter().zip(&plan.spots).enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        let out = pour.own.get(&i).is_some_and(Option::is_none);
                        let mut on = !out;
                        if ui.checkbox(&mut on, "").on_hover_text(tr!("オフにするとこのセリフを取り込み対象から除外します", "Uncheck to exclude this line from import")).changed() {
                            if on { _ = pour.own.remove(&i) } else { _ = pour.own.insert(i, None) }
                        }
                        ui.add_enabled_ui(!out, |ui| {
                            let page = spot.as_ref().map(|s| s.page);
                            let shown = page.map_or(tr!("ページ", "Page").into(), |n| trf!("{n}ページ", "Page {n}"));
                            egui::ComboBox::from_id_salt("page").width(74.0).selected_text(shown).show_ui(ui, |ui| {
                                for n in self.pages.keys() {
                                    if ui.selectable_label(page == Some(*n), trf!("{n}ページ", "Page {n}")).clicked()
                                        && let Some(panel) = homes(*n).first()
                                    {
                                        let spot = Spot { page: *n, panel: (*panel).into(), balloon: None };
                                        pour.own.insert(i, Some(spot));
                                    }
                                }
                            });
                            if let Some(spot) = spot {
                                let menu = egui::ComboBox::from_id_salt("panel").width(60.0);
                                menu.selected_text(&spot.panel).show_ui(ui, |ui| {
                                    for panel in homes(spot.page) {
                                        if ui.selectable_label(spot.panel == panel, panel).clicked()
                                            && spot.panel != panel
                                        {
                                            let to = Spot { panel: panel.into(), balloon: None, ..spot.clone() };
                                            pour.own.insert(i, Some(to));
                                        }
                                    }
                                });
                            }
                        });
                        let shape = line.shape.and_then(|shape| shape_names().into_iter().find(|s| s.0 == shape)).map(|s| s.1);
                        let how = match spot.as_ref().map(|s| &s.balloon) {
                            Some(Some(id)) => trf!("{id} に上書き", "replaces {id}"),
                            Some(None) => tr!("新規追加", "new balloon").into(),
                            None if out => tr!("除外", "excluded").into(),
                            None => tr!("割り当て先なし", "unassigned").into(),
                        };
                        let notes = [line.speaker.as_deref(), shape].into_iter().flatten();
                        let notes: Vec<_> = notes.chain(std::iter::once(how.as_str())).collect();
                        ui.weak(notes.join(tr!("・", ", ")));
                    });
                    let text = line.text.replace('\n', tr!("／", " / "));
                    ui.horizontal(|ui| {
                        ui.add_space(26.0);
                        ui.add(egui::Label::new(text).truncate()).on_hover_text(&line.text);
                    });
                });
            }
            if !plan.skipped.is_empty() {
                ui.separator();
                ui.weak(tr!("ト書き等として除外された行", "Lines skipped as stage directions")).on_hover_text(
                    tr!("「」付きのセリフがある台本では、囲みのない行をト書き・場面説明とみなして除外します（※で始まる行も除外）", "In scripts using 「」 for speech, lines without them are skipped as stage directions (lines starting with ※ are also skipped)"),
                );
                for row in &plan.skipped {
                    ui.add(egui::Label::new(RichText::new(row).weak()).truncate());
                }
            }
        });
    }

    fn add_pages(&mut self, counts: &[usize]) -> Result<(), String> {
        let add = || {
            let project = Project::open(&self.root)?;
            counts.iter().try_for_each(|count| project.create_page(None, &new_page(*count)?).map(drop))
        };
        let done: komagumi_core::Result<()> = add();
        self.reread_book();
        done.map_err(|e| e.to_string())
    }

    fn pour(&mut self, plan: &Plan) -> Result<(), String> {
        self.notice = None;
        let mut pages: BTreeMap<u32, Vec<(&Line, &Spot)>> = BTreeMap::new();
        for (line, spot) in plan.lines.iter().zip(&plan.spots) {
            if let Some(spot) = spot {
                pages.entry(spot.page).or_default().push((line, spot));
            }
        }
        // 保存を始める前に、全部のページで作れることを確かめる
        let project = self.project().map_err(|e| e.to_string())?;
        let mut ready = vec![];
        for (page, items) in &pages {
            if self.locked(*page) {
                return Err(trf!(
                    "{page}ページは編集ロック中のため流し込めません。ロックを解除するか対象ページを変更してください",
                    "Page {page} is locked and cannot be imported into. Unlock it or choose different pages"
                ));
            }
            let placed = self.pages.get(page).filter(|s| !s.stale).and_then(|s| s.placed.as_ref());
            let (sheet, base) = placed.ok_or_else(|| {
                trf!(
                    "{page}ページの原稿を読み込めません。先にエラーを修正してください",
                    "Could not load page {page}. Fix its errors first"
                )
            })?;
            let edits =
                sheet.pour(&project, items).map_err(|e| e.to_string())?.ok_or_else(|| moving::changed().to_owned())?;
            ready.push((*page, base.clone(), edits, items.len()));
        }
        let (mut count, mut done, mut failed) = (0, vec![], None);
        for (page, base, edits, items) in ready {
            if !self.put(page, &base, edits) {
                failed = Some(trf!(
                    "{page}ページへの流し込みに失敗しました。{}",
                    "Could not import into page {page}. {}",
                    self.notice.take().unwrap_or_default()
                ));
                break;
            }
            count += items;
            done.push(page);
        }
        let first = done.first().copied();
        self.batched(
            trf!("セリフ{count}件を{}ページに流し込みました", "Lines imported: {count} (pages: {})", done.len()),
            done,
        );
        match failed {
            Some(e) => Err(e),
            None => {
                // 窓を閉じたら、入れた所から見られるようにする
                first.into_iter().for_each(|page| self.go(page));
                Ok(())
            }
        }
    }
}

/// 台本を書く欄と、読み方。変わったら `true`
fn script_form(ui: &mut egui::Ui, ime: &mut Ime, pour: &mut Pour, language: Language, here: u32, height: f32) -> bool {
    let mut changed = false;
    ui.label(RichText::new(tr!("台本", "Script")).strong());
    egui::ScrollArea::vertical().id_salt("script").max_height(height - 96.0).min_scrolled_height(height - 96.0).auto_shrink(false).show(ui, |ui| {
        let id = egui::Id::unique("script");
        let example = match language {
            Language::Ja => {
                // 訳さない：日本語の台本の例
                "1ページ\n1コマ目\n太郎「おはよう」\n花子「おはよう！」\n2コマ目\nナレーション：その日の朝\nSE：ガラッ"
            }
            Language::En => {
                "PAGE ONE\nPanel 1\nMIA: Good morning!\nKEN (thinking): So sleepy...\nPanel 2\n\
                 CAPTION: Later that day.\nSFX: CRASH"
            }
        };
        let hint = trf!("ここに台本を貼り付けてください（原則1行＝1フキダシ）\n\n{example}", "Paste your script here (one line = one balloon)\n\n{example}");
        let edit = egui::TextEdit::multiline(&mut pour.text)
            .id(id)
            .font(egui::FontId::proportional(15.0))
            .desired_rows(((height - 110.0) / 22.0).max(6.0) as usize)
            .desired_width(f32::INFINITY)
            .hint_text(hint)
            .event_filter(FILTER);
        let edit = ui.add(edit);
        if !std::mem::replace(&mut pour.ready, true) {
            edit.request_focus();
        }
        ime.keep_undo(ui.ctx(), id);
        changed |= edit.changed();
    });
    let about = tr!(
        "セリフ内に改行を含む台本の場合にオンにします。空行で区切られたブロックを1つのフキダシとし、ブロック内の改行を保持します",
        "Enable for multi-line dialogue. Blank lines separate balloons, preserving line breaks within each block"
    );
    changed |= ui
        .checkbox(&mut pour.blocks, tr!("空行区切りで1つのセリフにする", "One balloon per block"))
        .on_hover_text(about)
        .changed();
    let about = tr!(
        "オフの場合は未入力のフキダシ（「セリフ」など）のみ上書きし、不足分を新規追加します",
        "When off, only placeholder balloons are filled and new ones are added as needed"
    );
    changed |= ui
        .checkbox(&mut pour.replace, tr!("既存のセリフも順番に上書きする", "Overwrite existing dialogue in order"))
        .on_hover_text(about)
        .changed();
    ui.horizontal(|ui| {
        ui.label(tr!("対象ページ", "Pages"));
        let only = egui::TextEdit::singleline(&mut pour.only).desired_width(120.0).hint_text(tr!("台本の見出しに従う", "From script"));
        let about = trf!("1-4 のように指定します。空欄時は台本内の「1ページ」等の見出しに従い、見出しがなければ現在の{here}ページに流し込みます", "Enter a range like 1-4. Leave blank to follow script headings such as \"PAGE 1\" (or import into the current page, {here}, if there are none)");
        changed |= ui.add(only).on_hover_text(about).changed();
    });
    changed
}
