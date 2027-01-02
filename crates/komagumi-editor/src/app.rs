//! 画面。左にページの一覧、中央にページ、右に選んだもの、下に検査結果を出す。

mod about;
mod art;
mod balloons;
mod borders;
mod chase;
mod cutting;
mod edition;
mod faces;
mod facing;
mod group;
mod lines;
mod nudge;
mod output;
mod pages;
mod parts;
mod past;
mod pour;
mod protect;
mod setup;
mod shapes;
mod sheet;
mod source;
mod spread;
mod tongue;
mod tools;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{
    self, Color32, CursorIcon, DragPanButtons, Event, Key, Modifiers, PointerButton, Pos2, Rect, RichText,
    ViewportCommand, emath::TSTransform, pos2, vec2,
};
use komagumi_core::activity::Activity;
use komagumi_core::adjust::{Drag, Grip, Hold, Sheet};
use komagumi_core::compose::Guides;
use komagumi_core::diagnostic::{Rule, Severity};
use komagumi_core::edit::Edit;
use komagumi_core::history::{self, Neighbors, Step, Target};
use komagumi_core::layout::{Border, Line, Place};
use komagumi_core::manuscript::{BOOK_FILE, Language};
use komagumi_core::{Diagnostic, Page, Project, tr, trf};
use komagumi_render::Rendered;
use komagumi_render::export::record_fonts;

use crate::editing::{Editing, Problem, Synced};
use crate::fixing;
use crate::ime::{FILTER, Ime};
use crate::loader::{Book, Change, Draft, Kind, Mark, PageView, Picture, Update};
use crate::look::{self, PICKED, button, icon, icons, primary, tool};
use crate::making;
use crate::moving::{self, Moving};
use crate::worker::{Request, Worker};
pub use about::version;
use parts::Act;
pub use tongue::Tongue;

const ERROR: Color32 = Color32::from_rgb(200, 40, 40);
const WARNING: Color32 = Color32::from_rgb(170, 110, 0);
const CHANGED: Color32 = Color32::from_rgb(230, 120, 0);
/// 読む順の番号の地の色
const NUMBER: Color32 = Color32::from_rgb(120, 60, 170);
/// 検査結果の重さごとの、色と印と名前
fn kinds() -> [(Severity, Color32, &'static str, &'static str); 2] {
    [
        (Severity::Error, ERROR, icons::X_CIRCLE, tr!("エラー", "Errors")),
        (Severity::Warning, WARNING, icons::WARNING, tr!("警告", "Warnings")),
    ]
}
const DONE: Color32 = Color32::from_rgb(30, 120, 60);
/// 初めから重ねる、確認用の表示。描く内容は、絵がまだないコマにしか出ない
const GUIDES: Guides = Guides { ids: false, grid: false, safe: false, art: true };

/// 一覧の幅の、初めの値と範囲
const LIST: f32 = 136.0;
const LIST_RANGE: [f32; 2] = [100.0, 420.0];
/// 一覧の絵の右に空ける、スクロールバーのぶん
const BAR: f32 = 14.0;
/// ページの周りの余白（mm）
const MARGIN: f32 = 4.0;
/// 大きい絵の解像度の範囲と刻み。拡大の途中で何度も描き直さないよう、粗く刻む
const DPI: [f32; 2] = [75.0, 400.0];
const DPI_STEP: f32 = 25.0;
/// コマの境界をつかめる近さと、しっぽの先の印の大きさ（画面上の長さ）
const REACH: f32 = 5.0;
/// これより短い動きは、クリックとみなす（画面上の長さ）
const SHAKE: f32 = 4.0;
/// フキダシを動かすとき、近くの線に吸い付く近さ（画面のピクセル）
const STICK: f32 = 6.0;
/// 吸い付いた線の色
const STUCK: Color32 = Color32::from_rgb(224, 48, 128);
/// つまみで選べる、絵の拡大率の上限
const MAX_ZOOM: f32 = 4.0;

#[derive(Default)]
pub struct App {
    work: Option<Work>,
    /// 新しく作っている作品
    making: Option<Making>,
    ime: Ime,
    /// 画面の言葉の選び方
    pub tongue: Tongue,
    /// 初期画面に並べるアプリアイコン
    brand: Option<egui::TextureHandle>,
}

/// 新しい作品の名前と場所
struct Making {
    title: String,
    language: Language,
    place: PathBuf,
    problem: Option<String>,
}

/// 開いている作品
struct Work {
    root: PathBuf,
    /// 見ている版。もとの作品なら空
    edition: Option<Language>,
    worker: Worker,
    book: Option<Book>,
    pages: BTreeMap<u32, PageState>,
    selected: u32,
    /// 見ているページと、並べて見ている向かいのページの、大きい絵
    pictures: BTreeMap<u32, egui::TextureHandle>,
    /// 最後に頼んだ大きい絵
    wanted: Option<(u32, Option<u32>, f32, Guides)>,
    /// 向かいのページを並べて見る
    paired: bool,
    /// ページか検査結果で選んだもの（ページと対象）
    picked: Option<(u32, String)>,
    /// まとめて選んだフキダシ（ページとID）。`picked` や `editing` と同時には選ばない
    group: (u32, Vec<String>),
    /// 囲んで選ぶときの、初めの位置（ページ上）
    band: Option<[f32; 2]>,
    /// 動かしているものが吸い付いている線
    stuck: Vec<Line>,
    /// 選んだコマの境界（ページとどの境界か）。`picked` と同時には選ばない
    edge: Option<(u32, Place)>,
    /// 中央に見えている範囲（ページ上のmm）
    visible: Rect,
    /// ページ上のmmから、画面上の位置への変換
    view: TSTransform,
    /// ページ全体が入る大きさにするか
    fit: bool,
    /// 一覧を、選んだページまで動かす
    reveal: bool,
    /// 一覧の並び具合。選んだページを動かさないために覚えておく
    shelf: pages::Shelf,
    /// 書いているセリフ
    editing: Option<Editing>,
    /// 次に描くときに、セリフの欄を選ぶ
    focus: bool,
    moving: Option<Moving>,
    /// ページを押したときに、セリフを打っていたフキダシ
    typing: Option<String>,
    /// 矢印キーで動かしている途中
    nudge: Option<nudge::Nudge>,
    /// 最後に押したとき、何かをつかんだか。離すまで、画面は動かさない
    grabbed: bool,
    /// 絵に入れてもらった、まだ保存していない変更
    drafted: Option<Draft>,
    /// 変換が終わったら保存する
    save_later: bool,
    neighbors: Neighbors,
    /// 選んだ直し方。書きかけを保存したときは、検査し直すまで待つ
    fixing: Option<(u32, Edit)>,
    /// 右の欄で決めたこと。書きかけを保存したときは、読み直すまで待つ
    pending: Option<(u32, Act)>,
    /// 足したもの（ページとID）。読み込まれたら選ぶ
    pick_later: Option<(u32, Vec<String>)>,
    /// 次に欄を選ぶとき、セリフを全部選ぶ
    select_all: bool,
    /// 選んだ検査結果が見えるところまで動かす
    show_result: bool,
    /// ページの並びの、戻せる変更
    order: Neighbors,
    /// 右の欄に出している、作品全体の設定
    settings: Option<setup::Settings>,
    /// 作品全体の設定の、戻せる変更
    book_steps: Neighbors,
    /// AIがしている操作
    activity: Option<Activity>,
    chase: chase::Chase,
    /// 上の帯を、窓の幅に合わせてどれだけ詰めているか
    tight: tools::Tight,
    /// 元に戻せなかった理由など
    notice: Option<String>,
    /// できたことの知らせ
    told: Option<String>,
    /// 書き出しの窓。開いていなければ空
    exporting: Option<output::Progress>,
    /// 書き出し方
    choice: output::Choice,
    /// 保存できないまま閉じようとした
    closing: bool,
    /// 検査結果をたたんでいる
    folded: bool,
    /// 印刷するときだけの注意も出す
    printing: bool,
    /// 右クリックした所（ページ上の位置）
    aim: [f32; 2],
    /// 隠したくない範囲を、次のドラッグで囲むコマ
    framing: Option<String>,
    /// 線を引いて、コマを切っている
    cutting: Option<cutting::Cutting>,
    /// コマ割りのひな形の窓を開いている
    choosing: bool,
    /// 書きかけの、範囲の名前
    label: Option<faces::Label>,
    /// 書きかけの、新しい名前（ID）
    renaming: Option<balloons::Renaming>,
    /// 書きかけの、話の名前とそのページ
    chapter: Option<(u32, String)>,
    /// 書きかけの、コマに描く内容
    art: Option<art::Written>,
    /// 大きい絵に重ねる、確認用の表示
    guides: Guides,
    /// 読む順の番号を、ページに重ねる
    numbered: bool,
    /// 履歴の窓
    past: Option<past::Past>,
    /// 全部のページを並べた窓
    spread: Option<spread::Spread>,
    /// 原稿を直接書く窓
    source: Option<source::Source>,
    /// 全ページのセリフの窓
    lines: Option<lines::Lines>,
    /// 何ページもまとめて書き換えたもの。まとめて元に戻せる
    batch: Option<lines::Batch>,
}

#[derive(Default)]
struct PageState {
    size: [f32; 2],
    thumb: Option<egui::TextureHandle>,
    marks: Vec<Mark>,
    /// 前に見たときから変わった場所
    changes: Vec<Change>,
    /// 変わってから、まだ見ていない
    unseen: bool,
    /// 原稿を読めず、前の絵を出している
    stale: bool,
    diagnostics: Vec<Diagnostic>,
    /// 検査した原稿の版
    version: String,
    /// 検査する前に受け取っていた、最後の頼みの番号
    seen: u64,
    /// 最後にファイルを書き換えたときの頼みの番号。これより前に読んだ結果は、もう古い
    since: u64,
    /// 絵のとおりの配置と、ファイルにあるとおりの原稿
    placed: Option<(Sheet, Page)>,
}

impl PageState {
    /// 最後に書き換えたあとで読み直してあるか
    fn fresh(&self) -> bool {
        self.seen >= self.since
    }

    fn count(&self, severity: Severity) -> usize {
        self.diagnostics.iter().filter(|d| d.severity == severity).count()
    }

    /// 検査結果の対象がある場所
    fn rect_of(&self, target: &str) -> Option<[f32; 4]> {
        self.marks.iter().find(|m| m.target == target).map(|m| m.rect)
    }
}

impl App {
    /// eguiに渡す前の入力を受け取る
    pub fn receive_input(&mut self, events: &mut Vec<Event>) {
        self.ime.receive(events);
    }

    pub fn open(&mut self, path: &Path, ctx: &egui::Context) {
        if self.work.as_mut().is_some_and(|w| w.source_dirty() || !w.leave(ctx)) {
            return;
        }
        let root = root_of(path);
        let follow = self.work.as_ref().is_none_or(|w| w.chase.on);
        let paired = self.work.as_ref().is_some_and(|w| w.paired);
        let ctx = ctx.clone();
        let worker = Worker::new(root.clone(), move || ctx.request_repaint());
        self.work = Some(Work {
            root,
            edition: None,
            worker,
            book: None,
            pages: BTreeMap::new(),
            selected: 0,
            pictures: BTreeMap::new(),
            wanted: None,
            paired,
            picked: None,
            group: (0, vec![]),
            band: None,
            stuck: vec![],
            edge: None,
            visible: Rect::ZERO,
            view: TSTransform::IDENTITY,
            fit: true,
            reveal: false,
            shelf: pages::Shelf::default(),
            editing: None,
            focus: false,
            moving: None,
            typing: None,
            nudge: None,
            grabbed: false,
            drafted: None,
            save_later: false,
            neighbors: Neighbors::default(),
            fixing: None,
            pending: None,
            pick_later: None,
            select_all: false,
            show_result: false,
            order: Neighbors::default(),
            settings: None,
            book_steps: Neighbors::default(),
            activity: None,
            chase: chase::Chase::new(follow),
            tight: tools::Tight::default(),
            notice: None,
            told: None,
            exporting: None,
            choice: output::Choice::default(),
            closing: false,
            folded: false,
            printing: false,
            aim: [0.0; 2],
            framing: None,
            cutting: None,
            choosing: false,
            label: None,
            renaming: None,
            chapter: None,
            art: None,
            guides: GUIDES,
            numbered: false,
            past: None,
            spread: None,
            source: None,
            lines: None,
            batch: None,
        });
    }

    /// `window` は、フォルダを選ぶ窓を重ねる相手
    pub fn show(&mut self, ui: &mut egui::Ui, window: Option<&eframe::Frame>) {
        let mut dropped: Vec<_> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        if self.making.is_some() || self.work.as_ref().is_some_and(Work::covered) {
            dropped.clear();
        }
        if let Some(work) = self.work.as_mut().filter(|_| dropped.iter().any(|f| making::is_image(f))) {
            work.take_images(ui.ctx(), &std::mem::take(&mut dropped));
        }
        let mut open = dropped.into_iter().next();
        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if button(ui, icons::FILE_PLUS, tr!("新規作成…", "New...")).clicked() {
                    self.ask_new();
                }
                if button(ui, icons::FOLDER_OPEN, tr!("開く…", "Open...")).clicked() {
                    open = self.ask_folder(window).or(open.take());
                }
                if let Some(work) = &mut self.work {
                    work.bar(ui);
                }
            });
            ui.add_space(4.0);
        });
        if let Some(path) = open {
            self.open(&path, ui.ctx());
        }
        match &mut self.work {
            Some(work) => {
                let covered = self.making.is_some() || work.covered();
                work.show(ui, &mut self.ime, &mut self.tongue, window, covered);
                work.show_export(ui.ctx(), window);
                work.show_past(ui.ctx());
                work.show_spread(ui.ctx());
                work.show_templates(ui.ctx());
                work.show_source(ui.ctx(), &mut self.ime, window);
                work.show_lines(ui.ctx(), &mut self.ime);
                work.close(ui.ctx());
            }
            None => {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space((ui.available_height() * 0.28).max(20.0));
                        let brand = self.brand.get_or_insert_with(|| {
                            ui.ctx().load_texture("komagumi-icon", look::app_icon_image(), egui::TextureOptions::LINEAR)
                        });
                        ui.add(egui::Image::new((brand.id(), vec2(72.0, 72.0))));
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new(tr!(
                                "作品フォルダをここにドラッグ＆ドロップしてください",
                                "Drop a project folder here"
                            ))
                            .size(20.0),
                        );
                        ui.add_space(12.0);
                        ui.label(tr!(
                            "初めての場合は新しい作品を作成してください",
                            "New here? Start by creating a project"
                        ));
                        ui.add_space(4.0);
                        if ui.add(primary(icons::FILE_PLUS, tr!("新しい作品を作成", "Create new project"))).clicked()
                        {
                            self.ask_new();
                        }
                        ui.add_space(24.0);
                        ui.menu_button((icon(icons::GLOBE), tongue::heading()), |ui| {
                            // 保存できなくても、今の画面は変わっている
                            _ = self.tongue.menu(ui);
                        });
                        ui.add_space(12.0);
                        about::version_line(ui);
                    });
                });
            }
        }
        self.make(ui.ctx(), window);
        self.ime.watch_focus(ui.ctx());
    }

    fn ask_new(&mut self) {
        let near = self.work.as_ref().and_then(|w| w.root.parent().map(Path::to_owned));
        self.making = Some(Making {
            title: String::new(),
            language: if komagumi_core::locale::english() { Language::En } else { Language::Ja },
            place: near.unwrap_or_else(home),
            problem: None,
        });
    }

    fn ask_folder(&self, window: Option<&eframe::Frame>) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new().set_title(tr!("作品フォルダを選択", "Choose project folder"));
        if let Some(window) = window {
            dialog = dialog.set_parent(window);
        }
        if let Some(near) = self.work.as_ref().and_then(|w| w.root.parent()) {
            dialog = dialog.set_directory(near);
        }
        dialog.pick_folder()
    }

    /// 新しい作品の名前と場所を聞く窓
    fn make(&mut self, ctx: &egui::Context, window: Option<&eframe::Frame>) {
        let Some(making) = &mut self.making else { return };
        let (mut create, mut cancel) = (false, false);
        let shown = egui::Modal::new(egui::Id::unique("new work")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new(tr!("新しい作品を作成", "Create new project")).strong().size(18.0));
            ui.add_space(8.0);
            ui.label(tr!("作品名", "Title"));
            let id = title_field();
            let field =
                egui::TextEdit::singleline(&mut making.title).id(id).desired_width(f32::INFINITY).event_filter(FILTER);
            let field = ui.add(field);
            if making.title.is_empty() && making.problem.is_none() && ctx.memory(|m| m.focused().is_none()) {
                field.request_focus();
            }
            self.ime.keep_undo(ctx, id);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(tr!("言語", "Language"));
                for language in Language::ALL {
                    let (name, about) = look::language(language);
                    ui.selectable_value(&mut making.language, language, name).on_hover_text(about);
                }
            });
            ui.add_space(6.0);
            ui.label(tr!("保存先フォルダ", "Save in"));
            ui.horizontal(|ui| {
                if ui.button(tr!("変更…", "Change...")).clicked() {
                    let mut dialog = rfd::FileDialog::new()
                        .set_title(tr!("保存先フォルダを選択", "Choose destination folder"))
                        .set_directory(&making.place);
                    if let Some(window) = window {
                        dialog = dialog.set_parent(window);
                    }
                    if let Some(place) = dialog.pick_folder() {
                        making.place = place;
                    }
                }
                ui.add(egui::Label::new(making.place.display().to_string()).truncate());
            });
            ui.weak(tr!(
                "このフォルダ内に作品名のサブフォルダが作成されます",
                "A subfolder named after the title will be created here"
            ));
            if let Some(problem) = &making.problem {
                ui.colored_label(ERROR, problem);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                create = ui.add(primary(icons::CHECK_CIRCLE, tr!("作成", "Create"))).clicked();
                cancel = ui.button(tr!("キャンセル", "Cancel")).clicked();
            });
        });
        if create {
            match making::create(&making.place, &making.title, making.language) {
                Ok(root) => {
                    self.making = None;
                    self.open(&root, ctx);
                }
                Err(e) => making.problem = Some(e),
            }
        } else if cancel
            // 窓の外を押しただけでは、書いた名前を消さない
            || (shown.should_close() && !shown.backdrop_response.clicked() && !self.ime.converting())
        {
            self.making = None;
        }
    }

    /// 窓や欄を、名前で開く（動作の確認用）
    pub fn set_up(&mut self, ctx: &egui::Context, name: &str) {
        let Some(work) = &mut self.work else { return };
        match name {
            "history" => work.open_past(),
            "spread" => work.open_spread(ctx),
            "templates" => work.choosing = true,
            "facing" => work.pair(true),
            "english" => _ = work.switch(ctx, Some(Language::En)),
            "source" => work.open_source(ctx),
            "lines" => work.open_lines(ctx),
            "guides" => (work.guides, work.numbered) = (Guides { ids: true, grid: true, safe: true, art: true }, true),
            _ => work.open_settings(ctx, name.strip_prefix("styles.")),
        }
    }

    /// 検査結果を押したときと同じように選ぶ（動作の確認用）
    pub fn pick(&mut self, ctx: &egui::Context, page: u32, target: &str) {
        if let Some(work) = &mut self.work {
            work.pick_result(ctx, page, target.to_owned());
        }
    }

    /// 開いたページの絵が全部届いたか
    pub fn ready(&self) -> bool {
        self.work.as_ref().is_none_or(|w| {
            let settled = |b: &Book| b.pages.iter().all(|n| w.pages.contains_key(n));
            w.book.as_ref().is_some_and(settled) && (w.pages.is_empty() || !w.pictures.is_empty())
        })
    }
}

fn title_field() -> egui::Id {
    egui::Id::unique("title of a new work")
}

/// 新しい作品を作る場所の、初めの候補
fn home() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    let documents = home.join("Documents");
    if documents.is_dir() { documents } else { home }
}

/// フォルダの中のファイルやページを渡されたときも、作品のフォルダを探す
fn root_of(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    path.ancestors().find(|p| p.join(BOOK_FILE).exists()).unwrap_or(&path).to_owned()
}

impl Work {
    /// 作品の言葉
    fn language(&self) -> Language {
        self.book.as_ref().map(|b| b.language).unwrap_or_default()
    }

    /// 手前に窓が出ていて、後ろのページに触れないか
    fn covered(&self) -> bool {
        self.exporting.is_some()
            || self.spread.is_some()
            || self.source.is_some()
            || self.choosing
            || self.lines.is_some()
    }

