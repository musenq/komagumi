//! 作品を、PDFや画像に書き出す窓。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use komagumi_core::Project;
use komagumi_core::diagnostic::Rule;
use komagumi_core::manuscript::PageSetup;
use komagumi_core::press::Press;
use komagumi_render::Format;
use komagumi_render::export::{self, EPUB_HEIGHT, Export, Exported, Kind, Recipient};
use komagumi_render::tone::Tone;

use super::*;

/// 選べる形
#[derive(Debug, Clone, Copy, PartialEq)]
enum Form {
    Pdf,
    Epub,
    Image(Format),
}

const KINDS: [(Form, &str, &str); 7] = [
    (Form::Pdf, "PDF", "全部のページを1冊にまとめます"),
    (Form::Epub, "電子書籍（EPUB）", "ストアに出せる、固定レイアウトの電子書籍です。作者、表紙、話の名前も入ります"),
    (Form::Image(Format::Png), "PNG", "1ページずつの画像です。きれいなまま残ります"),
    (Form::Image(Format::Jpeg), "JPEG", "1ページずつの画像です。カラーの絵では、ファイルが小さくなります"),
    (Form::Image(Format::Webp), "WebP", "1ページずつの画像です。きれいなまま、PNGより小さくなります"),
    (
        Form::Image(Format::Psd),
        "PSD（レイヤー分け）",
        "絵、枠線、フキダシ、文字が別のレイヤーになります。CLIP STUDIO PAINTなどで仕上げの加筆をするときに使います。文字も絵になります",
    ),
    (
        Form::Image(Format::PsdFlat),
        "PSD（1枚にまとめる）",
        "レイヤーを1枚にまとめたPSDです。印刷所に出すときに使います",
    ),
];

const SIZES: [(f32, &str); 4] =
    [(150.0, "150（画面で読む）"), (300.0, "300"), (350.0, "350（カラーの印刷）"), (600.0, "600（白黒の印刷）")];

/// 電子書籍の、ページの絵の高さ（px）
const HEIGHTS: [(u32, &str); 3] = [
    (1600, "1600（軽い。BOOK☆WALKERのおすすめ）"),
    (EPUB_HEIGHT, "2560（ふつう）"),
    (3200, "3200（大きい画面で拡大しても細かい）"),
];

const TONES: [(Tone, &str); 3] =
    [(Tone::Full, "そのまま"), (Tone::Gray, "グレースケール"), (Tone::Bw, "白黒2値（灰色は網点）")];

#[derive(Clone, Copy, PartialEq)]
enum Which {
    All,
    /// 見ているページだけ
    This,
    /// 番号を書いて選ぶ
    Some,
}

/// 選べる細かさ（dpi）
const DPI: std::ops::RangeInclusive<f32> = 10.0..=1200.0;

/// `1-3, 5` のように書いたページの番号を読む。順番と重なりは、直して返す
pub(super) fn pages_in(text: &str, all: &[u32]) -> Result<Vec<u32>, String> {
    // 日本語入力のまま打った数字や記号も読む
    let plain: String = text
        .chars()
        .map(|c| match c {
            '０'..='９' => char::from(b'0' + (c as u32 - '０' as u32) as u8),
            '、' | '，' | '・' | ' ' | '　' => ',',
            '〜' | '～' | 'ー' | '－' | '−' | '~' | '–' => '-',
            c => c,
        })
        .collect();
    let mut pages = vec![];
    for part in plain.split(',').filter(|p| !p.is_empty()) {
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        let (Ok(from), Ok(to)) = (from.parse::<u32>(), to.parse::<u32>()) else {
            return Err(format!("「{part}」を読めません。1-3, 5 のように書いてください"));
        };
        let (from, to) = (from.min(to), from.max(to));
        let before = pages.len();
        pages.extend(all.iter().filter(|n| (from..=to).contains(*n)));
        if pages.len() == before {
            return Err(format!("{part}ページはありません"));
        }
    }
    pages.sort_unstable();
    pages.dedup();
    if pages.is_empty() {
        Err("ページの番号を、1-3, 5 のように書いてください".into())
    } else {
        Ok(pages)
    }
}

