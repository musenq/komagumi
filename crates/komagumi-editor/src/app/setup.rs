//! 作品全体の設定を、右の欄で変える。

use komagumi_core::compose::compose;
use komagumi_core::edit::round;
use komagumi_core::manuscript::{
    self, Direction, FacePart, Language, Margin, NumberPosition, NumberSetup, PageNumber, Shape, Side, TextColor,
};
use komagumi_core::scene::{Color, Shadow};
use komagumi_core::{Project, font};
use komagumi_render::{Area, Options, render};
use serde_json::{Map, Value, json};

use super::parts::kept;
use super::*;
use crate::look::{self, section, shape_names, tool};
use crate::setting::{self, Setting, style_target};

const NORMAL: &str = "normal";
fn capital_note() -> &'static str {
    tr!(
        "アメコミ風のオールキャップス表示にします（原稿は通常どおり大文字・小文字で入力できます）",
        "Display text in all caps like American comics (you can still type in normal case)"
    )
}

/// よく使う紙の大きさ（縦に使うとき）
fn papers() -> [(&'static str, [f32; 2]); 9] {
    [
        (tr!("B5（雑誌・同人誌）", "B5 (magazines, doujinshi)"), [182.0, 257.0]),
        ("A5", [148.0, 210.0]),
        (tr!("B6（単行本）", "B6 (tankobon)"), [128.0, 182.0]),
        (tr!("新書判（単行本）", "Shinsho (tankobon)"), [103.0, 182.0]),
        (tr!("A6（文庫）", "A6 (bunko)"), [105.0, 148.0]),
        ("A4", [210.0, 297.0]),
        (tr!("アメコミ判", "US comic book"), [168.275, 260.35]),
        (tr!("英語版マンガ（5 × 7.5インチ）", "English manga (5 x 7.5 in)"), [127.0, 190.5]),
        (tr!("6 × 9インチ", "6 x 9 in"), [152.4, 228.6]),
    ]
}

fn builtin_faces() -> [(&'static str, &'static str); 5] {
    [
        ("antique", tr!("アンチック体（通常のセリフ）", "Antique (Japanese dialogue)")),
        ("gothic", tr!("太ゴシック体（叫び・タイトル）", "Bold gothic (Japanese shouts, titles)")),
        ("comic", tr!("Comic Neue（英語セリフ）", "Comic Neue (English dialogue)")),
        ("comic-italic", tr!("Comic Neue 斜体（英語強調）", "Comic Neue Italic (English emphasis)")),
        ("bangers", tr!("Bangers（英語叫び・描き文字）", "Bangers (English shouts, sound effects)")),
    ]
}

/// 開いている設定の欄
pub(super) struct Settings {
    /// 書体を出しているか。そうでなければ、紙とコマ
    faces: bool,
    /// 直している書体スタイル
    style: String,
    /// 書きかけの作品名。英語版を見ているときは、英語版の名前
    title: Option<String>,
    /// 書きかけの作者。「、」で区切る
    authors: Option<String>,
    /// 新しく作る書体スタイルの名前
    naming: Option<String>,
    /// つまみを動かしている途中の値。離したら保存する
    held: Option<Held>,
    /// 書体の見本と、何を描いたものか
    sample: Option<(String, egui::TextureHandle)>,
}

#[derive(Clone)]
struct Held {
    target: String,
    path: &'static str,
    value: Value,
    was: Value,
}

impl Settings {
    fn new(style: Option<&str>) -> Self {
        Self {
            faces: style.is_some(),
            style: style.unwrap_or(NORMAL).into(),
            title: None,
            authors: None,
            naming: None,
            held: None,
            sample: None,
        }
    }

    #[cfg(test)]
    pub(super) fn drawn(&self) -> bool {
        self.sample.is_some()
    }
}

/// 紙とコマの欄で、決まったこと
#[derive(Default)]
pub(super) struct Paper {
    /// 作品名か作者を書き終えた
    pub named: bool,
    /// 表紙を選ぶなら `true`、使わなくするなら `false`
    pub cover: Option<bool>,
    /// 英語版を作る
    pub edition: bool,
}

/// 作品名や作者の項目を変える。英語版を見ているときは、英語版のもの
fn book_change(setting: &Setting, edition: Option<Language>, path: &'static str, value: Value) -> setting::Change {
    let target = edition.map_or("book", |l| l.code()).to_owned();
    setting::Change::Set { was: setting.value(&target, path), target, path, value }
}

/// 今の作品名と作者。英語版で決めていなければ空
pub(super) fn names(setting: &Setting, edition: Option<Language>) -> (String, Vec<String>) {
    match (edition, &setting.book.en) {
        (None, _) => (setting.book.title.clone(), setting.book.authors.clone()),
        (Some(_), Some(en)) => (en.title.clone().unwrap_or_default(), en.authors.clone().unwrap_or_default()),
        (Some(_), None) => Default::default(),
    }
}

/// 「、」などで区切った名前
fn names_in(text: &str) -> Vec<String> {
    text.split(['、', ',', '，']).map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned).collect()
}

/// 1つの表の項目を並べる欄
pub(super) struct Form<'a> {
    pub setting: &'a Setting,
    pub target: String,
    held: &'a mut Option<Held>,
    /// 書体のファイルを選ぶ項目
    choose: Option<&'static str>,
}

/// 割り切れる数は、手で書くときと同じように、小数点を付けない
pub(super) fn number(v: f32, digits: i32) -> Value {
    let v = round(v, digits);
    if v.fract() == 0.0 { json!(v as i64) } else { json!(v) }
}

pub(super) fn hex(Color([r, g, b]): Color) -> Value {
    json!(format!("#{r:02x}{g:02x}{b:02x}"))
}

pub(super) fn color(value: &Value) -> Option<Color> {
    value.as_str().and_then(|s| Color::try_from(s.to_owned()).ok())
}