    /// `covered` は、手前に別の窓が出ていて、触れないとき
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        ime: &mut Ime,
        tongue: &mut Tongue,
        window: Option<&eframe::Frame>,
        covered: bool,
    ) {
        self.receive(ui.ctx());
        if !covered {
            self.keys(ui, ime);
        }
        self.follow_nudge(ui);
        // AIに頼もうと別のアプリへ移ったときに、今のセリフがファイルに入っているようにする
        self.save_later |= ui.input(|i| i.events.contains(&Event::WindowFocused(false)));
        if self.save_later && !ime.converting() {
            self.save_later = false;
            self.save(ui.ctx());
        }
        self.chase(ui, covered || ime.converting());
        if let Some(error) = self.book.as_ref().and_then(|b| b.error.as_ref()) {
            egui::Panel::top("error").show(ui, |ui| {
                ui.colored_label(ERROR, error);
            });
        }
        egui::Panel::left("pages")
            .resizable(true)
            .default_size(LIST)
            .size_range(LIST_RANGE[0]..=LIST_RANGE[1])
            .show(ui, |ui| self.list(ui));
        self.drop_hold(ui.ctx());
        // ページの上や検査結果で何かを選んだら、そちらを出す
        if self.settings.is_some() && (self.picked.is_some() || self.edge.is_some() || !self.group().is_empty()) {
            self.close_settings();
        }
        egui::Panel::right("text").resizable(true).default_size(280.0).show(ui, |ui| {
            let setting = self.settings.is_some();
            // 設定と、選んだものの欄で、スクロールの位置を分ける
            egui::ScrollArea::vertical()
                .id_salt(setting)
                .auto_shrink(false)
                .show(ui, |ui| if setting { self.setup(ui, ime, tongue, window) } else { self.words(ui, ime, window) });
        });
        if self.folded {
            egui::Panel::bottom("check-folded").resizable(false).show(ui, |ui| self.results_bar(ui));
        } else {
            egui::Panel::bottom("check").resizable(true).default_size(140.0).show(ui, |ui| self.results(ui));
        }
        egui::Panel::top("tools").show(ui, |ui| {
            ui.add_space(2.0);
            self.tools(ui, window);
            ui.add_space(2.0);
        });
        let space = egui::CentralPanel::default()
            .show(ui, |ui| {
                let space = ui.available_rect_before_wrap();
                self.page(ui, covered, window);
                space
            })
            .inner;
        self.messages(ui.ctx(), space);
        self.draft();
    }

    /// まだ保存していない変更を、絵に入れてもらう
    fn draft(&mut self) {
        let writing = self.editing.as_ref().filter(|e| e.dirty()).map(|e| {
            let values = [("text".to_owned(), e.text.as_str().into())].into_iter().collect();
            (e.page, vec![Edit::Set { target: e.id.clone(), values }])
        });
        let moving = self.moving.as_ref().and_then(|m| Some((m.page, m.trial()?.to_vec())));
        let mut draft: Option<Draft> = None;
        for (page, edits) in [moving, writing].into_iter().flatten() {
            let draft = draft.get_or_insert(Draft { page, edits: vec![] });
            if draft.page == page {
                draft.edits.extend(edits);
            }
        }
        if self.drafted != draft {
            self.worker.tell(Request::Draft(draft.clone()));
            self.drafted = draft;
        }
    }

    fn receive(&mut self, ctx: &egui::Context) {
        let updates: Vec<_> = self.worker.updates().collect();
        for update in updates {
            match update {
                Update::Book(book) => {
                    self.pages.retain(|n, _| book.pages.contains(n));
                    if !book.pages.contains(&self.selected) {
                        // 消えたページの近くへ移る
                        let near = book.pages.iter().min_by_key(|n| n.abs_diff(self.selected));
                        self.go(near.copied().unwrap_or_default());
                    }
                    self.book = Some(*book);
                }
                Update::Page(page) => {
                    self.receive_page(ctx, *page);
                    self.fix_now();
                    self.act_now();
                    self.pick_added(ctx);
                }
                Update::Picture(picture) => self.receive_picture(ctx, &picture),
                Update::History(page, neighbors) => {
                    if page == self.selected {
                        self.neighbors = neighbors;
                    }
                }
                Update::Order(order) => self.order = order,
                Update::Setting(steps) => self.book_steps = steps,
                Update::Activity(activity) => {
                    self.chase.notice(activity.as_ref());
                    self.activity = activity;
                }
            }
        }
    }

    fn receive_page(&mut self, ctx: &egui::Context, page: PageView) {
        let shown = page.number == self.selected || self.beside().is_some_and(|b| b.0 == page.number);
        let state = self.pages.entry(page.number).or_default();
        state.diagnostics = page.diagnostics;
        state.version = page.version;
        state.seen = page.seen;
        state.stale = page.drawn.is_none();
        let fresh = state.fresh();
        if fresh && self.moving.as_ref().is_some_and(|m| m.saved && m.page == page.number) {
            self.moving = None;
        }
        let Some(drawn) = page.drawn else { return };
        state.size = drawn.size;
        state.marks = drawn.marks;
        state.placed = Some((drawn.sheet, drawn.page));
        // 見た目の変わらない書き換えでは、前の強調を残す
        if !drawn.changes.is_empty() {
            state.changes = drawn.changes;
            state.unseen = !shown;
        }
        if let Some(thumb) = &drawn.thumb {
            state.thumb = Some(texture(ctx, "thumb", thumb));
        }
        if let Some(picture) = drawn.picture {
            self.receive_picture(ctx, &picture);
        }
        if fresh {
            self.sync(ctx, page.number);
        }
    }

    fn receive_picture(&mut self, ctx: &egui::Context, picture: &Picture) {
        self.pictures.insert(picture.page, texture(ctx, "page", &picture.image));
        self.trim_pictures();
    }

    /// 書いているセリフを、読み直したファイルに合わせる
    fn sync(&mut self, ctx: &egui::Context, page: u32) {
        let Some(editing) = self.editing.as_mut().filter(|e| e.page == page) else { return };
        let marks = &self.pages[&page].marks;
        let file = marks.iter().find(|m| m.balloon() == Some(&editing.id)).and_then(|m| m.text.as_deref());
        match editing.sync(file) {
            Synced::Same => {}
            Synced::Replaced => forget_typing(ctx, editing),
            Synced::Closed => {
                self.editing = None;
                self.picked = None;
            }
        }
    }

    /// フキダシを選んで、セリフを書けるようにする
    fn edit(&mut self, ctx: &egui::Context, page: u32, target: &str) {
        if self.locked(page) {
            return;
        }
        let find = |w: &Self| w.pages.get(&page)?.marks.iter().find(|m| m.target == target).cloned();
        let Some(id) = find(self).and_then(|m| m.balloon().map(str::to_owned)) else { return };
        self.focus = true;
        if self.editing.as_ref().is_some_and(|e| e.page == page && e.id == id) {
            return;
        }
        if !self.leave(ctx) {
            return;
        }
        let Some(text) = find(self).and_then(|m| m.text) else { return };
        let editing = Editing::new(page, id, text);
        forget_typing(ctx, &editing);
        self.editing = Some(editing);
        self.picked = Some((page, target.to_owned()));
    }

    /// 保存する。保存できず、決めてもらうことが残ったら `false`
    fn save(&mut self, ctx: &egui::Context) -> bool {
        self.end_nudge();
        self.save_title();
        self.save_label();
        self.save_chapter();
        self.save_art();
        let Some(editing) = &mut self.editing else { return true };
        if !editing.dirty() && editing.problem.is_none() {
            return true;
        }
        if editing.save(&self.root, self.edition).is_err() {
            return false;
        }
        self.closing = false;
        forget_typing(ctx, editing);
        // 読み直すまでの間に選び直しても、保存したセリフから始められるようにする
        let state = self.pages.get_mut(&editing.page);
        if let Some(mark) = state.and_then(|s| s.marks.iter_mut().find(|m| m.balloon() == Some(&editing.id))) {
            mark.text = Some(editing.text.clone());
        }
        let page = editing.page;
        self.rescan(page);
        true
    }

    /// ページを書き換えたあとに呼ぶ
    fn rescan(&mut self, page: u32) {
        self.drafted = None;
        self.worker.tell(Request::Draft(None));
        let since = self.worker.tell(Request::Rescan(page));
        if let Some(state) = self.pages.get_mut(&page) {
            state.since = since;
        }
    }

    /// 選んでいるもののID。見ているページのものだけ
    fn picked_id(&self) -> Option<&str> {
        let (_, target) = self.picked.as_ref().filter(|p| p.0 == self.selected)?;
        target.rsplit('/').next()
    }

    /// 画面で決めた変更を保存する。`base` は、決めたときに見えていた原稿
    fn put(&mut self, page: u32, base: &Page, edits: Vec<Edit>) -> bool {
        let done = moving::save((&self.root, self.edition), page, base, &edits);
        // 自分で変えたものを、変わった場所として強調しないようにする
        self.worker.tell(Request::Draft(Some(Draft { page, edits })));
        self.rescan(page);
        match done {
            Ok(saved) => {
                self.notice = None;
                if let Some((_, page)) = self.pages.get_mut(&page).and_then(|s| s.placed.as_mut()) {
                    *page = saved;
                }
                true
            }
            Err(reason) => {
                self.notice = Some(reason);
                false
            }
        }
    }

    /// 押したところに動かせるものがあれば、つかむ
    fn press(&mut self, ui: &egui::Ui, space: Rect) {
        let (pressed, primary) = ui.input(|i| (i.pointer.any_pressed(), i.pointer.primary_pressed()));
        let Some(pos) = ui.input(|i| i.pointer.interact_pos()).filter(|_| pressed) else { return };
        self.typing =
            self.editing.as_ref().filter(|e| ui.ctx().memory(|m| m.has_focus(field(e)))).map(|e| e.id.clone());
        self.end_nudge();
        self.grabbed = false;
        // 開いている選択肢や、重ねたお知らせの下にあるものを、つかまない
        let over = ui.ctx().layer_id_at(pos).is_some_and(|l| l.order != egui::Order::Background);
        if !over && space.contains(pos) && (primary || ui.input(|i| i.pointer.secondary_pressed())) {
            self.cross(ui.ctx(), pos);
        }
        if over || !primary || egui::Popup::is_any_open(ui.ctx()) {
            return;
        }
        let Some(state) = self.pages.get(&self.selected).filter(|s| space.contains(pos) && !s.stale) else { return };
        if !state.fresh() {
            // 前の変更を読み直すまでの一瞬は、画面も動かさずに待つ
            self.grabbed = true;
            return;
        }
        if self.locked(self.selected) {
            return;
        }
        let Some((sheet, base)) = &state.placed else { return };
        let from = on_page(self.view, pos);
        let (sheet, base) = (sheet.clone(), base.clone());
        if self.press_blade(from) {
            self.grabbed = true;
            return;
        }
        if ui.input(|i| i.modifiers.shift) && self.framing().is_none() {
            // 囲んで選ぶ。動かさずに離したら、押したものを足すか外す
            self.band = Some(from);
            self.grabbed = true;
            return;
        }
        let group = self.group();
        let grip = match self.framing() {
            Some(id) => sheet.on_picture(id, from).then(|| Grip::NewFace(id.to_owned())),
            None => sheet.grab(from, REACH / self.view.scaling, self.picked_id(), self.place().as_ref()),
        };
        let Some(grip) = grip else { return };
        let grip = match grip {
            Grip::Balloon(id) if group.contains(&id) => Grip::Group(group),
            grip => grip,
        };
        if self.edition.is_some() && edition::is_shared(&grip) {
            return;
        }
        self.stuck.clear();
        self.grabbed = true;
        self.moving =
            Some(Moving { page: self.selected, sheet, base, held: Some((grip, from)), drag: None, saved: false });
    }

    /// つかんだものを、ポインターに合わせて動かす。離したら保存する
    fn follow(&mut self, ui: &egui::Ui, dragged: bool) {
        let Some(Moving { held: Some((grip, from)), drag, saved: false, .. }) = &self.moving else { return };
        let (grip, from, started) = (grip.clone(), *from, drag.is_some());
        let (pos, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
        // 細かく置きたいときは、キーを押している間だけ吸い付かない
        let free = ui.input(|i| i.modifiers.command || i.modifiers.alt);
        if let Some(to) = pos.map(|p| on_page(self.view, p)) {
            let far = (to[0] - from[0]).hypot(to[1] - from[1]) * self.view.scaling >= SHAKE;
            if !started && dragged && far && !self.start(ui.ctx(), &grip) {
                self.moving = None;
                return;
            }
            if let Some(m) = self.moving.as_mut().filter(|_| started || (dragged && far)) {
                let ids = match &grip {
                    Grip::Balloon(id) => std::slice::from_ref(id),
                    Grip::Group(ids) => ids.as_slice(),
                    _ => &[],
                };
                let (by, lines) = if free || ids.is_empty() {
                    ([to[0] - from[0], to[1] - from[1]], vec![])
                } else {
                    m.sheet.snap(ids, [to[0] - from[0], to[1] - from[1]], STICK / self.view.scaling)
                };
                self.stuck = lines;
                m.drag = m.sheet.drag(&grip, from, [from[0] + by[0], from[1] + by[1]]);
            }
        }
        if !down {
            self.settle();
        }
    }

    /// 動かし始める。書きかけのセリフを保存し、動かすフキダシを選ぶ
    fn start(&mut self, ctx: &egui::Context, grip: &Grip) -> bool {
        self.notice = None;
        let page = self.selected;
        let id = match grip {
            Grip::Balloon(id) | Grip::Tail(id) | Grip::Size(id, _) => id,
            Grip::Group(_)
            | Grip::Image(_)
            | Grip::Cutout(_)
            | Grip::Face(..)
            | Grip::NewFace(_)
            | Grip::Vertex(..)
            | Grip::Outline(_) => return self.save(ctx),
            Grip::Border(border) | Grip::End(border, _) => return self.pick_border(ctx, border.place.clone()),
        };
        let marks = self.pages.get(&page).map(|s| s.marks.as_slice()).unwrap_or_default();
        let Some(target) = marks.iter().find(|m| m.balloon() == Some(id)).map(|m| m.target.clone()) else {
            return false;
        };
        self.edit(ctx, page, &target);
        // 続けてキーで戻したり消したりできるよう、セリフの欄は選ばない
        self.focus = false;
        if let Some(editing) = &self.editing {
            ctx.memory_mut(|m| m.surrender_focus(field(editing)));
        }
        self.editing.as_ref().is_some_and(|e| e.page == page && e.id == *id) && self.save(ctx)
    }

    /// 動かした結果を保存する
    fn settle(&mut self) {
        let Some(moving) = self.moving.as_mut().filter(|m| !m.saved) else { return };
        let Some(edits) = moving.trial().map(<[Edit]>::to_vec) else {
            self.moving = None;
            return;
        };
        moving.saved = true;
        if matches!(moving.held, Some((Grip::NewFace(_), _))) {
            self.framing = None;
        }
        let (page, base) = (moving.page, moving.base.clone());
        if !self.put(page, &base, edits) {
            self.moving = None;
        }
    }

    /// 保存して、欄を閉じる
    fn leave(&mut self, ctx: &egui::Context) -> bool {
        let saved = self.save(ctx);
        if saved {
            self.editing = None;
            self.picked = None;
            self.group.1.clear();
            self.edge = None;
            self.framing = None;
            self.cutting = None;
            self.renaming = None;
        }
        saved
    }

    /// 閉じる前に保存する。保存できないときは、1度だけ引き止める
    fn close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested())
            && !self.closing
            && (!self.save(ctx) || !self.save_lines() || self.source_dirty())
        {
            self.closing = true;
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
    }

    /// 見ているページを、AIの編集も含めて1つ戻すか、やり直す。設定を開いていれば、設定のほうを戻す
    fn travel(&mut self, ctx: &egui::Context, step: Step) {
        if !self.save(ctx) {
            return;
        }
        self.moving = None;
        if self.settings.is_some() {
            let done = history::travel(&self.root, Target::Book, None, step);
            self.notice = done.err().map(|e| e.to_string());
            self.reread_book();
            return;
        }
        if self.refuse(self.selected) {
            return;
        }
        let done = history::travel(&self.root, Target::Page(self.selected), None, step);
        self.notice = done.err().map(|e| e.to_string());
        self.rescan(self.selected);
    }

    /// 検査結果の候補を使って直す
    fn fix(&mut self, ctx: &egui::Context, page: u32, edit: Edit) {
        self.notice = None;
        if self.save(ctx) {
            self.fixing = Some((page, edit));
            self.fix_now();
        }
    }

    /// 選んだ直し方を使う。今の原稿を検査した結果に、同じ候補がまだあるときだけ直す
    fn fix_now(&mut self) {
        let Some((page, edit)) = &self.fixing else { return };
        let page = *page;
        let Some(state) = self.pages.get(&page).filter(|s| s.fresh()) else { return };
        let done = if state.diagnostics.iter().any(|d| d.fixes.contains(edit)) {
            fixing::apply((&self.root, self.edition), page, &state.version, edit)
        } else {
            Err(fixing::changed().into())
        };
        self.notice = done.err();
        self.fixing = None;
        self.rescan(page);
    }

    /// ページを移る。保存できないセリフがあれば、そこに残る
    fn select(&mut self, ctx: &egui::Context, page: u32) {
        if page != self.selected && self.leave(ctx) {
            self.go(page);
        }
    }

    fn go(&mut self, page: u32) {
        if page == self.selected {
            return;
        }
        self.neighbors = Neighbors::default();
        self.notice = None;
        self.told = None;
        self.moving = None;
        self.group.1.clear();
        self.band = None;
        self.edge = None;
        self.pending = None;
        self.framing = None;
        let shown = |w: &Self| [Some(w.selected), w.beside().map(|b| b.0)];
        let old = shown(self);
        self.selected = page;
        self.reveal = true;
        self.fit = true;
        let now = shown(self);
        // 見終わったページの強調は消す
        for n in old.into_iter().flatten().filter(|n| !now.contains(&Some(*n))) {
            _ = self.pages.get_mut(&n).map(|s| s.changes.clear());
        }
        for n in now.into_iter().flatten() {
            _ = self.pages.get_mut(&n).map(|s| s.unseen = false);
        }
        self.trim_pictures();
    }

    /// 前後のページへ移る
    fn turn(&mut self, ctx: &egui::Context, step: isize) {
        if let Some(page) = self.next_page(step) {
            self.select(ctx, page);
        }
    }

    fn keys(&mut self, ui: &egui::Ui, ime: &Ime) {
        let ctx = ui.ctx();
        if ime.converting() {
            return;
        }
        // 書きかけがあるうちは、打った文字を欄の中で戻す。なければページの編集を戻す
        let (undo, redo) = match self.editing.as_ref().filter(|e| ctx.memory(|m| m.has_focus(field(e)))) {
            Some(e) => (!e.dirty(), !e.dirty() && !can_retype(ctx, e)),
            // 設定の名前や数を打っている間は、その欄の中で戻す
            None => [!(self.settings.is_some() && ctx.egui_wants_keyboard_input()); 2].into(),
        };
        let key = |m, k| ui.input_mut(|i| i.consume_key(m, k));
        let trying = self.moving.as_ref().filter(|m| m.trial().is_some()).map(|m| m.page);
        if let Some(page) = trying.filter(|_| key(Modifiers::NONE, Key::Escape)) {
            (self.moving, self.nudge) = (None, None);
            // 途中の位置で描いたものを、次につかまないよう、読み直すのを待つ
            self.rescan(page);
        } else if self.framing.is_some() && key(Modifiers::NONE, Key::Escape) {
            self.framing = None;
        } else if self.cutting.is_some() && key(Modifiers::NONE, Key::Escape) {
            self.cutting = None;
        } else if (self.band.is_some() || !self.group().is_empty()) && key(Modifiers::NONE, Key::Escape) {
            self.band = None;
            self.group.1.clear();
        }
        if redo && (key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || key(Modifiers::COMMAND, Key::Y)) {
            self.travel(ctx, Step::Redo);
        } else if undo && !ui.input(|i| i.modifiers.shift) && key(Modifiers::COMMAND, Key::Z) {
            self.travel(ctx, Step::Undo);
        } else if key(Modifiers::COMMAND, Key::S) {
            self.save(ctx);
        } else if key(Modifiers::COMMAND, Key::F) {
            self.open_lines(ctx);
        }
        self.clipboard_keys(ctx);
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        if ui.input(|i| i.key_pressed(Key::Delete)) {
            if let Some(id) = self.editing.as_ref().map(|e| e.id.clone()) {
                self.act(ctx, Act::Remove(id));
                return;
            }
            let group = self.group();
            if !group.is_empty() {
                self.act(ctx, Act::Many(group, group::Many::Remove));
                return;
            }
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A))
            && let Some(page) = self.written()
        {
            let all = page.balloons.iter().map(|b| b.id.clone()).collect();
            self.choose_balloons(ctx, all);
        }
        if self.nudge(ui) {
            return;
        }
        let rtl = self.book.as_ref().is_none_or(|b| b.rtl);
        // 右から左へ読む本では、左が次のページ
        let (next, back) = if rtl { (Key::ArrowLeft, Key::ArrowRight) } else { (Key::ArrowRight, Key::ArrowLeft) };
        let pressed = |keys: [Key; 3]| ui.input(|i| keys.iter().any(|k| i.key_pressed(*k)));
        if pressed([next, Key::ArrowDown, Key::PageDown]) {
            self.turn(ctx, 1);
        }
        if pressed([back, Key::ArrowUp, Key::PageUp]) {
            self.turn(ctx, -1);
        }
    }

    fn list(&mut self, ui: &mut egui::Ui) {
        let numbers = self.book.as_ref().map(|b| b.pages.clone()).unwrap_or_default();
        let (mut clicked, mut asked, mut bolt, mut buttons) = (None, None, None, None);
        ui.add_space(4.0);
        let mut order = self.order_buttons(ui);
        let area = self.shelf.hold(ui, &numbers, self.selected);
        let shown = area.show(ui, |ui| {
            ui.add_space(6.0 + self.shelf.above);
            let width = (ui.available_width() - BAR).max(20.0);
            for number in numbers.iter().copied() {
                let state = self.pages.get(&number);
                let (selected, locked) = (number == self.selected, self.locked(number));
                let [w, h] = state.map(|s| s.size).filter(|s| s[0] > 0.0).unwrap_or([182.0, 257.0]);
                let size = vec2(width, width * h / w);
                let block = ui.vertical(|ui| {
                    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                    match state.and_then(|s| s.thumb.as_ref()) {
                        Some(thumb) => egui::Image::new(thumb).paint_at(ui, rect),
                        None => _ = ui.painter().rect_filled(rect, 0.0, Color32::WHITE),
                    }
                    let stroke = match (selected, response.hovered()) {
                        (true, _) => egui::Stroke::new(3.0, PICKED),
                        (_, true) => egui::Stroke::new(2.0, Color32::GRAY),
                        _ => egui::Stroke::new(1.0, Color32::LIGHT_GRAY),
                    };
                    ui.painter().rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Outside);
                    let font = egui::FontId::proportional(13.0);
                    if self.activity.as_ref().is_some_and(|a| a.page == Some(number)) {
                        let badge = Rect::from_min_size(rect.right_top() - vec2(28.0, 0.0), vec2(28.0, 20.0));
                        ui.painter().rect_filled(badge, 0.0, PICKED);
                        let center = egui::Align2::CENTER_CENTER;
                        ui.painter().text(badge.center(), center, "AI", font.clone(), Color32::WHITE);
                    }
                    if state.is_some_and(|s| s.unseen) {
                        let badge = Rect::from_min_size(
                            rect.min,
                            vec2(if komagumi_core::locale::english() { 48.0 } else { 36.0 }, 20.0),
                        );
                        ui.painter().rect_filled(badge, 0.0, CHANGED);
                        ui.painter().text(
                            badge.center(),
                            egui::Align2::CENTER_CENTER,
                            tr!("変更", "Edited"),
                            font,
                            Color32::WHITE,
                        );
                    }
                    if (selected || locked) && state.is_some_and(|s| s.placed.is_some()) {
                        bolt = protect::badge(ui, number, rect, locked).then_some((number, !locked)).or(bolt);
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(number.to_string()).strong());
                        let Some(state) = state else { return };
                        for (severity, color, code, name) in kinds() {
                            let count = state.count(severity);
                            if count == 0 {
                                continue;
                            }
                            let text = RichText::new(trf!("{name} {count}件", "{name}: {count}")).color(color);
                            let label = ui.add(egui::Button::new((icon(code).size(14.0).color(color), text)).small());
                            let found = state.diagnostics.iter().filter(|d| d.severity == severity);
                            let list: Vec<_> = found
                                .map(|d| {
                                    trf!("・{}　{}", "- {}  {}", d.target, d.message.lines().next().unwrap_or_default())
                                })
                                .collect();
                            let about = trf!(
                                "このページの{name}です（クリックすると検査結果へ移動します）\n{}",
                                "{name} on this page (click to jump to check results)\n{}",
                                list.join("\n")
                            );
                            if label.on_hover_text(about).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                asked = Some((number, severity));
                            }
                        }
                    });
                    if selected {
                        let bottom = ui.min_rect().bottom();
                        order = Self::page_buttons(ui, &numbers, number, locked).or(order.take());
                        buttons = Some((number, ui.min_rect().bottom() - bottom));
                    }
                    response
                });
                let response = block.inner;
                ui.add_space(6.0);
                if selected && self.reveal {
                    // 下のボタンまで見せる
                    block.response.scroll_to_me(None);
                    self.reveal = false;
                }
                if response.clicked() {
                    clicked = Some(number);
                }
            }
        });
        self.shelf.buttons = buttons;
        self.shelf.offset = shown.state.clamped_offset().y;
        // 押したページは見えているので、一覧は動かさない
        let still = clicked.is_some() || asked.is_some();
        if let Some(number) = clicked {
            self.select(ui.ctx(), number);
        }
        if let Some((number, severity)) = asked {
            let first = self.pages.get(&number).and_then(|s| s.diagnostics.iter().find(|d| d.severity == severity));
            if let Some(target) = first.map(|d| d.target.clone()) {
                self.pick_result(ui.ctx(), number, target);
                self.show_result = true;
                self.folded = false;
            }
        }
        if still {
            self.reveal = false;
        }
        if let Some(order) = order {
            self.rearrange(ui.ctx(), order);
        }
        if let Some((number, on)) = bolt {
            self.lock(ui.ctx(), number, on);
        }
    }

    /// 検査結果の対象を選ぶ
    fn pick_result(&mut self, ctx: &egui::Context, number: u32, target: String) {
        if self.leave(ctx) {
            self.go(number);
            self.edit(ctx, number, &target);
            self.picked = Some((number, target));
        }
    }

    /// 検査結果の見出し。押すと、たたむか開く
    fn results_bar(&mut self, ui: &mut egui::Ui) {
        let count = |s| self.pages.values().map(|p| p.count(s)).sum::<usize>();
        let (errors, warnings) = (count(Severity::Error), count(Severity::Warning));
        let (code, color) = match (errors, warnings) {
            (0, 0) => (icons::CHECK_CIRCLE, DONE),
            (0, _) => (icons::WARNING, WARNING),
            _ => (icons::X_CIRCLE, ERROR),
        };
        ui.add_space(4.0);
        // 狭いときは折り返す。文の途中では折り返さない
        ui.horizontal_wrapped(|ui| {
            let (arrow, about) = if self.folded {
                (icons::CARET_RIGHT, tr!("検査結果を開く", "Show check results"))
            } else {
                (icons::CARET_DOWN, tr!("検査結果をたたむ", "Hide check results"))
            };
            let name = (icon(arrow), RichText::new(tr!("検査結果", "Check")).strong());
            if ui.add(egui::Button::new(name).frame(false)).on_hover_text(about).clicked() {
                self.folded = !self.folded;
            }
            ui.label(icon(code).color(color));
            let counts = trf!("全ページ：エラー {errors}件、警告 {warnings}件", "All pages - Errors: {errors}, Warnings: {warnings}");
            ui.add(egui::Label::new(counts).extend());
            let about = tr!("印刷・製本時の問題もチェックします（のど側の断ち切り、余白へのセリフはみ出し、\
                         ページ数、モノクロ画像の解像度）", "Check for print issues too: spine-side bleed, text in margins, page count, and black-and-white image resolution");
            if ui.checkbox(&mut self.printing, tr!("印刷用チェックを含める", "Include print checks")).on_hover_text(about).changed() {
                self.worker.tell(Request::Printing(self.printing));
            }
        });
    }

    fn results(&mut self, ui: &mut egui::Ui) {
        self.results_bar(ui);
        let (mut clicked, mut chosen, mut record) = (None, None, false);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            // エラーを先に出す
            for (severity, color, code, name) in kinds() {
                for (number, state) in &self.pages {
                    for d in state.diagnostics.iter().filter(|d| d.severity == severity) {
                        let picked = self.picked.as_ref().is_some_and(|(n, t)| n == number && *t == d.target);
                        ui.horizontal_top(|ui| {
                            ui.label(icon(code).color(color)).on_hover_text(name);
                            // 選ぶまでは1行にする
                            let message =
                                if picked { &d.message } else { d.message.lines().next().unwrap_or_default() };
                            let mut text =
                                trf!("{number}ページ {}　{}", "Page {number}, {}  {}", d.target, message.trim_end());
                            if picked {
                                text += &trf!("\n対処法：{}", "\nFix: {}", d.hint);
                            }
                            let row = ui.add(egui::Button::selectable(picked, text).wrap());
                            if picked && std::mem::take(&mut self.show_result) {
                                row.scroll_to_me(Some(egui::Align::TOP));
                            }
                            if row.clicked() {
                                clicked = Some((*number, d.target.clone()));
                            }
                        });
                        if picked && d.rule == Rule::FontChanged {
                            let about = tr!(
                                "現在のフォントを作品の使用フォントとして記録し直します（fonts.lock）",
                                "Update fonts.lock with the fonts currently in use"
                            );
                            record |=
                                button(ui, icons::WRENCH, tr!("現在のフォントで記録を更新", "Record current fonts"))
                                    .on_hover_text(about)
                                    .clicked();
                        }
                        if picked && !d.fixes.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.add_space(26.0);
                                for fix in &d.fixes {
                                    let button = egui::Button::new((icon(icons::WRENCH), fixing::label(fix)));
                                    let able = !self.locked(*number);
                                    let button =
                                        ui.add_enabled(able, button).on_disabled_hover_text(protect::locked_note());
                                    if button
                                        .on_hover_text(tr!(
                                            "クリックして自動修正を適用します（「元に戻す」で復元できます）",
                                            "Apply this fix (can be undone)"
                                        ))
                                        .clicked()
                                    {
                                        chosen = Some((*number, fix.clone()));
                                    }
                                }
                            });
                        }
                    }
                }
            }
        });
        if record {
            let done = Project::open(&self.root).and_then(|project| record_fonts(&project));
            self.notice = done.err().map(|e| e.to_string());
            self.reread_book();
        }
        if let Some((number, edit)) = chosen {
            self.fix(ui.ctx(), number, edit);
        }
        if let Some((number, target)) = clicked {
            if self.picked.as_ref() == Some(&(number, target.clone())) {
                // もう一度押したら、選ぶのをやめる
                self.leave(ui.ctx());
            } else {
                self.pick_result(ui.ctx(), number, target);
            }
        }
    }

    /// 選んだもの。フキダシなら、セリフを書く欄を出す
    fn words(&mut self, ui: &mut egui::Ui, ime: &mut Ime, window: Option<&eframe::Frame>) {
        ui.add_space(4.0);
        self.settle_art();
        if self.editing.is_none() && self.locked(self.selected) {
            self.locked_form(ui);
            return;
        }
        let english = self.language() == Language::En;
        let Some(editing) = &mut self.editing else {
            let group = self.group();
            if !group.is_empty() {
                self.group_form(ui, &group);
            } else if self.edition.is_some() {
                self.edition_sheet(ui, ime);
            } else if let Some(id) = self.picked_id().map(str::to_owned) {
                self.panel(ui, &id, ime, window);
            } else if let Some(border) = self.border() {
                self.border_form(ui, &border);
            } else {
                self.sheet_form(ui, ime);
                Self::nothing(ui);
            }
            return;
        };
        let (mut remove, mut rename) = (false, false);
        // 両方の版で使う名前は、日本語版で変える
        let (edition, named) = (self.edition, self.edition.is_none());
        ui.horizontal(|ui| {
            ui.label(icon(icons::CHAT_CIRCLE_TEXT).color(PICKED));
            ui.label(RichText::new(tr!("セリフ", "Text")).strong());
            ui.label(trf!("{}ページ {}", "Page {}, {}", editing.page, editing.id));
            if named {
                rename = tool(
                    ui,
                    icons::TAG,
                    tr!(
                        "IDを変更（AIへの指示や原稿で使われる識別名）",
                        "Rename ID (used in the manuscript and AI prompts)"
                    ),
                    true,
                )
                .clicked();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (name, about) = match edition {
                    Some(_) => (
                        tr!("英語版から削除", "Remove"),
                        tr!(
                            "日本語版には残ります（「元に戻す」で復元できます）",
                            "Remove from the English edition only (can be undone)"
                        ),
                    ),
                    None => (
                        tr!("削除", "Delete"),
                        tr!("「元に戻す」で復元できます", "Delete this balloon (can be undone)"),
                    ),
                };
                remove = button(ui, icons::TRASH, name).on_hover_text(about).clicked();
            });
        });
        self.original(ui);
        let Some(editing) = &mut self.editing else { return };
        let id = field(editing);
        let text = egui::TextEdit::multiline(&mut editing.text)
            .id(id)
            .font(egui::FontId::proportional(18.0))
            .desired_rows(6)
            .desired_width(f32::INFINITY)
            .event_filter(FILTER);
        let response = ui.add(text);
        if std::mem::take(&mut self.focus) {
            response.request_focus();
            if std::mem::take(&mut self.select_all)
                && let Some(mut state) = TextEditState::load(ui.ctx(), id)
            {
                let end = CCursor::new(editing.text.chars().count());
                state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), end)));
                state.store(ui.ctx(), id);
            }
        }
        ime.keep_undo(ui.ctx(), id);

        let (mut save, mut undo_all) = trouble(ui, editing);
        save |= response.lost_focus();
        match &editing.problem {
            Some(_) => {}
            None if editing.dirty() => {
                ui.horizontal_wrapped(|ui| {
                    save |= ui
                        .add(primary(icons::FLOPPY_DISK, tr!("保存", "Save")))
                        .on_hover_text(tr!(
                            "入力欄の外をクリックしても自動保存されます",
                            "Save changes (clicking outside the field also saves automatically)"
                        ))
                        .clicked();
                    undo_all = ui.button(tr!("変更を破棄", "Discard changes")).clicked();
                });
            }
            None if edition.is_some() && editing.text.trim().is_empty() => {
                ui.colored_label(
                    WARNING,
                    tr!(
                        "未翻訳です。英語を入力すると日本語の代わりに表示されます",
                        "Untranslated. Enter English text to replace the Japanese"
                    ),
                );
            }
            None if english => _ = ui.weak(tr!("保存済み　強調: **word**", "Saved.  Emphasis: **word**")),
            None => {
                _ = ui.weak(tr!(
                    "保存済み　ルビ: ｜漢字《かんじ》　強調: **語句**",
                    "Saved.  Ruby: ｜kanji《reading》  Emphasis: **words**"
                ))
            }
        }
        if self.closing {
            ui.colored_label(
                ERROR,
                tr!(
                    "未保存の変更があります。もう一度閉じると変更を破棄して終了します",
                    "You have unsaved changes. Close again to discard them and quit"
                ),
            );
        }
        if undo_all {
            editing.discard();
            self.closing = false;
            forget_typing(ui.ctx(), editing);
            let page = editing.page;
            self.rescan(page);
        } else if save {
            self.save(ui.ctx());
        }
        if remove && let Some(id) = self.editing.as_ref().map(|e| e.id.clone()) {
            self.act(ui.ctx(), Act::Remove(id));
            return;
        }
        if let Some(id) = self.editing.as_ref().map(|e| e.id.clone()) {
            if rename {
                self.start_renaming(&id);
            }
            if let Some(act) = self.rename_form(ui, &id, ime) {
                self.act(ui.ctx(), act);
                return;
            }
        }
        self.balloon(ui);
    }

    fn page(&mut self, ui: &mut egui::Ui, covered: bool, window: Option<&eframe::Frame>) {
        if !covered {
            self.press(ui, ui.available_rect_before_wrap());
        }
        let id = self.picked_id().map(str::to_owned);
        let (place, border) = (self.place(), self.border());
        let (faces, framing) = (self.shown_faces(), self.framing().map(str::to_owned));
        let (stroke, cutting) = (self.follow_blade(ui), self.cutting.is_some());
        let (outline, knobs) = (self.outline(), self.size_knobs());
        let (group, band) = (self.group(), self.band(ui));
        let stuck = self.stuck.clone();
        let (locked, english) = (self.locked(self.selected), self.edition.is_some());
        let (faces, outline) = if locked || english { (vec![], None) } else { (faces, outline) };
        let numbers = if self.numbered { self.order_marks() } else { vec![] };
        let Some(state) = self.pages.get(&self.selected) else {
            let message = match &self.book {
                Some(b) if b.pages.is_empty() && b.error.is_none() => {
                    tr!(
                        "まだページがありません。左上の「ページ」ボタンから作成できます",
                        "No pages yet. Click \"Page\" at the top left to add one"
                    )
                }
                Some(b) if b.pages.is_empty() => "",
                _ => tr!("読み込み中…", "Loading..."),
            };
            ui.centered_and_justified(|ui| ui.label(message));
            return;
        };
        let Some(thumb) = &state.thumb else {
            ui.centered_and_justified(|ui| {
                ui.label(tr!(
                    "このページを読み込めません。下の検査結果を確認してください",
                    "Could not load this page. See the check results below"
                ))
            });
            return;
        };
        let [w, h] = state.size;
        let sheet = Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h));
        let beside = self.beside().map(|(n, by)| (n, by, self.pages.get(&n)));
        let other = beside.map(|b| b.0);
        let across = beside.map(|(_, by, _)| sheet.translate(vec2(by, 0.0)));
        if self.fit {
            self.visible = across.map_or(sheet, |a| a.union(sheet)).expand(MARGIN);
        }
        let texture = self.pictures.get(&self.selected).unwrap_or(thumb);
        let space = ui.available_size();
        let outer = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        let picked = self.picked.as_ref().filter(|p| p.0 == self.selected).and_then(|p| state.rect_of(&p.1));
        // 自由な形のコマは、形のとおりの線で示す
        let picked = picked.filter(|_| outline.is_none());
        let pan = if self.grabbed { !DragPanButtons::PRIMARY } else { DragPanButtons::all() };
        let scene = egui::Scene::new().zoom_range(0.2..=60.0).max_inner_size([w, h]).drag_pan_buttons(pan);
        let moving = self.moving.as_ref().filter(|m| m.page == self.selected);
        let moving = moving.and_then(|m| Some((&m.sheet, &m.held.as_ref()?.0, m.drag.as_ref()?.by)));
        // ボタンを押している間は、下にあるものを示さない
        let idle = moving.is_none() && !ui.input(|i| i.pointer.any_down());
        let (mut hovered, mut grip) = (None, None);
        // 向かいのページで、ポインターの下にあるもの
        let mut opposite = None;
        let view = &mut self.view;
        let mut response = scene
            .show(ui, &mut self.visible, |ui| {
                // 1画面ピクセルぶんの長さ（mm）。枠の太さを拡大率によらず同じにする
                *view = ui.ctx().layer_transform_to_global(ui.layer_id()).unwrap_or_default();
                let px = 1.0 / view.scaling;
                ui.allocate_rect(across.map_or(sheet, |a| a.union(sheet)), egui::Sense::hover());
                let painter = ui.painter().clone().with_clip_rect(Rect::EVERYTHING);
                let edge = |page, color, width: f32| {
                    let stroke = egui::Stroke::new(width * px, color);
                    painter.rect_stroke(page, 0.0, stroke, egui::StrokeKind::Outside);
                };
                let frame_in = |page: Rect, rect: [f32; 4], color, width: f32| {
                    let rect = on_sheet(rect).intersect(page).expand(2.0 * px);
                    painter.rect_stroke(
                        rect,
                        2.0 * px,
                        egui::Stroke::new(width * px, color),
                        egui::StrokeKind::Outside,
                    );
                };
                let frame = |rect, color, width| frame_in(sheet, rect, color, width);
                if let (Some((n, by, other)), Some(page)) = (beside, across) {
                    match self.pictures.get(&n).or(other.and_then(|s| s.thumb.as_ref())) {
                        Some(texture) => egui::Image::new(texture).paint_at(ui, page),
                        None => _ = painter.rect_filled(page, 0.0, Color32::WHITE),
                    }
                    edge(page, Color32::GRAY, 1.0);
                    for change in other.iter().flat_map(|s| &s.changes) {
                        let width = if change.kind == Kind::Removed { 1.0 } else { 3.0 };
                        frame_in(page, shift(change.rect, [by, 0.0]), CHANGED, width);
                    }
                }
                egui::Image::new(texture).paint_at(ui, sheet);
                // 並べているときは、直しているほうのページを示す
                if across.is_some() {
                    edge(sheet, PICKED, 2.0)
                } else {
                    edge(sheet, Color32::GRAY, 1.0)
                }
                for change in &state.changes {
                    frame(change.rect, CHANGED, if change.kind == Kind::Removed { 1.0 } else { 3.0 });
                }
                let line = |[a, b]: Line, color, width: f32| {
                    painter.line_segment([a.into(), b.into()], egui::Stroke::new(width * px, color));
                };
                let handle = |tip: [f32; 2]| {
                    painter.circle(tip.into(), REACH * px, Color32::WHITE, egui::Stroke::new(2.0 * px, PICKED));
                };
                // 選んだ境界。端の印をつかむと傾く
                if let Some(border) = &border {
                    line(border.line, PICKED, 3.0);
                    border.line.into_iter().for_each(handle);
                }
                for (_, rect) in &faces {
                    let stroke = egui::Stroke::new(2.0 * px, faces::FACE);
                    painter.rect_stroke(on_sheet(*rect), 0.0, stroke, egui::StrokeKind::Middle);
                    for corner in [[rect[0], rect[1]], [rect[2], rect[1]], [rect[2], rect[3]], [rect[0], rect[3]]] {
                        let knob = Rect::from_center_size(corner.into(), egui::Vec2::splat(7.0 * px));
                        painter.rect_filled(knob, 0.0, faces::FACE);
                    }
                }
                // 自由な形のコマ。角は大きい丸、角を足せる所は小さい丸
                if let Some(points) = &outline {
                    for (i, a) in points.iter().enumerate() {
                        let b = points[(i + 1) % points.len()];
                        line([*a, b], PICKED, 2.0);
                        let middle = pos2((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0);
                        painter.circle(middle, 3.0 * px, PICKED, egui::Stroke::new(px, Color32::WHITE));
                    }
                    points.iter().for_each(|p| handle(*p));
                }
                // 切る線と、切ったあとの形。切れないときは線だけを赤くする
                if let Some(stroke) = &stroke {
                    for shape in stroke.cut.iter().flat_map(|c| &c.shapes) {
                        let points = shape.0.iter().map(|p| Pos2::from(*p)).collect();
                        painter.add(egui::Shape::closed_line(points, egui::Stroke::new(3.0 * px, PICKED)));
                    }
                    line(stroke.line, if stroke.cut.is_some() { PICKED } else { ERROR }, 1.5);
                }
                // 絵は少し遅れて描き直されるので、枠と印を先に動かす
                let shifted = |p: [f32; 2], by: [f32; 2]| [p[0] + by[0], p[1] + by[1]];
                if let Some((sheet, grip, by)) = moving {
                    stuck.iter().for_each(|l| line(*l, STUCK, 1.5));
                    match grip {
                        Grip::Group(ids) => {
                            let rects = ids.iter().filter_map(|id| sheet.rect(id));
                            rects.for_each(|r| frame(shift(r, by), PICKED, 3.0));
                        }
                        Grip::Balloon(id) => _ = sheet.rect(id).map(|r| frame(shift(r, by), PICKED, 3.0)),
                        Grip::Tail(id) => _ = sheet.tip(id).map(|tip| handle(shifted(tip, by))),
                        Grip::Size(id, corner) => {
                            _ = sheet.resized(id, *corner, by).map(|r| frame(r, PICKED, 3.0));
                        }
                        // 上で、動かした先に出してある
                        Grip::Border(_)
                        | Grip::End(..)
                        | Grip::Face(..)
                        | Grip::NewFace(_)
                        | Grip::Vertex(..)
                        | Grip::Outline(_) => {}
                        Grip::Image(_) => _ = picked.map(|r| frame(r, PICKED, 3.0)),
                        Grip::Cutout(id) => _ = sheet.cutout_rect(id).map(|r| frame(shift(r, by), PICKED, 3.0)),
                    }
                    return;
                }
                if let Some(rect) = picked {
                    frame(rect, PICKED, 3.0);
                }
                for corner in knobs.into_iter().flatten() {
                    let knob = Rect::from_center_size(corner.into(), egui::Vec2::splat(8.0 * px));
                    painter.rect(
                        knob,
                        0.0,
                        Color32::WHITE,
                        egui::Stroke::new(1.5 * px, PICKED),
                        egui::StrokeKind::Middle,
                    );
                }
                let Some((sheet, _)) = &state.placed else { return };
                group.iter().filter_map(|id| sheet.seen_rect(id)).for_each(|r| frame(r, PICKED, 3.0));
                if let Some(area) = band {
                    // 離すと選ばれるものも示す
                    sheet
                        .balloons_in(area)
                        .iter()
                        .filter_map(|id| sheet.seen_rect(id))
                        .for_each(|r| frame(r, PICKED, 3.0));
                    painter.rect(
                        on_sheet(area),
                        0.0,
                        PICKED.gamma_multiply(0.15),
                        egui::Stroke::new(1.0 * px, PICKED),
                        egui::StrokeKind::Middle,
                    );
                    return;
                }
                if let Some(tip) = id.as_ref().and_then(|id| sheet.tip(id)) {
                    handle(tip);
                }
                let above = |p| ui.ctx().layer_id_at(p).is_some_and(|l| l.order != egui::Order::Background);
                let pointer = ui.ctx().pointer_latest_pos().filter(|p| !above(*p)).map(|p| on_page(*view, p));
                // 窓の外や、ほかの欄、手前の窓の上にあるときは使わない
                let Some(p) = pointer.filter(|p| !covered && ui.clip_rect().contains((*p).into())) else { return };
                if cutting {
                    return;
                }
                if let Some(id) = &framing {
                    // 囲むときは、下にあるものを選ばない
                    grip = sheet.on_picture(id, p).then(|| Grip::NewFace(id.clone()));
                    return;
                }
                fn under<'a>(state: &'a PageState, sheet: &Sheet, p: [f32; 2]) -> Option<&'a Mark> {
                    state.marks.iter().find(|m| match sheet.balloon_at(p) {
                        Some(id) => m.balloon() == Some(id),
                        None => sheet.panel_at(p) == Some(&m.target),
                    })
                }
                grip = sheet.grab(p, REACH * px, id.as_deref(), place.as_ref()).filter(|_| !state.stale && !locked);
                grip = grip.take().filter(|g| !english || !edition::is_shared(g));
                if let Some((n, by, other)) = beside.filter(|b| facing::inside([w, h], b.1, p)) {
                    grip = grip.take().filter(facing::is_handle);
                    let placed = other.and_then(|s| Some((s, &s.placed.as_ref()?.0)));
                    let found = placed.and_then(|(s, sheet)| under(s, sheet, [p[0] - by, p[1]]));
                    opposite = found.filter(|_| grip.is_none() && idle).map(|m| (n, m));
                    if let (Some((_, m)), Some(page)) = (opposite, across) {
                        frame_in(page, shift(m.rect, [by, 0.0]), Color32::from_black_alpha(90), 1.0);
                    }
                    return;
                }
                hovered = under(state, sheet, p);
                match &grip {
                    _ if !idle => {}
                    Some(Grip::Border(border)) => line(border.line, PICKED, 2.0),
                    Some(Grip::End(..) | Grip::Face(..) | Grip::Size(..) | Grip::Vertex(..) | Grip::Outline(_)) => {}
                    _ => _ = hovered.map(|m| frame(m.rect, Color32::from_black_alpha(90), 1.0)),
                }
            })
            .response;
        // ページは上の層に描かれるので、名前はさらに上の層に描く
        let names = egui::LayerId::new(ui.layer_id().order, ui.scope_id().with("face_names"));
        ui.ctx().set_sublayer(ui.layer_id(), names);
        let painter = ui.ctx().layer_painter(names).with_clip_rect(outer);
        // 絵の上でも読めるよう、地を付けて出す
        let tag = |text: &str, at: [f32; 2], color, above: bool| {
            let text = painter.layout_no_wrap(text.to_owned(), egui::FontId::proportional(13.0), Color32::WHITE);
            let size = text.size() + vec2(8.0, 2.0);
            let up = if above { vec2(1.0, size.y + 4.0) } else { size / 2.0 };
            let place = Rect::from_min_size(self.view * Pos2::from(at) - up, size);
            painter.rect_filled(place, 3.0, color);
            painter.galley(place.min + vec2(4.0, 1.0), text, Color32::WHITE);
        };
        for (label, [l, t, ..]) in faces.iter().filter(|f| !f.0.is_empty()) {
            tag(label, [*l, *t], faces::FACE, true);
        }
        numbers.iter().for_each(|(number, at)| tag(number, *at, NUMBER, false));
        let on_border = match &grip {
            Some(Grip::Border(border) | Grip::End(border, _)) => Some(border.place.clone()),
            _ => None,
        };
        let clicked = (response.clicked() && framing.is_none() && !cutting).then(|| hovered.map(|m| m.target.clone()));
        // 右クリックでは、そこにあるものを選んでから、メニューを出す
        let aimed = response.secondary_clicked().then(|| hovered.map(|m| m.target.clone()));
        if aimed.is_some()
            && let Some(pos) = ui.ctx().pointer_latest_pos()
        {
            self.aim = on_page(self.view, pos);
        }
        let whole = response.clone();
        if response.double_clicked() {
            self.fit = true;
        } else if response.changed() {
            self.fit = false;
        }
        let icon = |grip: &Grip| match grip {
            Grip::Border(border) | Grip::End(border, _) if border.place.between.is_none() => CursorIcon::ResizeVertical,
            Grip::Border(_) | Grip::End(..) => CursorIcon::ResizeHorizontal,
            Grip::Face(_, _, hold) => faces::cursor(*hold),
            Grip::NewFace(_) => CursorIcon::Crosshair,
            Grip::Size(_, corner) => faces::cursor(Hold::Corner(*corner)),
            Grip::Vertex(_, _, true) => CursorIcon::Copy,
            _ => CursorIcon::Move,
        };
        if cutting && response.contains_pointer() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        } else if let Some((_, grip, _)) = moving {
            ui.ctx().set_cursor_icon(icon(grip));
        } else if let Some(grip) = grip.as_ref().filter(|_| response.contains_pointer()) {
            ui.ctx().set_cursor_icon(icon(grip));
        }
        if idle && matches!(grip, Some(Grip::Border(_))) {
            let about = tr!(
                "ドラッグでコマ境界を移動、クリックで傾きと間隔を調整できます",
                "Drag to move border; click to adjust slant and gutter"
            );
            response = response.on_hover_text_at_pointer(about);
        } else if idle && matches!(grip, Some(Grip::End(..))) {
            response = response.on_hover_text_at_pointer(tr!("ドラッグで境界を傾けられます", "Drag to slant border"));
        } else if idle && matches!(grip, Some(Grip::Vertex(_, _, true))) {
            response =
                response.on_hover_text_at_pointer(tr!("ドラッグで新しい頂点を追加します", "Drag to add a corner"));
        } else if let Some((page, mark)) = hovered
            .filter(|m| idle && m.target.rsplit('/').next() != id.as_deref())
            .map(|m| (self.selected, m))
            .or(opposite)
        {
            // 選んだものは右に出ているので、重ねて隠さない
            let text = match &mark.text {
                Some(text) if text.is_empty() && english => {
                    trf!("{page}ページ {}\n（未翻訳）", "Page {page}, {}\n(untranslated)", mark.target)
                }
                Some(text) => trf!("{page}ページ {}\n{text}", "Page {page}, {}\n{text}", mark.target),
                None => trf!("{page}ページ {}", "Page {page}, {}", mark.target),
            };
            response = response.on_hover_text_at_pointer(text);
        }
        self.follow(ui, response.dragged_by(PointerButton::Primary));
        self.follow_band(ui);
        let adding = ui.input(|i| i.modifiers.shift || i.modifiers.command);

        // 画面のピクセルに合う解像度で描いてもらう
        let scale = (space.x / self.visible.width()).min(space.y / self.visible.height());
        let dpi = scale * ui.ctx().pixels_per_point() * 25.4;
        let limit = ui.input(|i| i.max_texture_side) as f32 / w.max(h) * 25.4;
        let dpi = ((dpi / DPI_STEP).ceil() * DPI_STEP).clamp(DPI[0], DPI[1]).min(limit.floor());
        let wanted = (self.selected, other, dpi, self.guides);
        if self.wanted != Some(wanted) {
            self.wanted = Some(wanted);
            self.worker.tell(Request::Look(self.selected, other, dpi, self.guides));
        }
        match clicked {
            Some(target) if adding => {
                if let Some((_, id)) = target.as_ref().and_then(|t| t.split_once('/')) {
                    self.toggle_balloon(ui.ctx(), id);
                }
            }
            Some(_) if on_border.is_some() => _ = on_border.map(|place| self.pick_border(ui.ctx(), place)),
            Some(Some(target)) if target.contains('/') => {
                // もう一度押したら、キーで動かしたり消したりできるよう、セリフの欄から離れる
                let again = self.typing.is_some() && target.rsplit('/').next() == self.typing.as_deref();
                match self.editing.as_ref().filter(|_| again).map(field) {
                    Some(id) => ui.ctx().memory_mut(|m| m.surrender_focus(id)),
                    None => self.edit(ui.ctx(), self.selected, &target),
                }
            }
            Some(target) => self.pick(ui.ctx(), target),
            None => {}
        }
        match aimed {
            // まとめて選んだものの上なら、選んだままにする
            Some(Some(target))
                if target.split_once('/').is_some_and(|(_, id)| self.group().iter().any(|i| i == id)) => {}
            Some(Some(target)) if target.contains('/') => {
                self.edit(ui.ctx(), self.selected, &target);
                // キーで消したりできるよう、セリフの欄は選ばない
                self.focus = false;
            }
            Some(target) => self.pick(ui.ctx(), target),
            None => {}
        }
        whole.context_menu(|ui| self.menu(ui, self.aim, window));
    }

    /// 書きかけを保存して、コマを選ぶ
    fn pick(&mut self, ctx: &egui::Context, target: Option<String>) {
        if self.leave(ctx) {
            self.picked = target.filter(|_| !self.locked(self.selected)).map(|t| (self.selected, t));
        }
    }
}