/// 前に選んだ書き出し方。もう一度開いたときに使う
#[derive(Clone, PartialEq)]
pub(super) struct Choice {
    /// 提出先。選ぶと、ページと場所のほかは全部決まる
    recipient: Option<Recipient>,
    form: Form,
    dpi: f32,
    /// 電子書籍の絵の高さ
    height: u32,
    which: Which,
    /// 選んで書き出すときの、ページの番号
    some: String,
    bleed: bool,
    marks: bool,
    /// 隠しノンブル
    numbers: bool,
    tone: Tone,
    lossless: bool,
    /// 作品の out フォルダのほかへ書き出すとき
    folder: Option<PathBuf>,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            recipient: None,
            form: Form::Pdf,
            dpi: 150.0,
            height: EPUB_HEIGHT,
            which: Which::All,
            some: String::new(),
            bleed: false,
            marks: false,
            numbers: false,
            tone: Tone::Full,
            lossless: false,
            folder: None,
        }
    }
}

impl Choice {
    /// この形式で選べる色
    fn tones(&self) -> &'static [(Tone, &'static str)] {
        match self.form {
            Form::Image(Format::Png | Format::PsdFlat) => &TONES,
            Form::Image(Format::Jpeg | Format::Webp) => &TONES[..2],
            _ => &TONES[..1],
        }
    }

    /// 形式、細かさ、印刷用のものを、自分で決める
    fn details(&mut self, ui: &mut egui::Ui) {
        ui.label("形式");
        for (form, name, about) in KINDS {
            if ui.radio(self.form == form, name).on_hover_text(about).clicked() && self.form != form {
                self.form = form;
                // 続きを描くためのものと、印刷所に出すものは、初めから細かくする
                if let Form::Image(format @ (Format::Psd | Format::PsdFlat)) = form {
                    self.dpi = self.dpi.max(format.usual_dpi());
                }
            }
        }
        let about = KINDS.iter().find(|k| k.0 == self.form).map_or("", |k| k.2);
        ui.weak(about);
        ui.add_space(6.0);
        if self.form == Form::Epub {
            ui.horizontal(|ui| {
                ui.label("絵の高さ（px）");
                let name = HEIGHTS.iter().find(|s| s.0 == self.height).map_or("そのほか", |s| s.1);
                egui::ComboBox::from_id_salt("height").selected_text(name).show_ui(ui, |ui| {
                    for (height, name) in HEIGHTS {
                        ui.selectable_value(&mut self.height, height, name);
                    }
                });
            });
        }
        if let Form::Image(_) = self.form {
            ui.horizontal(|ui| {
                ui.label("細かさ（dpi）");
                let name = SIZES.iter().find(|s| s.0 == self.dpi).map_or("そのほか", |s| s.1);
                egui::ComboBox::from_id_salt("dpi").selected_text(name).show_ui(ui, |ui| {
                    for (dpi, name) in SIZES {
                        ui.selectable_value(&mut self.dpi, dpi, name);
                    }
                });
                let dpi = egui::DragValue::new(&mut self.dpi).range(DPI).speed(1.0).max_decimals(0);
                ui.add(dpi.update_while_editing(false))
                    .on_hover_text("左右にドラッグするか、クリックして数字を打ちます");
            });
        } else {
            let about = if self.form == Form::Epub {
                "絵をPNGにします。ファイルは大きくなります。Kindleに出すときは、JPEGしか使えないので付けません"
            } else {
                "ファイルは大きくなります。付けないと、小さくなるカラーの絵を高画質のJPEGにします"
            };
            ui.checkbox(&mut self.lossless, "絵を元のまま入れる").on_hover_text(about);
        }
        let tones = self.tones();
        if tones.len() > 1 {
            ui.horizontal(|ui| {
                ui.label("色");
                let name = tones.iter().find(|t| t.0 == self.tone).unwrap_or(&tones[0]).1;
                egui::ComboBox::from_id_salt("tone").selected_text(name).show_ui(ui, |ui| {
                    for (tone, name) in tones {
                        ui.selectable_value(&mut self.tone, *tone, *name);
                    }
                });
            });
            if self.tone == Tone::Bw && tones.len() == TONES.len() && self.dpi < 600.0 {
                ui.colored_label(WARNING, "2値では、細かさを600dpi以上にします。粗いと、線と網点ががたつきます");
            }
        }
        if self.form == Form::Epub {
            ui.weak("作者と表紙は「作品の設定」、目次に出す話の名前は、何も選んでいないときの右の欄で決めます");
            return;
        }
        ui.horizontal(|ui| {
            // トンボは塗り足しの外に付くので、塗り足しも必ず入る
            let mut bleed = self.bleed || self.marks;
            let about = "印刷所に出すときに付けます。仕上がりより少し外まで書き出します";
            if ui.add_enabled(!self.marks, egui::Checkbox::new(&mut bleed, "塗り足しを含める")).on_hover_text(about).changed() {
                self.bleed = bleed;
            }
            ui.checkbox(&mut self.marks, "トンボ")
                .on_hover_text("断裁の位置の印です。なくてもよい印刷所が多く、付けてはいけない所もあります");
            ui.checkbox(&mut self.numbers, "隠しノンブル").on_hover_text(
                "番号の見えないページの、とじる側の端に、小さい番号を入れます。画像のファイル名も、ノンブルと同じ番号になります",
            );
        });
    }
}

