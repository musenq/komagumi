//! 作品をファイルに書き出す。コマンド、MCP、編集画面のどれからも、これを使う。

use komagumi_core::{tr, trf};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use komagumi_core::compose::Guides;
use komagumi_core::diagnostic::Rule;
use komagumi_core::edit::version;
use komagumi_core::font::Fonts;
use komagumi_core::history::{self, Target};
use komagumi_core::manuscript::{Direction, Edge, Language, PageNumber, PageSetup};
use komagumi_core::press::{Press, compose_with};
use komagumi_core::spread::binding;
use komagumi_core::{Diagnostic, Project, arrange, lock};

use crate::epub::Epub;
use crate::pdf::{self, Pdf};
use crate::tone::Tone;
use crate::{Area, Error, Format, Options, print, render, save_as, write};

/// 書き出す形
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// 1冊のPDF
    Pdf {
        /// 絵を劣化させずに入れる
        lossless: bool,
    },
    /// 1冊の電子書籍（EPUB）
    Epub {
        /// ページの絵の高さ（px）
        height: u32,
        /// 絵を劣化させずに入れる（PNG）。Kindleでは使えない
        lossless: bool,
    },
    /// 1ページずつの画像
    Pages { format: Format, dpi: f32 },
}

/// 電子書籍の絵の高さを決めないときの値（px）。Kindleが表紙に勧める大きさで、タブレットでも粗く見えない
pub const EPUB_HEIGHT: u32 = 2560;
/// 電子書籍の絵の高さに使える値（px）
pub const EPUB_HEIGHTS: std::ops::RangeInclusive<u32> = 600..=8000;

/// 提出先。選ぶと、形式から塗り足しまで全部が決まる
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recipient {
    /// 印刷所に、白黒の本文を出す
    PrintMono,
    /// 印刷所に、カラーの本文を出す
    PrintColor,
    /// Amazonのペーパーバック（KDP）
    Kdp,
}

impl Recipient {
    pub const ALL: [Self; 3] = [Self::PrintMono, Self::PrintColor, Self::Kdp];

    /// コマンドで使う名前。書き出し先のフォルダの名前にもなる
    pub fn name(self) -> &'static str {
        match self {
            Self::PrintMono => "print-mono",
            Self::PrintColor => "print-color",
            Self::Kdp => "kdp",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PrintMono => tr!("印刷所入稿（モノクロ本文）", "Print (black and white interior)"),
            Self::PrintColor => tr!("印刷所入稿（カラー本文）", "Print (color interior)"),
            Self::Kdp => tr!("Amazon KDP ペーパーバック", "Amazon KDP paperback"),
        }
    }

    /// 何ができるか
    pub fn about(self) -> &'static str {
        match self {
            Self::PrintMono => {
                tr!(
                    "レイヤー統合済みPSD（600dpi・グレースケール・塗り足し・隠しノンブル付き）。ファイル名はノンブルと同じ番号になります",
                    "Flattened PSD files (600 dpi, grayscale, with bleed area and hidden page numbers). Filenames match the page numbers"
                )
            }
            Self::PrintColor => {
                tr!(
                    "レイヤー統合済みPSD（350dpi・RGB・塗り足し・隠しノンブル付き）。ファイル名はノンブルと同じ番号になります",
                    "Flattened PSD files (350 dpi, RGB, with bleed area and hidden page numbers). Filenames match the page numbers"
                )
            }
            Self::Kdp => {
                tr!(
                    "1冊のPDF（塗り足し3.2mm・のど側なし・トンボなし）。ページ数や余白がKDPの規定に足りないときは警告します",
                    "Single PDF (3.2 mm bleed area except on the spine side, no crop marks). Warns if the page count or margins do not meet KDP requirements"
                )
            }
        }
    }

    /// 色のある絵にも求める解像度（dpi）
    fn least(self) -> Option<f32> {
        (self == Self::Kdp).then_some(KDP_DPI)
    }
}

/// KDPの決まり。塗り足しの幅（mm）、絵の解像度、ページ数の下限、塗り足しのあるときの外側の余白（mm）
const KDP_BLEED: f32 = 3.2;
const KDP_DPI: f32 = 300.0;
const KDP_PAGES: usize = 24;
const KDP_MARGIN: f32 = 9.6;
/// KDPで、とじる側に要る余白（mm）。左のページ数まで
const KDP_SPINE: [(usize, f32); 5] = [(150, 9.6), (300, 12.7), (500, 15.9), (700, 19.1), (828, 22.3)];