/// セリフを保存できない理由と、どうするかのボタン。保存し直すか、書きかけを捨てるかを返す
fn trouble(ui: &mut egui::Ui, editing: &mut Editing) -> (bool, bool) {
    let (mut save, mut undo_all) = (false, false);
    match editing.problem.clone() {
        Some(Problem::Changed(file)) => {
            ui.colored_label(
                ERROR,
                tr!(
                    "編集中にAIまたは他のアプリが同じセリフを変更しました。どちらを残しますか？",
                    "An AI or another app modified this text while you were editing. Which version do you want to keep?"
                ),
            );
            ui.group(|ui| ui.label(if file.is_empty() { tr!("（空）", "(empty)") } else { &file }));
            ui.horizontal_wrapped(|ui| {
                undo_all = ui.button(tr!("外部の変更を採用", "Keep external")).clicked();
                if ui.button(tr!("自分の編集で上書き", "Keep mine")).clicked() {
                    editing.insist();
                    save = true;
                }
            });
        }
        Some(Problem::Gone) => {
            ui.colored_label(
                ERROR,
                tr!(
                    "編集中にこのフキダシが削除されました。必要な文章はコピーしてから破棄してください",
                    "This balloon was deleted while you were editing. Copy any text you need, then discard your changes"
                ),
            );
            undo_all = ui.button(tr!("変更を破棄", "Discard changes")).clicked();
        }
        Some(Problem::Failed(reason)) => {
            ui.colored_label(ERROR, trf!("保存できません：{reason}", "Could not save: {reason}"));
            ui.horizontal_wrapped(|ui| {
                save |= ui.button(tr!("再試行", "Retry")).clicked();
                undo_all = ui.button(tr!("変更を破棄", "Discard changes")).clicked();
            });
        }
        None => {}
    }
    (save, undo_all)
}

