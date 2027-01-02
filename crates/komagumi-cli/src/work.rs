//! コマンドとMCPで共通の仕事。結果は値で返し、表示は呼ぶ側に任せる。

use komagumi_core::{tr, trf};
use std::path::Path;

use anyhow::{Context, bail};
use komagumi_core::art::{self, Arts};
use komagumi_core::compose::{Guides, scene};
use komagumi_core::diagnostic::Severity;
use komagumi_core::edit::{ApplyError, version};
use komagumi_core::manuscript::{BOOK_FILE, Language, Side, parse_book};
use komagumi_core::press::Press;
use komagumi_core::protect::is_locked;
use komagumi_core::show::show;
use komagumi_core::{Diagnostic, Error, Page, Project, Scene, arrange, locale, starter};
use komagumi_render::export::{self, Export, Exported, ExportedPage};
pub use komagumi_render::export::{EPUB_HEIGHT, EPUB_HEIGHTS, Kind, UsedFonts, complete, remember};
use komagumi_render::tone::Tone;
use komagumi_render::{Area, Format, Options, Rendered, overview, print};
use serde::Serialize;
use serde_json::{Value, json};

/// 作品の場所と、読む版。省略すると、もとの作品
#[derive(Clone, Copy)]
pub struct At<'a> {
    pub root: &'a Path,
    pub edition: Option<Language>,
}

impl At<'_> {
    pub fn project(self) -> komagumi_core::Result<Project> {
        Project::open_as(self.root, self.edition)
    }
}

/// 作品を開き、対象のページ番号を決める
pub fn open(at: At, pages: Vec<u32>) -> anyhow::Result<(Project, Vec<u32>)> {
    let project = at.project()?;
    let pages = if pages.is_empty() { project.page_numbers()? } else { pages };
    if pages.is_empty() {
        bail!(tr!(
            "pages フォルダにページがありません。追加するには komagumi add（MCPでは create_page）を使用してください",
            "No pages found in the pages folder. Add one with komagumi add (or create_page in MCP)"
        ));
    }
    if let Some(&missing) = pages.iter().find(|&&n| !project.page_path(n).exists()) {
        return Err(project.no_page(missing).into());
    }
    Ok((project, pages))
}

pub fn create_parent(path: &Path) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| trf!("{} を作れません", "Cannot create {}", dir.display()))?;
    }
    Ok(())
}

#[derive(Serialize)]
pub struct Report {
    pub errors: usize,
    pub warnings: usize,
    pub pages: Vec<PageReport>,
}

#[derive(Serialize)]
pub struct PageReport {
    pub page: u32,
    /// 原稿の版。ファイルを読めないときはない
    pub version: Option<String>,
    pub diagnostics: Vec<Diagnostic>,
}

/// `printing` なら、印刷するときだけ困ることも調べる
pub fn check(at: At, pages: Vec<u32>, printing: bool) -> anyhow::Result<Report> {
    let (project, pages) = open(at, pages)?;
    // 読めないページがあっても、残りのページを調べる
    let check_page = |page| {
        let source = project.page_source(page);
        let version = source.as_ref().ok().map(|s| version(s));
        let result = source.and_then(|s| project.parse_page(page, &s)).and_then(|p| {
            let placed = arrange(&project, &p)?;
            if !printing {
                return Ok(placed.diagnostics);
            }
            let mut scene = scene(placed, Guides::default())?;
            print::check(&mut scene);
            Ok(scene.diagnostics)
        });
        let diagnostics = result.unwrap_or_else(|e| vec![Diagnostic::unreadable(&e)]);
        PageReport { page, version, diagnostics }
    };
    let pages: Vec<_> = pages.into_iter().map(check_page).collect();
    let count = |s| pages.iter().flat_map(|p| &p.diagnostics).filter(|d| d.severity == s).count();
    Ok(Report { errors: count(Severity::Error), warnings: count(Severity::Warning), pages })
}

pub struct Overview {
    pub image: Rendered,
    /// 並べたページ
    pub pages: Vec<PageReport>,
    /// 1ページの幅（px）
    pub page_width: u32,
}