/// 書き出しの進み具合
pub(super) enum Progress {
    Choosing,
    Working { done: usize, total: usize, news: Receiver<News>, stop: Arc<AtomicBool> },
    Done(Result<Finished, String>),
}

pub(super) enum News {
    /// 終わったページの数
    Step(usize),
    /// 途中でやめたら空
    End(Result<Option<Exported>, String>),
}

/// 終わったあとに見せること
pub(super) struct Finished {
    files: Vec<PathBuf>,
    complete: bool,
    /// 印刷すると粗い絵など、画面の検査では出ない注意
    notes: Vec<String>,
}

impl From<Exported> for Finished {
    fn from(done: Exported) -> Self {
        let complete = done.complete();
        let notes = done.pages.iter().flat_map(|p| {
            let found = p.diagnostics.iter().filter(|d| d.rule == Rule::LowResolution || d.rule.print_only());
            found.map(|d| format!("{}ページ {}　{}", p.page, d.target, d.message))
        });
        // 1冊全体のことを先に見せる
        Self { complete, notes: done.notes.iter().cloned().chain(notes).collect(), files: done.files }
    }
}

impl Work {
    /// 書き出し方と、書き出すページ。ページの書き方がおかしければ、その理由
    fn export(&self) -> (Export, Result<Vec<u32>, String>) {
        let c = &self.choice;
        let kind = match c.form {
            Form::Image(format) => Kind::Pages { format, dpi: c.dpi },
            Form::Pdf => Kind::Pdf { lossless: c.lossless },
            Form::Epub => Kind::Epub { height: c.height, lossless: c.lossless },
        };
        let out = self.out();
        let mut how = match c.recipient {
            Some(to) => Export::to(to, &out),
            None => Export::new(kind, if c.numbers && c.form != Form::Epub { out.join("print") } else { out }),
        };
        if c.recipient.is_none() && c.form != Form::Epub {
            how.bleed = c.bleed || c.marks;
            how.press = Press { marks: c.marks, numbers: c.numbers, ..Press::default() };
            how.tone = if c.tones().iter().any(|t| t.0 == c.tone) { c.tone } else { Tone::Full };
        }
        if let Some(folder) = &c.folder {
            how.folder = folder.clone();
        }
        let all = self.book.as_ref().map(|b| b.pages.clone()).unwrap_or_default();
        let pages = match c.which {
            Which::All => Ok(all),
            Which::This => Ok(vec![self.selected]),
            Which::Some => pages_in(&c.some, &all),
        };
        (how, pages)
    }