/// 書き出し方
#[derive(Debug, Clone, PartialEq)]
pub struct Export {
    pub kind: Kind,
    /// 塗り足しまで含める
    pub bleed: bool,
    /// トンボや隠しノンブル
    pub press: Press,
    /// 画像の色
    pub tone: Tone,
    /// ネーム。絵がまだないコマに描く内容を重ねた、確認用のPDF
    pub storyboard: bool,
    /// 提出先に合わせたとき
    pub target: Option<Recipient>,
    /// 書き出し先のフォルダ
    pub folder: PathBuf,
    /// PDFか電子書籍のファイル。省略すると、フォルダの中の book.pdf か book.epub。ネームなら storyboard.pdf
    pub file: Option<PathBuf>,
}

impl Export {
    /// 印刷用のものを何も付けない
    pub fn new(kind: Kind, folder: PathBuf) -> Self {
        let (press, tone) = (Press::default(), Tone::Full);
        Self { kind, bleed: false, press, tone, storyboard: false, target: None, folder, file: None }
    }

    /// 提出先に合わせる。画面で見るための画像を置き換えないよう、`out` の中のフォルダに分ける
    pub fn to(target: Recipient, out: &Path) -> Self {
        let pages = |dpi| Kind::Pages { format: Format::PsdFlat, dpi };
        let (kind, tone) = match target {
            Recipient::PrintMono => (pages(600.0), Tone::Gray),
            Recipient::PrintColor => (pages(350.0), Tone::Full),
            Recipient::Kdp => (Kind::Pdf { lossless: false }, Tone::Full),
        };
        let press = match target {
            Recipient::Kdp => Press { open_spine: true, bleed: Some(KDP_BLEED), ..Press::default() },
            _ => Press { numbers: true, ..Press::default() },
        };
        let folder = out.join(target.name());
        Self { bleed: true, press, tone, target: Some(target), ..Self::new(kind, folder) }
    }

    /// 仕上がりの外まで書き出すか。トンボは、塗り足しの外に付く
    fn bleeds(&self) -> bool {
        self.bleed || self.press.marks
    }

    /// 一緒に使えない選び方なら、その理由と直し方
    fn problem(&self) -> Option<&'static str> {
        let image = match self.kind {
            Kind::Pages { format, .. } => Some(format),
            _ => None,
        };
        let marked = self.press.marks || self.press.numbers;
        let pdf = matches!(self.kind, Kind::Pdf { .. });
        if self.storyboard && (!pdf || self.bleed || marked || self.target.is_some()) {
            return Some(tr!(
                "ネームは確認用のPDFです。ほかの形式や、提出先・塗り足し・トンボ・隠しノンブルとは一緒に指定できません",
                "A storyboard is a PDF for review. It cannot be combined with other formats, a recipient preset, bleed area, crop marks, or hidden page numbers"
            ));
        }
        if matches!(self.kind, Kind::Epub { .. }) && (self.bleed || marked) {
            return Some(tr!(
                "塗り足し・トンボ・隠しノンブルは印刷用オプションのため、電子書籍（EPUB）では指定できません。外して書き出してください",
                "Bleed area, crop marks, and hidden page numbers are for print only and cannot be used in an e-book (EPUB). Export without them"
            ));
        }
        match self.tone {
            Tone::Full => None,
            _ if image.is_none() => Some(tr!(
                "カラーモードを変更できるのは画像出力のみです。png または psd-flat を指定してください",
                "Color mode can only be changed for image exports. Use png or psd-flat"
            )),
            _ if image == Some(Format::Psd) => Some(tr!(
                "レイヤー分けPSDのカラーモードは変更できません。レイヤー統合済みの psd-flat または png を指定してください",
                "Color mode cannot be changed for layered PSDs. Use psd-flat (flattened) or png"
            )),
            Tone::Bw if !matches!(image, Some(Format::Png | Format::PsdFlat)) => Some(tr!(
                "モノクロ2値に対応しているのは png と psd-flat のみです（JPEGでは線がにじむため非対応です）",
                "Black and white (1-bit) is only supported for png and psd-flat (JPEG blurs line art)"
            )),
            _ => None,
        }
    }
}

/// 書き出したもの
pub struct Exported {
    pub files: Vec<PathBuf>,
    pub pages: Vec<ExportedPage>,
    /// 1冊全体について知らせること
    pub notes: Vec<String>,
}

pub struct ExportedPage {
    pub page: u32,
    /// 原稿の版
    pub version: String,
    pub diagnostics: Vec<Diagnostic>,
}