/// ページを見開きの形に並べて、1枚の絵にする。`first_side` は1ページ目を置く側で、省くと作品の設定。解像度は、並べた大きさ（mm）から `dpi` で決める
pub fn overview(
    at: At,
    pages: Vec<u32>,
    first_side: Option<Side>,
    guides: Guides,
    dpi: impl Fn([f32; 2]) -> f32,
) -> anyhow::Result<Overview> {
    let (project, numbers) = open(at, pages)?;
    let done = overview::overview(&project, &numbers, first_side, guides, dpi)?;
    let pages = done.pages.into_iter().map(PageReport::from).collect();
    Ok(Overview { image: done.image, pages, page_width: done.page_width })
}

/// 必要な絵の一覧。作品名も返す
pub fn arts(at: At, pages: Vec<u32>) -> anyhow::Result<(String, Arts)> {
    let (project, pages) = open(at, pages)?;
    let found = art::arts(&project, &pages, print::coarse)?;
    Ok((project.book.title, found))
}

/// 1ページの描き方
pub struct Drawing {
    pub dpi: f32,
    /// 塗り足しまで含める
    pub bleed: bool,
    /// このコマだけを拡大する
    pub panel: Option<String>,
    pub guides: Guides,
}

impl Drawing {
    /// 1ページの配置を決め、描く範囲と一緒に返す
    pub fn plan(&self, project: &Project, page: &Page, fonts: &mut UsedFonts) -> anyhow::Result<(Scene, Options)> {
        let a = arrange(project, page)?;
        // IDの表示に使う書体は記録しない
        fonts.add(&a.fonts);
        let area = match &self.panel {
            Some(id) => Area::Rect(a.area_of(id)?),
            None if self.bleed => Area::Bleed,
            None => Area::Trim,
        };
        let mut scene = scene(a, self.guides)?;
        if self.panel.is_none() && (self.bleed || self.dpi >= print::MIN_DPI) {
            print::check(&mut scene);
        }
        Ok((scene, Options { dpi: self.dpi, area }))
    }
}

/// 1ページずつの画像にする書き出し方。使えない組み合わせなら、直し方を返す
pub fn image_kind(format: Format, dpi: Option<f32>, lossless: bool, height: Option<u32>) -> anyhow::Result<Kind> {
    if height.is_some() {
        bail!(tr!(
            "height は電子書籍（EPUB）専用オプションです。画像の解像度は dpi で指定してください",
            "height is only supported for e-books (EPUB). Use dpi to set image resolution"
        ));
    }
    if lossless {
        bail!(tr!(
            "lossless はPDF・電子書籍専用オプションです。画像を無劣化で出力したい場合は png または webp を指定してください",
            "lossless is only supported for PDFs and e-books. For lossless images, use png or webp"
        ));
    }
    Ok(Kind::Pages { format, dpi: dpi.unwrap_or(format.usual_dpi()) })
}

/// 印刷用のものを付ける。隠しノンブルを入れると、ファイル名もノンブルに合わせるので、画面用の画像とは別のフォルダにする
pub fn printed(mut how: Export, bleed: bool, marks: bool, numbers: bool, tone: Tone) -> Export {
    (how.bleed, how.tone) = (bleed, tone);
    how.press = Press { marks, numbers, ..Press::default() };
    if numbers {
        how.folder = how.folder.join("print");
    }
    how
}

/// 1冊にまとめる書き出し方。使えない組み合わせなら、直し方を返す
pub fn book_kind(epub: bool, lossless: bool, height: Option<u32>) -> anyhow::Result<Kind> {
    if !epub {
        if height.is_some() {
            bail!(tr!(
                "height は電子書籍（EPUB）専用オプションです。何も書き出していません",
                "height is only supported for e-books (EPUB). Nothing was exported"
            ));
        }
        return Ok(Kind::Pdf { lossless });
    }
    let height = height.unwrap_or(EPUB_HEIGHT);
    if !EPUB_HEIGHTS.contains(&height) {
        let (from, to) = (EPUB_HEIGHTS.start(), EPUB_HEIGHTS.end());
        bail!(trf!(
            "height は {from}〜{to}（px）の範囲で指定してください。何も書き出していません",
            "height must be between {from} and {to} px. Nothing was exported"
        ));
    }
    Ok(Kind::Epub { height, lossless })
}

/// 1冊のPDFか電子書籍か、1ページずつの画像に書き出す
pub fn export(at: At, pages: Vec<u32>, how: Export) -> anyhow::Result<Exported> {
    let (project, pages) = open(at, pages)?;
    export::export(&project, &pages, &how, |_| true)?.context(tr!("書き出しを中止しました", "Export canceled"))
}