    /// 書きかけを保存してから、書き出し方を選ぶ窓を開く
    pub(super) fn ask_export(&mut self, ctx: &egui::Context) {
        self.notice = None;
        self.told = None;
        if self.save(ctx) {
            self.exporting = Some(Progress::Choosing);
        }
    }

    fn start_export(&mut self, ctx: &egui::Context) {
        let (how, Ok(pages)) = self.export() else { return };
        let (sender, news) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.exporting = Some(Progress::Working { done: 0, total: pages.len(), news, stop: stop.clone() });
        let (root, edition, ctx) = (self.root.clone(), self.edition, ctx.clone());
        std::thread::spawn(move || {
            let tell = |news| {
                // 作品を閉じていれば、受け取る相手がいない
                let _ = sender.send(news);
                ctx.request_repaint();
            };
            let done = Project::open_as(root, edition).map_err(|e| e.to_string()).and_then(|project| {
                let step = |done| {
                    tell(News::Step(done));
                    !stop.load(Ordering::Relaxed)
                };
                export::export(&project, &pages, &how, step).map_err(|e| e.to_string())
            });
            tell(News::End(done));
        });
    }

    fn receive_export(&mut self) {
        while let Some(Progress::Working { done, news, .. }) = &mut self.exporting {
            let end = match news.try_recv() {
                Ok(News::Step(n)) => {
                    *done = n;
                    continue;
                }
                Err(TryRecvError::Empty) => return,
                Ok(News::End(end)) => end,
                Err(TryRecvError::Disconnected) => Err("書き出しが途中で止まりました".into()),
            };
            self.exporting = Some(match end {
                Ok(None) => Progress::Choosing,
                Ok(Some(done)) => Progress::Done(Ok(done.into())),
                Err(e) => Progress::Done(Err(e)),
            });
        }
    }

    /// 書き出しの窓。開いていなければ何もしない
    pub(super) fn show_export(&mut self, ctx: &egui::Context, window: Option<&eframe::Frame>) {
        self.receive_export();
        let Some(progress) = &self.exporting else { return };
        let choosing = matches!(progress, Progress::Choosing);
        let working = matches!(progress, Progress::Working { .. });
        let (mut start, mut close) = (false, false);
        let shown = egui::Modal::new(egui::Id::unique("export")).show(ctx, |ui| {
            ui.set_width(460.0);
            let name = if self.edition.is_some() { "英語版を書き出す" } else { "作品を書き出す" };
            ui.label(RichText::new(name).strong().size(18.0));
            ui.add_space(8.0);
            match &self.exporting {
                Some(Progress::Working { done, total, stop, .. }) => {
                    ui.add(
                        egui::ProgressBar::new(*done as f32 / (*total).max(1) as f32)
                            .text(format!("{total}ページのうち {done}ページ")),
                    );
                    ui.add_space(8.0);
                    let stopping = stop.load(Ordering::Relaxed);
                    let name = if stopping {
                        "今のページが終わるのを待っています…"
                    } else {
                        "中止する"
                    };
                    if ui.add_enabled(!stopping, egui::Button::new(name)).clicked() {
                        stop.store(true, Ordering::Relaxed);
                    }
                }
                Some(Progress::Done(done)) => close = self.finished(ui, done),
                _ => (start, close) = self.choose(ui, window),
            }
        });
        if start {
            self.start_export(ctx);
        } else if close || (shown.should_close() && !working && !(choosing && shown.backdrop_response.clicked())) {
            self.exporting = None;
        }
    }