impl Form<'_> {
    /// 動かしている途中の値
    fn held(&self, path: &str) -> Option<&Value> {
        self.held.as_ref().filter(|h| h.target == self.target && h.path == path).map(|h| &h.value)
    }

    pub(super) fn hold(&mut self, path: &'static str, value: Value) {
        // 動かし始めたときの値と比べて、その間のAIの変更に気づけるようにする
        let was = match &self.held {
            Some(h) if h.target == self.target && h.path == path => h.was.clone(),
            _ => self.setting.value(&self.target, path),
        };
        *self.held = Some(Held { target: self.target.clone(), path, value, was });
    }

    /// 数を、ドラッグか文字で決める
    fn drag(
        &self,
        ui: &mut egui::Ui,
        value: &mut f32,
        range: std::ops::RangeInclusive<f32>,
        speed: f32,
        unit: &str,
    ) -> bool {
        parts::amount(ui, value, range, speed, unit)
    }

    /// 名前と数の1行
    pub(super) fn number(
        &mut self,
        ui: &mut egui::Ui,
        path: &'static str,
        name: &str,
        now: f32,
        range: std::ops::RangeInclusive<f32>,
        (speed, unit): (f32, &str),
    ) {
        let mut value = self.held(path).and_then(Value::as_f64).map_or(now, |v| v as f32);
        ui.label(name);
        if self.drag(ui, &mut value, range, speed, unit) {
            self.hold(path, number(value, 2));
        }
        ui.end_row();
    }

    /// 割合を%で決める1行
    pub(super) fn percent(
        &mut self,
        ui: &mut egui::Ui,
        path: &'static str,
        name: &str,
        now: f32,
        [from, to]: [f32; 2],
    ) {
        let mut value = self.held(path).and_then(Value::as_f64).map_or(now, |v| v as f32) * 100.0;
        ui.label(name);
        if self.drag(ui, &mut value, from * 100.0..=to * 100.0, 1.0, "%") {
            self.hold(path, number(value / 100.0, 3));
        }
        ui.end_row();
    }

    /// 2つの数の1行
    fn pair(
        &mut self,
        ui: &mut egui::Ui,
        path: &'static str,
        name: &str,
        now: [f32; 2],
        (range, speed): (std::ops::RangeInclusive<f32>, f32),
        names: [&str; 2],
    ) {
        let held = self.held(path).and_then(|v| Some([v[0].as_f64()? as f32, v[1].as_f64()? as f32]));
        let mut value = held.unwrap_or(now);
        ui.label(name);
        ui.horizontal(|ui| {
            for (i, name) in names.into_iter().enumerate() {
                ui.label(name);
                if self.drag(ui, &mut value[i], range.clone(), speed, "mm") {
                    self.hold(path, json!(value.map(|v| number(v, 2))));
                }
            }
        });
        ui.end_row();
    }

    fn color(&mut self, ui: &mut egui::Ui, path: &'static str, name: &str, now: Color) {
        ui.label(name);
        let Color(mut value) = self.held(path).and_then(color).unwrap_or(now);
        if swatch(ui, &mut value).changed() {
            self.hold(path, hex(Color(value)));
        }
        ui.end_row();
    }

    /// 省くとほかの色と同じになる色
    fn own_color(
        &mut self,
        ui: &mut egui::Ui,
        path: &'static str,
        name: &str,
        now: Option<Color>,
        (usual, same): (Color, &str),
    ) {
        ui.label(name);
        ui.horizontal(|ui| {
            let now = self.held(path).map_or(now, color);
            let mut own = now.is_some();
            let Color(mut value) = now.unwrap_or(usual);
            if ui.add_enabled_ui(own, |ui| swatch(ui, &mut value).changed()).inner {
                self.hold(path, hex(Color(value)));
            }
            if ui
                .checkbox(&mut own, tr!("個別設定", "Custom"))
                .on_hover_text(trf!("オフの場合は{same}と同じ色になります", "When off, uses the same color as {same}"))
                .changed()
            {
                self.hold(path, if own { hex(usual) } else { Value::Null });
            }
        });
        ui.end_row();
    }

    /// 選択肢から選ぶ1行。`None` は、書かないときの値
    fn choice<T: PartialEq + Copy>(
        &mut self,
        ui: &mut egui::Ui,
        path: &'static str,
        (name, about): (&str, &str),
        now: T,
        choices: &[(T, &str, Value)],
    ) {
        ui.label(name);
        let shown = choices.iter().find(|c| c.0 == now).map_or("", |c| c.1);
        let menu = egui::ComboBox::from_id_salt((path, "choice")).selected_text(shown).show_ui(ui, |ui| {
            for (value, name, written) in choices {
                if ui.selectable_label(*value == now, *name).clicked() && *value != now {
                    self.hold(path, written.clone());
                }
            }
        });
        if !about.is_empty() {
            menu.response.on_hover_text(about);
        }
        ui.end_row();
    }

    /// 影。付けるか、ずらす量、色、濃さ
    fn shadow(&mut self, ui: &mut egui::Ui, paths: [&'static str; 4], name: &str, now: Option<Shadow>) {
        let [whole, offset, tint, opacity] = paths;
        ui.label(name);
        let mut on = now.is_some();
        if ui.checkbox(&mut on, tr!("付ける", "On")).changed() {
            let Shadow { offset, color, opacity } = Shadow::default();
            let usual = json!({
                "offset": offset.map(|v| round(v, 2)), "color": hex(color), "opacity": round(opacity, 2)
            });
            self.hold(whole, if on { usual } else { Value::Null });
        }
        ui.end_row();
        let Some(now) = now else { return };
        self.pair(
            ui,
            offset,
            tr!("　オフセット", "  Offset"),
            now.offset,
            (-20.0..=20.0, 0.05),
            [tr!("右", "Right"), tr!("下", "Down")],
        );
        self.color(ui, tint, tr!("　影の色", "  Color"), now.color);
        self.percent(ui, opacity, tr!("　不透明度", "  Opacity"), now.opacity, [0.0, 1.0]);
    }

    /// 書体を選ぶ1行。`same` は、書かないときの名前
    pub(super) fn face(
        &mut self,
        ui: &mut egui::Ui,
        path: &'static str,
        name: &str,
        now: Option<&str>,
        same: Option<&str>,
    ) {
        ui.label(name);
        let called = |spec: &str| {
            let builtin = builtin_faces().iter().find(|b| b.0 == spec).map(|b| b.1.to_owned());
            builtin.unwrap_or_else(|| {
                let file = Path::new(spec).file_name().unwrap_or_default();
                file.to_string_lossy().into_owned()
            })
        };
        let shown = now.map_or_else(|| same.unwrap_or_default().to_owned(), called);
        let menu = egui::ComboBox::from_id_salt((path, "face")).width(170.0).truncate().selected_text(shown);
        let menu = menu.show_ui(ui, |ui| {
            if let Some(same) = same
                && ui.selectable_label(now.is_none(), same).clicked()
                && now.is_some()
            {
                self.hold(path, Value::Null);
            }
            let book = &self.setting.book;
            let english = book.en.iter().flat_map(|en| en.styles.values()).filter_map(|s| s.font.as_deref());
            let used = book.styles.values().map(|s| s.font.as_str()).chain(english);
            let mut others: Vec<_> = used.filter(|f| !font::is_builtin(f)).collect();
            others.sort_unstable();
            others.dedup();
            for spec in builtin_faces().iter().map(|b| b.0).chain(others) {
                if ui.selectable_label(now == Some(spec), called(spec)).clicked() && now != Some(spec) {
                    self.hold(path, json!(spec));
                }
            }
            if ui.button(tr!("フォントファイルを選択…", "Choose font file...")).clicked() {
                self.choose = Some(path);
            }
        });
        menu.response.on_hover_text(tr!(
            "フォントファイルを選択すると作品の fonts フォルダにコピーされます",
            "Selected font files are copied to the project's fonts folder"
        ));
        ui.end_row();
    }
}