/// セリフの欄の名前。元に戻す履歴がまざらないよう、フキダシごとに分ける
fn field(editing: &Editing) -> egui::Id {
    egui::Id::unique(("text", editing.page, editing.id.as_str()))
}

/// 欄の中の「元に戻す」を空にする。保存したあとは、ページの履歴のほうで戻す
fn forget_typing(ctx: &egui::Context, editing: &Editing) {
    if let Some(mut state) = TextEditState::load(ctx, field(editing)) {
        state.clear_undoer();
        state.store(ctx, field(editing));
    }
}

/// 欄の中で、やり直せる文字があるか
fn can_retype(ctx: &egui::Context, editing: &Editing) -> bool {
    let state = TextEditState::load(ctx, field(editing));
    state.and_then(|s| Some(s.undoer().has_redo(&(s.cursor.char_range()?, editing.text.clone())))).unwrap_or(false)
}

/// 画面上の位置を、ページ上のmmに変える
fn on_page(view: TSTransform, p: Pos2) -> [f32; 2] {
    (view.inverse() * p).into()
}

fn shift([l, t, r, b]: [f32; 4], [x, y]: [f32; 2]) -> [f32; 4] {
    [l + x, t + y, r + x, b + y]
}

fn on_sheet([l, t, r, b]: [f32; 4]) -> Rect {
    Rect::from_min_max(pos2(l, t), pos2(r, b))
}