impl Exported {
    /// 画像が全部そろっているか
    pub fn complete(&self) -> bool {
        self.pages.iter().all(|p| complete(&p.diagnostics))
    }
}

/// 絵がまだないコマ（ページとID）
pub fn awaiting(pages: &[ExportedPage]) -> Vec<(u32, &str)> {
    let found = pages.iter().flat_map(|p| p.diagnostics.iter().map(move |d| (p.page, d)));
    found.filter(|(_, d)| d.rule == Rule::AwaitingArt).map(|(page, d)| (page, d.target.as_str())).collect()
}

/// 画像が欠けたまま書き出していないか
pub fn complete(diagnostics: &[Diagnostic]) -> bool {
    !diagnostics.iter().any(|d| d.rule == Rule::ImageUnreadable)
}

/// 書き出しに使ったフォント（名前とハッシュ値）
#[derive(Default)]
pub struct UsedFonts(BTreeMap<String, String>);

impl UsedFonts {
    pub fn add(&mut self, fonts: &Fonts) {
        for f in &fonts.list {
            self.0.entry(f.name.clone()).or_insert_with(|| f.hash().into());
        }
    }

    /// `fonts.lock` に記録する。書き換えたら `true`
    pub fn record(&self, root: &Path, replace: bool) -> komagumi_core::Result<bool> {
        lock::update(root, self.0.iter().map(|(n, h)| (n.as_str(), h.as_str())), replace)
    }
}

/// 全部のページが使うフォントを、`fonts.lock` に記録し直す。書き換えたら `true`
pub fn record_fonts(project: &Project) -> komagumi_core::Result<bool> {
    let mut fonts = UsedFonts::default();
    let english = project.book.en.as_ref().map(|_| project.edition(Language::En)).transpose()?;
    for project in std::iter::once(project).chain(&english) {
        for n in project.page_numbers()? {
            fonts.add(&arrange(project, &project.page(n)?)?.fonts);
        }
    }
    fonts.record(&project.root, true)
}

/// 書き出すときの原稿を履歴に残す。直接書き換えたものも、元に戻せるようにするため
pub fn remember(root: &Path, pages: &[u32]) {
    history::remember(root, Target::Book);
    pages.iter().for_each(|n| history::remember(root, Target::Page(*n)));
}

/// 書き出すと、できるか置き換わるファイル。ノンブルを入れて印刷所に出すときは、名前もノンブルに合わせる
pub fn files(setup: &PageSetup, export: &Export, pages: &[u32]) -> Vec<PathBuf> {
    let numbers = setup.page_number.as_ref().and_then(PageNumber::setup).unwrap_or_default();
    let name = |page: u32| if export.press.numbers { numbers.of(page) } else { page };
    match export.kind {
        Kind::Pdf { .. } => {
            // 仕上がりのPDFを、確認用のもので上書きしない
            let name = if export.storyboard { "storyboard.pdf" } else { "book.pdf" };
            vec![export.file.clone().unwrap_or_else(|| export.folder.join(name))]
        }
        Kind::Epub { .. } => vec![export.file.clone().unwrap_or_else(|| export.folder.join("book.epub"))],
        Kind::Pages { format, .. } => {
            pages.iter().map(|n| export.folder.join(format!("{:03}.{}", name(*n), format.extension()))).collect()
        }
    }
}

/// KDPに断られるおそれのある所
fn kdp(setup: &PageSetup, pages: &[u32]) -> Vec<String> {
    let (count, mut notes) = (pages.len(), vec![]);
    if count < KDP_PAGES || !count.is_multiple_of(2) {
        notes.push(trf!(
            "KDPペーパーバックは{KDP_PAGES}ページ以上かつ偶数ページである必要があります（現在{count}ページ）",
            "KDP paperbacks require at least {KDP_PAGES} pages and an even page count (currently {count})"
        ));
    }
    let m = setup.margin;
    let spine =
        |page: u32| if binding(setup, page) == Some(Edge::Left) { [m.left, m.right] } else { [m.right, m.left] };
    let inner = pages.iter().map(|p| spine(*p)[0]).fold(f32::MAX, f32::min);
    let outer = pages.iter().map(|p| spine(*p)[1]).fold(m.top.min(m.bottom), f32::min);
    let most = KDP_SPINE[KDP_SPINE.len() - 1];
    let (_, need) = *KDP_SPINE.iter().find(|(to, _)| count <= *to).unwrap_or(&most);
    if inner < need {
        notes.push(trf!(
            "KDPではこのページ数の本にのど側の余白が{need}mm以上必要です（現在{inner}mm）。[page] の margin を広げてください",
            "For this page count, KDP requires a spine-side margin of at least {need} mm (currently {inner} mm). Increase margin in [page]"
        ));
    }
    if outer < KDP_MARGIN {
        notes.push(trf!(
            "KDPでは上下・小口側の余白が{KDP_MARGIN}mm以上必要です（現在{outer}mm）。[page] の margin を広げてください",
            "KDP requires top, bottom, and outer margins of at least {KDP_MARGIN} mm (currently {outer} mm). Increase margin in [page]"
        ));
    }
    notes
}