    /// 書き出し方を選ぶ。書き出すか、やめるかを返す
    fn choose(&mut self, ui: &mut egui::Ui, window: Option<&eframe::Frame>) -> (bool, bool) {
        let selected = self.selected;
        let c = &mut self.choice;
        ui.horizontal(|ui| {
            ui.label("提出先");
            let name = c.recipient.map_or("決めない（形式から選ぶ）", Recipient::label);
            egui::ComboBox::from_id_salt("recipient").width(240.0).selected_text(name).show_ui(ui, |ui| {
                ui.selectable_value(&mut c.recipient, None, "決めない（形式から選ぶ）");
                for to in Recipient::ALL {
                    ui.selectable_value(&mut c.recipient, Some(to), to.label());
                }
            });
        });
        match c.recipient {
            Some(to) => {
                ui.weak(to.about());
                ui.weak("印刷所ごとに決まりが違うので、案内も確かめてください。違う所があれば「決めない」で選べます");
            }
            None => c.details(ui),
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("ページ");
            ui.radio_value(&mut c.which, Which::All, "全部");
            ui.radio_value(&mut c.which, Which::This, format!("見ているページだけ（{selected}ページ目）"));
            ui.radio_value(&mut c.which, Which::Some, "選ぶ");
        });
        if c.which == Which::Some {
            ui.horizontal(|ui| {
                ui.label("書き出すページ");
                let id = egui::Id::unique("pages to export");
                ui.add(egui::TextEdit::singleline(&mut c.some).id(id).desired_width(160.0).hint_text("1-3, 5"));
            });
        }
        ui.add_space(6.0);
        let (how, pages) = self.export();
        ui.horizontal(|ui| {
            ui.label("書き出す場所");
            if ui.button("場所を変える…").clicked() {
                let near = if how.folder.is_dir() { &how.folder } else { &self.root };
                let mut dialog = rfd::FileDialog::new().set_title("書き出す場所を選ぶ").set_directory(near);
                if let Some(window) = window {
                    dialog = dialog.set_parent(window);
                }
                if let Some(folder) = dialog.pick_folder() {
                    self.choice.folder = Some(folder);
                }
            }
        });
        ui.add(egui::Label::new(how.folder.display().to_string()).truncate());
        if let Err(e) = &pages {
            ui.colored_label(ERROR, e);
        }
        let pages = pages.unwrap_or_default();
        let setting = self.book.as_ref().and_then(|b| b.setting.as_ref());
        let setup = setting.map_or_else(PageSetup::default, |s| s.book.page.clone());
        let old: Vec<_> = export::files(&setup, &how, &pages).into_iter().filter(|f| f.exists()).collect();
        if let Some(first) = old.first().and_then(|f| f.file_name()) {
            let rest = if old.len() > 1 { format!(" など{}個", old.len()) } else { String::new() };
            ui.colored_label(WARNING, format!("今ある {}{rest} を置き換えます", first.to_string_lossy()));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let start = ui.add_enabled(!pages.is_empty(), look::primary(look::icons::EXPORT, "書き出す")).clicked();
            (start, ui.button("やめる").clicked())
        })
        .inner
    }

    /// 結果を見せる。閉じるなら `true`
    fn finished(&self, ui: &mut egui::Ui, done: &Result<Finished, String>) -> bool {
        match done {
            Err(e) => {
                ui.colored_label(ERROR, format!("書き出せませんでした：{e}"));
                ui.weak("同じファイルをほかのアプリで開いていたら、閉じてからやり直してください");
            }
            Ok(done) => {
                let name = |f: &PathBuf| f.file_name().unwrap_or_default().to_string_lossy().into_owned();
                match &done.files[..] {
                    [one] => ui.label(format!("{} を書き出しました", name(one))),
                    files => ui.label(format!("{}個の画像を書き出しました", files.len())),
                };
                if !done.complete {
                    ui.colored_label(ERROR, "読めない絵があり、欠けたまま書き出しました。下の検査結果を見てください");
                }
                egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                    done.notes.iter().for_each(|n| _ = ui.colored_label(WARNING, n));
                });
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let folder = done.as_ref().ok().and_then(|d| d.files.first()?.parent());
            if let Some(folder) =
                folder.filter(|_| look::button(ui, look::icons::FOLDER_OPEN, "フォルダを開く").clicked())
            {
                open_folder(folder);
            }
            ui.button("閉じる").clicked()
        })
        .inner
    }
}

/// OSのファイルの一覧で開く。開けなくても、書き出しは終わっている
fn open_folder(folder: &Path) {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(program).arg(folder).spawn();
}
