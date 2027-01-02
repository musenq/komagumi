//! 選んだコマやフキダシを変える、足す、消す。

use komagumi_core::adjust::{Copied, Onto};
use komagumi_core::figure::Piece;
use komagumi_core::fit::image_size;
use komagumi_core::manuscript::{Cutout, Edge, Language, Shape};
use komagumi_core::starter;
use komagumi_core::templates;
use serde_json::{Value, json};

use super::group::Many;
use super::*;
use crate::look::{button, edges, icon, icons, section, shapes, toggled, tool};
use crate::making;

/// 右の欄で決めたこと
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Act {
    /// 項目を1つずつ書き換える
    Set(String, Vec<(&'static str, Value)>),
    /// フキダシをコマの枠で切るか、枠の外へも出す
    Clip(String, bool),
    /// 形を変える。つなげない形なら、つないだ相手から離す
    Reshape(String, Shape),
    AddBalloon(String),
    /// 右クリックした所（ページ上の位置）に足す
    AddBalloonAt(String, [f32; 2]),
    /// ページに直接置く、題名などの文字
    AddTitle,
    AddPanel(String, Edge),
    /// コマの何番目かの範囲を消す。最後は、消すものの名前
    RemoveFace(String, usize, String),
    /// 境界の傾きをなくす
    Straighten(Place),
    /// 境界の空白を、書いていないときの値に戻す
    UsualGap(Place),
    Remove(String),
    /// 読む順の何番目（0から）にするか
    Order(String, usize),
    /// フキダシを入れるコマを変える
    Rehome(String, String),
    /// 名前（ID）を変える
    Rename(String, String),
    /// ページのコマを、全部自由な形にする
    FreePanels,
    /// 自由な形のコマを、段に戻す
    IntoRow(String),
    /// 自由な形のコマの角
    Shape(String, Vec<[f32; 2]>),
    /// ページ上の位置に、自由な形のコマを重ねる
    AddFreePanel([f32; 2]),
    /// 一番手前（真）か、一番奥にする
    Stack(String, bool),
    /// 隣のコマと入れ替える
    Swap(String, Edge),
    /// 引いた線で、コマを2つに切る
    Cut(String, Line),
    /// 何番目かのひな形で、コマ割りを決め直す
    Template(usize),
    /// 向かいのページのコマの絵の続きを、このページに描く
    Join(u32, String),
    /// 何個かのフキダシに、同じことをする
    Many(Vec<String>, Many),
    /// コピーしたフキダシを貼り付ける
    Paste(Copied, Onto),
}

pub(super) const ALL_EDGES: [Edge; 4] = [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right];

/// 新しく置いた人物の位置と高さ。頭が枠の上に出て、どう使うものか見て分かるようにする
const STANDING: ([f32; 2], f32) = ([0.5, 0.5], 1.3);
/// 人物の高さのつまみの範囲（%）
const HEIGHTS: [f32; 2] = [20.0, 400.0];

pub(super) fn set(id: &str, values: Vec<(&'static str, Value)>) -> Edit {
    Edit::Set { target: id.into(), values: values.into_iter().map(|(k, v)| (k.to_owned(), v)).collect() }
}

/// 数を、ドラッグか文字で決める
pub(super) fn amount(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    speed: f32,
    unit: &str,
) -> bool {
    let drag = egui::DragValue::new(value)
        .range(range)
        .clamp_existing_to_range(false)
        .speed(speed)
        .custom_formatter(|v, _| komagumi_core::edit::round(v as f32, 2).to_string())
        .suffix(unit)
        .update_while_editing(false);
    ui.add(drag)
        .on_hover_text(tr!(
            "左右にドラッグするか、クリックして数値を入力します",
            "Drag left or right, or click to type a number"
        ))
        .changed()
}

/// 値を選ぶつまみ
pub(super) fn slider<'a>(
    value: &'a mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f64,
    name: &str,
) -> egui::Slider<'a> {
    // 書いてある値は、刻みに合わなくても、動かすまで変えない。初めの設定では、出しただけで丸められる
    let clamping = egui::SliderClamping::Edits;
    egui::Slider::new(value, range).step_by(step).clamping(clamping).update_while_editing(false).text(name)
}

impl Work {
    /// 決めたことを使う。書きかけを保存したときは、読み直すまで待つ
    pub(super) fn act(&mut self, ctx: &egui::Context, act: Act) {
        self.act_on(ctx, self.selected, act);
    }

    /// `page` は、見ているページか、その向かいのページ
    pub(super) fn act_on(&mut self, ctx: &egui::Context, page: u32, act: Act) {
        self.notice = None;
        self.told = None;
        if self.refuse(page) {
            return;
        }
        if self.save(ctx) {
            self.pending = Some((page, act));
            self.act_now();
        }
    }

    /// 今のファイルのとおりの配置から編集を作る。古い配置で作ると、前の変更を消してしまう
    pub(super) fn act_now(&mut self) {
        let Some((page, act)) = &self.pending else { return };
        let language = self.language();
        let (page, act) = (*page, act.clone());
        let Some(state) = self.pages.get(&page).filter(|s| s.fresh()) else { return };
        let owner = if let Act::Join(n, _) = &act { self.pages.get(n).filter(|s| !s.stale) } else { None };
        if owner.is_some_and(|s| !s.fresh()) {
            return;
        }
        self.pending = None;
        let Some((sheet, base)) = state.placed.as_ref().filter(|_| !state.stale) else {
            self.notice = Some(
                tr!(
                    "このページに読み込みエラーがあるため編集できません。下の検査結果を確認してください",
                    "This page has load errors and cannot be edited. See the check results below"
                )
                .into(),
            );
            return;
        };
        let base = base.clone();
        if self.edition.is_some() && edition::refuses(&act, &base) {
            self.notice = Some(edition::refusal());
            return;
        }
        let (mut told, mut several) = (None, vec![]);
        let (edits, added) = match &act {
            Act::Set(id, values) => {
                // 人物を替えると、その顔を指すしっぽの相手がなくなる
                let gone = values.iter().any(|(key, value)| *key == "cutout" && value.get("keepout").is_none());
                let mut edits = if gone { sheet.leave_cutout(id) } else { vec![] };
                edits.push(set(id, values.clone()));
                (Some(edits), None)
            }
            Act::RemoveFace(panel, face, label) => {
                let same = sheet.faces(panel).get(*face).is_some_and(|f| f.label == *label);
                (same.then(|| sheet.remove_face(panel, *face)).flatten(), None)
            }
            Act::Reshape(id, shape) => (Some(reshape(sheet, &base, id, *shape)), None),
            Act::Many(ids, many) => {
                let edits = match many {
                    Many::Set(values) => Some(ids.iter().map(|id| set(id, values.clone())).collect()),
                    Many::Reshape(shape) => Some(ids.iter().flat_map(|id| reshape(sheet, &base, id, *shape)).collect()),
                    Many::Clip(clip) => Some(ids.iter().filter_map(|id| sheet.clip(id, *clip)).collect()),
                    Many::Align(to) => sheet.align(ids, *to),
                    Many::Distribute(across) => sheet.distribute(ids, *across),
                    Many::Remove => Some(sheet.remove_balloons(ids)),
                };
                (edits.filter(|e: &Vec<Edit>| !e.is_empty()), None)
            }
            Act::Paste(copied, onto) => {
                let styles = self.book.as_ref().map(|b| b.styles.as_slice()).unwrap_or_default();
                let pasted = sheet.paste(copied, onto, styles);
                pasted
                    .map(|(edits, ids)| {
                        several = ids;
                        edits
                    })
                    .map_or((None, None), |edits| (Some(edits), None))
            }
            Act::Clip(id, clip) => (sheet.clip(id, *clip).map(|e| vec![e]), None),
            Act::AddBalloon(panel) => {
                sheet.add_balloon(panel, starter::text(language)).map(|a| (a.edits, a.id)).unzip()
            }
            Act::AddBalloonAt(panel, at) => {
                let added = sheet.add_balloon(panel, starter::text(language)).map(|mut a| {
                    if let (Some(Edit::Add { balloon: Some(b), .. }), Some(at)) =
                        (a.edits.first_mut(), sheet.ratio(panel, *at))
                    {
                        b.insert("at".into(), at);
                    }
                    (a.edits, a.id)
                });
                added.unzip()
            }
            Act::AddTitle => sheet.add_title(starter::title(language)).map(|a| (a.edits, a.id)).unzip(),
            Act::AddPanel(panel, side) => sheet.add_panel(panel, *side).map(|a| (a.edits, a.id)).unzip(),
            Act::Straighten(place) => (sheet.tilt_border(place, 0.0).map(|e| vec![e]), None),
            Act::UsualGap(place) => (sheet.space_border(place, sheet.usual_gap(place)).map(|e| vec![e]), None),
            Act::Remove(id) if base.balloons.iter().any(|b| b.id == *id) => (Some(sheet.remove_balloon(id)), None),
            Act::Remove(id) => (sheet.remove_panel(id), None),
            Act::Order(id, to) => (sheet.reorder(id, *to).map(|e| vec![e]), None),
            Act::Rehome(id, panel) => (sheet.rehome(id, panel), None),
            Act::Rename(id, name) => match sheet.rename(id, name) {
                Ok(edits) if edits.is_empty() => {
                    self.renaming = None;
                    return;
                }
                Ok(edits) => (Some(edits), Some(name.clone())),
                Err(e) => {
                    self.notice = Some(e);
                    return;
                }
            },
            Act::FreePanels => (sheet.free_panels(), None),
            Act::IntoRow(id) => (sheet.into_row(id), None),
            Act::Shape(id, points) => (sheet.shape_panel(id, points).map(|e| vec![e]), None),
            Act::AddFreePanel(at) => {
                let added = sheet.add_free_panel(*at);
                (Some(added.edits), Some(added.id))
            }
            Act::Stack(id, front) => (sheet.stack(id, *front).map(|e| vec![e]), None),
            Act::Swap(id, side) => (sheet.swap(id, *side), None),
            // 続けて切れるように、新しいコマは選ばない
            Act::Cut(id, line) => (sheet.cut_panel(id, *line).map(|c| c.edits), None),
            Act::Template(at) => (templates::all().get(*at).and_then(|t| sheet.use_template(t)), None),
            Act::Join(from, panel) => {
                let joined = owner.and_then(|s| sheet.join(&s.placed.as_ref()?.0, panel));
                told = joined.as_ref().map(|(id, _)| {
                    trf!("{page}ページの {id} と見開きで連結しました。画像の位置調整は {from}ページの {panel} で行います", "Image now continues into {id} on page {page}. Adjust its framing in {panel} on page {from}"
                    )
                });
                joined.map(|(id, edits)| (edits, id)).unzip()
            }
        };
        // 絵の続きのコマは、新しい名前を指すようにする
        let follow = match &act {
            Act::Rename(id, name) => sheet
                .joint(id)
                .filter(|j| !j.continues)
                .map(|j| (j.page, set(&j.other, vec![("continues", json!(name))]))),
            _ => None,
        };
        if let Some((other, _)) = follow.as_ref().filter(|f| self.locked(f.0)) {
            self.notice = Some(trf!(
                "{other}ページがこのコマと見開き連結しています。{other}ページが編集ロック中のためIDを変更できません",
                "Cannot rename ID because page {other} continues this panel and is locked. Unlock page {other} first"
            ));
            return;
        }
        let Some(edits) = edits else {
            self.notice = Some(match act {
                Act::AddPanel(..) => tr!(
                    "コマが小さくなりすぎるため、ここには追加できません",
                    "Cannot add a panel here: the panels would become too small"
                )
                .into(),
                Act::Cut(..) => tr!(
                    "コマが細くなりすぎるため、ここでは分割できません",
                    "Cannot split here: the panels would become too thin"
                )
                .into(),
                Act::Template(_) => tr!(
                    "画像やフキダシが入ったコマ数が、このテンプレートのコマ数を超えています",
                    "This page has more panels with images or balloons than the template provides"
                )
                .into(),
                Act::Join(..) => tr!(
                    "のど側の端に接するコマが向かいのページにありません",
                    "No panel on the facing page touches the spine side"
                )
                .into(),
                Act::Shape(..) => tr!(
                    "この頂点を削除すると、コマがつぶれるか辺が交差します",
                    "Removing this corner would collapse the panel or make its edges cross"
                )
                .into(),
                _ => moving::changed().into(),
            });
            return;
        };
        if self.put(page, &base, edits) {
            if let Some((other, edit)) = follow
                && let Some(base) = self.pages.get(&other).and_then(|s| Some(s.placed.as_ref()?.1.clone()))
            {
                self.put(other, &base, vec![edit]);
            }
            if page != self.selected {
                // 元に戻せるよう、書き換えたほうのページへ移る
                self.pair(true);
                self.step_over(page);
                self.picked = act_target(&act).map(|id| (page, id.to_owned()));
            }
            self.told = told;
            if matches!(&act, Act::Set(_, values) if values[0].0 == "only") {
                // 見ている版から消えることがある
                self.editing = None;
                self.picked = None;
            }
            if matches!(act, Act::Many(_, Many::Remove)) {
                self.editing = None;
                self.group.1.clear();
            }
            if matches!(act, Act::Remove(_) | Act::Rename(..)) {
                self.editing = None;
                self.picked = None;
                self.renaming = None;
            }
            // すぐに書き換えられるように、足したフキダシの初めのセリフを選んでおく
            self.select_all = !matches!(act, Act::Rename(..) | Act::Join(..)) && added.is_some();
            several.extend(added);
            self.pick_later = (!several.is_empty()).then_some((page, several));
        }
    }

    /// 足したものが読み込まれたら、選ぶ
    pub(super) fn pick_added(&mut self, ctx: &egui::Context) {
        let Some((page, ids)) = self.pick_later.clone() else { return };
        let Some(state) = self.pages.get(&page).filter(|s| s.fresh()) else { return };
        let id = ids.first().map(String::as_str);
        let target = state.marks.iter().map(|m| &m.target).find(|t| t.rsplit('/').next() == id).cloned();
        self.pick_later = None;
        if ids.len() > 1 && page == self.selected {
            self.choose_balloons(ctx, ids);
            return;
        }
        let Some(target) = target.filter(|_| page == self.selected) else { return };
        if target.contains('/') {
            self.edit(ctx, page, &target);
            if !self.select_all {
                // 名前を変えただけなら、セリフの欄は選ばない
                self.focus = false;
            }
        } else {
            self.select_all = false;
            if self.leave(ctx) {
                self.picked = Some((page, target));
            }
        }
    }

    /// つまみを動かしている間、絵で確かめる。離したら保存する
    pub(super) fn preview(&mut self, edit: Edit) {
        self.preview_all(vec![edit]);
    }

    pub(super) fn preview_all(&mut self, edits: Vec<Edit>) {
        if self.locked(self.selected) {
            return;
        }
        let Some((sheet, base)) = self.pages.get(&self.selected).and_then(|s| s.placed.as_ref()) else { return };
        let drag = Some(Drag { edits, by: [0.0; 2] });
        match self.moving.as_mut().filter(|m| m.held.is_none() && !m.saved) {
            Some(moving) => moving.drag = drag,
            None => {
                let (sheet, base) = (sheet.clone(), base.clone());
                self.moving = Some(Moving { page: self.selected, sheet, base, held: None, drag, saved: false });
            }
        }
    }

    /// 確かめている途中の値
    pub(super) fn previewing(&self, id: &str, key: &str) -> Option<&Value> {
        let moving = self.moving.as_ref().filter(|m| m.page == self.selected)?;
        moving.drag.as_ref()?.edits.iter().find_map(|edit| match edit {
            Edit::Set { target, values } if target == id => {
                values.get(key).or_else(|| values.get("cutout").and_then(|c| c.get(key)))
            }
            _ => None,
        })
    }

    fn previewed(&self, id: &str, key: &str) -> Option<f32> {
        self.previewing(id, key)?.as_f64().map(|v| v as f32)
    }

    pub(super) fn settle_preview(&mut self, ui: &egui::Ui) {
        if self.nudge.is_none()
            && self.moving.as_ref().is_some_and(|m| m.held.is_none())
            && !ui.input(|i| i.pointer.any_down())
        {
            self.settle();
        }
    }

    pub(super) fn written(&self) -> Option<&Page> {
        self.pages.get(&self.selected)?.placed.as_ref().map(|p| &p.1)
    }

    /// 選んだコマ
    pub(super) fn panel(&mut self, ui: &mut egui::Ui, id: &str, ime: &mut Ime, window: Option<&eframe::Frame>) {
        let last = self.written().is_some_and(|p| p.panels.len() < 2);
        let mut act = None;
        ui.horizontal(|ui| {
            ui.label(icon(icons::LAYOUT).color(PICKED));
            ui.label(RichText::new(tr!("コマ", "Panel")).strong());
            ui.label(trf!("{}ページ {id}", "Page {}, {id}", self.selected));
            self.rename_button(ui, id);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let remove =
                    ui.add_enabled(!last, egui::Button::new((icon(icons::TRASH), tr!("コマを削除", "Delete"))));
                let remove = remove.on_hover_text(tr!(
                    "コマ内のフキダシも同時に削除します（「元に戻す」で復元できます）",
                    "Delete this panel and its balloons (can be undone)"
                ));
                if remove
                    .on_disabled_hover_text(tr!(
                        "最後の1コマは削除できません",
                        "Cannot delete the last remaining panel"
                    ))
                    .clicked()
                {
                    act = Some(Act::Remove(id.into()));
                }
            });
        });
        act = self.rename_form(ui, id, ime).or(act);
        let Some(panel) = self.written().and_then(|p| p.panels.iter().find(|p| p.id == id)).cloned() else { return };
        let Some((sheet, _)) = self.pages.get(&self.selected).and_then(|s| s.placed.as_ref()) else { return };
        let (zoom, outer) = (sheet.zoom_of(id), sheet.outer_edges(id));

        section(ui, icons::IMAGE, tr!("画像", "Image"));
        let drawn = panel.continues.is_none();
        match &panel.image {
            _ if !drawn => {}
            Some(image) => {
                _ = {
                    let path = ui.add(egui::Label::new(image.display().to_string()).truncate());
                    path.on_hover_text(trf!("画像ファイル\n{}", "Image file\n{}", self.root.join(image).display()))
                }
            }
            None => {
                _ = ui.weak(tr!(
                    "未設定（画像ファイルをここにドラッグ＆ドロップしても配置できます）",
                    "None (or drag and drop an image file onto the window)"
                ))
            }
        }
        let mut choose = false;
        if drawn {
            ui.horizontal_wrapped(|ui| {
                choose = button(ui, icons::FOLDER_OPEN, tr!("画像を選択…", "Choose image...")).clicked();
                if panel.image.is_some() && button(ui, icons::X, tr!("画像を解除", "Remove")).clicked() {
                    act = Some(Act::Set(id.into(), vec![("image", Value::Null)]));
                }
            });
        }
        if drawn {
            self.art_form(ui, id, panel.art.as_deref(), panel.image.is_some(), ime);
        }
        let joint = self.joint_form(ui, id, panel.continues.as_deref());
        let mut change = |key, value| act = Some(Act::Set(id.into(), vec![(key, value)]));
        let mut zoomed = None;
        if let Some(zoom) = zoom {
            let mut flip = panel.flip;
            if ui.checkbox(&mut flip, (icon(icons::FLIP_HORIZONTAL), tr!("左右反転", "Flip horizontally"))).changed()
            {
                change("flip", if flip { json!(true) } else { Value::Null });
            }
            let mut value = self.previewed(id, "zoom").unwrap_or(zoom);
            zoomed = ui
                .add(slider(&mut value, 1.0..=MAX_ZOOM.max(zoom), 0.01, tr!("拡大率", "Zoom")))
                .changed()
                .then_some(value);
            ui.weak(
                tr!("ページ上で画像をドラッグすると表示位置を調整できます（拡大率 1.0 では、画像がコマからはみ出している方向にのみ動きます）", "Drag the image on the page to pan (at zoom 1.0, panning only works along the axis where the image overflows the panel)"),
            );
        }

        let (changed, resized, choose_cutout) = self.cutout(ui, id, panel.cutout.as_ref());
        act = changed.or(act);
        act = self.face_list(ui, id, ime).or(act);
        let mut change = |key, value| act = Some(Act::Set(id.into(), vec![(key, value)]));

        section(ui, icons::SQUARE, tr!("コマ枠", "Border"));
        let mut border = panel.border;
        if ui.checkbox(&mut border, tr!("枠線を描画", "Draw border")).changed() {
            change("border", if border { Value::Null } else { json!(false) });
        }
        if !outer.is_empty() {
            ui.label(tr!("断ち切り", "Bleed")).on_hover_text(tr!(
                "画像を紙端まで広げる辺を選択します",
                "Choose which edges extend to the edge of the page"
            ));
            if let Some(edge) = edges(ui, "bleed", &panel.bleed, &outer) {
                let bleed: Vec<_> = toggled(&panel.bleed, edge).into_iter().map(Edge::name).collect();
                change("bleed", if bleed.is_empty() { Value::Null } else { json!(bleed) });
            }
        }

        let (shaped, bent) = self.shape_form(ui, id);
        act = shaped.or(act);

        section(ui, icons::PLUS, tr!("追加", "Add"));
        if button(ui, icons::CHAT_CIRCLE, tr!("フキダシを追加", "Add balloon")).clicked() {
            act = Some(Act::AddBalloon(id.into()));
        }
        if !outer.is_empty() || panel.polygon.is_none() {
            ui.label(tr!("隣にコマを追加", "Add adjacent panel")).on_hover_text(tr!(
                "このコマ（上下の場合はこの段）を2分割して新しいコマを追加します",
                "Split this panel (or row, for top/bottom) in two to add a new panel"
            ));
            if let Some(edge) = edges(ui, "add-panel", &[], &ALL_EDGES) {
                act = Some(Act::AddPanel(id.into(), edge));
            }
        }

        if let Some(value) = zoomed {
            self.zoom(id, value);
        }
        if let Some(edit) = resized.or(bent) {
            self.preview(edit);
        }
        self.settle_preview(ui);
        if let Some((page, act)) = joint.act.or_else(|| Some((self.selected, act?))) {
            self.act_on(ui.ctx(), page, act);
        }
        if let Some((page, panel)) = joint.go.filter(|_| self.leave(ui.ctx())) {
            self.step_over(page);
            self.picked = Some((page, panel));
        }
        if choose && let Some(file) = self.image_dialog(window).pick_file() {
            self.take_images(ui.ctx(), &[file]);
        }
        if choose_cutout && let Some(file) = self.image_dialog(window).pick_file() {
            self.take_cutout(ui.ctx(), &file);
        }
    }

    /// 枠から飛び出す人物。すぐ使う変更、つまみで確かめている変更、絵を選ぶか
    fn cutout(&self, ui: &mut egui::Ui, id: &str, now: Option<&Cutout>) -> (Option<Act>, Option<Edit>, bool) {
        section(ui, icons::PERSON_ARMS_SPREAD, tr!("飛び出し画像", "Breakout image"));
        let Some(now) = now else {
            ui.weak(tr!(
                "背景透過画像（人物など）をコマ枠より手前に重ねて配置できます",
                "Overlay a transparent image (such as a character) in front of the panel border"
            ));
            return (
                None,
                None,
                button(ui, icons::FOLDER_OPEN, tr!("飛び出し画像を選択…", "Choose breakout image...")).clicked(),
            );
        };
        let mut act = None;
        let mut change = |with: Cutout| act = Some(Act::Set(id.into(), vec![("cutout", with.value())]));
        ui.add(egui::Label::new(now.image.display().to_string()).truncate());
        let mut choose = false;
        let mut remove = false;
        ui.horizontal_wrapped(|ui| {
            choose = button(ui, icons::FOLDER_OPEN, tr!("飛び出し画像を選択…", "Choose breakout image...")).clicked();
            remove = button(ui, icons::X, tr!("解除", "Remove")).clicked();
        });
        let mut resized = None;
        if let Some((sheet, _)) = self.pages.get(&self.selected).and_then(|s| s.placed.as_ref())
            && let Some(height) = sheet.cutout_height(id)
        {
            ui.label(tr!("飛び出しを許可する辺", "Breakout edges")).on_hover_text(tr!(
                "選択していない辺では枠線の内側でクリップされます",
                "Unselected edges are clipped to the panel border"
            ));
            if let Some(edge) = edges(ui, "cutout", &now.edges, &ALL_EDGES) {
                change(Cutout { edges: toggled(&now.edges, edge), ..now.clone() });
            }
            let people = sheet.people(id);
            if people.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr!("対象パーツ", "Use")).on_hover_text(tr!(
                        "画像内に複数の要素が離れて写っている場合、1つだけ抽出できます",
                        "Isolate a single figure when the image contains multiple separate parts"
                    ));
                    let all = egui::Button::selectable(now.pick.is_none(), (icon(icons::USERS), tr!("すべて", "All")));
                    if ui.add(all).clicked() && now.pick.is_some() {
                        change(Cutout { pick: None, ..now.clone() });
                    }
                    let chosen = now.pick.and_then(|at| nearest(people, at));
                    for (i, one) in people.iter().enumerate() {
                        let name = (icon(icons::USER), (i + 1).to_string());
                        let pick = ui.add(egui::Button::selectable(chosen == Some(i), name));
                        let pick = pick.on_hover_text(trf!(
                            "左から{}番目のみを使用します",
                            "Use only figure {} from the left",
                            i + 1
                        ));
                        if pick.clicked() && chosen != Some(i) {
                            change(Cutout { pick: Some(one.at), ..now.clone() });
                        }
                    }
                });
            }
            let mut flip = now.flip;
            if ui.checkbox(&mut flip, (icon(icons::FLIP_HORIZONTAL), tr!("左右反転", "Flip horizontally"))).changed()
            {
                change(Cutout { flip, ..now.clone() });
            }
            let mut percent = self.previewed(id, "height").unwrap_or(height) * 100.0;
            let range = HEIGHTS[0].min(percent)..=HEIGHTS[1].max(percent);
            if ui
                .add(slider(&mut percent, range, 1.0, tr!("高さ", "Height")).suffix("%"))
                .on_hover_text(tr!(
                    "コマの高さに対する割合です（足元の位置を基準に拡縮します）",
                    "Percentage of panel height (scales from the feet)"
                ))
                .changed()
            {
                resized = sheet.resize_cutout(id, percent / 100.0);
            }
            let placed = now.at.is_some() || now.height.is_some();
            if placed
                && sheet.can_follow(id)
                && button(ui, icons::STACK, tr!("背景画像と位置を合わせる", "Match background image")).clicked()
            {
                change(Cutout { at: None, height: None, ..now.clone() });
            }
            ui.weak(tr!(
                "ページ上でドラッグすると飛び出し画像の位置を調整できます",
                "Drag the breakout image on the page to move it"
            ));
        }
        if remove {
            act = Some(Act::Set(id.into(), vec![("cutout", Value::Null)]));
        }
        (act, resized, choose)
    }

    pub(super) fn zoom(&mut self, id: &str, zoom: f32) {
        let placed = self.pages.get(&self.selected).and_then(|s| s.placed.as_ref());
        if let Some(edit) = placed.and_then(|(sheet, _)| sheet.zoom(id, zoom)) {
            self.preview(edit);
        }
    }

    /// 選んだフキダシの、セリフのほか
    pub(super) fn balloon(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.editing.as_ref().map(|e| e.id.clone()) else { return };
        let Some(balloon) = self.written().and_then(|p| p.balloons.iter().find(|b| b.id == id)).cloned() else {
            return;
        };
        let mut act = None;
        ui.horizontal(|ui| self.copy_buttons(ui));
        section(ui, icons::SHAPES, tr!("形", "Shape"));
        if let Some(shape) = shapes(ui, balloon.shape) {
            act = Some(Act::Reshape(id.clone(), shape));
        }
        let sized = self.size_form(ui, &balloon, &mut act);
        if let Some(clipped) = self.clipped(&id) {
            ui.add_space(4.0);
            ui.label(tr!("コマ枠のクリップ", "Panel border")).on_hover_text(tr!(
                "連結したフキダシにはまとめて適用されます",
                "Applies to all connected balloons together"
            ));
            ui.horizontal(|ui| {
                for (clip, code, name, about) in [
                    (
                        false,
                        icons::ARROWS_OUT_SIMPLE,
                        tr!("枠外にはみ出す", "Cross border"),
                        tr!(
                            "コマ枠線の上や余白にも重ねて描画します",
                            "Allow the balloon to extend over the panel border and margin"
                        ),
                    ),
                    (
                        true,
                        icons::CROP,
                        tr!("枠内に収める", "Clip to panel"),
                        tr!(
                            "はみ出した部分をコマ枠線の内側でクリップします",
                            "Clip the balloon inside the panel border"
                        ),
                    ),
                ] {
                    let choice = ui.add(egui::Button::selectable(clip == clipped, (icon(code), name)));
                    if choice.on_hover_text(about).clicked() && clip != clipped {
                        act = Some(Act::Clip(id.clone(), clip));
                    }
                }
            });
        }
        section(ui, icons::TEXT_AA, tr!("文字", "Text"));
        let styles = self.book.as_ref().map(|b| b.styles.as_slice()).unwrap_or_default();
        let mut edit_style = false;
        ui.horizontal(|ui| {
            let auto = if balloon.style_by_shape { tr!("（自動）", " (auto)") } else { "" };
            let shown = trf!("スタイル：{}{auto}", "Style: {}{auto}", balloon.style);
            egui::ComboBox::from_id_salt("style").selected_text(shown).show_ui(ui, |ui| {
                let usual =
                    self.book.as_ref().and_then(|b| b.setting.as_ref()).map(|s| s.book.style_for(balloon.shape));
                let name = trf!("形に応じて自動（{}）", "By shape ({})", usual.unwrap_or("normal"));
                let about = tr!(
                    "形状ごとの自動適用スタイルは「作品設定」→「スタイル」で設定します",
                    "Configure default styles per shape under Settings > Styles"
                );
                let by_shape = ui.selectable_label(balloon.style_by_shape, name).on_hover_text(about);
                if by_shape.clicked() && !balloon.style_by_shape {
                    act = Some(Act::Set(id.clone(), vec![("style", Value::Null)]));
                }
                for style in styles {
                    let now = *style == balloon.style && !balloon.style_by_shape;
                    if ui.selectable_label(now, style).clicked() && !now {
                        act = Some(Act::Set(id.clone(), vec![("style", json!(style))]));
                    }
                }
            });
            let about = tr!(
                "このスタイルの文字サイズ・色・フキダシ装飾を編集します（同じスタイルを使う全フキダシに反映されます）",
                "Edit this style's font size, color, and appearance (applies to all balloons using it)"
            );
            edit_style = tool(ui, icons::PENCIL_SIMPLE, about, true).clicked();
        });
        let mut scale = self.previewed(&id, "font_scale").unwrap_or(balloon.font_scale);
        let range = balloon.font_scale.min(0.5)..=balloon.font_scale.max(2.0);
        let mut slid = ui
            .add(slider(&mut scale, range, 0.05, tr!("文字倍率", "Text scale")))
            .changed()
            .then(|| ("font_scale", komagumi_core::edit::round(scale, 2)));
        let wrapped = self.wrap_form(ui, &balloon, &mut act);
        let mut horizontal = balloon.horizontal;
        if ui.checkbox(&mut horizontal, tr!("横書き", "Horizontal text")).changed() {
            // 作品の言葉で決まる向きと同じなら、書かない
            let usual = self.language() == Language::En;
            let written = if horizontal == usual { Value::Null } else { json!(horizontal) };
            act = Some(Act::Set(id.clone(), vec![("horizontal", written)]));
        }
        if balloon.shape == Shape::None {
            let mut angle = self.previewed(&id, "angle").unwrap_or(balloon.angle);
            let most = balloon.angle.abs().max(90.0);
            if ui
                .add(slider(&mut angle, -most..=most, 1.0, tr!("傾き", "Rotation")).suffix("°"))
                .on_hover_text(tr!("右に動かすと時計回りに回転します", "Drag right to rotate clockwise"))
                .changed()
            {
                slid = Some(("angle", komagumi_core::edit::round(angle, 0)));
            }
        }
        section(ui, icons::CHAT_TEARDROP, tr!("しっぽ・連結", "Tail and connection"));
        self.tail(ui);
        act = self.speaker(ui, &id).or(act);
        let spaced = self.gap_form(ui, &balloon, &mut act);
        if let Some(to) = self.partner(ui, &id, balloon.connect_to.as_deref()) {
            act = Some(Act::Set(id.clone(), vec![("connect_to", to)]));
        }
        act = self.place_form(ui, &balloon).or(act);
        let slid = slid.map(|(key, value)| set(&id, vec![(key, json!(value))]));
        if let Some(edit) = slid.or(sized).or(wrapped).or(spaced).filter(|_| self.save(ui.ctx())) {
            self.preview(edit);
        }
        self.settle_preview(ui);
        if let Some(act) = act {
            self.act(ui.ctx(), act);
        } else if edit_style {
            self.open_settings(ui.ctx(), Some(&balloon.style));
        }
    }

    /// フキダシを、コマの枠で切っているか。コマの中にないものには、枠がない
    pub(super) fn clipped(&self, id: &str) -> Option<bool> {
        self.pages.get(&self.selected)?.placed.as_ref()?.0.clipped(id)
    }

    /// つなぐ相手を選ぶ。変えたら、`connect_to` の値を返す
    fn partner(&self, ui: &mut egui::Ui, id: &str, now: Option<&str>) -> Option<Value> {
        let (sheet, page) = self.pages.get(&self.selected)?.placed.as_ref()?;
        // 形のないフキダシは、つなげない
        page.balloons.iter().find(|b| b.id == id).filter(|b| b.shape.joins())?;
        let partners = sheet.partners(id);
        if partners.is_empty() && now.is_none() {
            return None;
        }
        let name = |id: &str| {
            let text = page.balloons.iter().find(|b| b.id == id).map_or("", |b| b.text.trim());
            let line = text.lines().next().unwrap_or_default();
            trf!("{id}「{line}」", "{id} \"{line}\"")
        };
        let mut chosen = None;
        let shown = now.map_or(tr!("なし", "none").into(), name);
        let menu =
            egui::ComboBox::from_id_salt("connect").selected_text(trf!("連結先：{shown}", "Connected to: {shown}"));
        let menu = menu.show_ui(ui, |ui| {
            if ui.selectable_label(now.is_none(), tr!("なし", "none")).clicked() && now.is_some() {
                chosen = Some(Value::Null);
            }
            for partner in partners {
                if ui.selectable_label(now == Some(partner), name(partner)).clicked() && now != Some(partner) {
                    chosen = Some(json!(partner));
                }
            }
        });
        menu.response.on_hover_text(tr!(
            "同じ話者が続けて話すときに、2つのフキダシを1つに連結します",
            "Connect two balloons into one when the same speaker continues talking"
        ));
        chosen
    }

    /// しっぽを付けるか消すボタンの名前と、押したときにすること
    pub(super) fn tail_change(&self, id: &str) -> Option<(&'static str, Act)> {
        let (sheet, _) = self.pages.get(&self.selected)?.placed.as_ref()?;
        let (name, tail) = if sheet.tip(id).is_some() {
            (tr!("しっぽを削除", "Remove tail"), Value::Null)
        } else {
            // 形のないフキダシには、しっぽがない
            let Some(Edit::Set { values, .. }) = sheet.add_tail(id) else { return None };
            (tr!("しっぽを追加", "Add tail"), values.get("tail_to")?.clone())
        };
        Some((name, Act::Set(id.into(), vec![("tail_to", tail)])))
    }

    /// 選んだフキダシのしっぽを、付けるか消す
    fn tail(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.editing.as_ref().map(|e| e.id.clone()) else { return };
        let Some((name, act)) = self.tail_change(&id) else { return };
        let tailed = matches!(&act, Act::Set(_, values) if values[0].1.is_null());
        if button(ui, icons::CHAT_TEARDROP, name).clicked() {
            self.act(ui.ctx(), act);
        }
        ui.weak(if tailed {
            tr!(
                "ページ上でフキダシや、しっぽ先端のハンドルをドラッグして移動できます",
                "Drag the balloon or the tail tip handle on the page to move them"
            )
        } else {
            tr!("ページ上でドラッグしてフキダシを移動できます", "Drag the balloon to move it on the page")
        });
    }

    /// 何も選んでいないときの、使い方
    pub(super) fn nothing(ui: &mut egui::Ui) {
        for (code, text) in [
            (
                icons::CHAT_CIRCLE_TEXT,
                tr!(
                    "フキダシをクリックすると、セリフや形状を編集できます",
                    "Click a balloon to edit its text and shape"
                ),
            ),
            (
                icons::IMAGE,
                tr!(
                    "コマをクリックすると、画像の配置や飛び出し画像を設定できます",
                    "Click a panel to place an image or add a breakout image"
                ),
            ),
            (
                icons::ARROWS_OUT_CARDINAL,
                tr!("フキダシとコマの境界線はドラッグで移動できます", "Drag balloons and panel borders to move them"),
            ),
            (
                icons::ANGLE,
                tr!(
                    "コマの境界線をクリックすると、傾きと間隔を調整できます",
                    "Click a panel border to adjust its slant and gutter"
                ),
            ),
            (
                icons::CURSOR_CLICK,
                tr!(
                    "右クリックでその位置への追加や削除ができます",
                    "Right-click anywhere to add or delete items there"
                ),
            ),
            (
                icons::SELECTION_PLUS,
                tr!(
                    "Shift+クリックまたはShift+ドラッグで複数のフキダシを選択できます",
                    "Shift+click or Shift+drag to select multiple balloons"
                ),
            ),
            (
                icons::ARROWS_OUT_CARDINAL,
                tr!(
                    "選択中のフキダシをもう一度クリックすると、矢印キーで0.5mm（Shift併用で5mm）ずつ微調整できます",
                    "Click a selected balloon again to nudge it with arrow keys (0.5 mm, or 5 mm with Shift)"
                ),
            ),
        ] {
            ui.horizontal_top(|ui| {
                ui.label(icon(code).color(PICKED));
                ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
            });
        }
    }

    pub(super) fn image_dialog(&self, window: Option<&eframe::Frame>) -> rfd::FileDialog {
        let assets = self.root.join("assets");
        let near = if assets.is_dir() { &assets } else { &self.root };
        let dialog = rfd::FileDialog::new()
            .set_title(tr!("画像を選択", "Choose image"))
            .add_filter(tr!("画像", "Images"), &making::IMAGES)
            .set_directory(near);
        match window {
            Some(window) => dialog.set_parent(window),
            None => dialog,
        }
    }

    /// 枠から飛び出す人物の絵を、選んだコマに入れる
    pub(super) fn take_cutout(&mut self, ctx: &egui::Context, file: &Path) {
        self.notice = None;
        self.told = None;
        let Some(id) = self.chosen_panel() else { return };
        let Some(panel) = self.written().and_then(|p| p.panels.iter().find(|p| p.id == id)).cloned() else { return };
        let (image, kept) = match making::add_image(&self.root, file) {
            Ok(path) => (PathBuf::from(&path), making::is_outside(&self.root, file).then(|| kept(&[path]))),
            Err(e) => {
                self.notice = Some(e);
                return;
            }
        };
        let cutout = match panel.cutout {
            // 絵だけを替え、置き方は残す
            Some(old) => Cutout { image, pick: None, keepout: vec![], ..old },
            None => {
                // コマの絵から切り抜いたものなら、同じ所に重ねる
                let ratio = |path: &Path| image_size(&self.root.join(path)).ok().map(|[w, h]| w / h);
                let same = panel.image.as_ref().and_then(|i| Some((ratio(i)? / ratio(&image)? - 1.0).abs() < 0.01));
                let (at, height) = if same == Some(true) { (None, None) } else { (Some(STANDING.0), Some(STANDING.1)) };
                Cutout { image, edges: vec![Edge::Top], at, height, pick: None, flip: false, keepout: vec![] }
            }
        };
        self.act(ctx, Act::Set(id, vec![("cutout", cutout.value())]));
        self.told = kept;
    }

    /// 絵を作品に入れる。1枚だけで、コマを選んでいれば、そのコマの絵にする
    pub(super) fn take_images(&mut self, ctx: &egui::Context, files: &[PathBuf]) {
        self.notice = None;
        self.told = None;
        if self.edition.is_some() {
            self.notice = Some(edition::refusal());
            return;
        }
        let (mut added, mut copied) = (vec![], vec![]);
        for file in files {
            match making::add_image(&self.root, file) {
                Ok(path) => {
                    if making::is_outside(&self.root, file) {
                        copied.push(path.clone());
                    }
                    added.push(path);
                }
                Err(e) => self.notice = Some(e),
            }
        }
        let picked = self.picked.as_ref().filter(|p| p.0 == self.selected).map(|p| p.1.clone());
        let panel = picked.filter(|id| self.written().is_some_and(|page| page.panels.iter().any(|p| p.id == *id)));
        let kept = (!copied.is_empty()).then(|| kept(&copied));
        match (&added[..], panel) {
            ([], _) => {}
            ([image], Some(panel)) if files.len() == 1 => {
                let page = self.written().map(|p| &p.panels);
                let continued = page.into_iter().flatten().any(|p| p.id == panel && p.continues.is_some());
                let mut values = vec![("image", json!(image))];
                // 向かいのページの絵の続きをやめて、自分の絵にする
                values.extend(continued.then_some(("continues", Value::Null)));
                self.act(ctx, Act::Set(panel, values));
                self.told = kept;
            }
            _ => {
                let kept = kept.unwrap_or_else(|| {
                    tr!("既に作品フォルダ内にある画像です", "Image is already in the project folder").into()
                });
                self.told = Some(trf!(
                    "{kept}。コマを選択して「画像を選択…」から配置できます",
                    "{kept}. Select a panel and click \"Choose image...\" to place it"
                ));
            }
        }
    }
}