/// 押すと色を選べる四角。白くても見えるように、縁を付ける
pub(super) fn swatch(ui: &mut egui::Ui, color: &mut [u8; 3]) -> egui::Response {
    let response = ui.color_edit_button_srgb(color);
    let line = egui::Stroke::new(1.0, Color32::from_gray(170));
    ui.painter().rect_stroke(response.rect, 4.0, line, egui::StrokeKind::Inside);
    response
}

pub(super) fn grid(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(name).num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, add);
}

impl Work {
    /// 設定を開く。`style` を渡すと、その書体スタイルを出す
    pub(super) fn open_settings(&mut self, ctx: &egui::Context, style: Option<&str>) {
        self.notice = None;
        self.told = None;
        if self.leave(ctx) {
            self.moving = None;
            self.settings = Some(Settings::new(style));
        }
    }

    pub(super) fn close_settings(&mut self) {
        self.save_title();
        self.settings = None;
    }

    /// 書きかけの作品名と作者を保存する
    pub(super) fn save_title(&mut self) {
        let Some(state) = &mut self.settings else { return };
        let (title, authors) = (state.title.take(), state.authors.take());
        let Some(setting) = self.book.as_ref().and_then(|b| b.setting.as_ref()) else { return };
        let mut changes = vec![];
        let now = names(setting, self.edition);
        if let Some(title) = title.as_deref().map(str::trim).filter(|t| *t != now.0) {
            // 英語版の名前を消すと、日本語版と同じになる
            let same = title.is_empty() && self.edition.is_some();
            changes.push(book_change(setting, self.edition, "title", if same { Value::Null } else { json!(title) }));
        }
        if let Some(authors) = authors.map(|a| names_in(&a)).filter(|a| *a != now.1) {
            changes.push(book_change(
                setting,
                self.edition,
                "authors",
                if authors.is_empty() { Value::Null } else { json!(authors) },
            ));
        }
        for change in changes {
            self.change_setting(&change);
        }
    }

    /// 保存し、全部のページを描き直す
    pub(super) fn change_setting(&mut self, change: &setting::Change) -> bool {
        self.told = None;
        let done = setting::save(&self.root, change);
        self.notice = done.as_ref().err().cloned();
        let saved = done.is_ok();
        // 断られたのがAIの変更のためなら、今の値を出す
        if let (Some(book), Ok(now)) = (&mut self.book, done.or_else(|_| Setting::read(&self.root))) {
            if let Ok(seen) = self.edition.map_or(Ok(now.book.clone()), |l| now.book.edition(l)) {
                (book.title, book.language) = (seen.title, seen.language);
            }
            book.rtl = now.book.page.direction == Direction::Rtl;
            book.styles = now.book.styles.keys().cloned().collect();
            book.setting = Some(now);
        }
        if saved {
            self.reread_book();
        }
        saved
    }

    /// 作品全体の設定を書き換えたあとに呼ぶ
    pub(super) fn reread_book(&mut self) {
        self.drafted = None;
        let since = self.worker.tell(Request::Restart);
        for state in self.pages.values_mut() {
            state.since = since;
            state.changes.clear();
        }
    }