impl From<ExportedPage> for PageReport {
    fn from(p: ExportedPage) -> Self {
        Self { page: p.page, version: Some(p.version), diagnostics: p.diagnostics }
    }
}

/// 編集できなかった理由。版が違ったときは、すぐ編集し直せるように、`current` で作る今の内容も入れる
pub fn refusal(e: &ApplyError, current: impl FnOnce(&str) -> Option<Value>) -> Value {
    let (kind, current) = match e {
        ApplyError::Stale { current: source, .. } => ("stale-version", current(source)),
        ApplyError::Failed(Error::Locked(_)) => ("page-locked", None),
        ApplyError::Failed(_) => ("invalid-edit", None),
    };
    json!({ "error": { "kind": kind, "message": e.to_string() }, "current": current })
}

/// 計算後の位置。読めない原稿なら何もない
pub fn page_view(project: &Project, page: u32, source: &str) -> Option<Value> {
    show(project, page, source).ok().and_then(|v| serde_json::to_value(v).ok())
}

/// `komagumi.toml` の中身と版。書き間違いで読めないときは、理由を `error` に入れる
pub fn book_view(root: &Path, source: &str) -> Value {
    let mut view = json!({ "version": version(source), "source": source });
    match parse_book(source, BOOK_FILE) {
        Ok(book) => {
            view["styles"] = book.styles.keys().cloned().collect();
            let project = Project { root: root.into(), book };
            let pages = project.page_numbers().unwrap_or_default();
            let locked = |n: &u32| project.page_source(*n).is_ok_and(|s| is_locked(&s));
            let locked: Vec<u32> = pages.iter().copied().filter(locked).collect();
            view["all_pages"] = pages.into();
            if !locked.is_empty() {
                view["locked_pages"] = locked.into();
            }
        }
        Err(e) => view["error"] = e.to_string().into(),
    }
    view
}

pub fn read_book(root: &Path) -> anyhow::Result<String> {
    let path = root.join(BOOK_FILE);
    std::fs::read_to_string(&path).with_context(|| trf!("{} を読めません", "Cannot read {}", path.display()))
}

/// ページを足す。中身を省くとひな形になる
pub fn add_page(root: &Path, page: Option<u32>, source: Option<&str>) -> anyhow::Result<(Project, u32)> {
    let project = Project::open(root)?;
    let page = project.create_page(page, source.unwrap_or(starter::page(project.book.language)))?;
    Ok((project, page))
}

/// 書き出したファイルの場所。作品フォルダからの相対パスと、WSLなら、Windowsのアプリから開けるパスも入れる
pub fn location(root: &Path, path: &Path) -> Value {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let mut out = json!({ "path": full.display().to_string() });
    if let Ok(file) = path.strip_prefix(root) {
        out["file"] = file.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/").into();
    }
    if locale::in_wsl()
        && let Some(windows) =
            windows_path(&full.display().to_string(), std::env::var("WSL_DISTRO_NAME").ok().as_deref())
    {
        out["windows_path"] = windows.into();
    }
    out
}

/// WSLのパスを、Windowsから見たパスに直す。`distro` は、WSLのLinuxの名前
fn windows_path(path: &str, distro: Option<&str>) -> Option<String> {
    let drive = path.strip_prefix("/mnt/").and_then(|rest| {
        let (letter, rest) = rest.split_once('/').unwrap_or((rest, ""));
        let one = letter.len() == 1 && letter.chars().all(|c| c.is_ascii_alphabetic());
        one.then(|| format!("{}:\\{}", letter.to_ascii_uppercase(), rest.replace('/', "\\")))
    });
    drive.or_else(|| Some(format!("\\\\wsl.localhost\\{}{}", distro?, path.replace('/', "\\"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wsl_paths_can_be_opened_from_windows() {
        let to = |path, distro| windows_path(path, distro);
        assert_eq!(to("/mnt/c/Users/a/out/book.pdf", None).unwrap(), r"C:\Users\a\out\book.pdf");
        assert_eq!(to("/home/a/out/001.png", Some("Ubuntu")).unwrap(), r"\\wsl.localhost\Ubuntu\home\a\out\001.png");
        assert_eq!(to("/mnt/data/a.png", Some("Ubuntu")).unwrap(), r"\\wsl.localhost\Ubuntu\mnt\data\a.png");
        assert_eq!(to("/home/a", None), None);
    }
}
