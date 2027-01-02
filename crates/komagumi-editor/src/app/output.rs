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
    /// 絵がまだないコマに、描く内容を重ねたPDF
    Storyboard,
    Epub,
    Image(Format),
}

fn kinds() -> [(Form, &'static str, &'static str); 8] {
    [
        (Form::Pdf, "PDF", tr!("全ページを1冊のPDFにまとめます", "Combine all pages into a single PDF")),
        (
            Form::Storyboard,
            tr!("ネーム（確認用PDF）", "Storyboard (PDF for review)"),
            tr!(
                "画像のないコマに描く内容を重ねたPDFです。絵を用意する前に、コマ割りとセリフを確認してもらうときに使います",
                "PDF with the art description shown in panels that have no image yet, for reviewing layout and dialogue before the artwork exists"
            ),
        ),
        (
            Form::Epub,
            tr!("電子書籍（EPUB）", "E-book (EPUB)"),
            tr!(
                "電子書籍ストア向けの固定レイアウトEPUBです（作者・表紙・目次付き）",
                "Fixed-layout EPUB for e-book stores, with authors, cover, and table of contents"
            ),
        ),
        (
            Form::Image(Format::Png),
            "PNG",
            tr!("1ページごとの可逆圧縮画像です（劣化なし）", "One lossless image per page"),
        ),
        (
            Form::Image(Format::Jpeg),
            "JPEG",
            tr!(
                "1ページごとの画像です（カラー作品のファイルサイズを抑えられます）",
                "One image per page (smaller files for color work)"
            ),
        ),
        (
            Form::Image(Format::Webp),
            "WebP",
            tr!("1ページごとの可逆圧縮画像です（PNGより軽量）", "One lossless image per page (smaller than PNG)"),
        ),
        (
            Form::Image(Format::Psd),
            tr!("PSD（レイヤー分け）", "PSD (layered)"),
            tr!(
                "画像・枠線・フキダシ・文字を別レイヤーで書き出します。CLIP STUDIO PAINT等での仕上げ加筆向け（文字はラスタライズされます）",
                "Images, borders, balloons, and text on separate layers, for finishing in CLIP STUDIO PAINT and similar apps (text is rasterized)"
            ),
        ),
        (
            Form::Image(Format::PsdFlat),
            tr!("PSD（レイヤー統合）", "PSD (flattened)"),
            tr!("全レイヤーを1枚に統合したPSDです（印刷所入稿向け）", "Single flattened layer for print submission"),
        ),
    ]
}