    /// 右の欄に、設定を出す
    pub(super) fn setup(
        &mut self,
        ui: &mut egui::Ui,
        ime: &mut Ime,
        tongue: &mut Tongue,
        window: Option<&eframe::Frame>,
    ) {
        ui.add_space(4.0);
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(icon(icons::GEAR).color(PICKED));
            let name = if self.edition.is_some() {
                tr!("英語版設定", "English edition settings")
            } else {
                tr!("作品設定", "Settings")
            };
            ui.label(RichText::new(name).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = tool(ui, icons::X, tr!("設定を閉じる", "Close settings"), true).clicked();
                let menu = ui.menu_button(icon(icons::GLOBE), |ui| tongue.menu(ui));
                menu.response.on_hover_text(tongue::heading());
                match menu.inner {
                    // 検査の結果のように、できあがった文を読み直す
                    Some(Ok(true)) => self.reread_book(),
                    Some(Err(e)) => {
                        self.reread_book();
                        self.notice = Some(e);
                    }
                    _ => {}
                }
            });
        });
        if close {
            self.close_settings();
            return;
        }
        let made = self.has_edition();
        let Some(mut state) = self.settings.take() else { return };
        // 描いている間に書き換えないよう、借りておいて、あとで戻す
        let Some(setting) = self.book.as_mut().and_then(|b| b.setting.take()) else {
            ui.colored_label(
                ERROR,
                trf!(
                    "{BOOK_FILE} を読み込めないため変更できません。上のエラーを確認してください",
                    "Could not read {BOOK_FILE}, so settings cannot be changed. See the error above"
                ),
            );
            self.settings = Some(state);
            return;
        };
        let paper = if self.edition.is_some() {
            tr!("作品", "Project")
        } else {
            tr!("ページ・コマ", "Pages and panels")
        };
        ui.horizontal(|ui| {
            for (faces, code, name) in [(false, icons::FILE, paper), (true, icons::TEXT_AA, tr!("スタイル", "Styles"))]
            {
                if ui.add(egui::Button::selectable(state.faces == faces, (icon(code), name))).clicked() {
                    state.faces = faces;
                }
            }
        });
        ui.weak(tr!(
            "変更は即座に全ページへ反映されます（ツールバーの「元に戻す」で復元可能）",
            "Changes apply to all pages immediately (use Undo in the toolbar to revert)"
        ));

        let (mut change, mut choose, mut done) = (None, None, Paper::default());
        if state.faces {
            if !setting.book.styles.contains_key(&state.style) {
                state.style = NORMAL.into();
            }
            if let Some(language) = self.edition {
                (change, choose) = Self::edition_style_form(&self.root, ui, &mut state, &setting, language);
            } else {
                change = self.style_list(ui, &mut state, &setting, ime);
                choose = Self::style_form(&self.root, ui, &mut state, &setting);
            }
        } else if let Some(language) = self.edition {
            done = Self::edition_form(ui, &mut state, &setting, language, ime);
        } else {
            done = Self::paper_form(ui, &mut state, &setting, made, ime);
        }
        ui.add_space(8.0);
        ui.separator();
        about::version_line(ui);
        // つまみを離したら保存する
        if !ui.input(|i| i.pointer.any_down())
            && let Some(Held { target, path, value, was }) = state.held.take()
        {
            change = Some(setting::Change::Set { target, path, was, value });
        }
        let target = style_target(&state.style, self.edition);
        let was = choose.map(|path| (path, setting.value(&target, path)));
        let cover = done.cover.map(|choose| (choose, book_change(&setting, self.edition, "cover", Value::Null)));
        self.settings = Some(state);
        if let Some(book) = &mut self.book {
            book.setting = Some(setting);
        }
        if done.named {
            self.save_title();
        }
        if done.edition {
            self.add_edition(ui.ctx());
            return;
        }
        let mut copied = false;
        match cover {
            Some((false, remove)) => change = Some(remove),
            Some((true, mut put)) => {
                if let Some(file) = self.image_dialog(window).pick_file() {
                    copied = making::is_outside(&self.root, &file);
                    change = self.cover_from(&file).map(|path| {
                        if let setting::Change::Set { value, .. } = &mut put {
                            *value = json!(path);
                        }
                        put
                    });
                }
            }
            None => {}
        }
        if let Some((path, was)) = was
            && let Some(file) = self.font_dialog(window).pick_file()
        {
            match making::add_font(&self.root, &file) {
                Ok(font) => change = Some(setting::Change::Set { target, path, was, value: json!(font) }),
                Err(e) => self.notice = Some(e),
            }
        }
        if let Some(change) = change
            && self.change_setting(&change)
            && let Some(state) = &mut self.settings
        {
            match change {
                setting::Change::AddStyle { name, .. } => {
                    state.style = name;
                    state.naming = None;
                }
                // 英語版で決めた値をやめても、スタイルは残る
                setting::Change::Remove { .. } if self.edition.is_some() => {}
                setting::Change::Remove { .. } => state.style = NORMAL.into(),
                setting::Change::AddEdition => {}
                setting::Change::Set { value, .. } => {
                    self.told = value.as_str().filter(|_| copied).map(|path| kept(&[path.to_owned()]));
                }
            }
        }
    }

    fn font_dialog(&self, window: Option<&eframe::Frame>) -> rfd::FileDialog {
        let dialog = rfd::FileDialog::new()
            .set_title(tr!("フォントを選択", "Choose font"))
            .add_filter(tr!("フォント", "Fonts"), &making::FONTS);
        match window {
            Some(window) => dialog.set_parent(window),
            None => dialog,
        }
    }

    /// 表紙の絵を作品に入れ、設定に書くパスを返す
    fn cover_from(&mut self, file: &Path) -> Option<String> {
        making::add_image(&self.root, file).map_err(|e| self.notice = Some(e)).ok()
    }

    /// 紙とコマの設定
    fn paper_form(ui: &mut egui::Ui, state: &mut Settings, setting: &Setting, made: bool, ime: &mut Ime) -> Paper {
        let page = &setting.book.page;
        section(ui, icons::BOOK_OPEN, tr!("作品情報", "Project"));
        ui.label(tr!("作品名", "Title")).on_hover_text(tr!(
            "PDFと電子書籍のタイトルに使用されます（フォルダ名は変わりません）",
            "Used as the PDF and e-book title (does not rename the project folder)"
        ));
        let (title, authors) = names(setting, None);
        let mut done = Paper { named: line(ui, "title", &mut state.title, &title, "", ime), ..Default::default() };
        ui.label(tr!("作者名", "Authors")).on_hover_text(tr!(
            "PDFと電子書籍のメタデータに反映されます（複数の場合は「、」で区切ります）",
            "Saved in PDF and e-book metadata (separate multiple names with commas)"
        ));
        done.named |= line(
            ui,
            "authors",
            &mut state.authors,
            &authors.join(tr!("、", ", ")),
            tr!("原作者、作画者", "Writer, Artist"),
            ime,
        );

        let mut book = Form { setting, target: "book".into(), held: &mut state.held, choose: None };
        grid(ui, "book", |ui| {
            let about = tr!(
                "英語にすると横書きおよび英語用の折り返しルールが既定値になります（明示的に設定済みの項目は維持されます）",
                "Sets horizontal text and English line breaking as defaults (explicitly configured settings are kept)"
            );
            let all = Language::ALL.map(|l| (l, look::language(l).0, json!(l.code())));
            book.choice(ui, "language", (tr!("言語", "Language"), about), setting.book.language, &all);
        });

        let about = tr!(
            "電子書籍の表紙および書棚サムネイルに使用される画像です（未設定の場合は1ページ目が表紙になります）",
            "Cover image for e-books and library thumbnails (defaults to page 1 if unset)"
        );
        ui.horizontal(|ui| {
            ui.label(tr!("電子書籍の表紙", "E-book cover")).on_hover_text(about);
            if ui.button(tr!("画像を選択…", "Choose image...")).on_hover_text(about).clicked() {
                done.cover = Some(true);
            }
            if setting.book.cover.is_some() && ui.button(tr!("解除", "Remove")).clicked() {
                done.cover = Some(false);
            }
        });
        if let Some(cover) = &setting.book.cover {
            ui.add(egui::Label::new(RichText::new(cover.display().to_string()).weak()).truncate());
        }
        if setting.book.language == Language::Ja {
            done.edition = edition::offer(ui, made);
        }

        let mut form = Form { setting, target: "page".into(), held: &mut state.held, choose: None };
        let mm = (0.5, "mm");
        section(ui, icons::FILE, tr!("ページ・判型", "Page"));
        grid(ui, "paper", |ui| {
            ui.label(tr!("判型", "Page size"));
            let size = papers().into_iter().find(|p| p.1 == page.size);
            let menu = egui::ComboBox::from_id_salt("paper size")
                .selected_text(size.map_or(tr!("カスタム", "Custom"), |p| p.0));
            menu.show_ui(ui, |ui| {
                for (name, size) in papers() {
                    if ui.selectable_label(size == page.size, name).clicked() && size != page.size {
                        form.hold("size", json!(size.map(|v| number(v, 3))));
                    }
                }
            });
            ui.end_row();
            form.pair(ui, "size", "", page.size, (20.0..=1200.0, 1.0), [tr!("幅", "W"), tr!("高さ", "H")]);
            let about = tr!("変更するとコマの並び順も左右反転します", "Changing this also mirrors panel reading order");
            let directions = [
                (Direction::Rtl, tr!("右開き（右から左）", "Right to left"), json!("rtl")),
                (Direction::Ltr, tr!("左開き（左から右）", "Left to right"), json!("ltr")),
            ];
            form.choice(ui, "direction", (tr!("綴じ方向", "Reading direction"), about), page.direction, &directions);
            let about = tr!(
                "1ページ目を見開きの左右どちらに配置するかを設定します（ノンブル位置や見開き一覧に反映）",
                "Choose which side of the spread page 1 sits on (affects page number placement and spread overview)"
            );
            let sides = [
                (None, tr!("自動（単ページ開始）", "Auto (page 1 alone)"), Value::Null),
                (Some(Side::Right), tr!("右ページ", "Right"), json!("right")),
                (Some(Side::Left), tr!("左ページ", "Left"), json!("left")),
            ];
            form.choice(ui, "first_side", (tr!("1ページ目の位置", "Page 1 side"), about), page.first_side, &sides);
            form.color(ui, "background_color", tr!("背景色（紙の色）", "Background color"), page.background_color);
            form.number(ui, "bleed", tr!("塗り足し", "Bleed"), page.bleed, 0.0..=20.0, mm);
        });

        section(ui, icons::FRAME_CORNERS, tr!("余白", "Margins"));
        let Margin { top, bottom, left, right } = page.margin;
        grid(ui, "margin", |ui| {
            form.number(ui, "margin.top", tr!("上", "Top"), top, 0.0..=200.0, mm);
            form.number(ui, "margin.bottom", tr!("下", "Bottom"), bottom, 0.0..=200.0, mm);
            form.number(ui, "margin.left", tr!("左", "Left"), left, 0.0..=200.0, mm);
            form.number(ui, "margin.right", tr!("右", "Right"), right, 0.0..=200.0, mm);
        });

        section(ui, icons::LAYOUT, tr!("コマ・枠線", "Panels and borders"));
        grid(ui, "panels", |ui| {
            form.number(ui, "gutter.rows", tr!("段の間隔", "Gutter (rows)"), page.gutter.rows, 0.0..=60.0, (0.2, "mm"));
            form.number(
                ui,
                "gutter.panels",
                tr!("コマの間隔", "Gutter (panels)"),
                page.gutter.panels,
                0.0..=60.0,
                (0.2, "mm"),
            );
            form.number(ui, "border", tr!("枠線の太さ", "Border width"), page.border, 0.0..=10.0, (0.05, "mm"));
            form.color(ui, "border_color", tr!("枠線の色", "Border color"), page.border_color);
            let usual = (page.border_color, tr!("コマの枠線", "the panel borders"));
            form.own_color(
                ui,
                "balloon_border_color",
                tr!("フキダシ枠線の色", "Balloon border"),
                page.balloon_border_color,
                usual,
            );
        });

        section(ui, icons::HASH, tr!("ページ番号（ノンブル）", "Page numbers"));
        let number = page.page_number.as_ref().and_then(PageNumber::setup);
        let mut on = number.is_some();
        if ui.checkbox(&mut on, tr!("ページ番号を表示", "Show page numbers")).changed() {
            form.hold("page_number", if on { json!(true) } else { Value::Null });
        }
        if let Some(NumberSetup { start, position, style }) = number {
            grid(ui, "number", |ui| {
                ui.label(tr!("開始番号", "Start at"));
                let mut first = form.held("page_number.start").and_then(Value::as_u64).unwrap_or(start.into());
                let drag = egui::DragValue::new(&mut first).range(0..=9999).speed(0.1).update_while_editing(false);
                if ui.add(drag).changed() {
                    form.hold("page_number.start", json!(first));
                }
                ui.end_row();
                let places = [
                    (NumberPosition::Outer, tr!("小口側（外側）", "Outer edge"), json!("outer")),
                    (NumberPosition::Center, tr!("中央", "Center"), json!("center")),
                    (NumberPosition::Inner, tr!("のど側（綴じ側）", "Spine side"), json!("inner")),
                    (
                        NumberPosition::Hidden,
                        tr!("隠しノンブル（入稿時のみ）", "Hidden (for print only)"),
                        json!("hidden"),
                    ),
                ];
                form.choice(ui, "page_number.position", (tr!("配置", "Position"), ""), position, &places);
                let styles = setting.book.styles.keys().map(|s| (Some(s.as_str()), s.as_str(), json!(s)));
                let styles: Vec<_> = std::iter::once((
                    None,
                    tr!("自動（12級・背景に応じて黒/白）", "Auto (12 Q, black or white)"),
                    Value::Null,
                ))
                .chain(styles)
                .collect();
                form.choice(ui, "page_number.style", (tr!("スタイル", "Style"), ""), style.as_deref(), &styles);
            });
        }
        done
    }

    /// 書体スタイルを選ぶ、足す、消す
    fn style_list(
        &self,
        ui: &mut egui::Ui,
        state: &mut Settings,
        setting: &Setting,
        ime: &mut Ime,
    ) -> Option<setting::Change> {
        let mut change = None;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("edited style").selected_text(&state.style).show_ui(ui, |ui| {
                for name in setting.book.styles.keys() {
                    ui.selectable_value(&mut state.style, name.clone(), name);
                }
            });
            let about = tr!(
                "現在のスタイルを複製して新しいスタイルを作成します",
                "Create a new style based on the current one"
            );
            if button(ui, icons::PLUS, tr!("新規作成", "New")).on_hover_text(about).clicked() {
                state.naming = Some(String::new());
            }
            let used = self.users(&state.style, setting);
            let why = match &used {
                _ if state.style == NORMAL => tr!(
                    "normal は既定スタイルのため削除できません",
                    "\"normal\" is the default style and cannot be deleted"
                )
                .into(),
                Some(used) => trf!("{used}で使用中のため削除できません", "Cannot delete: used by {used}"),
                None => tr!("このスタイルを削除します", "Delete this style").to_owned(),
            };
            if tool(ui, icons::TRASH, &why, state.style != NORMAL && used.is_none()).clicked() {
                let target = style_target(&state.style, None);
                let was = setting.table(&target).clone();
                change = Some(setting::Change::Remove { target, was });
            }
        });
        let mut cancel = false;
        if let Some(name) = &mut state.naming {
            ui.label(tr!("新しいスタイル名", "New style name"));
            let id = egui::Id::unique("name of a new style");
            let field = egui::TextEdit::singleline(name).id(id).desired_width(f32::INFINITY).event_filter(FILTER);
            let field = ui.add(field.hint_text(tr!("shout、narration など", "e.g. shout, narration")));
            if name.is_empty() && ui.memory(|m| m.focused().is_none()) {
                field.request_focus();
            }
            ime.keep_undo(ui.ctx(), id);
            let name = name.trim().to_owned();
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.horizontal(|ui| {
                let make =
                    ui.add_enabled(!name.is_empty(), primary(icons::CHECK_CIRCLE, tr!("作成", "Create"))).clicked();
                if make || (entered && !name.is_empty()) {
                    let mut written = setting.table(&style_target(&state.style, None)).as_object().cloned();
                    // 1つの形に使えるスタイルは、1つだけ
                    _ = written.as_mut().map(|w| w.remove("shapes"));
                    change = Some(setting::Change::AddStyle {
                        name,
                        values: written.unwrap_or_else(|| usual_style(setting.book.language)),
                    });
                }
                cancel = ui.button(tr!("キャンセル", "Cancel")).clicked();
            });
        }
        if cancel {
            state.naming = None;
        }
        change
    }

    /// 書体スタイルを使っている所
    fn users(&self, style: &str, setting: &Setting) -> Option<String> {
        let pages = self
            .pages
            .iter()
            .filter(|(_, s)| s.placed.as_ref().is_some_and(|(_, page)| page.balloons.iter().any(|b| b.style == style)));
        let pages: Vec<_> = pages.map(|(n, _)| n.to_string()).collect();
        if !pages.is_empty() {
            return Some(trf!("{}ページのフキダシ", "balloons (pages: {})", pages.join(tr!("、", ", "))));
        }
        let number = setting.book.page.page_number.as_ref().and_then(PageNumber::setup).and_then(|n| n.style);
        (number.as_deref() == Some(style)).then(|| tr!("ページ番号", "page numbers").into())
    }

    /// 英語版の作品名、作者、表紙
    fn edition_form(
        ui: &mut egui::Ui,
        state: &mut Settings,
        setting: &Setting,
        language: Language,
        ime: &mut Ime,
    ) -> Paper {
        let (title, authors) = names(setting, Some(language));
        let base = &setting.book;
        section(ui, icons::BOOK_OPEN, tr!("英語版の作品情報", "English edition"));
        ui.label(tr!("英語タイトル", "English title")).on_hover_text(tr!(
            "英語版PDF・電子書籍のタイトルに使用されます（空欄時は日本語版と同じ）",
            "Title for the English PDF and e-book (leave blank to use the Japanese title)"
        ));
        let mut done =
            Paper { named: line(ui, "title", &mut state.title, &title, &base.title, ime), ..Default::default() };
        ui.label(tr!("作者名", "Authors")).on_hover_text(tr!(
            "英語表記の作者名を設定します（空欄時は日本語版と同じ）",
            "Author names in English (leave blank to use the Japanese names)"
        ));
        done.named |= line(
            ui,
            "authors",
            &mut state.authors,
            &authors.join(tr!("、", ", ")),
            &base.authors.join(tr!("、", ", ")),
            ime,
        );
        ui.horizontal(|ui| {
            ui.label(tr!("電子書籍の表紙", "E-book cover")).on_hover_text(tr!(
                "英語タイトル入りの表紙画像があれば選択します",
                "Choose a cover image with the English title, if available"
            ));
            done.cover = ui.button(tr!("画像を選択…", "Choose image...")).clicked().then_some(true);
            if base.en.as_ref().is_some_and(|en| en.cover.is_some())
                && ui.button(tr!("日本語版と同じ", "Same as Japanese")).clicked()
            {
                done.cover = Some(false);
            }
        });
        let own = base.en.as_ref().and_then(|en| en.cover.as_ref());
        if let Some(cover) = own.or(base.cover.as_ref()) {
            ui.add(egui::Label::new(RichText::new(cover.display().to_string()).weak()).truncate());
        }
        ui.add_space(8.0);
        ui.weak(
            tr!("判型・余白・コマ間隔・ページ番号は日本語版と共通です。ツールバーで「日本語」に切り替えて変更してください", "Page size, margins, gutters, and page numbers are shared with the Japanese edition. Switch to \"Japanese\" in the toolbar to change them"),
        );
        done
    }

    /// 英語版の書体スタイル。決めていない項目は、日本語版のスタイルから決まる
    fn edition_style_form(
        root: &Path,
        ui: &mut egui::Ui,
        state: &mut Settings,
        setting: &Setting,
        language: Language,
    ) -> (Option<setting::Change>, Option<&'static str>) {
        ui.add_space(4.0);
        egui::ComboBox::from_id_salt("edited style").selected_text(&state.style).show_ui(ui, |ui| {
            for name in setting.book.styles.keys() {
                ui.selectable_value(&mut state.style, name.clone(), name);
            }
        });
        let trial = state.held.as_ref().and_then(|h| setting.trial(&h.target, h.path, h.value.clone()));
        let Ok(book) = trial.as_ref().unwrap_or(&setting.book).edition(language) else { return (None, None) };
        let style = &book.styles[&state.style];
        sample(ui, &mut state.sample, root, &book, &state.style);
        let target = style_target(&state.style, Some(language));
        let mut form = Form { setting, target: target.clone(), held: &mut state.held, choose: None };
        section(ui, icons::TEXT_AA, tr!("文字", "Text"));
        grid(ui, "letters", |ui| {
            form.face(ui, "font", tr!("フォント", "Font"), Some(&style.font), None);
            form.number(ui, "size", tr!("サイズ", "Size"), style.size, 4.0..=400.0, (0.5, tr!("級", " Q")));
            form.number(
                ui,
                "line_height",
                tr!("行間", "Line height"),
                style.line_height,
                0.5..=4.0,
                (0.02, tr!("倍", "x")),
            );
            form.percent(ui, "letter_spacing", tr!("字間", "Letter spacing"), style.letter_spacing, [-0.5, 3.0]);
            ui.label(tr!("英字", "Case"));
            let mut capital = style.uppercase;
            if ui.checkbox(&mut capital, tr!("すべて大文字", "All caps")).on_hover_text(capital_note()).changed()
            {
                form.hold("uppercase", json!(capital));
            }
            ui.end_row();
            let strong = style.emphasis.as_ref().and_then(|e| e.font.as_deref());
            form.face(
                ui,
                "emphasis.font",
                tr!("強調フォント", "Emphasis font"),
                strong,
                Some(tr!("自動（斜体）", "Auto (italic)")),
            );
        });
        ui.add_space(4.0);
        let choose = form.choose;
        let was = setting.table(&target);
        let mut change = None;
        if was.is_null() {
            ui.weak(tr!(
                "日本語版のスタイルから自動算出しています。変更した項目のみ英語版で上書きされます",
                "Derived automatically from the Japanese style. Only modified fields override it in the English edition"
            ));
        } else if ui
            .button(tr!("自動算出に戻す", "Reset to auto"))
            .on_hover_text(tr!(
                "このスタイルの英語版上書きを解除し、日本語版からの自動算出に戻します",
                "Clear English overrides for this style and derive it automatically from the Japanese style"
            ))
            .clicked()
        {
            change = Some(setting::Change::Remove { target, was: was.clone() });
        }
        ui.add_space(8.0);
        ui.weak(tr!(
            "文字色・フチ・フキダシ装飾は日本語版と共通です",
            "Text color, outlines, and balloon appearance are shared with the Japanese edition"
        ));
        (change, choose)
    }

    /// 選んだ書体スタイルの設定。フォントのファイルを選ぶなら、その項目を返す
    fn style_form(root: &Path, ui: &mut egui::Ui, state: &mut Settings, setting: &Setting) -> Option<&'static str> {
        // つまみを動かしている途中の値も、見本に出す
        let trial = state.held.as_ref().and_then(|h| setting.trial(&h.target, h.path, h.value.clone()));
        let book = trial.as_ref().unwrap_or(&setting.book);
        let style = &book.styles[&state.style];
        sample(ui, &mut state.sample, root, book, &state.style);
        let mut form = Form { setting, target: style_target(&state.style, None), held: &mut state.held, choose: None };
        let mm = (0.05, "mm");
        section(ui, icons::TEXT_AA, tr!("文字", "Text"));
        grid(ui, "letters", |ui| {
            form.face(ui, "font", tr!("フォント", "Font"), Some(&style.font), None);
            form.number(ui, "size", tr!("サイズ", "Size"), style.size, 4.0..=400.0, (0.5, tr!("級", " Q")));
            form.number(
                ui,
                "line_height",
                tr!("行間", "Line height"),
                style.line_height,
                0.5..=4.0,
                (0.02, tr!("倍", "x")),
            );
            form.percent(ui, "letter_spacing", tr!("字間", "Letter spacing"), style.letter_spacing, [-0.5, 3.0]);
            let mut capital = style.uppercase;
            ui.label(tr!("英字", "Case"));
            if ui.checkbox(&mut capital, tr!("すべて大文字", "All caps")).on_hover_text(capital_note()).changed()
            {
                // `normal` を書いていない英語の作品では、大文字が初めの値
                form.hold("uppercase", json!(capital));
            }
            ui.end_row();
            let same = Some(if book.language == Language::En {
                tr!("自動（斜体）", "Auto (italic)")
            } else {
                tr!("自動（太ゴシック体）", "Auto (bold gothic)")
            });
            let strong = style.emphasis.as_ref().and_then(|e| e.font.as_deref());
            form.face(ui, "emphasis.font", tr!("強調フォント", "Emphasis font"), strong, same);
            let (top, bottom) = match style.color {
                TextColor::Plain(c) => (c, None),
                TextColor::Gradient([a, b]) => (a, Some(b)),
            };
            ui.label(tr!("文字色", "Text color"));
            ui.horizontal(|ui| {
                let held = form.held("color").map(|v| match v {
                    Value::Array(both) => (both.first().and_then(color), both.get(1).and_then(color)),
                    one => (color(one), None),
                });
                let (top, bottom) = held.map_or((top, bottom), |(a, b)| (a.unwrap_or(top), b));
                let Color(mut from) = top;
                let mut to = bottom.map(|c| c.0);
                let mut changed = swatch(ui, &mut from).changed();
                if let Some(to) = &mut to {
                    ui.label("→");
                    changed |= swatch(ui, to).changed();
                }
                let mut two = to.is_some();
                if ui
                    .checkbox(&mut two, tr!("グラデーション", "Gradient"))
                    .on_hover_text(tr!(
                        "上から下へ2色のグラデーションを適用します",
                        "Blend two colors from top to bottom"
                    ))
                    .changed()
                {
                    to = two.then_some(from);
                    changed = true;
                }
                if changed {
                    let from = hex(Color(from));
                    form.hold("color", to.map_or(from.clone(), |to| json!([from, hex(Color(to))])));
                }
            });
            ui.end_row();
        });

        if state.style != NORMAL {
            ui.add_space(4.0);
            ui.label(tr!("自動適用する形状", "Use for shapes")).on_hover_text(tr!(
                "フキダシでスタイルを指定していないとき、ここで選択した形状にこのスタイルを自動適用します",
                "Automatically apply this style to balloons with these shapes unless another style is specified"
            ));
            ui.horizontal_wrapped(|ui| {
                for (shape, name, about) in shape_names() {
                    let on = style.shapes.contains(&shape);
                    let other = Some(book.style_for(shape)).filter(|s| *s != NORMAL && *s != state.style);
                    let pick = ui.add_enabled(other.is_none(), egui::Button::selectable(on, name));
                    let pick = pick.on_hover_text(about);
                    if pick
                        .on_disabled_hover_text(trf!(
                            "{} に割り当て済みです",
                            "Already assigned to {}",
                            other.unwrap_or_default()
                        ))
                        .clicked()
                    {
                        let all = shape_names()
                            .into_iter()
                            .map(|s| s.0)
                            .filter(|s| style.shapes.contains(s) != (*s == shape));
                        let all: Vec<_> = all.map(Shape::name).collect();
                        form.hold("shapes", if all.is_empty() { Value::Null } else { json!(all) });
                    }
                }
            });
        }

        section(ui, icons::TEXT_T, tr!("文字フチ・影", "Text outline and shadow"));
        grid(ui, "outline", |ui| {
            form.number(ui, "outline", tr!("フチの太さ", "Outline"), style.outline, 0.0..=20.0, mm);
            form.color(ui, "outline_color", tr!("フチの色", "Outline color"), style.outline_color);
            form.number(ui, "outer_outline", tr!("外側フチ", "Outer outline"), style.outer_outline, 0.0..=20.0, mm);
            form.color(ui, "outer_outline_color", tr!("外側フチの色", "Outer color"), style.outer_outline_color);
            let paths = ["shadow", "shadow.offset", "shadow.color", "shadow.opacity"];
            form.shadow(ui, paths, tr!("文字の影", "Text shadow"), style.shadow);
        });

        section(ui, icons::CHAT_CIRCLE, tr!("フキダシ装飾", "Balloon appearance"));
        ui.weak(tr!("形状が「文字のみ」の場合は適用されません", "Does not apply to \"Text only\" balloons"));
        grid(ui, "skin", |ui| {
            form.color(ui, "fill_color", tr!("背景色", "Fill color"), style.fill_color);
            form.percent(ui, "fill_opacity", tr!("背景の不透明度", "Fill opacity"), style.fill_opacity, [0.0, 1.0]);
            form.number(ui, "border_width", tr!("枠線の太さ", "Border width"), style.border_width, 0.0..=10.0, mm);
            let page = &book.page;
            let usual = (
                page.balloon_border_color.unwrap_or(page.border_color),
                tr!("作品のフキダシ枠線", "the project's balloon border"),
            );
            form.own_color(ui, "border_color", tr!("枠線の色", "Border color"), style.border_color, usual);
            form.number(
                ui,
                "double_border",
                tr!("二重線の間隔", "Double border gap"),
                style.double_border,
                0.0..=10.0,
                mm,
            );
            form.number(
                ui,
                "corner_radius",
                tr!("角丸の半径（四角）", "Corner radius (box)"),
                style.corner_radius,
                0.0..=100.0,
                (0.2, "mm"),
            );
            ui.label(tr!("内側余白（四角）", "Padding (box)"));
            let mut own = style.padding.is_some();
            if ui
                .checkbox(&mut own, tr!("手動指定", "Custom"))
                .on_hover_text(tr!(
                    "オフの場合は文字サイズから自動計算されます",
                    "Calculated automatically from text size when off"
                ))
                .changed()
            {
                form.hold("padding", if own { json!([4, 3]) } else { Value::Null });
            }
            ui.end_row();
            if let Some(padding) = style.padding {
                form.pair(ui, "padding", "", padding, (0.0..=100.0, 0.1), [tr!("横", "H"), tr!("縦", "V")]);
            }
            let paths = ["balloon_shadow", "balloon_shadow.offset", "balloon_shadow.color", "balloon_shadow.opacity"];
            form.shadow(ui, paths, tr!("フキダシの影", "Balloon shadow"), style.balloon_shadow);
        });

        ui.add_space(8.0);
        if book.language == Language::En {
            return form.choose;
        }
        section(ui, icons::TRANSLATE, tr!("混植（漢字・かな）", "Mixed fonts (kanji, kana)"));
        ui.weak(tr!(
            "漢字とかなで個別にフォントやサイズを調整できます",
            "Configure font and size separately for kanji and kana"
        ));
        grid(ui, "parts", |ui| {
            let part =
                |p: &Option<FacePart>| p.as_ref().map_or((None, 1.0, 0.0), |p| (p.font.clone(), p.scale, p.shift));
            let same = Some(tr!("基本フォントと同じ", "Same as main font"));
            let (font, scale, _) = part(&style.kanji);
            form.face(ui, "kanji.font", tr!("漢字フォント", "Kanji font"), font.as_deref(), same);
            form.percent(ui, "kanji.scale", tr!("漢字サイズ", "Kanji size"), scale, [0.2, 3.0]);
            let (font, scale, shift) = part(&style.kana);
            form.face(ui, "kana.font", tr!("かなフォント", "Kana font"), font.as_deref(), same);
            form.percent(ui, "kana.scale", tr!("かなサイズ", "Kana size"), scale, [0.2, 3.0]);
            form.percent(ui, "kana.shift", tr!("かなの横補正", "Kana shift"), shift, [-0.5, 0.5]);
        });
        ui.add_space(8.0);
        form.choose
    }
}