fn texture(ctx: &egui::Context, name: &str, image: &Rendered) -> egui::TextureHandle {
    let size = [image.width as usize, image.height as usize];
    ctx.load_texture(name, egui::ColorImage::from_rgb(size, &image.rgb), egui::TextureOptions::LINEAR)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput};

    use super::*;
    use crate::testing::{self, PAGE};

    /// 窓を開かずに画面を動かす
    struct Screen {
        ctx: egui::Context,
        app: App,
        /// 窓の幅
        wide: f32,
        /// 最後に描いた文字と、その場所
        texts: Vec<(String, Rect)>,
    }

    impl Screen {
        fn new(work: &testing::Work) -> Self {
            let mut s = Self { ctx: egui::Context::default(), app: App::default(), wide: 1100.0, texts: vec![] };
            look::install(&s.ctx);
            s.app.open(&work.0, &s.ctx);
            s.until(App::ready);
            s
        }

        fn send(&mut self, mut events: Vec<Event>) {
            self.app.receive_input(&mut events);
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(self.wide, 860.0)));
            let input =
                RawInput { screen_rect, events, max_texture_side: Some(8192), focused: true, ..Default::default() };
            let output = self.ctx.run_ui(input, |ui| self.app.show(ui, None));
            // 後から描いた絵に覆われた文字は、見えない
            let covers = |s: &egui::epaint::ClippedShape, place: Rect| {
                let picture = s.shape.texture_id() != egui::TextureId::default();
                picture && s.shape.visual_bounding_rect().intersect(s.clip_rect).contains_rect(place)
            };
            let texts = output.shapes.iter().enumerate().filter_map(|(i, s)| match &s.shape {
                egui::Shape::Text(t) => {
                    let place = Rect::from_min_size(t.pos, t.galley.size()).intersect(s.clip_rect);
                    let hidden = output.shapes[i + 1..].iter().any(|s| covers(s, place));
                    (place.is_positive() && !hidden).then(|| (t.galley.text().to_owned(), place))
                }
                _ => None,
            });
            self.texts = texts.collect();
            output.drop_without_applying_deltas();
        }

        /// 画面に出ている文字の場所
        fn find(&self, text: &str) -> Option<Rect> {
            self.texts.iter().find(|t| t.0 == text).map(|t| t.1)
        }

        /// この文字のボタンを押す
        fn push(&mut self, text: &str) {
            let place = self.seek(text);
            self.click(place.center());
        }

        /// この文字の場所。右の欄の下に隠れていれば、スクロールして探す。
        /// 画面の書体はOSで違い、行の高さも変わるので、見えているとは限らない
        fn seek(&mut self, text: &str) -> Rect {
            self.send(vec![]);
            for down in [-120.0; 12].into_iter().chain([120.0; 24]) {
                if self.find(text).is_some() {
                    break;
                }
                self.scroll(down);
            }
            self.find(text).unwrap_or_else(|| panic!("「{text}」がない: {:?}", self.texts))
        }

        /// 右の欄をスクロールする。負の値で、下のほうを出す
        fn scroll(&mut self, down: f32) {
            self.scroll_at(pos2(1000.0, 500.0), down);
        }

        fn scroll_at(&mut self, place: Pos2, down: f32) {
            let (unit, modifiers) = (egui::MouseWheelUnit::Point, Modifiers::NONE);
            let (delta, phase) = (vec2(0.0, down), egui::TouchPhase::Move);
            let source = egui::MouseWheelSource::Wheel;
            self.send(vec![Event::PointerMoved(place), Event::MouseWheel { unit, delta, phase, modifiers, source }]);
            // なめらかに動くので、止まるまで待つ
            for _ in 0..8 {
                self.send(vec![]);
            }
        }

        /// 並びを変えたあと、全部のページを読み直すまで進める
        fn reread_all(&mut self) {
            self.until(|a| a.ready() && a.work.as_ref().unwrap().pages.values().all(PageState::fresh));
        }

        /// 足したものが選ばれるまで進める
        fn added(&mut self) {
            self.until(|a| a.work.as_ref().is_some_and(|w| w.pending.is_none() && w.pick_later.is_none()));
            self.reread(self.work().selected);
        }

        fn texts_of(&self, number: u32) -> Vec<&str> {
            page(&self.app, number).marks.iter().filter_map(|m| m.text.as_deref()).collect()
        }

        fn until(&mut self, done: impl Fn(&App) -> bool) {
            let start = Instant::now();
            while !done(&self.app) {
                assert!(start.elapsed() < Duration::from_secs(20), "いつまでも終わらない");
                self.send(vec![]);
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn key(&mut self, key: Key) {
            self.key_with(key, Modifiers::NONE);
        }

        fn key_with(&mut self, key: Key, modifiers: Modifiers) {
            for pressed in [true, false] {
                self.send(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
            }
        }

        fn click(&mut self, pos: Pos2) {
            self.click_with(pos, PointerButton::Primary);
        }

        fn click_with(&mut self, pos: Pos2, button: PointerButton) {
            self.send(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let modifiers = Modifiers::NONE;
                self.send(vec![Event::PointerButton { pos, button, pressed, modifiers }]);
            }
        }

        /// ページ上のmmから、画面上の位置へ
        fn at(&self, p: [f32; 2]) -> Pos2 {
            self.work().view * Pos2::from(p)
        }

        fn button(&mut self, pos: Pos2, pressed: bool) {
            let (button, modifiers) = (PointerButton::Primary, Modifiers::NONE);
            self.send(vec![Event::PointerButton { pos, button, pressed, modifiers }]);
        }

        /// ページ上の `from` でつかみ、`by`（mm）動かす。まだ離さない
        fn pull(&mut self, from: [f32; 2], by: [f32; 2]) -> Pos2 {
            let ends = [self.at(from), self.at([from[0] + by[0], from[1] + by[1]])];
            self.send(vec![Event::PointerMoved(ends[0])]);
            self.button(ends[0], true);
            for i in 1..=4 {
                self.send(vec![Event::PointerMoved(ends[0].lerp(ends[1], i as f32 / 4.0))]);
            }
            ends[1]
        }

        fn drag(&mut self, from: [f32; 2], by: [f32; 2]) {
            let end = self.pull(from, by);
            self.button(end, false);
        }

        /// 書き換えたページを読み直すまで進める
        fn reread(&mut self, number: u32) {
            self.until(|a| page(a, number).fresh() && a.work.as_ref().unwrap().moving.is_none());
        }

        fn center(&self, target: &str) -> [f32; 2] {
            on_sheet(page(&self.app, self.work().selected).rect_of(target).unwrap()).center().into()
        }

        /// フキダシを選ぶ。欄が選ばれるまで進める
        fn edit(&mut self, page: u32, target: &str) {
            self.app.work.as_mut().unwrap().edit(&self.ctx, page, target);
            self.send(vec![]);
            self.send(vec![]);
        }

        fn write(&mut self, text: &str) {
            self.send(vec![Event::Text(text.into())]);
        }

        fn editing(&self) -> &Editing {
            self.work().editing.as_ref().unwrap()
        }

        fn work(&self) -> &Work {
            self.app.work.as_ref().unwrap()
        }
    }

    fn page(app: &App, number: u32) -> &PageState {
        &app.work.as_ref().unwrap().pages[&number]
    }

    #[test]
    fn balloons_are_joined_and_separated() {
        let work = testing::Work::new("joining");
        let mut s = Screen::new(&work);
        let file = || std::fs::read_to_string(work.0.join("pages/001.toml")).unwrap();
        s.edit(1, "p2/b2");
        s.push("連結先：なし");
        s.push("b1「おはよう」");
        s.reread(1);
        assert!(file().contains("connect_to = \"b1\""));
        s.send(vec![]);
        assert!(s.find("連結先：b1「おはよう」").is_some(), "{:?}", s.texts);
        // つなげない形にすると、離れる
        s.push("フラッシュ");
        s.reread(1);
        assert!(file().contains("shape = \"flash\"") && !file().contains("connect_to"), "{}", file());
        // 相手を消しても、残りは読めるままになる
        work.write("pages/001.toml", &(PAGE.to_owned() + "connect_to = \"b1\"\n"));
        s.until(|a| page(a, 1).placed.as_ref().is_some_and(|p| p.1.balloons[1].connect_to.is_some()));
        s.edit(1, "p1/b1");
        s.push("削除");
        s.reread(1);
        assert_eq!(s.texts_of(1), ["こんにちは"]);
        assert!(!file().contains("connect_to") && !page(&s.app, 1).stale);
    }

    #[test]
    fn work_is_exported_from_the_window() {
        let work = testing::Work::new("export");
        let mut s = Screen::new(&work);
        let finish = |s: &mut Screen| {
            s.push("書き出し");
            s.until(|a| matches!(a.work.as_ref().unwrap().exporting, Some(output::Progress::Done(_))));
            s.send(vec![]);
        };
        // 書きかけのセリフも入るよう、保存してから窓を開く
        s.edit(1, "p1/b1");
        s.write("、また");
        s.push("書き出し…");
        s.send(vec![]);
        assert!(std::fs::read_to_string(work.0.join("pages/001.toml")).unwrap().contains("、また"));
        finish(&mut s);
        assert!(s.find("book.pdf を書き出しました").is_some(), "{:?}", s.texts);
        assert!(std::fs::read(work.0.join("out/book.pdf")).unwrap().starts_with(b"%PDF"));
        s.push("閉じる");
        assert!(s.work().exporting.is_none());

        // 前に書き出したものを置き換えるときは、先に知らせる
        s.push("書き出し…");
        s.send(vec![]);
        s.send(vec![]);
        assert!(s.find("既存の book.pdf を上書きします").is_some(), "{:?}", s.texts);
        s.push("PNG");
        finish(&mut s);
        assert!(s.find("2件の画像を書き出しました").is_some(), "{:?}", s.texts);
        assert!(work.0.join("out/001.png").exists() && work.0.join("out/002.png").exists());
        s.push("閉じる");

        // 見ているページだけを、レイヤーを分けて
        s.push("書き出し…");
        s.push("PSD（レイヤー分け）");
        s.push("現在のページ（1ページ）");
        finish(&mut s);
        assert!(std::fs::read(work.0.join("out/001.psd")).unwrap().starts_with(b"8BPS"));
        assert!(!work.0.join("out/002.psd").exists());
        s.push("閉じる");

        // 提出先を選ぶと、形式の欄は消え、ノンブルと同じ名前で別のフォルダに入る
        s.push("書き出し…");
        s.push("カスタム（手動設定）");
        s.push("印刷所入稿（カラー本文）");
        s.send(vec![]);
        assert!(s.find("塗り足しを含める").is_none() && s.find("形式").is_none(), "{:?}", s.texts);
        finish(&mut s);
        assert!(std::fs::read(work.0.join("out/print-color/001.psd")).unwrap().starts_with(b"8BPS"));
        s.push("閉じる");
        // 自分で決めるときは、トンボと2値も選べる
        s.push("書き出し…");
        s.push("印刷所入稿（カラー本文）");
        s.push("カスタム（手動設定）");
        s.push("PNG");
        s.push("トンボ");
        s.push("隠しノンブル");
        s.push("カラーのまま");
        s.push("モノクロ2値（網点化）");
        finish(&mut s);
        assert_eq!(std::fs::read(work.0.join("out/print/001.png")).unwrap()[24..26], [1, 0]);
        s.push("閉じる");
        s.push("書き出し…");
        s.push("トンボ");
        s.push("隠しノンブル");
        s.push("キャンセル");

        // 電子書籍には、作者がいないことを知らせる
        s.push("書き出し…");
        s.push("電子書籍（EPUB）");
        s.push("すべて");
        s.send(vec![]);
        assert!(s.find("塗り足しを含める").is_none() && s.find("画像の高さ（px）").is_some(), "{:?}", s.texts);
        finish(&mut s);
        assert!(s.find("book.epub を書き出しました").is_some(), "{:?}", s.texts);
        assert!(s.texts.iter().any(|t| t.0.starts_with("作者名が設定されていません")), "{:?}", s.texts);
        assert!(work.0.join("out/book.epub").exists());
        s.push("閉じる");

        // 書けないときは、理由を出す
        s.push("書き出し…");
        s.push("PSD（レイヤー分け）");
        s.push("現在のページ（1ページ）");
        s.push("キャンセル");
        std::fs::remove_file(work.0.join("out/001.psd")).unwrap();
        std::fs::create_dir(work.0.join("out/001.psd")).unwrap();
        s.push("書き出し…");
        finish(&mut s);
        assert!(s.texts.iter().any(|t| t.0.starts_with("書き出せませんでした")), "{:?}", s.texts);
    }

    #[test]
    fn keys_turn_pages() {
        let work = testing::Work::new("keys");
        let mut s = Screen::new(&work);
        assert_eq!(s.work().selected, 1);
        // 右から左へ読む本
        s.key(Key::ArrowLeft);
        assert_eq!(s.work().selected, 2);
        s.key(Key::ArrowLeft);
        assert_eq!(s.work().selected, 2);
        s.key(Key::ArrowRight);
        assert_eq!(s.work().selected, 1);
        s.key(Key::PageDown);
        s.until(|a| a.work.as_ref().unwrap().pictures.contains_key(&2));
    }

    #[test]
    fn changes_stay_until_the_page_is_seen() {
        let work = testing::Work::new("unseen");
        let mut s = Screen::new(&work);
        work.write("pages/002.toml", &PAGE.replace("こんにちは", "こんばんは"));
        s.until(|a| page(a, 2).unseen);
        assert_eq!(page(&s.app, 2).changes.len(), 1);
        assert!(page(&s.app, 1).changes.is_empty());
        // 見ると「変更」は消えるが、強調は見ている間残る
        s.key(Key::ArrowLeft);
        assert!(!page(&s.app, 2).unseen && page(&s.app, 2).changes.len() == 1);
        s.key(Key::ArrowRight);
        assert!(page(&s.app, 2).changes.is_empty());
        // 見ているページの変更は、すぐ強調する
        work.write("pages/001.toml", &PAGE.replace("おはよう", "やあ"));
        s.until(|a| !page(a, 1).changes.is_empty());
        assert!(!page(&s.app, 1).unseen);
    }

    #[test]
    fn broken_page_keeps_the_last_picture() {
        let work = testing::Work::new("stale");
        let mut s = Screen::new(&work);
        work.write("pages/001.toml", "schema = ");
        s.until(|a| page(a, 1).stale);
        assert!(page(&s.app, 1).thumb.is_some() && page(&s.app, 1).count(Severity::Error) == 1);
        work.write("pages/001.toml", PAGE);
        s.until(|a| !page(a, 1).stale);
        assert!(page(&s.app, 1).diagnostics.is_empty());
    }

    fn file(work: &testing::Work, number: u32) -> String {
        std::fs::read_to_string(work.0.join(format!("pages/00{number}.toml"))).unwrap()
    }

    fn target_text(app: &App, number: u32, target: &str) -> String {
        page(app, number).marks.iter().find(|m| m.target == target).unwrap().text.clone().unwrap()
    }

    #[test]
    fn text_is_saved_when_the_field_is_left() {
        let work = testing::Work::new("write");
        let mut s = Screen::new(&work);
        s.edit(1, "p1/b1");
        s.write("！");
        assert_eq!(s.editing().text, "おはよう！");
        assert_eq!(file(&work, 1), PAGE);
        // 別のフキダシへ
        s.edit(1, "p2/b2");
        assert!(file(&work, 1).contains("おはよう！"));
        s.write("？");
        // ページを移る
        s.app.work.as_mut().unwrap().select(&s.ctx, 2);
        assert!(file(&work, 1).contains("こんにちは？") && s.work().selected == 2);
        s.until(|a| target_text(a, 1, "p2/b2") == "こんにちは？");
        // 自分で書いたものは、変わった場所にしない
        assert!(page(&s.app, 1).changes.is_empty() && !page(&s.app, 1).unseen);
        // ほかのアプリへ移る
        s.edit(2, "p1/b1");
        s.write("〜");
        s.send(vec![Event::WindowFocused(false)]);
        assert!(file(&work, 2).contains("おはよう〜"));
        s.write("ん");
        s.key_with(Key::S, Modifiers::COMMAND);
        assert!(file(&work, 2).contains("おはよう〜ん"));
    }

    #[test]
    fn undo_covers_typing_and_edits_by_others() {
        let work = testing::Work::new("undo");
        let mut s = Screen::new(&work);
        s.edit(1, "p1/b1");
        s.write("！");
        s.key_with(Key::S, Modifiers::COMMAND);
        s.until(|a| target_text(a, 1, "p1/b1") == "おはよう！");
        // AIが、別のフキダシを直した
        let by_ai = file(&work, 1).replace("こんにちは", "こんばんは");
        work.write("pages/001.toml", &by_ai);
        s.until(|a| target_text(a, 1, "p2/b2") == "こんばんは");
        // 欄が選ばれていても、書きかけがなければページを戻す
        s.key_with(Key::Z, Modifiers::COMMAND);
        s.until(|a| target_text(a, 1, "p2/b2") == "こんにちは");
        assert_eq!(s.editing().text, "おはよう！");
        s.key_with(Key::Z, Modifiers::COMMAND);
        s.until(|a| a.work.as_ref().unwrap().editing.as_ref().unwrap().text == "おはよう");
        assert!(!s.editing().dirty());
        s.key_with(Key::Y, Modifiers::COMMAND);
        s.key_with(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
        s.until(|a| target_text(a, 1, "p2/b2") == "こんばんは");
        assert_eq!(file(&work, 1), by_ai);
    }

    #[test]
    fn edits_by_others_while_writing() {
        let work = testing::Work::new("both");
        let mut s = Screen::new(&work);
        s.edit(1, "p1/b1");
        s.write("！");
        // 別のフキダシなら、両方残る
        work.write("pages/001.toml", &PAGE.replace("こんにちは", "こんばんは"));
        s.until(|a| target_text(a, 1, "p2/b2") == "こんばんは");
        assert!(s.editing().problem.is_none() && s.editing().dirty());
        // 同じフキダシなら、決めるまで離れない
        work.write("pages/001.toml", &PAGE.replace("おはよう", "AIの文"));
        s.until(|a| a.work.as_ref().unwrap().editing.as_ref().unwrap().problem.is_some());
        s.app.work.as_mut().unwrap().select(&s.ctx, 2);
        assert_eq!((s.work().selected, s.editing().text.as_str()), (1, "おはよう！"));
        assert!(file(&work, 1).contains("AIの文"));
        // 相手の文にすると、続けて書ける
        let ctx = s.ctx.clone();
        let w = s.app.work.as_mut().unwrap();
        w.editing.as_mut().unwrap().discard();
        assert!(w.leave(&ctx));
        assert!(file(&work, 1).contains("AIの文"));
    }

    #[test]
    fn converting_text_does_not_move_to_the_next_field() {
        use eframe::egui::ImeEvent;
        let work = testing::Work::new("ime");
        let mut s = Screen::new(&work);
        s.edit(1, "p1/b1");
        let preedit = |text: &str| Event::Ime(ImeEvent::Preedit { text: text.into(), active_range_chars: None });
        s.send(vec![preedit("ね")]);
        // 変換中は、ほかのアプリへ移っても待つ
        s.send(vec![Event::WindowFocused(false)]);
        assert_eq!(file(&work, 1), PAGE);
        s.edit(1, "p2/b2");
        s.send(vec![preedit(""), Event::Ime(ImeEvent::Commit("ね".into()))]);
        assert_eq!(s.editing().text, "こんにちは");
        assert!(file(&work, 1).contains("おはようね"));
        s.send(vec![preedit("犬")]);
        s.send(vec![preedit(""), Event::Ime(ImeEvent::Commit("犬".into()))]);
        assert_eq!(s.editing().text, "こんにちは犬");
    }

    #[test]
    fn saved_text_is_not_replaced_by_an_older_reading() {
        let work = testing::Work::new("order");
        let mut s = Screen::new(&work);
        s.edit(1, "p1/b1");
        for (i, c) in ["一", "二", "三", "四", "五"].iter().enumerate() {
            s.write(c);
            s.key_with(Key::S, Modifiers::COMMAND);
            assert_eq!(s.editing().text.chars().count(), 5 + i);
            assert!(s.editing().problem.is_none());
        }
        // 途中で読んだ古いページが届いても、欄の文は変わらない
        for _ in 0..80 {
            s.send(vec![]);
            assert_eq!(s.editing().text, "おはよう一二三四五");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(s.editing().text, "おはよう一二三四五");
        assert!(!s.editing().dirty() && page(&s.app, 1).changes.is_empty());
    }

    /// 3つのフキダシが、左のコマに並んだページ
    const THREE: &str = r#"schema = 1
[layout]
rows = [{ height = 1, panels = ["p1", "p2"] }]
[[panel]]
id = "p1"
[[panel]]
id = "p2"
[[balloon]]
id = "a"
panel = "p1"
at = [0.7, 0.2]
text = "ああ"
[[balloon]]
id = "b"
panel = "p1"
at = [0.6, 0.32]
text = "いい"
[[balloon]]
id = "c"
panel = "p2"
at = [0.3, 0.8]
text = "うう"
"#;

    impl Screen {
        /// Shiftを押しながら、ほかの入力をする
        fn with_shift(&mut self, act: impl FnOnce(&mut Self)) {
            self.send(vec![Event::ModifiersChanged(Modifiers::SHIFT)]);
            act(self);
            self.send(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        }
    }

    #[test]
    fn many_balloons_are_chosen_moved_aligned_and_removed() {
        let work = testing::Work::new("group");
        work.write("pages/001.toml", THREE);
        let mut s = Screen::new(&work);
        let at = |work: &testing::Work, i: usize| read(work, 1).balloons[i].at;
        // Shiftを押しながら、1つずつ足す。もう一度押すと外れる
        let (a, b, c) = (s.center("p1/a"), s.center("p1/b"), s.center("p2/c"));
        s.click(s.at(a));
        s.with_shift(|s| s.click(s.at(b)));
        assert_eq!(s.work().group(), ["a", "b"]);
        assert!(s.work().editing.is_none());
        s.send(vec![]);
        assert!(s.find("フキダシ 2個を選択中").is_some(), "{:?}", s.texts);
        s.with_shift(|s| s.click(s.at(c)));
        s.with_shift(|s| s.click(s.at(b)));
        assert_eq!(s.work().group(), ["a", "c"]);

        // 1つをドラッグすると、選んだものが一緒に動く。1回で戻る
        let before = [at(&work, 0), at(&work, 1), at(&work, 2)];
        s.drag(a, [-11.0, 17.0]);
        s.reread(1);
        let moved = [0, 2].map(|i| [at(&work, i)[0] - before[i][0], at(&work, i)[1] - before[i][1]]);
        assert!(moved.iter().all(|m| m[0] < -0.05 && m[1] > 0.03), "{moved:?}");
        assert_eq!(at(&work, 1), before[1]);
        assert_eq!(s.work().group(), ["a", "c"]);
        s.key_with(Key::Z, Modifiers::COMMAND);
        s.reread(1);
        assert_eq!(file(&work, 1), THREE);

        // 囲んで足し、上をそろえる
        s.with_shift(|s| s.drag([b[0] - 25.0, b[1] - 20.0], [30.0, 30.0]));
        assert_eq!(s.work().group(), ["a", "c", "b"]);
        s.push(icons::ALIGN_TOP);
        s.reread(1);
        let top = |s: &Screen, id: &str| page(&s.app, 1).rect_of(id).unwrap()[1];
        let tops = ["p1/a", "p1/b", "p2/c"].map(|id| top(&s, id));
        assert!(tops.iter().all(|t| (t - tops[0]).abs() < 0.2), "{tops:?}");

        // 矢印キーと、消すのも、まとめて
        let before = at(&work, 1);
        s.key(Key::ArrowRight);
        s.until(|a| a.work.as_ref().unwrap().nudge.is_none());
        s.reread(1);
        assert!(at(&work, 1)[0] > before[0] && read(&work, 1).balloons.len() == 3);
        s.push("トゲ");
        s.added();
        assert_eq!(file(&work, 1).matches("shape = \"burst\"").count(), 3);
        s.key(Key::Delete);
        s.reread(1);
        assert!(read(&work, 1).balloons.is_empty() && s.work().group().is_empty());
        s.key_with(Key::Z, Modifiers::COMMAND);
        s.reread(1);
        // 全部選ぶのと、選ぶのをやめる
        s.key_with(Key::A, Modifiers::COMMAND);
        assert_eq!(s.work().group().len(), 3);
        s.key(Key::Escape);
        assert!(s.work().group().is_empty());
    }

    #[test]
    fn a_dragged_balloon_sticks_to_its_neighbors() {
        let work = testing::Work::new("stick");
        work.write("pages/001.toml", THREE);
        let mut s = Screen::new(&work);
        let (a, b) = (s.center("p1/a"), s.center("p1/b"));
        // 左右の中央が、aとほぼそろう所まで
        let by = [a[0] - b[0] + 0.6, 7.0];
        let end = s.pull(b, by);
        assert!(!s.work().stuck.is_empty());
        s.button(end, false);
        s.reread(1);
        assert!((s.center("p1/b")[0] - a[0]).abs() < 0.11, "{:?} {a:?}", s.center("p1/b"));
        // Ctrlを押している間は、吸い付かない
        s.key_with(Key::Z, Modifiers::COMMAND);
        s.reread(1);
        let end = s.pull(b, by);
        s.send(vec![Event::ModifiersChanged(Modifiers::COMMAND)]);
        s.send(vec![Event::PointerMoved(end)]);
        assert!(s.work().stuck.is_empty());
        s.button(end, false);
        s.send(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        s.reread(1);
        assert!((s.center("p1/b")[0] - a[0] - 0.6).abs() < 0.2, "{:?} {a:?}", s.center("p1/b"));
    }

    #[test]
    fn balloons_are_copied_to_another_page() {
        let work = testing::Work::new("copy");
        work.write("pages/001.toml", THREE);
        let mut s = Screen::new(&work);
        let (a, b) = (s.center("p1/a"), s.center("p1/b"));
        // セリフの欄を選んでいても、文字を選んでいなければ、フキダシをコピーする
        s.click(s.at(a));
        s.send(vec![Event::Copy]);
        s.key_with(Key::V, Modifiers::COMMAND);
        s.added();
        assert_eq!((read(&work, 1).balloons.len(), s.editing().id.as_str()), (4, "b1"));
        assert!(read(&work, 1).balloons[1].text.contains("ああ"), "もとの次に入る");
        s.key_with(Key::Z, Modifiers::COMMAND);
        s.reread(1);
        assert_eq!(file(&work, 1), THREE);
        // 欄で選んだ文字のコピーと、ふつうの文の貼り付けは、じゃましない
        s.click(s.at(a));
        s.send(vec![]);
        s.key_with(Key::A, Modifiers::COMMAND);
        s.send(vec![Event::Copy]);
        s.send(vec![Event::Paste("やあ".into())]);
        assert_eq!(s.editing().text, "やあ");
        s.key_with(Key::S, Modifiers::COMMAND);
        s.reread(1);

        // 2つまとめて切り取り、次のページに貼る
        s.click(s.at(a));
        s.with_shift(|s| s.click(s.at(b)));
        assert_eq!(s.work().group(), ["a", "b"]);
        s.send(vec![Event::Cut]);
        s.reread(1);
        assert_eq!(read(&work, 1).balloons.len(), 1);
        let ctx = s.ctx.clone();
        s.app.work.as_mut().unwrap().select(&ctx, 2);
        let text = group::copied(&ctx).unwrap().text();
        s.send(vec![Event::Paste(text)]);
        s.added();
        let second = read(&work, 2);
        assert_eq!(second.balloons.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["b1", "a", "b", "b2"]);
        assert_eq!((second.balloons[1].text.as_str(), second.balloons[1].at), ("やあ", [0.7, 0.2]));
        assert_eq!(s.work().group(), ["a", "b"]);

        // 右クリックした所にも貼れる
        let target = page(&s.app, 2).rect_of("p2").unwrap();
        let to = [target[0] + 15.0, target[1] + 30.0];
        s.click_with(s.at(to), PointerButton::Secondary);
        s.push("ここにフキダシを貼り付け");
        s.added();
        let pasted = s.work().group();
        assert_eq!((read(&work, 2).balloons.len(), pasted.len()), (6, 2));
        let inside = read(&work, 2).balloons.iter().filter(|b| pasted.contains(&b.id) && b.panel == "p2").count();
        assert_eq!(inside, 2);
    }

    #[test]
    fn result_leads_to_its_place() {
        let work = testing::Work::new("results");
        // 2ページだけに、小さすぎる文字の注意を出す
        work.write("pages/002.toml", &PAGE.replace("id = \"b2\"", "id = \"b2\"\nfont_scale = 0.4"));
        let mut s = Screen::new(&work);
        assert_eq!(page(&s.app, 2).diagnostics[0].target, "p2/b2");
        let row = s.texts.iter().find(|t| t.0.starts_with("2ページ p2/b2")).unwrap().1;
        s.click(row.center());
        assert_eq!(s.work().picked, Some((2, "p2/b2".into())));
        assert_eq!((s.work().selected, s.editing().text.as_str()), (2, "こんにちは"));
        assert!(page(&s.app, 2).rect_of("p2/b2").is_some());
    }

    #[test]
    fn chosen_fix_is_applied_after_the_text_is_saved() {
        let work = testing::Work::new("fix");
        work.write("pages/001.toml", &PAGE.replace("id = \"b2\"", "id = \"b2\"\nfont_scale = 0.4"));
        let mut s = Screen::new(&work);
        let fix = page(&s.app, 1).diagnostics[0].fixes[0].clone();
        s.edit(1, "p1/b1");
        s.write("！");
        let ctx = s.ctx.clone();
        s.app.work.as_mut().unwrap().fix(&ctx, 1, fix.clone());
        s.until(|a| page(a, 1).diagnostics.is_empty());
        let saved = file(&work, 1);
        assert!(saved.contains("おはよう！") && !saved.contains("font_scale = 0.4"), "{saved}");
        assert_eq!(s.work().notice, None);
        // 直した場所は強調する
        s.until(|a| page(a, 1).changes.iter().any(|c| c.target == "p2/b2"));
        // もう候補にない直し方は使わない
        s.app.work.as_mut().unwrap().fix(&ctx, 1, fix);
        assert_eq!(file(&work, 1), saved);
        assert!(s.work().notice.is_some());
        // 直したぶんだけを戻せる
        s.key_with(Key::Z, Modifiers::COMMAND);
        s.until(|a| !page(a, 1).diagnostics.is_empty());
        assert!(file(&work, 1).contains("おはよう！"));
    }

    fn read(work: &testing::Work, number: u32) -> Page {
        komagumi_core::Project::open(&work.0).unwrap().page(number).unwrap()
    }

    #[test]
    fn dragging_a_balloon_moves_it() {
        let work = testing::Work::new("drag");
        let mut s = Screen::new(&work);
        let before = s.center("p1/b1");
        let end = s.pull(before, [-14.0, 30.0]);
        // 離すまでは、絵だけが変わる
        s.until(|a| on_sheet(page(a, 1).rect_of("p1/b1").unwrap()).center().y > before[1] + 29.0);
        assert_eq!(file(&work, 1), PAGE);
        s.button(end, false);
        s.reread(1);
        let after = s.center("p1/b1");
        assert!((after[0] - before[0] + 14.0).abs() < 0.3 && (after[1] - before[1] - 30.0).abs() < 0.3, "{after:?}");
        assert_ne!(read(&work, 1).balloons[0].at, [0.5, 0.5]);
        // 動かしたものが選ばれ、変わった場所にはしない。画面は動かない
        assert_eq!((s.editing().id.as_str(), s.work().fit), ("b1", true));
        assert!(page(&s.app, 1).changes.is_empty() && s.work().notice.is_none());
        // 1回で戻る
        s.key_with(Key::Z, Modifiers::COMMAND);
        assert_eq!(file(&work, 1), PAGE);
    }

    #[test]
    fn arrow_keys_move_the_picked_balloon_little_by_little() {
        let work = testing::Work::new("nudge");
        let mut s = Screen::new(&work);
        let before = s.center("p1/b1");
        let moved = |s: &mut Screen| {
            s.until(|a| a.work.as_ref().unwrap().nudge.is_none());
            s.reread(1);
            let after = s.center("p1/b1");
            [after[0] - before[0], after[1] - before[1]]
        };
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 0.2 && (a[1] - b[1]).abs() < 0.2;
        // セリフの欄で文字を打っている間は、欄の中で動く
        s.click(s.at(before));
        s.send(vec![]);
        s.key(Key::ArrowRight);
        s.click(s.at(before));
        // 欄から離れたときの保存が終わるまで待つ
        s.send(vec![]);
        for _ in 0..4 {
            s.key(Key::ArrowRight);
        }
        s.key_with(Key::ArrowDown, Modifiers::SHIFT);
        assert_eq!((file(&work, 1), s.work().selected), (PAGE.into(), 1));
        let by = moved(&mut s);
        assert!(near(by, [2.0, 5.0]), "{by:?}");
        // 続けて押したぶんは、1回で戻る
        s.key_with(Key::Z, Modifiers::COMMAND);
        assert_eq!(file(&work, 1), PAGE);
        s.reread(1);
        // 保存を待つ間に元に戻しても、別のページへ移っても、動かしたぶんは失われない
        s.key(Key::ArrowUp);
        s.send(vec![]);
        s.key(Key::PageDown);
        assert_eq!(s.work().selected, 2);
        assert!(file(&work, 1).contains("at = [0.5, 0.498]"), "{}", file(&work, 1));
        // 何も選んでいなければ、ページが変わる
        s.key(Key::ArrowRight);
        assert_eq!(s.work().selected, 1);
    }

    #[test]
    fn warnings_for_printing_are_shown_when_asked() {
        let work = testing::Work::new("printing");
        let mut s = Screen::new(&work);
        let count = |a: &App| page(a, 2).diagnostics.iter().filter(|d| d.rule == Rule::PageCount).count();
        assert_eq!(count(&s.app), 0);
        s.push("印刷用チェックを含める");
        s.until(|a| count(a) == 1);
        s.push("印刷用チェックを含める");
        s.until(|a| count(a) == 0);
    }

    #[test]
    fn dragging_elsewhere_moves_the_view() {
        let work = testing::Work::new("pan");
        let mut s = Screen::new(&work);
        let (view, [x, y]) = (s.work().view, s.center("p1/b1"));
        s.drag([x, y + 60.0], [10.0, 10.0]);
        s.send(vec![]);
        assert!(s.work().view != view && !s.work().fit);
        // 押しただけや、少しずれただけでは動かさない
        s.drag([x, y], [0.5, 0.0]);
        s.until(|a| page(a, 1).fresh());
        assert_eq!(file(&work, 1), PAGE);
    }

    #[test]
    fn balloon_is_added_changed_and_removed() {
        let work = testing::Work::new("balloon");
        let mut s = Screen::new(&work);
        let [l, t, ..] = page(&s.app, 1).rect_of("p1").unwrap();
        s.click(s.at([l + 5.0, t + 5.0]));
        assert_eq!(s.work().picked, Some((1, "p1".into())));
        s.push("フキダシを追加");
        s.added();
        // 足したフキダシが選ばれ、すぐに書き換えられる
        assert_eq!(s.editing().id, "b3");
        s.send(vec![]);
        s.send(vec![]);
        s.write("ただいま");
        assert_eq!(s.editing().text, "ただいま");
        assert!(page(&s.app, 1).changes.is_empty(), "自分で足したものは強調しない");
        // 書きかけのまま形を変えても、セリフも残る
        s.push("トゲ");
        s.reread(1);
        s.added();
        let b = read(&work, 1).balloons.into_iter().find(|b| b.id == "b3").unwrap();
        assert_eq!((b.shape.name(), b.text.as_str(), b.panel.as_str()), ("burst", "ただいま", "p1"));
        for (name, clip) in [("枠内に収める", true), ("枠外にはみ出す", false)] {
            s.push(name);
            s.reread(1);
            s.added();
            assert_eq!(read(&work, 1).balloons.iter().find(|b| b.id == "b3").unwrap().clip, clip);
        }
        s.push("削除");
        s.reread(1);
        assert!(s.work().editing.is_none());
        assert_eq!(read(&work, 1).balloons.len(), 2);
        // 全部戻すと、最初の原稿に戻る
        for _ in 0..6 {
            s.key_with(Key::Z, Modifiers::COMMAND);
            s.reread(1);
        }
        assert_eq!(file(&work, 1), PAGE);
    }

    #[test]
    fn delete_key_removes_a_dragged_balloon_but_not_text() {
        let work = testing::Work::new("delete");
        let mut s = Screen::new(&work);
        s.edit(1, "p1/b1");
        s.key(Key::Delete);
        assert_eq!(read(&work, 1).balloons.len(), 2);
        s.key(Key::Escape);
        s.drag(s.center("p1/b1"), [3.0, 3.0]);
        s.reread(1);
        s.send(vec![]);
        s.key(Key::Delete);
        s.reread(1);
        assert_eq!(read(&work, 1).balloons.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["b2"]);
    }

    #[test]
    fn panel_is_added_and_removed() {
        let work = testing::Work::new("panel");
        let mut s = Screen::new(&work);
        let [l, t, ..] = page(&s.app, 1).rect_of("p1").unwrap();
        s.click(s.at([l + 5.0, t + 5.0]));
        s.push("下");
        // 「断ち切り」の「下」が先にある
        s.reread(1);
        assert_eq!(read(&work, 1).panels[0].bleed.len(), 1);
        s.send(vec![]);
        s.scroll(-2000.0);
        let heading = s.find("隣にコマを追加").unwrap().bottom();
        let below = s.texts.iter().find(|t| t.0 == "下" && t.1.top() > heading).unwrap().1;
        s.click(below.center());
        s.added();
        let now = read(&work, 1);
        assert_eq!(now.layout.rows.iter().map(|r| r.ids().join(",")).collect::<Vec<_>>(), ["p1,p2", "p3"]);
        assert!(now.panels[0].bleed.is_empty());
        assert_eq!(s.work().picked, Some((1, "p3".into())));
        s.push("コマを削除");
        s.reread(1);
        assert_eq!(read(&work, 1).layout.rows.len(), 1);
        assert!(s.work().picked.is_none() && s.work().notice.is_none());
    }

    #[test]
    fn picture_is_put_into_the_picked_panel() {
        let (work, other) = (testing::Work::new("picking"), testing::Work::new("picking-from"));
        let gray = Rendered { width: 30, height: 40, dpi: 72.0, rgb: vec![128; 30 * 40 * 3] };
        gray.save_png(&other.0.join("cut.png")).unwrap();
        let mut s = Screen::new(&work);
        let file = [other.0.join("cut.png")];
        // コマを選んでいなければ、入れるだけ
        s.app.work.as_mut().unwrap().take_images(&s.ctx, &file);
        assert!(s.work().told.as_ref().unwrap().contains("作品フォルダの assets/cut.png にコピーしました"));
        assert!(work.0.join("assets/cut.png").exists());
        assert_eq!(read(&work, 1).panels[0].image, None);
        // 上にはお知らせが重なっているので、下のほうを押す
        let [l, _, _, b] = page(&s.app, 1).rect_of("p1").unwrap();
        s.click(s.at([l + 5.0, b - 5.0]));
        s.app.work.as_mut().unwrap().take_images(&s.ctx, &file);
        s.reread(1);
        assert_eq!(read(&work, 1).panels[0].image, Some("assets/cut.png".into()));
        assert!(s.work().told.as_ref().unwrap().contains("assets/cut.png"));
        // もう作品の中にある絵なら、コピーしたとは言わない
        s.app.work.as_mut().unwrap().take_images(&s.ctx, &[work.0.join("assets/cut.png")]);
        s.reread(1);
        assert!(s.work().told.is_none());
        s.push("画像を解除");
        s.reread(1);
        assert_eq!(read(&work, 1).panels[0].image, None);
    }

    #[test]
    fn a_figure_is_put_in_front_of_the_frame() {
        let (work, other) = (testing::Work::new("figure"), testing::Work::new("figure-from"));
        // 離れて立つ2人
        let solid = |x: u32, y: u32| (100..500).contains(&x) && y > 300 || (700..1000).contains(&x) && y > 900;
        let draw = |x, y| image::Rgba([200, 90, 60, if solid(x, y) { 255 } else { 0 }]);
        image::RgbaImage::from_fn(1200, 2000, draw).save(other.0.join("two.png")).unwrap();
        let mut s = Screen::new(&work);
        let cutout = || read(&work, 1).panels[1].cutout.clone();
        let [l, t, ..] = page(&s.app, 1).rect_of("p2").unwrap();
        s.click(s.at([l + 5.0, t + 5.0]));
        s.app.work.as_mut().unwrap().take_cutout(&s.ctx, &other.0.join("two.png"));
        s.reread(1);
        let placed = cutout().unwrap();
        assert_eq!((placed.image.to_str(), placed.edges.len()), (Some("assets/two.png"), 1));
        // 1人だけにする。一覧のページ番号にも「2」がある
        s.send(vec![]);
        let second = s.texts.iter().rfind(|t| t.0 == "2").unwrap().1;
        s.click(second.center());
        s.reread(1);
        assert!(cutout().unwrap().pick.unwrap()[0] > 0.5);
        // 飛び出す辺を足す。「断ち切り」より上にある
        s.push("左");
        s.reread(1);
        assert_eq!(cutout().unwrap().edges.len(), 2);
        // 人物の上でつかむと、コマの絵ではなく人物が動く
        let sheet = |s: &Screen| page(&s.app, 1).placed.as_ref().unwrap().0.clone();
        let before = sheet(&s).cutout_rect("p2").unwrap();
        // 真ん中にはフキダシがあるので、その下をつかむ
        let grabbed = [(before[0] + before[2]) / 2.0, before[1] + (before[3] - before[1]) * 0.75];
        s.drag(grabbed, [12.0, -9.0]);
        s.reread(1);
        let after = sheet(&s).cutout_rect("p2").unwrap();
        assert!((after[0] - before[0] - 12.0).abs() < 1.0 && (after[1] - before[1] + 9.0).abs() < 1.0, "{after:?}");
        s.send(vec![]);
        assert!(s.find("高さ").is_some() && s.work().notice.is_none());
        s.push("解除");
        s.reread(1);
        assert_eq!(cutout(), None);
    }

    #[test]
    fn things_are_added_from_the_tools_and_the_menu() {
        let work = testing::Work::new("tools");
        let mut s = Screen::new(&work);
        // コマを選んでいなければ、最初のコマに足す
        s.push("フキダシ");
        s.added();
        assert_eq!(read(&work, 1).balloons.iter().find(|b| b.id == "b3").unwrap().panel, "p1");
        // 右クリックした所に足す
        let [l, t, r, b] = page(&s.app, 1).rect_of("p2").unwrap();
        let spot = [l + (r - l) * 0.3, t + (b - t) * 0.8];
        let pos = s.at(spot);
        s.click_with(pos, PointerButton::Secondary);
        assert_eq!(s.work().picked, Some((1, "p2".into())));
        s.push("ここにフキダシを追加");
        s.added();
        let added = read(&work, 1).balloons.into_iter().find(|b| b.id == "b4").unwrap();
        assert!(
            added.panel == "p2" && (added.at[0] - 0.3).abs() < 0.02 && (added.at[1] - 0.8).abs() < 0.02,
            "{added:?}"
        );
        // フキダシの上では、フキダシのメニューになる
        let pos = s.at(s.center("p2/b4"));
        s.click_with(pos, PointerButton::Secondary);
        s.push("このフキダシを削除");
        s.reread(1);
        assert!(read(&work, 1).balloons.iter().all(|b| b.id != "b4"));
    }

    #[test]
    fn notices_are_closed_without_touching_the_page() {
        let work = testing::Work::new("notice");
        let mut s = Screen::new(&work);
        s.app.work.as_mut().unwrap().told = Some("できました".into());
        s.send(vec![]);
        s.send(vec![]);
        let (size, picked) = (s.work().visible, s.work().picked.clone());
        s.push(icons::X);
        assert!(s.work().told.is_none());
        assert_eq!((s.work().visible, s.work().picked.clone()), (size, picked));
    }

    #[test]
    fn results_are_folded_and_opened_again() {
        let work = testing::Work::new("fold");
        work.write("pages/001.toml", &PAGE.replace("id = \"b2\"", "id = \"b2\"\nfont_scale = 0.4"));
        let mut s = Screen::new(&work);
        let shown = |s: &Screen| s.texts.iter().any(|t| t.0.starts_with("1ページ p2/b2"));
        assert!(shown(&s));
        s.push("検査結果");
        s.send(vec![]);
        assert!(!shown(&s) && s.find("全ページ：エラー 0件、警告 1件").is_some());
        // 一覧の件数を押すと、開いて見せる
        s.push("警告 1件");
        s.send(vec![]);
        assert!(shown(&s));
    }

    #[test]
    fn pages_are_added_moved_and_removed() {
        let work = testing::Work::new("pages");
        let mut s = Screen::new(&work);
        work.write("pages/002.toml", &PAGE.replace("おはよう", "二"));
        s.until(|a| page(a, 2).unseen);
        s.push("ページ");
        s.reread_all();
        // 選んでいた1ページの次に入る
        assert_eq!((s.work().selected, s.work().pages.len()), (2, 3));
        assert_eq!(s.texts_of(3)[0], "二");
        assert!(s.work().pages.values().all(|p| p.changes.is_empty()));
        s.push(icons::ARROW_DOWN);
        s.reread_all();
        assert_eq!((s.work().selected, s.texts_of(2)[0]), (3, "二"));
        s.push(icons::TRASH);
        s.reread_all();
        assert_eq!((s.work().selected, s.work().pages.len()), (2, 2));
        for pages in [3, 3, 2] {
            s.until(|a| a.work.as_ref().unwrap().order.undo.is_some());
            s.push("構成を戻す");
            s.reread_all();
            assert_eq!(s.work().pages.len(), pages);
        }
        assert_eq!((s.texts_of(1)[0], s.texts_of(2)[0]), ("おはよう", "二"));
    }

    #[test]
    fn number_of_warnings_leads_to_the_results() {
        let work = testing::Work::new("count");
        // 2ページだけに、小さすぎる文字の注意を2件出す
        let small = PAGE.replace("text = ", "font_scale = 0.2\ntext = ");
        work.write("pages/002.toml", &small);
        let mut s = Screen::new(&work);
        let count = page(&s.app, 2).count(Severity::Warning);
        assert_eq!(count, 2);
        s.push("警告 2件");
        assert_eq!(s.work().selected, 2);
        assert_eq!(s.work().picked.as_ref().unwrap().1, page(&s.app, 2).diagnostics[0].target);
        s.send(vec![]);
        assert!(s.find("全ページ：エラー 0件、警告 2件").is_some());
    }

    #[test]
    fn work_by_ai_is_shown() {
        let work = testing::Work::new("ai");
        let mut s = Screen::new(&work);
        assert!(s.work().activity.is_none());
        let working = komagumi_core::activity::start(&work.0, "原稿を編集する", Some(2), false);
        s.until(|a| a.work.as_ref().unwrap().activity.is_some());
        s.send(vec![]);
        assert!(s.find("AI操作中：原稿を編集する（2ページ）").is_some() && s.find("AI").is_some());
        drop(working);
    }

    /// AIが、このページを直し始める
    fn ai_edits(s: &mut Screen, work: &testing::Work, number: u32) {
        let state = |a: &App| a.work.as_ref().unwrap().activity.clone().filter(|x| x.edits && x.page == Some(number));
        let working = komagumi_core::activity::start(&work.0, "ページを編集する", Some(number), true);
        s.until(|a| state(a).is_some_and(|x| x.running));
        drop(working);
        s.until(|a| state(a).is_some_and(|x| !x.running));
        s.send(vec![]);
    }

    #[test]
    fn view_follows_the_page_ai_is_editing() {
        let work = testing::Work::new("follow");
        let mut s = Screen::new(&work);
        // 読んでいるだけでは移らない
        let reading = komagumi_core::activity::start(&work.0, "ページを読む", Some(2), false);
        s.until(|a| a.work.as_ref().unwrap().activity.is_some());
        s.send(vec![]);
        assert_eq!(s.work().selected, 1);
        drop(reading);
        ai_edits(&mut s, &work, 2);
        assert_eq!(s.work().selected, 2);
        // 人がほかのページを見に行ったら、同じページの続きでは連れ戻さない
        s.key(Key::PageUp);
        assert_eq!(s.work().selected, 1);
        ai_edits(&mut s, &work, 2);
        assert_eq!(s.work().selected, 1);
        ai_edits(&mut s, &work, 1);
        ai_edits(&mut s, &work, 2);
        assert_eq!(s.work().selected, 2);
        // 切ってあれば移らない
        s.push("AIに追従");
        ai_edits(&mut s, &work, 1);
        assert_eq!(s.work().selected, 2);
        // 付け直すと、そのとき直しているページへ移る
        s.push("AIに追従");
        s.send(vec![]);
        assert_eq!(s.work().selected, 1);
    }

    #[test]
    fn view_does_not_leave_while_a_person_is_writing() {
        let work = testing::Work::new("busy");
        let mut s = Screen::new(&work);
        s.edit(1, "p1/b1");
        s.write("まだ書いて");
        ai_edits(&mut s, &work, 2);
        assert_eq!((s.work().selected, s.editing().text.as_str()), (1, "おはようまだ書いて"));
        // 書き終えて欄を離れたら移る。書いたものは保存してある
        let [l, t, ..] = page(&s.app, 1).rect_of("p1").unwrap();
        s.click(s.at([l + 5.0, t + 5.0]));
        s.until(|a| a.work.as_ref().unwrap().selected == 2);
        assert_eq!(read(&work, 1).balloons[0].text, "おはようまだ書いて");
    }

    #[test]
    fn page_made_by_ai_is_shown_when_it_is_ready() {
        let work = testing::Work::new("made");
        let mut s = Screen::new(&work);
        let working = komagumi_core::activity::start(&work.0, "ページを足す", Some(3), true);
        s.until(|a| a.work.as_ref().unwrap().activity.is_some());
        assert_eq!(s.work().selected, 1);
        work.write("pages/003.toml", PAGE);
        drop(working);
        s.until(|a| a.work.as_ref().unwrap().selected == 3);
    }

    #[test]
    fn english_balloons_lie_across_unless_told_otherwise() {
        let work = testing::Work::new("english");
        work.write(BOOK_FILE, "schema = 1\ntitle = \"Trial\"\nlanguage = \"en\"\n");
        let mut s = Screen::new(&work);
        s.push("タイトル");
        s.added();
        let written = || std::fs::read_to_string(work.0.join("pages/001.toml")).unwrap();
        assert!(written().contains("text = \"Title\""), "{}", written());
        s.send(vec![]);
        s.push("横書き");
        s.reread(1);
        assert!(written().contains("horizontal = false"), "{}", written());
        s.push("横書き");
        s.reread(1);
        assert!(!written().contains("horizontal = false"), "{}", written());
        assert!(read(&work, 1).balloons.iter().all(|b| b.horizontal));
    }

    #[test]
    fn title_is_added_and_turned_sideways() {
        let work = testing::Work::new("title");
        let mut s = Screen::new(&work);
        s.push("タイトル");
        s.added();
        assert_eq!(s.editing().id, "t1");
        let title = |work: &testing::Work| read(work, 1).balloons.into_iter().find(|b| b.id == "t1").unwrap();
        assert_eq!((title(&work).panel.as_str(), title(&work).horizontal), ("header", true));
        s.send(vec![]);
        s.push("横書き");
        s.reread(1);
        assert!(!title(&work).horizontal);
        // コマの中のフキダシと同じように動かせる
        let from = title(&work).at;
        s.drag(s.center("header/t1"), [0.0, 40.0]);
        s.reread(1);
        assert!(title(&work).at[1] > from[1] + 0.1 && s.work().notice.is_none(), "{:?}", s.work().notice);
        // 形を付けると、回した角度は消える
        let turned = file(&work, 1).replace("shape = \"none\"", "shape = \"none\"\nangle = 10");
        work.write("pages/001.toml", &turned);
        s.until(|a| page(a, 1).placed.as_ref().unwrap().1.balloons.iter().any(|b| b.angle == 10.0));
        s.send(vec![]);
        s.push("楕円");
        s.reread(1);
        assert_eq!((title(&work).shape.name(), title(&work).angle), ("ellipse", 0.0), "{:?}", s.work().notice);
    }

    #[test]
    fn new_work_is_made_and_opened() {
        let work = testing::Work::new("new");
        let mut s = Screen::new(&work);
        s.push("新規作成…");
        s.app.making.as_mut().unwrap().place = work.0.clone();
        s.send(vec![]);
        s.push("作成");
        assert!(s.app.making.as_ref().unwrap().problem.is_some(), "名前がない");
        s.send(vec![]);
        let field = s.find("作品名").unwrap();
        s.click(field.center() + vec2(0.0, 22.0));
        s.write("雨の日");
        // 後ろの作品には触れない
        s.key_with(Key::Z, Modifiers::COMMAND);
        s.write("雨の日");
        s.push("作成");
        assert!(s.app.making.is_none());
        s.until(App::ready);
        assert_eq!(s.work().book.as_ref().unwrap().title, "雨の日");
        assert_eq!(s.work().root, work.0.join("雨の日"));
    }

    #[test]
    fn a_clicked_page_stays_in_its_place() {
        let work = testing::Work::new("still");
        for n in 3..=8 {
            work.write(&format!("pages/{n:03}.toml"), PAGE);
        }
        let mut s = Screen::new(&work);
        // 一覧に見えている、ページの番号の場所
        let places = |s: &Screen| -> BTreeMap<u32, f32> {
            let listed = s.texts.iter().filter(|t| t.1.right() < LIST);
            let found: Vec<(u32, Rect)> = listed.filter_map(|(t, place)| Some((t.parse().ok()?, *place))).collect();
            // 端で切れているものは、場所が分からない
            let whole = found.iter().map(|f| f.1.height()).fold(0.0, f32::max) - 0.1;
            found.iter().filter(|f| f.1.height() >= whole).map(|(n, place)| (*n, place.top())).collect()
        };
        let rest = |s: &mut Screen| (0..60).for_each(|_| s.send(vec![]));
        let first = places(&s);
        let row = (first[&2] - first[&1]) - (first[&3] - first[&2]);
        assert!(row > 20.0, "{first:?}");
        let click = |s: &mut Screen, number: u32, above: f32| {
            let old = places(s);
            s.click(pos2(LIST / 2.0, old[&number] - above));
            // 一覧が動くとしたら、なめらかに動くので、止まるまで待つ
            rest(s);
            assert_eq!(s.work().selected, number);
            let new = places(s);
            assert!((new[&number] - old[&number]).abs() < 0.5, "{number}を押すと動く: {old:?} -> {new:?}");
            // ボタンの場所が空くのは、選んだページの下だけ
            let usual = first[&3] - first[&2];
            for (n, top) in &new {
                let Some(next) = new.get(&(n + 1)) else { continue };
                let gap = next - top - if *n == number { row } else { 0.0 };
                assert!((gap - usual).abs() < 0.5, "{number}を押すと{n}の下が空く: {new:?}");
            }
        };
        for number in [2, 3, 1, 2, 3] {
            click(&mut s, number, 20.0);
        }
        // 先頭に残った空きは、一覧からポインターが離れると詰まる
        assert!(places(&s)[&1] > first[&1] + 20.0);
        s.send(vec![Event::PointerMoved(pos2(600.0, 400.0))]);
        rest(&mut s);
        assert!((places(&s)[&1] - first[&1]).abs() < 0.5);
        // 途中まで送ったところで、上の端が隠れたページと、下のページを押す
        for down in [-500.0, -3000.0] {
            s.scroll_at(pos2(LIST / 2.0, 500.0), down);
            rest(&mut s);
            // 押すと、下のページは見えなくなることがある
            let (top, bottom) = (*places(&s).keys().next().unwrap(), *places(&s).keys().last().unwrap());
            click(&mut s, bottom, 5.0);
            let top = top.max(*places(&s).keys().next().unwrap());
            click(&mut s, top, 5.0);
            let bottom = *places(&s).keys().last().unwrap();
            click(&mut s, bottom, 5.0);
        }
        // 空きを抱えたまま先頭に戻っても、余分な空きは残らない
        s.scroll_at(pos2(LIST / 2.0, 500.0), 5000.0);
        rest(&mut s);
        assert!((places(&s)[&1] - first[&1]).abs() < 0.5);
    }

    #[test]
    fn a_locked_page_is_only_looked_at() {
        let work = testing::Work::new("locked");
        let file = |n: u32| std::fs::read_to_string(work.0.join(format!("pages/{n:03}.toml"))).unwrap();
        let mut s = Screen::new(&work);
        let before = file(1);
        let center = |s: &Screen, id: &str| {
            let sheet = &s.work().pages[&1].placed.as_ref().unwrap().0;
            let [l, t, r, b] = sheet.rect(id).unwrap();
            [(l + r) / 2.0, (t + b) / 2.0]
        };
        let b1 = center(&s, "b1");
        s.push("このページをロック");
        s.reread(1);
        assert!(file(1).contains("locked = true"));
        let locked = file(1);
        // クリック、ドラッグ、囲む、キー、道具、ごみ箱、元に戻すのどれでも変わらない
        s.click(s.at(b1));
        assert!(s.work().editing.is_none() && s.work().picked.is_none());
        s.drag(b1, [10.0, 10.0]);
        s.key_with(Key::A, Modifiers::COMMAND);
        s.key(Key::Delete);
        assert!(s.work().group().is_empty());
        s.push("フキダシ");
        s.push(icons::TRASH);
        s.key_with(Key::Z, Modifiers::COMMAND);
        for _ in 0..20 {
            s.send(vec![]);
        }
        assert_eq!((file(1), s.work().pages.len()), (locked, 2));
        // まとめて置き換えても、ロックしたページは飛ばす
        let ctx = s.ctx.clone();
        let w = s.app.work.as_mut().unwrap();
        w.open_lines(&ctx);
        w.lines.as_mut().unwrap().set_words("おはよう", "こんばんは");
        s.send(vec![]);
        s.push("1か所をすべて置換");
        s.reread(2);
        assert!(file(1).contains("おはよう") && file(2).contains("こんばんは"));
        s.push("閉じる");
        // 外すと、元どおりになって、また直せる
        s.push("ロックを解除");
        s.reread(1);
        assert_eq!(file(1), before);
        s.click(s.at(b1));
        assert!(s.work().editing.is_some());
    }

    #[test]
    fn page_list_can_be_widened() {
        let work = testing::Work::new("list");
        work.write("pages/003.toml", PAGE);
        let mut s = Screen::new(&work);
        // 一覧の端は、ページを出す範囲の中央の動きから分かる
        let middle = |s: &Screen| s.at(s.work().visible.center().into()).x;
        let start = middle(&s);
        let edge = |s: &Screen| LIST + (middle(s) - start) * 2.0;
        for (by, expected) in [(100.0, LIST + 100.0), (900.0, LIST_RANGE[1]), (-900.0, LIST_RANGE[0])] {
            let from = pos2(edge(&s), 400.0);
            s.send(vec![Event::PointerMoved(from)]);
            s.button(from, true);
            let to = from + vec2(by, 0.0);
            s.send(vec![Event::PointerMoved(to)]);
            s.button(to, false);
            // 離したあとも、絵の大きさに押されて動かない
            for _ in 0..5 {
                s.send(vec![]);
            }
            assert!((edge(&s) - expected).abs() < 3.0, "{by}: {} != {expected}", edge(&s));
        }
    }

    #[test]
    fn escape_cancels_a_drag() {
        let work = testing::Work::new("cancel");
        let mut s = Screen::new(&work);
        let (from, view) = (s.center("p1/b1"), s.work().view);
        let end = s.pull(from, [0.0, 40.0]);
        s.key(Key::Escape);
        s.send(vec![Event::PointerMoved(end + vec2(20.0, 20.0))]);
        s.button(end, false);
        s.until(|a| (on_sheet(page(a, 1).rect_of("p1/b1").unwrap()).center().y - from[1]).abs() < 0.1);
        assert!(file(&work, 1) == PAGE && s.work().view == view);
    }

    #[test]
    fn edits_by_others_while_dragging() {
        let work = testing::Work::new("drag-both");
        let mut s = Screen::new(&work);
        // 書きかけのセリフも、別のフキダシの変更も残る
        s.edit(1, "p2/b2");
        s.write("！");
        let end = s.pull(s.center("p1/b1"), [0.0, 40.0]);
        let by_ai = file(&work, 1).replace("おはよう", "やあ");
        assert!(by_ai.contains("こんにちは！"));
        work.write("pages/001.toml", &by_ai);
        s.button(end, false);
        s.reread(1);
        let saved = read(&work, 1);
        assert_eq!((saved.balloons[0].text.as_str(), saved.balloons[1].text.as_str()), ("やあ", "こんにちは！"));
        assert!(saved.balloons[0].at[1] > 0.6);
        // 同じものが動かされていたら、上書きしない
        let end = s.pull(s.center("p1/b1"), [0.0, -40.0]);
        let by_ai = file(&work, 1).replacen("at = [0.5, 0.", "at = [0.4, 0.", 1);
        work.write("pages/001.toml", &by_ai);
        s.button(end, false);
        assert_eq!((file(&work, 1), s.work().notice.as_deref()), (by_ai, Some(moving::changed())));
        s.reread(1);
        s.drag(s.center("p1/b1"), [0.0, -40.0]);
        assert!(s.work().notice.is_none() && read(&work, 1).balloons[0].at[1] < 0.6);
    }

    #[test]
    fn tail_is_added_and_dragged() {
        let work = testing::Work::new("tail");
        let mut s = Screen::new(&work);
        s.edit(1, "p1/b1");
        let tip = |a: &App| page(a, 1).placed.as_ref().unwrap().0.tip("b1");
        assert_eq!(tip(&s.app), None);
        let (sheet, base) = page(&s.app, 1).placed.clone().unwrap();
        s.app.work.as_mut().unwrap().put(1, &base, vec![sheet.add_tail("b1").unwrap()]);
        s.reread(1);
        let from = tip(&s.app).unwrap();
        s.drag(from, [9.0, 12.0]);
        s.reread(1);
        let to = tip(&s.app).unwrap();
        assert!((to[0] - from[0] - 9.0).abs() < 0.3 && (to[1] - from[1] - 12.0).abs() < 0.3, "{from:?} {to:?}");
        assert_eq!(read(&work, 1).balloons[0].at, [0.5, 0.5]);
    }

    #[test]
    fn borders_can_be_dragged_one_after_another() {
        let work = testing::Work::new("border");
        let rows = "rows = [{ height = 1, panels = [\"p1\"] }, { height = 1, panels = [\"p2\"] }]";
        work.write("pages/001.toml", &PAGE.replace("rows = [{ height = 1, panels = [\"p1\", \"p2\"] }]", rows));
        let mut s = Screen::new(&work);
        let bottom = |s: &Screen| page(&s.app, 1).rect_of("p1").unwrap()[3];
        let start = bottom(&s);
        for _ in 0..2 {
            let from = [s.center("p1")[0], bottom(&s) + 1.0];
            s.drag(from, [5.0, 15.0]);
            s.reread(1);
        }
        assert!((bottom(&s) - start - 30.0).abs() < 0.5);
        assert!(page(&s.app, 1).changes.is_empty() && s.work().fit);
    }

    #[test]
    fn fine_values_stay_when_only_looking() {
        let work = testing::Work::new("look");
        let gray = Rendered { width: 300, height: 100, dpi: 72.0, rgb: vec![128; 300 * 100 * 3] };
        gray.save_png(&work.0.join("cut.png")).unwrap();
        // 画面のつまみの刻みに合わない値
        let source = PAGE
            .replacen("id = \"p1\"", "id = \"p1\"\nimage = \"cut.png\"\nzoom = 1.125", 1)
            .replacen("id = \"b1\"", "id = \"b1\"\nfont_scale = 0.42", 1)
            .replacen("id = \"b2\"", "id = \"b2\"\nshape = \"none\"\nangle = 7.3\nfont_scale = 2.03", 1)
            .replace("panels = [\"p1\", \"p2\"]", "panels = [\"p1\", \"p2\"], lean = [7.7], gap_between = [31.3]");
        work.write("pages/001.toml", &source);
        let mut s = Screen::new(&work);
        for target in ["p1/b1", "p2/b2"] {
            s.edit(1, target);
            assert!(s.find("文字倍率").is_some() && s.work().moving.is_none(), "{target}");
        }
        let ctx = s.ctx.clone();
        assert!(s.app.work.as_mut().unwrap().leave(&ctx));
        s.app.work.as_mut().unwrap().picked = Some((1, "p1".into()));
        (0..3).for_each(|_| s.send(vec![]));
        assert!(s.find("拡大率").is_some());
        assert!(s.app.work.as_mut().unwrap().pick_border(&ctx, Place { between: Some([1, 0]), ..Place::default() }));
        (0..3).for_each(|_| s.send(vec![]));
        assert!(s.find("コマの境界").is_some() && s.work().moving.is_none());
        assert_eq!(file(&work, 1), source);
    }

    #[test]
    fn border_is_tilted_and_spaced() {
        let work = testing::Work::new("tilt");
        let rows = "rows = [{ height = 1, panels = [\"p1\"] }, { height = 1, panels = [\"p2\"] }]";
        let source = PAGE.replace("rows = [{ height = 1, panels = [\"p1\", \"p2\"] }]", rows);
        work.write("pages/001.toml", &source);
        let mut s = Screen::new(&work);
        let place = Place::default();
        let border = |s: &Screen| s.work().border().unwrap();
        // 境界を押すと選ばれ、角度と空白の欄が出る
        let middle = [s.center("p1")[0], page(&s.app, 1).rect_of("p1").unwrap()[3] + 3.0];
        let pos = s.at(middle);
        s.click(pos);
        s.send(vec![]);
        assert_eq!((s.work().place(), border(&s).gap), (Some(place.clone()), 6.0));
        assert!(s.find("段の境界").is_some() && s.find("傾き").is_some() && s.find("間隔").is_some());
        // 端をつかむと傾く
        s.drag(border(&s).line[0], [0.0, 5.0]);
        s.reread(1);
        assert_eq!((read(&work, 1).layout.rows[0].slant, border(&s).tilt), (10.0, 10.0));
        // つまみで空白を変えても、傾きは残る。動かしている間は保存しない
        let slide =
            |s: &mut Screen, gap| s.app.work.as_mut().unwrap().change_border(|sheet| sheet.space_border(&place, gap));
        slide(&mut s, 20.0);
        assert_eq!((border(&s).gap, read(&work, 1).layout.rows[0].gap_below), (20.0, None));
        s.send(vec![]);
        // 読み直すまでの間に動かしても、前の変更を消さない
        slide(&mut s, 1.0);
        s.reread(1);
        let row = read(&work, 1).layout.rows[0].clone();
        assert_eq!((row.slant, row.gap_below), (10.0, Some(20.0)));
        // 同じ段を先に書き換えられていたら、上書きしない
        slide(&mut s, 0.0);
        let by_ai = file(&work, 1).replace("slant = 10", "slant = 4");
        work.write("pages/001.toml", &by_ai);
        s.send(vec![]);
        assert_eq!((file(&work, 1), s.work().notice.as_deref()), (by_ai, Some(moving::changed())));
        s.reread(1);
        // 押すだけで元に戻せる
        for name in ["水平・垂直に戻す", "既定の間隔（6mm）に戻す"] {
            s.push(name);
            s.reread(1);
            s.send(vec![]);
        }
        assert_eq!(file(&work, 1), source);
        // ほかのものを選ぶと、境界は選ばれなくなる
        s.edit(1, "p1/b1");
        assert!(s.work().place().is_none() && s.work().border().is_none());
    }

    #[test]
    fn picture_is_moved_and_enlarged_after_the_panel_is_picked() {
        let work = testing::Work::new("picture");
        let gray = Rendered { width: 300, height: 100, dpi: 72.0, rgb: vec![128; 300 * 100 * 3] };
        gray.save_png(&work.0.join("cut.png")).unwrap();
        work.write("pages/001.toml", &PAGE.replacen("id = \"p1\"", "id = \"p1\"\nimage = \"cut.png\"", 1));
        let mut s = Screen::new(&work);
        let [x, y] = s.center("p1/b1");
        let place = [x, y + 60.0];
        // 選ぶまでは、絵は動かない
        s.drag(place, [10.0, 0.0]);
        assert_eq!(read(&work, 1).panels[0].focus, [0.5, 0.5]);
        s.send(vec![]);
        let pos = s.at(place);
        s.click(pos);
        assert_eq!(s.work().picked, Some((1, "p1".into())));
        s.drag(place, [10.0, 0.0]);
        s.reread(1);
        let focus = read(&work, 1).panels[0].focus;
        assert!(focus[0] < 0.49 && focus[1] == 0.5, "{focus:?}");
        s.app.work.as_mut().unwrap().zoom("p1", 1.8);
        s.send(vec![]);
        s.reread(1);
        let panel = &read(&work, 1).panels[0];
        assert_eq!((panel.zoom, panel.focus), (1.8, focus));
        assert_eq!(page(&s.app, 1).placed.as_ref().unwrap().0.zoom_of("p1"), Some(1.8));
    }

    #[test]
    fn fix_works_after_another_page_was_saved() {
        let work = testing::Work::new("fix-other");
        work.write("pages/002.toml", &PAGE.replace("id = \"b2\"", "id = \"b2\"\nfont_scale = 0.4"));
        let mut s = Screen::new(&work);
        s.edit(1, "p1/b1");
        s.write("！");
        s.key_with(Key::S, Modifiers::COMMAND);
        let fix = page(&s.app, 2).diagnostics[0].fixes[0].clone();
        let ctx = s.ctx.clone();
        s.app.work.as_mut().unwrap().fix(&ctx, 2, fix);
        s.until(|a| page(a, 2).diagnostics.is_empty());
        // 戻すものがなくて何も変わらなかったあとも、使える
        s.app.work.as_mut().unwrap().travel(&ctx, Step::Redo);
        assert!(s.work().notice.is_some());
        s.reread(1);
    }

    #[test]
    fn work_is_found_from_a_file_inside() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/sample");
        for inside in ["", "komagumi.toml", "pages", "pages/001.toml"] {
            assert!(root_of(&sample.join(inside)).join(BOOK_FILE).exists(), "{inside}");
        }
        assert_eq!(root_of(Path::new("/ない/フォルダ")).file_name().unwrap(), "フォルダ");
    }

    #[test]
    fn settings_of_the_whole_work_are_changed() {
        let work = testing::Work::new("settings");
        let mut s = Screen::new(&work);
        let book = || std::fs::read_to_string(work.0.join(BOOK_FILE)).unwrap();
        let first = book();
        s.edit(1, "p1/b1");
        s.push("作品設定");
        assert!(s.work().settings.is_some() && s.work().editing.is_none());
        s.push("B5（雑誌・同人誌）");
        s.push("A5");
        s.reread_all();
        assert!(book().contains("size = [148, 210]"), "{}", book());
        for n in [1, 2] {
            assert_eq!(page(&s.app, n).size, [148.0, 210.0]);
            assert!(page(&s.app, n).changes.is_empty(), "自分で変えたものは強調しない");
        }
        // 数は、ドラッグを離したときに保存する
        let from = s.seek("14").center();
        s.send(vec![Event::PointerMoved(from)]);
        s.button(from, true);
        for i in 1..=4 {
            s.send(vec![Event::PointerMoved(from + vec2(i as f32 * 5.0, 0.0))]);
        }
        assert!(!book().contains("margin"), "{}", book());
        s.button(from + vec2(20.0, 0.0), false);
        s.reread_all();
        let margin = s.work().book.as_ref().unwrap().setting.as_ref().unwrap().book.page.margin;
        assert!(margin.top > 14.0 && margin.bottom == 14.0, "{margin:?} {}", book());

        // 設定を開いている間は、設定を戻す
        for _ in 0..2 {
            s.key_with(Key::Z, Modifiers::COMMAND);
            s.reread_all();
        }
        assert_eq!(book(), first);
        assert_eq!(file(&work, 1), PAGE);

        // 作品の名前は、ほかの所を押すと保存される
        s.scroll(2000.0);
        let title = s.texts.iter().filter(|t| t.0 == "試し").map(|t| t.1).max_by(|a, b| a.left().total_cmp(&b.left()));
        s.click(title.unwrap().center());
        s.key_with(Key::A, Modifiers::COMMAND);
        s.write("雨の日");
        assert_eq!(book(), first);
        let [l, t, ..] = page(&s.app, 1).rect_of("p1").unwrap();
        s.click(s.at([l + 5.0, t + 5.0]));
        s.reread_all();
        s.send(vec![]);
        assert!(book().contains("title = \"雨の日\""), "{}", book());
        assert!(s.work().settings.is_none(), "コマを選んだら、コマの欄に変わる");
        assert_eq!(s.work().picked, Some((1, "p1".into())));
    }

    #[test]
    fn electronic_books_get_authors_and_chapter_names() {
        let work = testing::Work::new("authors");
        let mut s = Screen::new(&work);
        let read = |name: &str| std::fs::read_to_string(work.0.join(name)).unwrap();
        s.push("作品設定");
        s.send(vec![]);
        s.push("原作者、作画者");
        s.write("原作の人、作画の人");
        s.push("作品設定");
        s.reread_all();
        assert!(read(BOOK_FILE).contains("authors = [\"原作の人\", \"作画の人\"]"), "{}", read(BOOK_FILE));

        // 話の名前は、そのページに書く。別のページへ移っても、書きかけを失わない
        s.push("第1話 はじまり");
        s.write("第1話");
        s.app.work.as_mut().unwrap().go(2);
        s.send(vec![]);
        s.send(vec![]);
        s.reread_all();
        assert!(read("pages/001.toml").contains("chapter = \"第1話\""), "{}", read("pages/001.toml"));
        assert!(!read("pages/002.toml").contains("chapter"));
    }

    #[test]
    fn what_to_draw_is_written_before_the_artwork() {
        let work = testing::Work::new("art");
        let mut s = Screen::new(&work);
        let read = || std::fs::read_to_string(work.0.join("pages/001.toml")).unwrap();
        s.app.pick(&s.ctx.clone(), 1, "p1");
        s.push("例：屋上。笑う少女、腰から上");
        s.write("雨の屋上");
        // 別のコマを選んでも、書きかけを失わない
        s.app.pick(&s.ctx.clone(), 1, "p2");
        s.send(vec![]);
        s.reread(1);
        assert!(read().contains("id = \"p1\"\nart = \"雨の屋上\""), "{}", read());
        assert_eq!(read().matches("art = ").count(), 1);

        // 書いている間にAIが同じ欄を変えたら、上書きしない
        s.app.pick(&s.ctx.clone(), 1, "p1");
        s.push("雨の屋上");
        s.write("！");
        work.write("pages/001.toml", &read().replace("雨の屋上", "晴れた屋上"));
        s.reread(1);
        s.app.pick(&s.ctx.clone(), 1, "p2");
        s.send(vec![]);
        assert!(read().contains("晴れた屋上") && !read().contains('！'), "{}", read());
        assert_eq!(s.work().notice.as_deref(), Some(moving::changed()));
    }

    #[test]
    fn styles_are_made_changed_and_removed() {
        let work = testing::Work::new("styles");
        let mut s = Screen::new(&work);
        let style = |s: &Screen, name: &str| {
            let book = &s.work().book.as_ref().unwrap().setting.as_ref().unwrap().book;
            book.styles.get(name).cloned()
        };
        s.app.set_up(&s.ctx, "styles.normal");
        s.send(vec![]);
        s.push("新規作成");
        s.send(vec![]);
        s.send(vec![]);
        s.write("大声");
        s.push("作成");
        s.reread_all();
        assert_eq!(style(&s, "大声").map(|s| (s.font, s.size)), Some(("antique".into(), 20.0)));
        // 作ったものが選ばれ、続けて直せる
        s.send(vec![]);
        s.push("アンチック体（通常のセリフ）");
        s.push("太ゴシック体（叫び・タイトル）");
        s.reread_all();
        assert_eq!(
            (style(&s, "大声").unwrap().font, style(&s, "normal").unwrap().font),
            ("gothic".into(), "antique".into())
        );
        s.push("グラデーション");
        s.reread_all();
        assert!(matches!(style(&s, "大声").unwrap().color, komagumi_core::manuscript::TextColor::Gradient(_)));
        assert!(s.work().settings.as_ref().unwrap().drawn(), "見本が出ている");

        // 使っているものは消せない。使うのをやめたら消せる
        let used = PAGE.replacen("text = ", "style = \"大声\"\ntext = ", 1);
        work.write("pages/002.toml", &used);
        s.until(|a| page(a, 2).placed.as_ref().is_some_and(|p| p.1.balloons[0].style == "大声"));
        let remove = |s: &mut Screen| {
            s.send(vec![]);
            // ページの一覧にも同じ印があるので、右の欄のものを選ぶ
            let found = s.texts.iter().filter(|t| t.0 == icons::TRASH).map(|t| t.1);
            let place = found.max_by(|a, b| a.left().total_cmp(&b.left())).unwrap();
            s.click(place.center());
            s.send(vec![]);
        };
        remove(&mut s);
        assert!(style(&s, "大声").is_some());
        work.write("pages/002.toml", PAGE);
        s.until(|a| page(a, 2).placed.as_ref().is_some_and(|p| p.1.balloons[0].style == "normal"));
        remove(&mut s);
        s.reread_all();
        assert!(
            style(&s, "大声").is_none() && !std::fs::read_to_string(work.0.join(BOOK_FILE)).unwrap().contains("大声")
        );

        // フキダシの欄から、その書体を直しに行ける
        s.edit(1, "p1/b1");
        s.send(vec![]);
        assert!(s.work().settings.is_none());
        let pencil = s.find(icons::PENCIL_SIMPLE).unwrap();
        s.click(pencil.center());
        s.send(vec![]);
        assert!(s.find("文字フチ・影").is_some(), "{:?}", s.texts);
    }

    #[test]
    fn faces_are_framed_named_and_pointed_at() {
        let work = testing::Work::new("faces");
        image::RgbImage::new(400, 600).save(work.0.join("a.png")).unwrap();
        let first = PAGE.replacen("id = \"p1\"", "id = \"p1\"\nimage = \"a.png\"", 1);
        work.write("pages/001.toml", &first);
        let mut s = Screen::new(&work);
        let [l, t, r, _] = page(&s.app, 1).rect_of("p1").unwrap();
        let pick = |s: &mut Screen| {
            s.click(s.at([l + 5.0, t + 5.0]));
            s.send(vec![]);
            assert_eq!(s.work().picked, Some((1, "p1".into())));
        };
        pick(&mut s);
        s.push("範囲をドラッグで追加");
        // 押しただけでは、選んだものも、囲む用意も変わらない
        s.click(s.at([l + 30.0, t + 30.0]));
        assert!(s.work().framing().is_some() && s.work().picked_id() == Some("p1"));
        s.drag([l + 20.0, t + 20.0], [25.0, 30.0]);
        s.reread(1);
        assert!(s.work().framing().is_none());
        let faces = |s: &Screen| page(&s.app, 1).placed.as_ref().unwrap().0.faces("p1");
        let rect = faces(&s)[0].rect;
        for (a, b) in rect.iter().zip([l + 20.0, t + 20.0, l + 45.0, t + 50.0]) {
            assert!((a - b).abs() < 0.5, "{rect:?}");
        }
        // 角で広げる。やり直すときのために、Escでやめられる
        s.pull([rect[2], rect[3]], [10.0, 5.0]);
        let (key, modifiers) = (Key::Escape, Modifiers::NONE);
        s.send(vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
        // 途中の位置で描いたものを読み直すまでは、次をつかませない
        assert!(s.work().moving.is_none() && !page(&s.app, 1).fresh());
        s.button(s.at([rect[2] + 10.0, rect[3] + 5.0]), false);
        s.reread(1);
        assert_eq!(faces(&s)[0].rect, rect);
        s.drag([rect[2], rect[3]], [10.0, 5.0]);
        s.reread(1);
        let wide = faces(&s)[0].rect;
        assert!((wide[2] - rect[2] - 10.0).abs() < 0.5 && wide[0] == rect[0], "{rect:?} {wide:?} {:?}", s.texts);

        // 名前を変えると、しっぽの相手に選べる
        let field = |s: &Screen| {
            let found = s.texts.iter().filter(|t| t.0 == "顔").map(|t| t.1);
            found.max_by(|a, b| a.left().total_cmp(&b.left())).unwrap().center()
        };
        s.send(vec![]);
        s.click(field(&s));
        s.key_with(Key::A, Modifiers::COMMAND);
        s.write("少女");
        s.click(s.at([r - 3.0, t + 3.0]));
        s.reread(1);
        assert_eq!(faces(&s)[0].label, "少女");
        // 名前は、ページの上の、枠の左上にも出る
        s.send(vec![]);
        let corner = s.at([rect[0], rect[1]]);
        let shown = |t: &&(String, Rect)| t.0 == "少女" && t.1.expand(12.0).contains(corner);
        assert!(s.texts.iter().any(|t| shown(&t)), "{corner:?} {:?}", s.texts);
        s.edit(1, "p1/b1");
        s.push("しっぽの対象：なし");
        s.push("少女");
        s.added();
        assert!(file(&work, 1).contains("tail_to = \"少女\""), "{}", file(&work, 1));
        // 消しても、しっぽは残る
        pick(&mut s);
        let found = s.texts.iter().filter(|t| t.0 == icons::TRASH && t.1.top() > 100.0).map(|t| t.1);
        let trash = found.max_by(|a, b| a.left().total_cmp(&b.left())).unwrap();
        s.click(trash.center());
        s.added();
        let page = read(&work, 1);
        assert!(page.panels[0].keepout.is_empty(), "{}", file(&work, 1));
        assert!(matches!(page.balloons[0].tail_to, Some(komagumi_core::manuscript::TailTo::At(_))));
        for _ in 0..5 {
            s.key_with(Key::Z, Modifiers::COMMAND);
            s.reread(1);
        }
        assert_eq!(file(&work, 1), first);
    }

    /// 開いたまま、`text` が最後に出ている所。右の欄は、一覧や検査結果より右にある
    fn rightmost(s: &Screen, text: &str) -> Pos2 {
        let found = s.texts.iter().filter(|t| t.0.contains(text)).map(|t| t.1);
        found.max_by(|a, b| a.left().total_cmp(&b.left())).unwrap_or_else(|| panic!("{text}: {:?}", s.texts)).center()
    }

    #[test]
    fn balloons_are_reordered_resized_moved_and_renamed() {
        let work = testing::Work::new("places");
        let mut s = Screen::new(&work);
        let ids = |s: &Screen| page(&s.app, 1).placed.as_ref().unwrap().0.order().collect::<Vec<_>>().join(" ");
        s.edit(1, "p2/b2");
        s.push("前へ");
        s.added();
        assert_eq!(ids(&s), "b2 b1");
        // 何も選んでいなければ、ページの欄に一覧が出る。行をドラッグしても並べ替えられる
        s.app.work.as_mut().unwrap().leave(&s.ctx);
        s.send(vec![]);
        s.send(vec![]);
        let (from, to) = (rightmost(&s, "1　b2　こんにちは"), rightmost(&s, "2　b1　おはよう"));
        s.send(vec![Event::PointerMoved(from)]);
        s.button(from, true);
        for i in 1..=4 {
            s.send(vec![Event::PointerMoved(from.lerp(to + vec2(0.0, 8.0), i as f32 / 4.0))]);
        }
        s.button(to + vec2(0.0, 8.0), false);
        s.added();
        assert_eq!(ids(&s), "b1 b2");

        // 角をつかんで大きくする。自動の大きさに戻せる
        s.edit(1, "p1/b1");
        s.send(vec![]);
        let left = s.find("サイズ").unwrap().left();
        let corner = s.work().size_knobs().unwrap()[2];
        s.drag(corner, [8.0, 6.0]);
        s.reread(1);
        let wide = s.work().size_knobs().unwrap()[2];
        assert!((wide[0] - corner[0] - 8.0).abs() < 0.6 && (wide[1] - corner[1] - 6.0).abs() < 0.6, "{wide:?}");
        assert!(file(&work, 1).contains("size = ["));
        // ボタンが増えても、右の欄は広がらず、ページがずれない
        assert_eq!(s.find("サイズ").unwrap().left(), left);
        s.push("自動");
        s.added();
        assert!(!file(&work, 1).contains("size = ["));
        s.push("折り返し：自動");
        s.push("折り返さない");
        s.added();
        assert!(file(&work, 1).contains("wrap = 0"));

        // 名前を変えても、選んだままになる
        (0..4).for_each(|_| s.scroll(120.0));
        let tag = s.texts.iter().filter(|t| t.0 == icons::TAG).map(|t| t.1);
        let tag = tag.max_by(|a, b| a.left().total_cmp(&b.left()));
        s.click(tag.unwrap().center());
        s.send(vec![]);
        s.key_with(Key::A, Modifiers::COMMAND);
        s.write("挨拶");
        s.push("変更");
        s.added();
        assert!(file(&work, 1).contains("id = \"挨拶\"") && s.editing().id == "挨拶");
        // 別のコマに入れると、読む順も後ろになる
        s.push("配置先：コマ p1");
        s.push("コマ p2");
        s.added();
        assert!(file(&work, 1).contains("panel = \"p2\"") && !file(&work, 1).contains("panel = \"p1\""));
        assert!(page(&s.app, 1).changes.is_empty(), "{:?}", page(&s.app, 1).changes);
        for _ in 0..8 {
            s.key_with(Key::Z, Modifiers::COMMAND);
            s.reread(1);
        }
        assert_eq!(file(&work, 1), PAGE);
    }

    #[test]
    fn panels_are_laid_over_bent_and_swapped() {
        let work = testing::Work::new("shapes");
        let mut s = Screen::new(&work);
        s.push("コマ");
        s.push("重ねコマを追加");
        s.added();
        let points = |s: &Screen| s.work().outline().unwrap();
        assert_eq!((s.work().picked_id(), points(&s).len()), (Some("p3"), 4));
        // 角を動かし、辺の途中から角を増やす
        let old = points(&s);
        s.drag(old[1], [12.0, -9.0]);
        s.reread(1);
        assert!((points(&s)[1][0] - old[1][0] - 12.0).abs() < 0.6, "{:?}", points(&s));
        let (a, b) = (points(&s)[2], points(&s)[3]);
        s.drag([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], [0.0, 15.0]);
        s.reread(1);
        assert_eq!(points(&s).len(), 5);
        s.send(vec![]);
        s.push("最背面へ");
        s.added();
        assert!(page(&s.app, 1).placed.as_ref().unwrap().1.panels[0].id == "p3");
        s.push("通常の段組みに戻す");
        s.added();
        assert!(!file(&work, 1).contains("polygon") && file(&work, 1).contains("[\"p3\"]"), "{}", file(&work, 1));

        // 隣と入れ替える
        s.click(s.at(page(&s.app, 1).rect_of("p1").map(|[l, t, ..]| [l + 5.0, t + 5.0]).unwrap()));
        s.send(vec![]);
        s.send(vec![]);
        assert_eq!(s.work().picked_id(), Some("p1"));
        let old = page(&s.app, 1).rect_of("p1").unwrap();
        let heading = s.find("隣のコマと入れ替え").unwrap().bottom();
        let left = s.texts.iter().find(|t| t.0 == "左" && t.1.top() > heading).unwrap().1.center();
        s.click(left);
        s.added();
        assert!(page(&s.app, 1).rect_of("p1").unwrap()[0] < old[0] - 20.0);
        s.push("自由変形（多角形）に変換");
        s.added();
        assert_eq!(file(&work, 1).matches("polygon").count(), 3);
        assert!(s.work().outline().is_some() && !page(&s.app, 1).stale);
    }

    #[test]
    fn one_page_has_its_own_settings() {
        let work = testing::Work::new("sheet");
        let mut s = Screen::new(&work);
        s.send(vec![]);
        // 空きを、数を打って決める
        let label = s.find("上部空き（ヘッダー）").unwrap();
        let value = s.texts.iter().find(|t| t.0 == "0" && (t.1.center().y - label.center().y).abs() < 6.0);
        s.click(value.unwrap().1.center());
        s.key_with(Key::A, Modifiers::COMMAND);
        s.write("20");
        s.key(Key::Enter);
        s.added();
        assert!(file(&work, 1).contains("top = 20"), "{}", file(&work, 1));
        s.push("個別設定");
        s.added();
        assert!(file(&work, 1).contains("background_color = \"#ffffff\""));
        // 番号を入れる作品では、ページごとに消せる
        work.write(BOOK_FILE, "schema = 1\n[page]\npage_number = true\n");
        s.until(|a| {
            a.work.as_ref().unwrap().book.as_ref().unwrap().setting.as_ref().unwrap().book.page.page_number.is_some()
        });
        s.reread_all();
        s.push("このページにページ番号を表示");
        s.added();
        assert!(file(&work, 1).contains("page_number = false"));
        // 重ねて見る表示は、ファイルを変えない
        let before = file(&work, 1);
        s.push("ガイド");
        for name in ["ID・保護領域", "グリッド", "読む順"] {
            s.push(name);
        }
        s.until(|a| a.work.as_ref().unwrap().worker.updates().count() == 0);
        s.send(vec![]);
        let w = s.work();
        assert!(w.guides.ids && w.guides.grid && w.numbered && w.order_marks().len() == 2);
        assert_eq!(file(&work, 1), before);
    }

    #[test]
    fn past_versions_are_chosen_from_the_list() {
        let work = testing::Work::new("past");
        let mut s = Screen::new(&work);
        for text in ["一", "二", "三"] {
            s.edit(1, "p1/b1");
            s.key_with(Key::A, Modifiers::COMMAND);
            s.write(text);
            s.key_with(Key::S, Modifiers::COMMAND);
            s.reread(1);
        }
        s.push(icons::CLOCK_COUNTER_CLOCKWISE);
        s.send(vec![]);
        s.send(vec![]);
        let rows: Vec<_> = s.texts.iter().filter(|t| t.0 == "この版へ戻す").map(|t| t.1).collect();
        assert_eq!(rows.len(), 4, "{:?}", s.texts);
        // 新しい順なので、最後が初めの原稿
        s.click(rows[3].center());
        s.reread(1);
        assert_eq!(file(&work, 1), PAGE);
        // 取り消した側の版も選べる
        s.send(vec![]);
        s.send(vec![]);
        s.click(rows[1].center());
        s.reread(1);
        assert!(file(&work, 1).contains("二"), "{}", file(&work, 1));
        s.push("ページ構成");
        s.push("すべて");
        s.send(vec![]);
        assert!(s.find("編集履歴").is_some());
        s.push(icons::CLOCK_COUNTER_CLOCKWISE);
        assert!(s.work().past.is_none());
    }

    #[test]
    fn a_page_is_written_by_hand_and_copied() {
        let work = testing::Work::new("source");
        let mut s = Screen::new(&work);
        s.push("原稿（TOML）を編集…");
        s.send(vec![]);
        // 読めない原稿は保存できない
        s.app.work.as_mut().unwrap().source.as_mut().unwrap().set_text("schema = ");
        s.send(vec![]);
        s.push("このページに保存");
        assert_eq!(file(&work, 1), PAGE);
        let mine = PAGE.replace("おはよう", "書いた");
        s.app.work.as_mut().unwrap().source.as_mut().unwrap().set_text(&mine);
        // 書きかけは、1回では閉じない
        s.send(vec![]);
        s.push("閉じる");
        assert!(s.work().source.is_some());
        // 書いている間にAIが変えたら、どちらにするか聞く
        work.write("pages/001.toml", &PAGE.replace("こんにちは", "AI"));
        s.push("このページに保存");
        s.send(vec![]);
        s.send(vec![]);
        assert!(file(&work, 1).contains("AI"));
        s.push("自分の編集で上書き保存");
        s.reread_all();
        assert!(s.work().source.is_none() && file(&work, 1) == mine);
        // 書いた原稿を、次のページとして足す
        s.push("原稿（TOML）を編集…");
        s.send(vec![]);
        s.push("次ページとして追加");
        s.reread_all();
        assert_eq!((s.work().selected, s.app.work.as_ref().unwrap().pages.len()), (2, 3));
        assert_eq!((file(&work, 2), file(&work, 3)), (mine.clone(), PAGE.to_owned()));
        assert_eq!(file(&work, 1), mine);
    }

    #[test]
    fn all_pages_are_seen_at_once_and_kept_as_a_picture() {
        let work = testing::Work::new("spread");
        let mut s = Screen::new(&work);
        s.push(icons::SQUARES_FOUR);
        s.send(vec![]);
        s.push("画像として保存");
        s.until(|_| work.0.join("out/overview.png").exists());
        s.until(|a| a.work.as_ref().unwrap().spread.as_ref().is_some_and(spread::Spread::kept));
        s.send(vec![]);
        // 2ページ目を押すと、移って閉じる
        let number = s.texts.iter().rfind(|t| t.0 == "2").unwrap().1;
        s.click(number.center() - vec2(0.0, 80.0));
        assert!(s.work().spread.is_none() && s.work().selected == 2);
    }

    #[test]
    fn pages_to_export_are_written_as_numbers() {
        let all = [1, 2, 3, 5, 8];
        for (text, expected) in [
            ("2", vec![2]),
            ("1-3, 8", vec![1, 2, 3, 8]),
            ("８、２～３", vec![2, 3, 8]),
            ("3-1 3", vec![1, 2, 3]),
            ("4-9", vec![5, 8]),
        ] {
            assert_eq!(output::pages_in(text, &all).unwrap(), expected, "{text}");
        }
        for bad in ["", "4", "1,,x", "1-2-3", "-3"] {
            assert!(output::pages_in(bad, &all).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_page_jumps_to_a_far_place_and_fonts_are_recorded() {
        let work = testing::Work::new("far");
        work.write("pages/003.toml", &PAGE.replace("おはよう", "三"));
        work.write("fonts.lock", "[fonts]\nantique = \"0\"\n");
        let mut s = Screen::new(&work);
        // 記録と違うフォントを、検査結果から記録し直す
        let changed = |s: &Screen| page(&s.app, 1).diagnostics.iter().any(|d| d.rule == Rule::FontChanged);
        assert!(changed(&s), "{:?}", page(&s.app, 1).diagnostics);
        s.app.pick(&s.ctx, 1, "fonts/antique");
        s.send(vec![]);
        s.send(vec![]);
        s.push("現在のフォントで記録を更新");
        s.reread_all();
        assert!(!changed(&s));

        s.push(icons::ARROWS_DOWN_UP);
        s.send(vec![]);
        s.push("3ページ目へ");
        s.reread_all();
        let moved = s.work().selected == 3 && file(&work, 2).contains("三") && file(&work, 3) == PAGE;
        assert!(moved, "{} {:?} {:?}", s.work().selected, s.work().notice, s.texts);
    }

    #[test]
    fn panels_are_cut_by_drawing_a_line() {
        let work = testing::Work::new("cut");
        let mut s = Screen::new(&work);
        let rows = || read(&work, 1).layout.rows.iter().map(|r| r.ids().join(",")).collect::<Vec<_>>().join(" ");
        let before = rows();
        let [l, t, r, b] = page(&s.app, 1).rect_of("p1").unwrap();
        let (x, y) = ((l + r) / 2.0, (t + b) / 2.0);
        s.push("分割");
        s.send(vec![]);
        assert!(s.work().cutting.is_some());
        // 引いている間は、保存しない
        let end = s.pull([l + 3.0, y], [r - l - 6.0, 0.0]);
        assert_eq!(rows(), before);
        s.button(end, false);
        s.reread(1);
        assert_eq!((rows().as_str(), read(&work, 1).panels.len()), ("p1,p3,p2", 3));
        let moved = page(&s.app, 1).rect_of("p1").unwrap();
        assert!((moved[1] - t).abs() < 0.1 && moved[3] < y && s.work().picked.is_none());
        // 続けて切れる。押しただけでは切れない
        s.click(s.at([x, t + 10.0]));
        assert!(s.work().cutting.is_some() && read(&work, 1).panels.len() == 3);
        s.drag([x, t + 5.0], [0.0, 40.0]);
        s.reread(1);
        assert_eq!(rows(), "p1,p4,p3,p2");
        // 細すぎる所では切れず、理由が出る
        s.drag([l + 4.0, y + 20.0], [0.0, 40.0]);
        s.send(vec![]);
        assert!(s.work().notice.as_ref().is_some_and(|n| n.contains("細く")) && read(&work, 1).panels.len() == 4);
        s.key(Key::Escape);
        assert!(s.work().cutting.is_none());
        // 積んだコマの境界も、ドラッグで動く
        let [.., bottom] = page(&s.app, 1).rect_of("p1").unwrap();
        s.drag([r - 20.0, bottom + 3.0], [0.0, 20.0]);
        s.reread(1);
        assert!((page(&s.app, 1).rect_of("p1").unwrap()[3] - bottom - 20.0).abs() < 0.5, "{}", file(&work, 1));
        // 切ったのは、1つずつ元に戻せる
        for _ in 0..3 {
            s.push(icons::ARROW_U_UP_LEFT);
            s.reread(1);
        }
        assert_eq!(file(&work, 1), PAGE);
    }

    #[test]
    fn a_template_keeps_what_is_in_the_panels() {
        let work = testing::Work::new("template");
        let mut s = Screen::new(&work);
        s.push("コマ割りテンプレート…");
        (0..3).for_each(|_| s.send(vec![]));
        // 2つのコマにセリフがあるので、1コマにはできない。2コマの最初のものを選ぶ
        let heading = s.find("2コマ").unwrap();
        let one = s.find("1コマ").unwrap();
        s.click(one.left_bottom() + vec2(30.0, 50.0));
        assert!(s.work().choosing);
        s.click(heading.left_bottom() + vec2(30.0, 50.0));
        s.reread(1);
        let page = read(&work, 1);
        assert_eq!(page.layout.rows.iter().map(|r| r.ids().join(",")).collect::<Vec<_>>(), ["p1", "p2"]);
        assert_eq!((page.balloons.len(), s.work().choosing), (2, false));
    }

    /// 2と3が向かい合う、3ページの作品。2ページの p1 に横長の絵がある
    fn facing_work(name: &str) -> testing::Work {
        let work = testing::Work::new(name);
        image::RgbImage::from_fn(900, 300, |x, _| image::Rgb([(x / 4) as u8, 0, 99]))
            .save(work.0.join("a.png"))
            .unwrap();
        let one = |id: &str, more: &str| {
            format!(
                "schema = 1\n[layout]\nrows = [{{ height = 1, panels = [\"{id}\"] }}]\n[[panel]]\nid = \"{id}\"\n{more}\n\
                 [[balloon]]\nid = \"b\"\npanel = \"{id}\"\nat = [0.5, 0.5]\ntext = \"あ\"\n"
            )
        };
        work.write("pages/002.toml", &one("p1", "image = \"a.png\""));
        work.write("pages/003.toml", &one("c", ""));
        work
    }

    #[test]
    fn two_facing_pages_are_seen_and_edited_together() {
        let work = facing_work("paired");
        let mut s = Screen::new(&work);
        s.push("見開き");
        // 1ページ目の隣には、ページがない
        assert!(s.work().paired && s.work().beside().is_none());
        s.key(Key::ArrowDown);
        s.until(|a| a.work.as_ref().unwrap().pictures.len() == 2);
        assert_eq!((s.work().selected, s.work().beside().map(|b| b.0)), (2, Some(3)));
        // 2ページは右、3ページは左
        let by = s.work().beside().unwrap().1;
        assert!(by < 0.0);
        let there = s.at([by + 91.0, 50.0]);
        s.send(vec![Event::PointerMoved(there)]);
        s.click(there);
        s.send(vec![]);
        assert_eq!((s.work().selected, s.work().picked_id()), (3, Some("c")));
        // 見えている所は動かず、絵も読み込み直さない
        assert!(s.at([91.0, 50.0]).distance(there) < 0.5 && s.work().pictures.len() == 2);
        // 押したまま動かせば、向かいのページのフキダシも、そのまま動かせる
        let (before, by) = (page(&s.app, 2).rect_of("p1/b").unwrap(), s.work().beside().unwrap().1);
        let middle = on_sheet(before).center();
        s.drag([middle.x + by, middle.y], [10.0, 20.0]);
        s.reread(2);
        let after = page(&s.app, 2).rect_of("p1/b").unwrap();
        assert!((after[1] - before[1] - 20.0).abs() < 1.0, "{before:?} {after:?}");
        assert_eq!(s.work().selected, 2);
        // 右クリックのメニューも、押したページのもの
        let there = s.at([s.work().beside().unwrap().1 + 91.0, 50.0]);
        s.click_with(there, PointerButton::Secondary);
        s.send(vec![]);
        assert_eq!((s.work().selected, s.work().picked_id()), (3, Some("c")));
        assert!(s.find("ここにフキダシを追加").is_some());
        s.key(Key::Escape);
        // めくると、次と前の見開きへ移る
        assert_eq!((s.work().next_page(-1), s.work().next_page(1)), (Some(1), None));
        s.push("見開き");
        assert!(s.work().beside().is_none());
        s.until(|a| a.work.as_ref().unwrap().pictures.len() == 1);
        assert_eq!(s.work().next_page(-1), Some(2));
    }

    #[test]
    fn cutting_goes_on_across_the_fold() {
        let work = facing_work("paired-cut");
        let mut s = Screen::new(&work);
        s.app.work.as_mut().unwrap().pair(true);
        s.key(Key::ArrowDown);
        s.send(vec![]);
        s.push("分割");
        let by = s.work().beside().unwrap().1;
        s.drag([by + 2.0, 100.0], [178.0, 0.0]);
        s.reread(3);
        assert_eq!(page(&s.app, 3).placed.as_ref().unwrap().1.panels.len(), 2);
        assert!(s.work().selected == 3 && s.work().cutting.is_some());
    }

    #[test]
    fn picture_is_continued_on_the_facing_page() {
        let work = facing_work("joined");
        let file = |n: u32| std::fs::read_to_string(work.0.join(format!("pages/00{n}.toml"))).unwrap();
        let mut s = Screen::new(&work);
        s.app.pick(&s.ctx.clone(), 2, "p1");
        s.push("見開きで連結");
        s.added();
        s.reread(2);
        // 書き換えたページへ移るので、すぐに元へ戻せる
        assert_eq!((s.work().selected, s.work().picked_id(), s.work().paired), (3, Some("c"), true));
        assert!(file(3).contains("continues = \"p1\""), "{}", file(3));
        assert!(s.work().told.as_ref().is_some_and(|t| t.contains("3ページの c")), "{:?}", s.work().notice);
        assert!(s.find("2ページの p1 から見開き連結中").is_some());
        assert!(s.find("画像を選択…").is_none());
        let joined = file(3);
        s.key_with(Key::Z, Modifiers::COMMAND);
        s.reread(3);
        assert!(!file(3).contains("continues"));
        s.until(|a| a.work.as_ref().unwrap().neighbors.redo.is_some());
        s.key_with(Key::Y, Modifiers::COMMAND);
        s.reread(3);
        assert_eq!(file(3), joined);
        s.until(|a| page(a, 2).placed.as_ref().unwrap().0.joint("p1").is_some());

        // 絵のあるコマの名前を変えると、続きのほうも付いてくる
        s.push("連結元のコマを選択");
        assert_eq!((s.work().selected, s.work().picked_id()), (2, Some("p1")));
        s.app.work.as_mut().unwrap().act(&s.ctx.clone(), Act::Rename("p1".into(), "sky".into()));
        s.added();
        s.reread(3);
        assert!(file(3).contains("continues = \"sky\"") && file(2).contains("\"sky\""));
        s.until(|a| page(a, 2).placed.as_ref().unwrap().0.joint("sky").is_some());
        assert!(page(&s.app, 3).diagnostics.iter().all(|d| d.rule != Rule::SpreadBroken));

        // 絵のあるほうからもやめられる
        s.app.pick(&s.ctx.clone(), 2, "sky");
        s.push("見開き連結を解除");
        s.reread(3);
        assert!(!file(3).contains("continues") && file(2).contains("a.png"));
        assert_eq!((s.work().selected, s.work().picked_id()), (3, Some("c")));

        // 続きのコマに別の絵を放り込むと、続きをやめて、その絵になる
        work.write("pages/003.toml", &joined.replace("p1", "sky"));
        s.until(|a| page(a, 3).placed.as_ref().unwrap().0.joint("c").is_some());
        s.app.work.as_mut().unwrap().take_images(&s.ctx.clone(), &[work.0.join("a.png")]);
        s.reread(3);
        assert!(!file(3).contains("continues") && file(3).contains("image = \"a.png\""), "{}", file(3));
    }

    #[test]
    fn every_line_is_read_edited_and_replaced_in_one_window() {
        let work = testing::Work::new("lines");
        let file = |n: u32| std::fs::read_to_string(work.0.join(format!("pages/00{n}.toml"))).unwrap();
        let mut s = Screen::new(&work);
        s.push("セリフ一覧");
        s.send(vec![]);
        assert!(s.find("1ページ").is_some() && s.texts.iter().filter(|t| t.0 == "こんにちは").count() == 2);
        // 欄の中で書いて、外を押すと保存する
        let place = s.find("おはよう").unwrap().right_center();
        s.click(place);
        s.write("！");
        s.send(vec![]);
        assert!(!file(1).contains("おはよう！"));
        s.click(s.find("セリフ一覧").unwrap().center());
        s.reread(1);
        assert!(file(1).contains("おはよう！") && !file(2).contains("おはよう！"));

        // 探すと絞られ、全部のページをまとめて置き換えられる
        let words = |s: &mut Screen, find: &str, to: &str| {
            s.app.work.as_mut().unwrap().lines.as_mut().unwrap().set_words(find, to);
            s.send(vec![]);
            s.send(vec![]);
        };
        let before = [file(1), file(2)];
        words(&mut s, "おはよう", "やあ");
        assert!(s.find("こんにちは").is_none());
        s.click(s.find("2か所をすべて置換").unwrap().center());
        s.reread_all();
        assert!(file(1).contains("やあ！") && file(2).contains("やあ\""));
        words(&mut s, "", "");
        assert!(s.find("「おはよう」2か所を「やあ」に置換しました").is_some(), "{:?}", s.texts);
        s.click(s.find("まとめて元に戻す").unwrap().center());
        s.reread_all();
        assert_eq!([file(1), file(2)], before);
        // 1つだけ置き換える
        words(&mut s, "こんにちは", "では");
        s.click(s.find("置換").unwrap().center());
        s.reread_all();
        assert!(file(1).contains("では") && file(2) == before[1]);

        // 書いている間に同じセリフがほかで変わったら、どちらを残すか聞く
        words(&mut s, "", "");
        s.click(s.find("おはよう").unwrap().right_center());
        s.write("ございます");
        s.send(vec![]);
        work.write("pages/002.toml", &before[1].replace("おはよう", "やっほー"));
        s.until(|a| a.work.as_ref().unwrap().lines.as_ref().unwrap().drafts_in_trouble());
        s.send(vec![]);
        s.click(s.find("自分の編集で上書き").unwrap().center());
        s.reread_all();
        assert!(file(2).contains("おはようございます"), "{}", file(2));

        // 名前を押すと、そのフキダシへ移る
        s.send(vec![]);
        let last = s.texts.iter().rfind(|t| t.0 == "b2").unwrap().1.center();
        s.click(last);
        s.send(vec![]);
        assert!(s.work().lines.is_none());
        assert_eq!((s.work().selected, s.editing().id.as_str()), (2, "b2"));
    }

    #[test]
    fn a_script_is_poured_from_the_window() {
        let work = testing::Work::new("pour");
        let file = |n: u32| std::fs::read_to_string(work.0.join(format!("pages/00{n}.toml"))).unwrap();
        let mut s = Screen::new(&work);
        s.key_with(Key::F, Modifiers::COMMAND);
        s.send(vec![]);
        s.click(s.find("台本流し込み…").unwrap().center());
        let text = "2ページ\n1コマ目\n太郎「来たよ」\n歩いてくる\n3ページ\n1コマ目\n「ひとつ」\n4コマ目\nN「おわり」";
        s.app.work.as_mut().unwrap().lines.as_mut().unwrap().pour.as_mut().unwrap().set_text(text);
        // 窓の大きさが決まるまで待つ
        (0..4).for_each(|_| s.send(vec![]));
        // 足りないページは、コマの数に合わせて足せる
        assert!(s.find("ページが1ページ不足しています").is_some() && s.find("歩いてくる").is_some());
        s.click(s.find("不足ページを追加").unwrap().center());
        s.until(|a| a.work.as_ref().unwrap().pages.get(&3).is_some_and(|p| p.placed.is_some()));
        s.reread_all();
        s.send(vec![]);
        let before = file(2);
        s.click(s.find("3件のセリフを流し込む").unwrap().center());
        s.reread_all();
        assert_eq!(s.texts_of(2), ["おはよう", "来たよ", "こんにちは"]);
        assert_eq!(s.texts_of(3), ["ひとつ", "おわり"]);
        assert!(file(3).contains("shape = \"box\"") && file(3).contains("panel = \"p4\""), "{}", file(3));
        s.send(vec![]);
        s.click(s.find("まとめて元に戻す").unwrap().center());
        s.reread_all();
        assert_eq!(file(2), before);
        assert!(s.texts_of(3).is_empty());
    }

    #[test]
    fn an_english_edition_is_made_and_translated() {
        let work = testing::Work::new("edition");
        let book = || std::fs::read_to_string(work.0.join(BOOK_FILE)).unwrap();
        let japanese = |n: u32| Project::open(&work.0).unwrap().page(n).unwrap();
        let before = japanese(1);
        let mut s = Screen::new(&work);
        assert!(s.find("英語版").is_none(), "作るまでは、切り替えを出さない");
        s.push("作品設定");
        s.push("英語版を作成");
        s.reread_all();
        assert!(book().contains("[en]") && s.work().edition == Some(Language::En));
        // 題名を書いて、ほかの所を押すと保存する。初めは日本語の題名を薄く出しておく
        s.send(vec![]);
        s.click(s.texts.iter().rfind(|t| t.0 == "試し").unwrap().1.center());
        s.write("A Try");
        s.edit(1, "p1/b1");
        assert!(book().contains("title = \"A Try\"") && book().contains("title = \"試し\""), "{}", book());
        s.reread_all();

        // もとのセリフを見ながら訳す
        s.send(vec![]);
        assert!(s.find("おはよう").is_some() && s.editing().text.is_empty());
        s.write("Good morning");
        s.key(Key::Escape);
        s.app.work.as_mut().unwrap().leave(&s.ctx);
        s.reread(1);
        assert_eq!(s.texts_of(1), ["Good morning", ""]);
        // 動かしても、日本語版の位置は変わらない
        let from = s.center("p1/b1");
        s.drag(from, [0.0, 20.0]);
        s.reread(1);
        assert!(s.center("p1/b1")[1] > from[1] + 15.0);
        assert!(file(&work, 1).contains("en = { text = \"Good morning\", at ="), "{}", file(&work, 1));
        let mut now = japanese(1);
        now.balloons[0].en = None;
        assert_eq!(format!("{:?}", now.balloons), format!("{:?}", before.balloons));

        // 絵とコマ割りは、英語版からは動かない
        let source = file(&work, 1);
        let gap = on_sheet(page(&s.app, 1).rect_of("p2").unwrap()).left_center() - vec2(1.5, 0.0);
        s.app.work.as_mut().unwrap().leave(&s.ctx);
        s.drag(gap.into(), [10.0, 0.0]);
        s.send(vec![]);
        assert_eq!(file(&work, 1), source);
        // コマを選ぶと、日本語に切り替えて直せる
        s.app.work.as_mut().unwrap().pick(&s.ctx, Some("p1".into()));
        s.push("日本語版に切り替えて編集");
        s.reread_all();
        assert_eq!((s.work().edition, s.work().picked_id()), (None, Some("p1")));
        assert_eq!(s.texts_of(1), ["おはよう", "こんにちは"]);
    }

    #[test]
    fn balloons_are_shown_in_one_edition_or_both() {
        let work = testing::Work::new("only");
        work.write(BOOK_FILE, "schema = 1\ntitle = \"試し\"\n[en]\n");
        let mut s = Screen::new(&work);
        s.push("英語版");
        s.reread_all();
        s.edit(1, "p1/b1");
        s.push("英語版から削除");
        s.reread(1);
        assert!(file(&work, 1).contains("only = \"ja\""), "{}", file(&work, 1));
        assert_eq!(page(&s.app, 1).marks.iter().filter(|m| m.balloon().is_some()).count(), 1);
        // 消したものは、一覧から戻せる
        s.send(vec![]);
        s.push("両方に表示");
        s.reread(1);
        assert_eq!(file(&work, 1), PAGE);

        // 英語版で足したものは、英語版だけに出る
        s.app.work.as_mut().unwrap().pick(&s.ctx, None);
        s.push("フキダシ");
        s.added();
        let id = s.editing().id.clone();
        assert!(file(&work, 1).contains("only = \"en\""), "{}", file(&work, 1));
        s.push("日本語");
        s.reread_all();
        assert!(!page(&s.app, 1).marks.iter().any(|m| m.balloon() == Some(&id)));
        s.push("両方に表示");
        s.reread(1);
        assert!(page(&s.app, 1).marks.iter().any(|m| m.balloon() == Some(&id)));
        assert!(!file(&work, 1).contains("only") && file(&work, 1).contains("en = { text ="), "{}", file(&work, 1));
    }

    #[test]
    fn lines_are_translated_in_the_list() {
        let work = testing::Work::new("translate");
        work.write(BOOK_FILE, "schema = 1\ntitle = \"試し\"\n[en]\n");
        let mut s = Screen::new(&work);
        s.push("英語版");
        s.reread_all();
        s.key_with(Key::F, Modifiers::COMMAND);
        (0..3).for_each(|_| s.send(vec![]));
        assert!(s.find("翻訳済み 0/4").is_some() && s.find("おはよう").is_some(), "{:?}", s.texts);
        // もとのセリフのすぐ下の欄に書く
        let original = s.find("おはよう").unwrap();
        s.click(original.left_bottom() + vec2(20.0, 16.0));
        s.write("Hello");
        s.click(s.find("セリフ一覧").unwrap().center());
        s.reread_all();
        (0..3).for_each(|_| s.send(vec![]));
        assert!(s.find("翻訳済み 1/4").is_some(), "{:?}", s.texts);
        assert!(file(&work, 1).contains("en = { text = \"Hello\" }"), "{}", file(&work, 1));
        s.click(s.find("未翻訳のみ表示").unwrap().center());
        (0..3).for_each(|_| s.send(vec![]));
        assert!(s.find("Hello").is_none());
        // 台本を流し込むと、訳していないものに入る
        s.click(s.find("台本流し込み…").unwrap().center());
        let text = "PAGE ONE\nPanel 2\nMIA: Good evening!";
        s.app.work.as_mut().unwrap().lines.as_mut().unwrap().pour.as_mut().unwrap().set_text(text);
        (0..4).for_each(|_| s.send(vec![]));
        s.click(s.find("1件のセリフを流し込む").unwrap().center());
        s.reread_all();
        assert_eq!(s.texts_of(1), ["Hello", "Good evening!"]);
        assert!(file(&work, 1).contains("こんにちは"), "{}", file(&work, 1));
    }

    #[test]
    fn styles_of_the_english_edition_are_changed_alone() {
        let work = testing::Work::new("edition-style");
        work.write(BOOK_FILE, "schema = 1\ntitle = \"試し\"\n[en]\n[styles.normal]\nfont = \"antique\"\nsize = 20\n");
        let book = || std::fs::read_to_string(work.0.join(BOOK_FILE)).unwrap();
        let first = book();
        let mut s = Screen::new(&work);
        s.push("英語版");
        s.reread_all();
        s.push("作品設定");
        s.push("スタイル");
        s.until(|a| a.work.as_ref().unwrap().settings.as_ref().unwrap().drawn());
        s.push("すべて大文字");
        s.reread_all();
        assert!(book().contains("[en.styles.normal]\nuppercase = false"), "{}", book());
        s.push("自動算出に戻す");
        s.reread_all();
        assert!(!book().contains("uppercase"), "{}", book());
        assert!(book().contains(&first[first.find("[styles.normal]").unwrap()..]), "{}", book());
    }

    #[test]
    fn a_style_can_follow_the_shape() {
        let work = testing::Work::new("by-shape");
        work.write(
            BOOK_FILE,
            "schema = 1\n[styles.loud]\nfont = \"gothic\"\nsize = 24\n[styles.soft]\nfont = \"antique\"\nsize = 18\n",
        );
        let book = || std::fs::read_to_string(work.0.join(BOOK_FILE)).unwrap();
        let mut s = Screen::new(&work);
        s.app.set_up(&s.ctx.clone(), "styles.loud");
        s.push("トゲ");
        s.until(|a| a.work.as_ref().unwrap().pages.values().all(PageState::fresh));
        assert!(book().contains("shapes = [\"burst\"]"), "{}", book());
        // 1つの形に使えるのは、1つだけ
        s.app.set_up(&s.ctx.clone(), "styles.soft");
        s.push("トゲ");
        s.reread_all();
        assert_eq!(book().matches("burst").count(), 1);
        s.edit(1, "p1/b1");
        s.app
            .work
            .as_mut()
            .unwrap()
            .act(&s.ctx.clone(), Act::Reshape("b1".into(), komagumi_core::manuscript::Shape::Burst));
        s.reread(1);
        s.until(|a| page(a, 1).placed.as_ref().unwrap().1.balloons[0].style == "loud");
        s.send(vec![]);
        s.push("スタイル：loud（自動）");
        s.push("normal");
        s.reread(1);
        let written = || std::fs::read_to_string(work.0.join("pages/001.toml")).unwrap();
        assert!(written().contains("style = \"normal\""));
        s.push("スタイル：normal");
        s.push("形に応じて自動（loud）");
        s.reread(1);
        assert!(!written().contains("style ="));
    }
    #[test]
    fn toolbar_speaks_english_and_fits() {
        let _here = komagumi_core::locale::Here::speak(Language::En);
        let work = testing::Work::new("english");
        let mut s = Screen::new(&work);
        s.send(vec![]);
        // 幅が足りないと、上の帯の右側と左側が重なる
        let order = ["Settings", "Dialogue", "Follow AI", "Export..."];
        let places = order.map(|name| s.find(name).unwrap_or_else(|| panic!("{name}: {:?}", s.texts)));
        assert!(places.windows(2).all(|p| p[0].max.x < p[1].min.x), "{places:?}");
        for name in ["Add", "Balloon", "Title", "Panel", "Image...", "Split", "Spread", "Guides", "Page 1"] {
            assert!(s.find(name).is_some(), "{name}: {:?}", s.texts);
        }
    }

    #[test]
    fn toolbar_never_overlaps_in_a_narrow_window() {
        for language in [Language::Ja, Language::En] {
            let _here = komagumi_core::locale::Here::speak(language);
            let work = testing::Work::new(&format!("narrow-{}", language.code()));
            let title = "とても長い題名の作品は、上の帯に入りきらない";
            work.write(BOOK_FILE, &format!("schema = 1\ntitle = \"{title}\"\n[en]\n"));
            let mut s = Screen::new(&work);
            // 狭めていくときも、広げていくときも重ならない
            let widths = (760..=1500_u16).step_by(20);
            let mut seen = [0; 3];
            for wide in widths.clone().rev().chain(widths) {
                s.wide = f32::from(wide);
                for _ in 0..4 {
                    s.send(vec![]);
                }
                let top = s.find(icons::FILE_PLUS).unwrap().center().y;
                let mut bar: Vec<_> = s.texts.iter().filter(|t| (t.1.center().y - top).abs() < 8.0).collect();
                bar.sort_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x));
                let apart = bar.windows(2).all(|t| t[0].1.max.x <= t[1].1.min.x + 0.5);
                assert!(apart && bar.last().unwrap().1.max.x <= s.wide, "{language:?} {wide}: {bar:?}");
                // 版の切り替えは、いつも選べる。題名も、頭は見える
                let tight = s.work().tight;
                let short = tight == tools::Tight::Short;
                let names = match (language, short) {
                    (Language::Ja, false) => ["日本語", "英語版"],
                    (Language::Ja, true) => ["日", "英"],
                    (Language::En, false) => ["Japanese", "English edition"],
                    (Language::En, true) => ["JA", "EN"],
                };
                for name in names.into_iter().chain([icons::GEAR, icons::EXPORT, icons::CLOCK_COUNTER_CLOCKWISE]) {
                    assert!(bar.iter().any(|t| t.0 == name), "{language:?} {wide} {name}: {bar:?}");
                }
                seen[tight as usize] += 1;
                // 幅が同じなら、詰め具合は行き来しない
                s.send(vec![]);
                assert_eq!(s.work().tight, tight, "{language:?} {wide}");
            }
            assert!(seen[0] > 0 && seen[1] > 0, "{seen:?}");
            eprintln!("{language:?} {seen:?}");
            // 絵だけのボタンも押せる
            s.wide = 760.0;
            for _ in 0..4 {
                s.send(vec![]);
            }
            s.push(icons::GEAR);
            assert!(s.work().settings.is_some());
        }
    }

    #[test]
    fn nothing_hides_behind_the_right_column_in_a_narrow_window() {
        for language in [Language::Ja, Language::En] {
            let _here = komagumi_core::locale::Here::speak(language);
            let work = testing::Work::new(&format!("column-{}", language.code()));
            let mut s = Screen::new(&work);
            let (names, column) = match language {
                Language::Ja => (
                    ["フキダシ", "タイトル", "コマ", "画像…", "分割", "見開き", "ガイド", "印刷用チェックを含める"],
                    "段の間隔",
                ),
                Language::En => (
                    ["Balloon", "Title", "Panel", "Image...", "Split", "Spread", "Guides", "Include print checks"],
                    "Gutter (rows)",
                ),
            };
            for wide in (760..=1100_u16).step_by(20) {
                s.wide = f32::from(wide);
                for _ in 0..4 {
                    s.send(vec![]);
                }
                // 右の欄と、その左の余白
                let edge = s.find(column).unwrap().min.x - 8.0;
                for name in names {
                    let place = s.find(name).unwrap_or_else(|| panic!("{wide} {name}: {:?}", s.texts));
                    assert!(place.max.x + 4.0 <= edge, "{wide} {name}: {place:?} {edge}");
                }
            }
        }
    }

    #[test]
    fn version_is_shown_before_and_after_opening_a_project() {
        assert!(version().starts_with(concat!("komagumi ", env!("CARGO_PKG_VERSION"))), "{}", version());
        let mut s = Screen { ctx: egui::Context::default(), app: App::default(), wide: 1100.0, texts: vec![] };
        look::install(&s.ctx);
        s.send(vec![]);
        s.send(vec![]);
        assert!(s.find(&version()).is_some(), "{:?}", s.texts);

        let work = testing::Work::new("version");
        let mut s = Screen::new(&work);
        s.push("作品設定");
        for page in ["ページ・コマ", "スタイル"] {
            s.push(page);
            s.seek(&version());
        }
    }

    #[test]
    fn display_language_is_switched_from_the_settings() {
        // 切り替えが、同時に動くほかのテストに及ばないようにする
        let _here = komagumi_core::locale::Here::speak(Language::Ja);
        let work = testing::Work::new("tongue");
        let source = work.0.join(BOOK_FILE);
        let before = std::fs::read_to_string(&source).unwrap();
        let mut s = Screen::new(&work);
        s.push("作品設定");
        s.push(icons::GLOBE);
        s.push("English");
        s.send(vec![]);
        s.send(vec![]);
        for name in ["Settings", "Dialogue", "Pages and panels"] {
            assert!(s.find(name).is_some(), "{name}: {:?}", s.texts);
        }
        // 全部のページを読み直し、作品には触らない
        s.until(|a| page(a, 1).fresh());
        assert_eq!(std::fs::read_to_string(&source).unwrap(), before);
        s.push(icons::GLOBE);
        s.push("日本語");
        s.send(vec![]);
        s.send(vec![]);
        assert!(s.find("セリフ一覧").is_some(), "{:?}", s.texts);
    }
}