fn sizes() -> [(f32, &'static str); 4] {
    [
        (150.0, tr!("150（画面閲覧用）", "150 (screen)")),
        (300.0, "300"),
        (350.0, tr!("350（カラー印刷用）", "350 (color print)")),
        (600.0, tr!("600（モノクロ印刷用）", "600 (black-and-white print)")),
    ]
}

/// 電子書籍の、ページの絵の高さ（px）
fn heights() -> [(u32, &'static str); 3] {
    [
        (1600, tr!("1600（軽量・BOOK☆WALKER推奨）", "1600 (lightweight, recommended for BOOK WALKER)")),
        (EPUB_HEIGHT, tr!("2560（標準）", "2560 (standard)")),
        (3200, tr!("3200（高精細）", "3200 (high resolution)")),
    ]
}

fn all_tones() -> [(Tone, &'static str); 3] {
    [
        (Tone::Full, tr!("カラーのまま", "Full color")),
        (Tone::Gray, tr!("グレースケール", "Grayscale")),
        (Tone::Bw, tr!("モノクロ2値（網点化）", "Black and white (halftone)")),
    ]
}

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
            return Err(trf!(
                "「{part}」を解釈できません。1-3, 5 の形式で入力してください",
                "Invalid page range \"{part}\". Enter page numbers like 1-3, 5"
            ));
        };
        let (from, to) = (from.min(to), from.max(to));
        let before = pages.len();
        pages.extend(all.iter().filter(|n| (from..=to).contains(*n)));
        if pages.len() == before {
            return Err(trf!("{part}ページは存在しません", "Page not found: {part}"));
        }
    }
    pages.sort_unstable();
    pages.dedup();
    if pages.is_empty() {
        Err(tr!("ページ番号を 1-3, 5 の形式で入力してください", "Enter page numbers like 1-3, 5").into())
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
    fn tones(&self) -> Vec<(Tone, &'static str)> {
        let count = match self.form {
            Form::Image(Format::Png | Format::PsdFlat) => 3,
            Form::Image(Format::Jpeg | Format::Webp) => 2,
            _ => 1,
        };
        all_tones().into_iter().take(count).collect()
    }

    /// 形式、細かさ、印刷用のものを、自分で決める
    fn details(&mut self, ui: &mut egui::Ui) {
        ui.label(tr!("形式", "Format"));
        for (form, name, about) in kinds() {
            if ui.radio(self.form == form, name).on_hover_text(about).clicked() && self.form != form {
                self.form = form;
                // 続きを描くためのものと、印刷所に出すものは、初めから細かくする
                if let Form::Image(format @ (Format::Psd | Format::PsdFlat)) = form {
                    self.dpi = self.dpi.max(format.usual_dpi());
                }
            }
        }
        let about = kinds().iter().find(|k| k.0 == self.form).map_or("", |k| k.2);
        ui.weak(about);
        ui.add_space(6.0);
        if self.form == Form::Storyboard {
            return;
        }
        if self.form == Form::Epub {
            ui.horizontal(|ui| {
                ui.label(tr!("画像の高さ（px）", "Image height (px)"));
                let name = heights().iter().find(|s| s.0 == self.height).map_or(tr!("カスタム", "Custom"), |s| s.1);
                egui::ComboBox::from_id_salt("height").selected_text(name).show_ui(ui, |ui| {
                    for (height, name) in heights() {
                        ui.selectable_value(&mut self.height, height, name);
                    }
                });
            });
        }
        if let Form::Image(_) = self.form {
            ui.horizontal(|ui| {
                ui.label(tr!("解像度（dpi）", "Resolution (dpi)"));
                let name = sizes().iter().find(|s| s.0 == self.dpi).map_or(tr!("カスタム", "Custom"), |s| s.1);
                egui::ComboBox::from_id_salt("dpi").selected_text(name).show_ui(ui, |ui| {
                    for (dpi, name) in sizes() {
                        ui.selectable_value(&mut self.dpi, dpi, name);
                    }
                });
                let dpi = egui::DragValue::new(&mut self.dpi).range(DPI).speed(1.0).max_decimals(0);
                ui.add(dpi.update_while_editing(false)).on_hover_text(tr!(
                    "左右にドラッグするか、クリックして数値を入力します",
                    "Drag left or right, or click to type a number"
                ));
            });
        } else {
            let about = if self.form == Form::Epub {
                tr!(
                    "ページ画像をPNGで埋め込みます（ファイルサイズが増えます）。Kindle向けはJPEG専用のためオフにしてください",
                    "Embed pages as lossless PNG (larger file). Leave off for Kindle, which requires JPEG"
                )
            } else {
                tr!(
                    "すべての画像を無劣化で埋め込みます（オフの場合はカラー画像を高画質JPEGで圧縮します）",
                    "Embed all images losslessly (when off, color images use high-quality JPEG)"
                )
            };
            ui.checkbox(&mut self.lossless, tr!("画像を無劣化で埋め込む", "Embed images losslessly"))
                .on_hover_text(about);
        }
        let tones = self.tones();
        if tones.len() > 1 {
            ui.horizontal(|ui| {
                ui.label(tr!("カラーモード", "Color mode"));
                let name = tones.iter().find(|t| t.0 == self.tone).unwrap_or(&tones[0]).1;
                egui::ComboBox::from_id_salt("tone").selected_text(name).show_ui(ui, |ui| {
                    for (tone, name) in &tones {
                        ui.selectable_value(&mut self.tone, *tone, *name);
                    }
                });
            });
            if self.tone == Tone::Bw && tones.len() == all_tones().len() && self.dpi < 600.0 {
                ui.colored_label(
                    WARNING,
                    tr!(
                        "モノクロ2値では解像度 600dpi 以上を推奨します（低いと線や網点が荒れます）",
                        "600 dpi or higher is recommended for black and white (lower resolutions make lines and halftones rough)"
                    ),
                );
            }
        }
        if self.form == Form::Epub {
            ui.weak(tr!(
                "作者・表紙は「作品設定」、目次の話タイトルは各ページの個別設定から指定します",
                "Set authors and cover in Settings, and chapter titles for the table of contents in each page's settings"
            ));
            return;
        }
        ui.horizontal(|ui| {
            // トンボは塗り足しの外に付くので、塗り足しも必ず入る
            let mut bleed = self.bleed || self.marks;
            let about = tr!(
                "印刷入稿向けに、仕上がりサイズより外側の塗り足し領域まで書き出します",
                "Include the bleed area outside the trim for printing"
            );
            if ui
                .add_enabled(!self.marks, egui::Checkbox::new(&mut bleed, tr!("塗り足しを含める", "Include bleed")))
                .on_hover_text(about)
                .changed()
            {
                self.bleed = bleed;
            }
            ui.checkbox(&mut self.marks, tr!("トンボ", "Crop marks")).on_hover_text(tr!(
                "断裁位置の目印を付けます（不要な印刷所も多く、Amazon KDPでは付与不可です）",
                "Add trim marks (many printers don't need them, and Amazon KDP rejects them)"
            ));
            ui.checkbox(&mut self.numbers, tr!("隠しノンブル", "Hidden page numbers")).on_hover_text(tr!(
                "ページ番号が非表示のページののど側に小さな番号を入れます。出力ファイル名もノンブル基準になります",
                "Print tiny page numbers on the spine side of unnumbered pages and name exported files by page number"
            ));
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
            found.map(|d| trf!("{}ページ {}　{}", "Page {}, {}  {}", p.page, d.target, d.message))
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
            Form::Storyboard => Kind::Pdf { lossless: false },
            Form::Epub => Kind::Epub { height: c.height, lossless: c.lossless },
        };
        let out = self.out();
        let mut how = match c.recipient {
            Some(to) => Export::to(to, &out),
            None => Export::new(
                kind,
                if c.numbers && !matches!(c.form, Form::Epub | Form::Storyboard) { out.join("print") } else { out },
            ),
        };
        how.storyboard = c.recipient.is_none() && c.form == Form::Storyboard;
        if c.recipient.is_none() && !matches!(c.form, Form::Epub | Form::Storyboard) {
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
                Err(TryRecvError::Disconnected) => {
                    Err(tr!("書き出しが途中で止まりました", "Export stopped unexpectedly").into())
                }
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
            let name = if self.edition.is_some() {
                tr!("英語版を書き出す", "Export English edition")
            } else {
                tr!("作品を書き出す", "Export project")
            };
            ui.label(RichText::new(name).strong().size(18.0));
            ui.add_space(8.0);
            match &self.exporting {
                Some(Progress::Working { done, total, stop, .. }) => {
                    ui.add(
                        egui::ProgressBar::new(*done as f32 / (*total).max(1) as f32)
                            .text(trf!("{total}ページのうち {done}ページ", "Page {done} of {total}")),
                    );
                    ui.add_space(8.0);
                    let stopping = stop.load(Ordering::Relaxed);
                    let name = if stopping {
                        tr!("現在のページの完了を待っています…", "Finishing current page...")
                    } else {
                        tr!("中止", "Stop")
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
            ui.label(tr!("提出先", "Send to"));
            let name = c.recipient.map_or(tr!("カスタム（手動設定）", "Custom (set by hand)"), Recipient::label);
            egui::ComboBox::from_id_salt("recipient").width(240.0).selected_text(name).show_ui(ui, |ui| {
                ui.selectable_value(&mut c.recipient, None, tr!("カスタム（手動設定）", "Custom (set by hand)"));
                for to in Recipient::ALL {
                    ui.selectable_value(&mut c.recipient, Some(to), to.label());
                }
            });
        });
        match c.recipient {
            Some(to) => {
                ui.weak(to.about());
                ui.weak(tr!(
                    "入稿規定は印刷所ごとに異なります。要件が違う場合は「カスタム」から個別に設定してください",
                    "Print requirements vary by printer. If yours differ, choose Custom and configure options manually"
                ));
            }
            None => c.details(ui),
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(tr!("対象ページ", "Pages"));
            ui.radio_value(&mut c.which, Which::All, tr!("すべて", "All"));
            ui.radio_value(
                &mut c.which,
                Which::This,
                trf!("現在のページ（{selected}ページ）", "This page ({selected})"),
            );
            ui.radio_value(&mut c.which, Which::Some, tr!("範囲を指定", "Range"));
        });
        if c.which == Which::Some {
            ui.horizontal(|ui| {
                ui.label(tr!("ページ範囲", "Page range"));
                let id = egui::Id::unique("pages to export");
                ui.add(egui::TextEdit::singleline(&mut c.some).id(id).desired_width(160.0).hint_text("1-3, 5"));
            });
        }
        ui.add_space(6.0);
        let (how, pages) = self.export();
        ui.horizontal(|ui| {
            ui.label(tr!("出力先フォルダ", "Save in"));
            if ui.button(tr!("変更…", "Change...")).clicked() {
                let near = if how.folder.is_dir() { &how.folder } else { &self.root };
                let mut dialog = rfd::FileDialog::new()
                    .set_title(tr!("出力先フォルダを選択", "Choose output folder"))
                    .set_directory(near);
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
            let rest = if old.len() > 1 {
                trf!(" など{}件", " and more ({} files total)", old.len())
            } else {
                String::new()
            };
            ui.colored_label(
                WARNING,
                trf!("既存の {}{rest} を上書きします", "Will overwrite existing {}{rest}", first.to_string_lossy()),
            );
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let start = ui
                .add_enabled(!pages.is_empty(), look::primary(look::icons::EXPORT, tr!("書き出し", "Export")))
                .clicked();
            (start, ui.button(tr!("キャンセル", "Cancel")).clicked())
        })
        .inner
    }

    /// 結果を見せる。閉じるなら `true`
    fn finished(&self, ui: &mut egui::Ui, done: &Result<Finished, String>) -> bool {
        match done {
            Err(e) => {
                ui.colored_label(ERROR, trf!("書き出せませんでした：{e}", "Export failed: {e}"));
                ui.weak(tr!(
                    "出力先ファイルを他のアプリで開いている場合は、閉じてからやり直してください",
                    "If the file is open in another app, close it and try again"
                ));
            }
            Ok(done) => {
                let name = |f: &PathBuf| f.file_name().unwrap_or_default().to_string_lossy().into_owned();
                match &done.files[..] {
                    [one] => ui.label(trf!("{} を書き出しました", "Exported {}", name(one))),
                    files => ui.label(trf!("{}件の画像を書き出しました", "Images exported: {}", files.len())),
                };
                if !done.complete {
                    ui.colored_label(
                        ERROR,
                        tr!(
                            "読み込めない画像があり、欠けた状態で書き出しました。下の検査結果を確認してください",
                            "Some images could not be loaded and were omitted from the export. See the check results below"
                        ),
                    );
                }
                egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                    done.notes.iter().for_each(|n| _ = ui.colored_label(WARNING, n));
                });
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let folder = done.as_ref().ok().and_then(|d| d.files.first()?.parent());
            if let Some(folder) = folder
                .filter(|_| look::button(ui, look::icons::FOLDER_OPEN, tr!("フォルダを開く", "Open folder")).clicked())
            {
                open_folder(folder);
            }
            ui.button(tr!("閉じる", "Close")).clicked()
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
