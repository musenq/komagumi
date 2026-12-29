//! 選んだコマやフキダシを変える、足す、消す。

use komagumi_core::manuscript::{Edge, Shape};
use serde_json::{Value, json};

use super::*;
use crate::making;

/// 右の欄で決めたこと
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Act {
    /// 項目を1つずつ書き換える
    Set(String, Vec<(&'static str, Value)>),
    /// 形を変える。つなげない形なら、つないだ相手から離す
    Reshape(String, Shape),
    AddBalloon(String),
    /// ページに直接置く、題名などの文字
    AddTitle,
    AddPanel(String, Edge),
    /// 境界の傾きをなくす
    Straighten(Place),
    /// 境界の空白を、書いていないときの値に戻す
    UsualGap(Place),
    Remove(String),
}

/// 足したフキダシの、初めのセリフ
const TEXT: &str = "セリフ";
const TITLE: &str = "題名";

const SHAPES: [(Shape, &str); 7] = [
    (Shape::Ellipse, "楕円"),
    (Shape::Box, "四角（ナレーション）"),
    (Shape::Burst, "トゲ（叫び）"),
    (Shape::Cloud, "雲（考えごと）"),
    (Shape::Wavy, "ゆれた線（脱力、震え声）"),
    (Shape::Flash, "フラッシュ（強い驚き）"),
    (Shape::None, "文字だけ"),
];

const EDGES: [(Edge, &str); 4] = [(Edge::Top, "上"), (Edge::Bottom, "下"), (Edge::Left, "左"), (Edge::Right, "右")];

fn set(id: &str, values: Vec<(&'static str, Value)>) -> Edit {
    Edit::Set { target: id.into(), values: values.into_iter().map(|(k, v)| (k.to_owned(), v)).collect() }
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
        self.notice = None;
        self.told = None;
        if self.save(ctx) {
            self.pending = Some((self.selected, act));
            self.act_now();
        }
    }

    /// 今のファイルのとおりの配置から編集を作る。古い配置で作ると、前の変更を消してしまう
    pub(super) fn act_now(&mut self) {
        let Some((page, act)) = &self.pending else { return };
        let (page, act) = (*page, act.clone());
        let Some(state) = self.pages.get(&page).filter(|s| s.fresh()) else { return };
        self.pending = None;
        let Some((sheet, base)) = state.placed.as_ref().filter(|_| !state.stale) else {
            self.notice = Some("このページは読めないので、直せません。下の検査結果を見てください".into());
            return;
        };
        let base = base.clone();
        let (edits, added) = match &act {
            Act::Set(id, values) => (Some(vec![set(id, values.clone())]), None),
            Act::Reshape(id, shape) => {
                let mut values = vec![("shape", json!(shape.name()))];
                if *shape == Shape::None {
                    // 文字だけのものには、しっぽがない
                    values.push(("tail_to", Value::Null));
                } else if base.balloons.iter().any(|b| b.id == *id && b.angle != 0.0) {
                    // 傾けられるのは、文字だけのとき
                    values.push(("angle", Value::Null));
                }
                let mut edits = if shape.joins() { vec![] } else { sheet.separate(id) };
                edits.push(set(id, values));
                (Some(edits), None)
            }
            Act::AddBalloon(panel) => sheet.add_balloon(panel, TEXT).map(|a| (a.edits, a.id)).unzip(),
            Act::AddTitle => sheet.add_title(TITLE).map(|a| (a.edits, a.id)).unzip(),
            Act::AddPanel(panel, side) => sheet.add_panel(panel, *side).map(|a| (a.edits, a.id)).unzip(),
            Act::Straighten(place) => (sheet.tilt_border(*place, 0.0).map(|e| vec![e]), None),
            Act::UsualGap(place) => (sheet.space_border(*place, sheet.usual_gap(*place)).map(|e| vec![e]), None),
            Act::Remove(id) if base.balloons.iter().any(|b| b.id == *id) => (Some(sheet.remove_balloon(id)), None),
            Act::Remove(id) => (sheet.remove_panel(id), None),
        };
        let Some(edits) = edits else {
            self.notice = Some(match act {
                Act::AddPanel(..) => "コマが小さくなりすぎるので、ここには足せません".into(),
                _ => moving::CHANGED.into(),
            });
            return;
        };
        if self.put(page, &base, edits) {
            if matches!(act, Act::Remove(_)) {
                self.editing = None;
                self.picked = None;
            }
            self.pick_later = added.map(|id| (page, id));
        }
    }

    /// 足したものが読み込まれたら、選ぶ
    pub(super) fn pick_added(&mut self, ctx: &egui::Context) {
        let Some((page, id)) = &self.pick_later else { return };
        let page = *page;
        let Some(state) = self.pages.get(&page).filter(|s| s.fresh()) else { return };
        let target = state.marks.iter().map(|m| &m.target).find(|t| t.rsplit('/').next() == Some(id)).cloned();
        self.pick_later = None;
        let Some(target) = target.filter(|_| page == self.selected) else { return };
        if target.contains('/') {
            self.edit(ctx, page, &target);
            // すぐに書き換えられるように、初めのセリフを選んでおく
            self.select_all = true;
        } else if self.leave(ctx) {
            self.picked = Some((page, target));
        }
    }

    /// つまみを動かしている間、絵で確かめる。離したら保存する
    pub(super) fn preview(&mut self, edit: Edit) {
        let Some((sheet, base)) = self.pages.get(&self.selected).and_then(|s| s.placed.as_ref()) else { return };
        let drag = Some(Drag { edit, by: [0.0; 2] });
        match self.moving.as_mut().filter(|m| m.held.is_none() && !m.saved) {
            Some(moving) => moving.drag = drag,
            None => {
                let (sheet, base) = (sheet.clone(), base.clone());
                self.moving = Some(Moving { page: self.selected, sheet, base, held: None, drag, saved: false });
            }
        }
    }

    /// 確かめている途中の値
    fn previewed(&self, id: &str, key: &str) -> Option<f32> {
        match &self.moving.as_ref()?.drag.as_ref()?.edit {
            Edit::Set { target, values } if target == id => values.get(key)?.as_f64().map(|v| v as f32),
            _ => None,
        }
    }

    pub(super) fn settle_preview(&mut self, ui: &egui::Ui) {
        if self.moving.as_ref().is_some_and(|m| m.held.is_none()) && !ui.input(|i| i.pointer.any_down()) {
            self.settle();
        }
    }

    fn written(&self) -> Option<&Page> {
        self.pages.get(&self.selected)?.placed.as_ref().map(|p| &p.1)
    }

    /// 選んだコマ
    pub(super) fn panel(&mut self, ui: &mut egui::Ui, id: &str, window: Option<&eframe::Frame>) {
        ui.label(RichText::new("コマ").strong());
        ui.label(format!("{}ページ {id}", self.selected));
        let Some(panel) = self.written().and_then(|p| p.panels.iter().find(|p| p.id == id)).cloned() else { return };
        let Some((sheet, _)) = self.pages.get(&self.selected).and_then(|s| s.placed.as_ref()) else { return };
        let (zoom, outer) = (sheet.zoom_of(id), sheet.outer_edges(id));
        let mut act = None;
        let mut change = |key, value| act = Some(Act::Set(id.into(), vec![(key, value)]));

        ui.add_space(6.0);
        match &panel.image {
            Some(image) => _ = ui.add(egui::Label::new(format!("絵：{}", image.display())).truncate()),
            None => _ = ui.weak("絵はまだありません"),
        }
        let mut choose = false;
        ui.horizontal_wrapped(|ui| {
            choose = ui.button("絵を選ぶ…").on_hover_text("絵のファイルを、ここに放り込んでも入ります").clicked();
            if panel.image.is_some() && ui.button("絵を外す").clicked() {
                change("image", Value::Null);
            }
        });
        let mut zoomed = None;
        if let Some(zoom) = zoom {
            let mut flip = panel.flip;
            if ui.checkbox(&mut flip, "左右反転").changed() {
                change("flip", if flip { json!(true) } else { Value::Null });
            }
            let mut value = self.previewed(id, "zoom").unwrap_or(zoom);
            zoomed = ui.add(slider(&mut value, 1.0..=MAX_ZOOM.max(zoom), 0.01, "拡大率")).changed().then_some(value);
            ui.weak("ページの上で絵をドラッグすると、見せる位置を動かせます。拡大率が1のときは、コマからはみ出している向きにだけ動きます");
        }

        ui.add_space(6.0);
        let mut border = panel.border;
        if ui.checkbox(&mut border, "枠線を引く").changed() {
            change("border", if border { Value::Null } else { json!(false) });
        }
        if !outer.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label("断ち切り").on_hover_text("絵を紙の端まで広げる辺です");
                for (edge, name) in EDGES.into_iter().filter(|(e, _)| outer.contains(e)) {
                    let mut on = panel.bleed.contains(&edge);
                    if ui.checkbox(&mut on, name).changed() {
                        let bleed: Vec<_> = EDGES
                            .iter()
                            .map(|(e, _)| *e)
                            .filter(|e| if *e == edge { on } else { panel.bleed.contains(e) })
                            .map(Edge::name)
                            .collect();
                        change("bleed", if bleed.is_empty() { Value::Null } else { json!(bleed) });
                    }
                }
            });
        }

        ui.add_space(6.0);
        if ui.button("フキダシを足す").clicked() {
            act = Some(Act::AddBalloon(id.into()));
        }
        if !outer.is_empty() || panel.polygon.is_none() {
            ui.horizontal_wrapped(|ui| {
                ui.label("隣にコマを足す").on_hover_text("このコマ（上と下なら、この段）を半分にして足します");
                for (edge, name) in EDGES {
                    if ui.button(name).clicked() {
                        act = Some(Act::AddPanel(id.into(), edge));
                    }
                }
            });
        }
        let last = self.written().is_some_and(|p| p.panels.len() < 2);
        let remove = ui.add_enabled(!last, egui::Button::new("コマを消す"));
        let remove = remove.on_hover_text("中のフキダシも一緒に消します。「元に戻す」で戻せます");
        if remove.on_disabled_hover_text("最後のコマは消せません").clicked() {
            act = Some(Act::Remove(id.into()));
        }

        if let Some(value) = zoomed {
            self.zoom(id, value);
        }
        self.settle_preview(ui);
        if let Some(act) = act {
            self.act(ui.ctx(), act);
        }
        if choose && let Some(file) = self.image_dialog(window).pick_file() {
            self.take_images(ui.ctx(), &[file]);
        }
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
        ui.add_space(8.0);
        let name = |shape| SHAPES.iter().find(|s| s.0 == shape).map_or("", |s| s.1);
        egui::ComboBox::from_id_salt("shape").selected_text(format!("形：{}", name(balloon.shape))).show_ui(ui, |ui| {
            for (shape, name) in SHAPES {
                if ui.selectable_label(shape == balloon.shape, name).clicked() && shape != balloon.shape {
                    act = Some(Act::Reshape(id.clone(), shape));
                }
            }
        });
        let styles = self.book.as_ref().map(|b| b.styles.as_slice()).unwrap_or_default();
        egui::ComboBox::from_id_salt("style").selected_text(format!("書体：{}", balloon.style)).show_ui(ui, |ui| {
            for style in styles {
                if ui.selectable_label(*style == balloon.style, style).clicked() && *style != balloon.style {
                    act = Some(Act::Set(id.clone(), vec![("style", json!(style))]));
                }
            }
        });
        let mut scale = self.previewed(&id, "font_scale").unwrap_or(balloon.font_scale);
        let range = balloon.font_scale.min(0.5)..=balloon.font_scale.max(2.0);
        let mut slid = ui
            .add(slider(&mut scale, range, 0.05, "文字の倍率"))
            .changed()
            .then(|| ("font_scale", komagumi_core::edit::round(scale, 2)));
        let mut horizontal = balloon.horizontal;
        if ui.checkbox(&mut horizontal, "横書き").changed() {
            act = Some(Act::Set(id.clone(), vec![("horizontal", if horizontal { json!(true) } else { Value::Null })]));
        }
        if balloon.shape == Shape::None {
            let mut angle = self.previewed(&id, "angle").unwrap_or(balloon.angle);
            let most = balloon.angle.abs().max(90.0);
            if ui
                .add(slider(&mut angle, -most..=most, 1.0, "傾き").suffix("°"))
                .on_hover_text("右に動かすと、時計回りに傾きます")
                .changed()
            {
                slid = Some(("angle", komagumi_core::edit::round(angle, 0)));
            }
        }
        self.tail(ui);
        if let Some(to) = self.partner(ui, &id, balloon.connect_to.as_deref()) {
            act = Some(Act::Set(id.clone(), vec![("connect_to", to)]));
        }
        ui.add_space(6.0);
        if ui.button("フキダシを消す").on_hover_text("「元に戻す」で戻せます").clicked() {
            act = Some(Act::Remove(id.clone()));
        }
        if let Some((key, value)) = slid.filter(|_| self.save(ui.ctx())) {
            self.preview(set(&id, vec![(key, json!(value))]));
        }
        self.settle_preview(ui);
        if let Some(act) = act {
            self.act(ui.ctx(), act);
        }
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
            format!("{id}「{line}」")
        };
        let mut chosen = None;
        ui.add_space(6.0);
        let shown = now.map_or("なし".into(), name);
        let menu = egui::ComboBox::from_id_salt("connect").selected_text(format!("つなぐ相手：{shown}"));
        let menu = menu.show_ui(ui, |ui| {
            if ui.selectable_label(now.is_none(), "なし").clicked() && now.is_some() {
                chosen = Some(Value::Null);
            }
            for partner in partners {
                if ui.selectable_label(now == Some(partner), name(partner)).clicked() && now != Some(partner) {
                    chosen = Some(json!(partner));
                }
            }
        });
        menu.response.on_hover_text("同じ人が続けて話すとき、2つのフキダシを1つの形につなぎます");
        chosen
    }

    /// 選んだフキダシのしっぽを、付けるか消す
    fn tail(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.editing.as_ref().map(|e| e.id.clone()) else { return };
        let Some((sheet, _)) = self.pages.get(&self.selected).and_then(|s| s.placed.as_ref()) else { return };
        let tailed = sheet.tip(&id).is_some();
        let (name, tail) = if tailed {
            ("しっぽを消す", Value::Null)
        } else {
            // 形のないフキダシには、しっぽがない
            let Some(Edit::Set { values, .. }) = sheet.add_tail(&id) else { return };
            let Some(tail) = values.get("tail_to").cloned() else { return };
            ("しっぽを付ける", tail)
        };
        ui.add_space(6.0);
        if ui.button(name).clicked() {
            self.act(ui.ctx(), Act::Set(id, vec![("tail_to", tail)]));
        }
        ui.weak(if tailed {
            "ページの上でドラッグすると、フキダシと、しっぽの先の丸い印を動かせます"
        } else {
            "ページの上でドラッグすると、フキダシを動かせます"
        });
    }

    /// 何も選んでいないとき
    pub(super) fn nothing(&mut self, ui: &mut egui::Ui, window: Option<&eframe::Frame>) {
        ui.weak("フキダシをクリックすると、セリフや形を直せます");
        ui.weak("コマをクリックすると、絵を入れたり、フキダシやコマを足したりできます");
        ui.weak("フキダシとコマの境界は、ドラッグで動かせます");
        ui.weak("コマの境界をクリックすると、角度と空白を変えられます");
        ui.add_space(8.0);
        let title = ui.button("題名などの文字を足す");
        if title.on_hover_text("コマの中ではなく、ページに直接、横書きの文字を置きます").clicked()
        {
            self.act(ui.ctx(), Act::AddTitle);
        }
        let add = ui.button("絵をまとめて足す…");
        if add.on_hover_text("絵のファイルを、作品の assets フォルダにコピーします").clicked()
            && let Some(files) = self.image_dialog(window).pick_files()
        {
            self.take_images(ui.ctx(), &files);
        }
    }

    fn image_dialog(&self, window: Option<&eframe::Frame>) -> rfd::FileDialog {
        let assets = self.root.join("assets");
        let near = if assets.is_dir() { &assets } else { &self.root };
        let dialog = rfd::FileDialog::new().set_title("絵を選ぶ").add_filter("絵", &making::IMAGES).set_directory(near);
        match window {
            Some(window) => dialog.set_parent(window),
            None => dialog,
        }
    }

    /// 絵を作品に入れる。1枚だけで、コマを選んでいれば、そのコマの絵にする
    pub(super) fn take_images(&mut self, ctx: &egui::Context, files: &[PathBuf]) {
        self.notice = None;
        self.told = None;
        let mut added = vec![];
        for file in files {
            match making::add_image(&self.root, file) {
                Ok(path) => added.push(path),
                Err(e) => self.notice = Some(e),
            }
        }
        let picked = self.picked.as_ref().filter(|p| p.0 == self.selected).map(|p| p.1.clone());
        let panel = picked.filter(|id| self.written().is_some_and(|page| page.panels.iter().any(|p| p.id == *id)));
        match (&added[..], panel) {
            ([], _) => {}
            ([image], Some(panel)) if files.len() == 1 => {
                self.act(ctx, Act::Set(panel, vec![("image", json!(image))]));
            }
            _ => {
                self.told =
                    Some(format!("絵を{}枚、作品に入れました。コマを選んで「絵を選ぶ…」を押すと使えます", added.len()));
            }
        }
    }
}