/// `pages` を書き出す。1ページ終わるたびに、終わった数を `step` に渡す。`step` が `false` を返したらやめて、`None` を返す
pub fn export(
    project: &Project,
    pages: &[u32],
    export: &Export,
    mut step: impl FnMut(usize) -> bool,
) -> Result<Option<Exported>, Error> {
    if let Some(problem) = export.problem() {
        return Err(Error::Export(trf!("{problem}。何も書き出していません", "{problem}. Nothing was exported")));
    }
    let root = &project.root;
    remember(root, pages);
    let (mut pdf, mut epub) = (None, None);
    match export.kind {
        Kind::Pdf { lossless } => {
            pdf = Some(Pdf::new(pdf::Options {
                title: project.book.title.clone(),
                language: project.book.language,
                authors: project.book.authors.clone(),
                rtl: project.book.page.direction == Direction::Rtl,
                bleed: export.bleeds(),
                lossless,
            }))
        }
        Kind::Epub { lossless, .. } => epub = Some(Epub::new(project, lossless)?),
        Kind::Pages { .. } => {}
    }
    let files = files(&project.book.page, export, pages);
    for folder in files.iter().filter_map(|f| f.parent()) {
        std::fs::create_dir_all(folder)
            .map_err(|e| Error::Save { path: folder.display().to_string(), message: e.to_string() })?;
    }
    let (mut fonts, mut done) = (UsedFonts::default(), vec![]);
    for (i, &page) in pages.iter().enumerate() {
        let source = project.page_source(page)?;
        let written = project.parse_page(page, &source)?;
        let guides = Guides { art: export.storyboard, ..Guides::default() };
        let mut scene = compose_with(project, &written, export.press, guides)?;
        // ネームは確認用なので、使うフォントを記録しない
        if !export.storyboard {
            fonts.add(&scene.fonts);
        }
        let mut printing = export.bleed || export.press.marks;
        if let Some(pdf) = &mut pdf {
            pdf.add_page(&scene)?;
        } else if let (Some(epub), Kind::Epub { height, .. }) = (&mut epub, export.kind) {
            let dpi = height as f32 / scene.size[1] * 25.4;
            let image = render(&scene, Options { dpi, area: Area::Trim })?;
            epub.add_page(page, &image, written.layout.chapter.as_deref())?;
        } else if let Kind::Pages { format, dpi } = export.kind {
            let area = if export.bleeds() { Area::Bleed } else { Area::Trim };
            save_as(&scene, Options { dpi, area }, &files[i], format, export.tone)?;
            printing |= dpi >= print::MIN_DPI;
        }
        if printing {
            print::check_for(&mut scene, export.target.and_then(Recipient::least));
            if export.target == Some(Recipient::Kdp) {
                // KDPのページ数の決まりは、1冊全体のこととして知らせる
                scene.diagnostics.retain(|d| d.rule != Rule::PageCount);
            }
        } else {
            // 絵の入れ忘れは、印刷しないときも知らせる
            scene.diagnostics.extend(scene.for_print.extract_if(.., |d| d.rule == Rule::AwaitingArt));
        }
        if export.storyboard {
            scene.diagnostics.retain(|d| d.rule != Rule::AwaitingArt);
        }
        done.push(ExportedPage { page, version: version(&source), diagnostics: scene.diagnostics });
        if !step(i + 1) {
            return Ok(None);
        }
    }
    if let Some(pdf) = pdf {
        write(&files[0], &pdf.finish()?)?;
    }
    let mut notes = if export.target == Some(Recipient::Kdp) { kdp(&project.book.page, pages) } else { vec![] };
    if let Some(epub) = epub {
        let (data, found) = epub.finish()?;
        write(&files[0], &data)?;
        notes.extend(found);
    }
    fonts.record(root, false)?;
    Ok(Some(Exported { files, pages: done, notes }))
}