/// 名前を書く1行。書き終えたら `true`
pub(super) fn line(
    ui: &mut egui::Ui,
    name: &str,
    typed: &mut Option<String>,
    now: &str,
    hint: &str,
    ime: &mut Ime,
) -> bool {
    let id = egui::Id::unique(("name of the work", name));
    let mut text = typed.clone().unwrap_or_else(|| now.to_owned());
    let field = egui::TextEdit::singleline(&mut text).id(id).desired_width(f32::INFINITY).event_filter(FILTER);
    let field = ui.add(field.hint_text(hint));
    if field.changed() {
        *typed = Some(text);
    }
    ime.keep_undo(ui.ctx(), id);
    field.lost_focus()
}

/// `komagumi.toml` に書いていない `normal` を写すときの中身
fn usual_style(language: Language) -> Map<String, Value> {
    let written = match language {
        Language::Ja => json!({ "font": "antique", "size": 20 }),
        Language::En => json!({ "font": "comic", "size": 14, "line_height": 1.15, "uppercase": true }),
    };
    if let Value::Object(written) = written { written } else { Map::new() }
}

/// 書体スタイルの見本を出す
fn sample(
    ui: &mut egui::Ui,
    drawn: &mut Option<(String, egui::TextureHandle)>,
    root: &Path,
    book: &manuscript::Book,
    name: &str,
) {
    let page = &book.page;
    let key = (&book.styles[name], page.border_color, page.balloon_border_color, book.language);
    let key = format!("{name} {key:?}");
    if drawn.as_ref().is_none_or(|d| d.0 != key) {
        *drawn = draw_sample(root, book, name).map(|image| (key, texture(ui.ctx(), "sample", &image)));
    }
    if let Some((_, texture)) = drawn {
        ui.add_space(4.0);
        ui.add(egui::Image::new(&*texture).max_width(ui.available_width()).corner_radius(6.0));
    }
}