/// 書き換えるもののID
/// 形を変える編集。つなげない形なら、つないだ相手から離す
fn reshape(sheet: &Sheet, base: &Page, id: &str, shape: Shape) -> Vec<Edit> {
    let mut values = vec![("shape", json!(shape.name()))];
    if shape == Shape::None {
        // 文字だけのものには、しっぽがない
        values.push(("tail_to", Value::Null));
    } else if base.balloons.iter().any(|b| b.id == id && b.angle != 0.0) {
        // 傾けられるのは、文字だけのとき
        values.push(("angle", Value::Null));
    }
    let mut edits = if shape.joins() { vec![] } else { sheet.separate(id) };
    edits.push(set(id, values));
    edits
}

fn act_target(act: &Act) -> Option<&str> {
    if let Act::Set(id, _) = act { Some(id) } else { None }
}

/// 絵をコピーした先の知らせ
pub(super) fn kept(copied: &[String]) -> String {
    match copied {
        [path] => {
            trf!("画像を作品フォルダの {path} にコピーしました", "Copied image to {path} in the project folder")
        }
        _ => trf!(
            "画像{}枚を作品フォルダの assets にコピーしました",
            "Images copied to assets/ in the project folder: {}",
            copied.len()
        ),
    }
}

/// 点に一番近い人物の番号
fn nearest(people: &[Piece], [x, y]: [f32; 2]) -> Option<usize> {
    let far = |p: &Piece| (p.at[0] - x).hypot(p.at[1] - y);
    (0..people.len()).min_by(|a, b| far(&people[*a]).total_cmp(&far(&people[*b])))
}