/// 楕円、四角、文字だけの見本を、ページと同じ計算で描く
fn draw_sample(root: &Path, book: &manuscript::Book, name: &str) -> Option<Rendered> {
    /// 見本の大きさ（mm）と、それに合う文字の大きさ（級）
    const SIZE: [f32; 2] = [72.0, 34.0];
    const USUAL: f32 = 20.0;
    const DPI: f32 = 200.0;
    // 見本の文字は訳さないので、初めからその言葉の作品として描く
    let mut book = manuscript::Book { original: None, ..book.clone() };
    // 大きい文字では、紙も大きくして縮める
    let k = (book.styles[name].size / USUAL).max(1.0);
    book.page = manuscript::PageSetup {
        size: SIZE.map(|v| v * k),
        bleed: 0.0,
        margin: Margin { top: 0.0, bottom: 0.0, left: 0.0, right: 0.0 },
        // 白いフチやフキダシが見える色
        background_color: Color([176, 190, 205]),
        page_number: None,
        border_color: book.page.border_color,
        balloon_border_color: book.page.balloon_border_color,
        ..Default::default()
    };
    let name = serde_json::to_string(name).ok()?;
    let balloon = |id: &str, at: [f32; 2], shape: &str, text: &str| {
        format!(
            "[[balloon]]\nid = \"{id}\"\npanel = \"page\"\nat = {at:?}\nstyle = {name}\nshape = \"{shape}\"\n\
             wrap = 0\ntext = \"{text}\"\n"
        )
    };
    let [speech, caption, sound] = match book.language {
        // 訳さない：作品の言語に合わせた見本
        Language::Ja => ["漢字と\\nかな", "語り", "ドン!"],
        // 横書きなので、左から並べる
        Language::En => ["Hi, **Mia!**", "Later...", "BOOM!"],
    };
    let places = if book.language == Language::En { [0.2, 0.52, 0.82] } else { [0.8, 0.48, 0.2] };
    let source = "schema = 1\n".to_owned()
        + &balloon("b1", [places[0], 0.5], "ellipse", speech)
        + &balloon("b2", [places[1], 0.5], "box", caption)
        + &balloon("b3", [places[2], 0.5], "none", sound);
    let project = Project { root: root.into(), book };
    let scene = compose(&project, &project.parse_page(1, &source).ok()?).ok()?;
    render(&scene, Options { dpi: DPI / k, area: Area::Trim }).ok()
}
