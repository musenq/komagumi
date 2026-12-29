//! コマンドとMCPで共通の仕事。結果は値で返し、表示は呼ぶ側に任せる。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use komagumi_core::compose::{Guides, scene};
use komagumi_core::diagnostic::{Rule, Severity};
use komagumi_core::edit::{ApplyError, version};
use komagumi_core::font::Fonts;
use komagumi_core::history::{self, Target};
use komagumi_core::manuscript::{BOOK_FILE, Direction, Side, parse_book};
use komagumi_core::overview::overview as lay_out;
use komagumi_core::show::show;
use komagumi_core::{Diagnostic, Page, Project, arrange, compose, lock, starter};
use komagumi_render::pdf::{self, Pdf};
use komagumi_render::{Area, Format, Options, Rendered, print, render};
use serde::Serialize;
use serde_json::{Value, json};

/// 作品を開き、対象のページ番号を決める
pub fn open(root: &Path, pages: Vec<u32>) -> anyhow::Result<(Project, Vec<u32>)> {
    let project = Project::open(root)?;
    let pages = if pages.is_empty() { project.page_numbers()? } else { pages };
    if pages.is_empty() {
        bail!("pages フォルダにページがありません。足すなら komagumi add（MCPでは create_page）を使います");
    }
    if let Some(&missing) = pages.iter().find(|&&n| !project.page_path(n).exists()) {
        return Err(project.no_page(missing).into());
    }
    Ok((project, pages))
}

/// 書き出すときの原稿を履歴に残す。直接書き換えたものも、元に戻せるようにするため
pub fn remember(root: &Path, pages: &[u32]) {
    history::remember(root, Target::Book);
    pages.iter().for_each(|n| history::remember(root, Target::Page(*n)));
}

pub fn create_parent(path: &Path) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("{} を作れません", dir.display()))?;
    }
    Ok(())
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

    pub fn record(&self, root: &Path, replace: bool) -> anyhow::Result<bool> {
        Ok(lock::update(root, self.0.iter().map(|(n, h)| (n.as_str(), h.as_str())), replace)?)
    }
}

/// 画像が欠けたまま書き出していないか
pub fn complete(diagnostics: &[Diagnostic]) -> bool {
    !diagnostics.iter().any(|d| d.rule == Rule::ImageUnreadable)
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

pub fn check(root: &Path, pages: Vec<u32>) -> anyhow::Result<Report> {
    let (project, pages) = open(root, pages)?;
    // 読めないページがあっても、残りのページを調べる
    let check_page = |page| {
        let source = project.page_source(page);
        let version = source.as_ref().ok().map(|s| version(s));
        let result = source.and_then(|s| project.parse_page(page, &s)).and_then(|p| arrange(&project, &p));
        let diagnostics = result.map_or_else(|e| vec![Diagnostic::unreadable(&e)], |a| a.diagnostics);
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
    root: &Path,
    pages: Vec<u32>,
    first_side: Option<Side>,
    dpi: impl Fn([f32; 2]) -> f32,
) -> anyhow::Result<Overview> {
    let (mut project, numbers) = open(root, pages)?;
    let setup = &mut project.book.page;
    // ページ番号の左右も、並べ方に合わせる
    let first_side = *setup.first_side.insert(first_side.unwrap_or(setup.first_side()));
    let plan = lay_out(&numbers, setup.size, setup.direction, first_side)?;
    let options = Options { dpi: dpi(plan.scene.size), area: Area::Trim };
    let mut image = render(&plan.scene, options)?;
    let mut pages = Vec::new();
    let mut page_width = 0;
    for (page, at) in plan.pages {
        let source = project.page_source(page)?;
        let scene = compose(&project, &project.parse_page(page, &source)?)?;
        let drawn = render(&scene, options)?;
        page_width = drawn.width;
        image.paste(&drawn, at.map(|v| (v / 25.4 * options.dpi).round() as u32));
        pages.push(PageReport { page, version: Some(version(&source)), diagnostics: scene.diagnostics });
    }
    Ok(Overview { image, pages, page_width })
}

pub struct Exported {
    pub path: PathBuf,
    pub pages: Vec<PageReport>,
    /// 画像が全部そろっているか
    pub complete: bool,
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

/// 1ページを描き、検査結果と一緒に返す
pub fn draw(
    project: &Project,
    page: &Page,
    how: &Drawing,
    fonts: &mut UsedFonts,
) -> anyhow::Result<(Rendered, Vec<Diagnostic>)> {
    let a = arrange(project, page)?;
    // IDの表示に使う書体は記録しない
    fonts.add(&a.fonts);
    let area = match &how.panel {
        Some(id) => Area::Rect(a.area_of(id)?),
        None if how.bleed => Area::Bleed,
        None => Area::Trim,
    };
    let mut scene = scene(a, how.guides)?;
    if how.panel.is_none() && (how.bleed || how.dpi >= print::MIN_DPI) {
        print::check(&mut scene);
    }
    let image = render(&scene, Options { dpi: how.dpi, area })?;
    Ok((image, scene.diagnostics))
}

/// 1ページずつの画像を out/ に書き出す。書き出したファイルは `pages` と同じ順
pub fn export_images(
    root: &Path,
    pages: Vec<u32>,
    format: Format,
    dpi: f32,
    bleed: bool,
) -> anyhow::Result<(Vec<PathBuf>, Vec<PageReport>)> {
    let (project, numbers) = open(root, pages)?;
    remember(root, &numbers);
    let how = Drawing { dpi, bleed, panel: None, guides: Guides::default() };
    let mut fonts = UsedFonts::default();
    let (mut files, mut pages) = (vec![], vec![]);
    for page in numbers {
        let source = project.page_source(page)?;
        let (image, diagnostics) = draw(&project, &project.parse_page(page, &source)?, &how, &mut fonts)?;
        let path = root.join("out").join(format!("{page:03}.{}", format.extension()));
        create_parent(&path)?;
        image.save(&path, format)?;
        files.push(path);
        pages.push(PageReport { page, version: Some(version(&source)), diagnostics });
    }
    fonts.record(root, false)?;
    Ok((files, pages))
}

/// PDFの作り方
#[derive(Default)]
pub struct Export {
    pub pages: Vec<u32>,
    /// 省略すると out/book.pdf
    pub output: Option<PathBuf>,
    pub bleed: bool,
    pub lossless: bool,
}

/// 1冊のPDFに書き出す
pub fn export(root: &Path, options: Export) -> anyhow::Result<Exported> {
    let Export { pages, output, bleed, lossless } = options;
    let (project, numbers) = open(root, pages)?;
    remember(root, &numbers);
    let rtl = project.book.page.direction == Direction::Rtl;
    let mut pdf = Pdf::new(pdf::Options { title: project.book.title.clone(), rtl, bleed, lossless });
    let mut fonts = UsedFonts::default();
    let mut pages = Vec::new();
    for page in numbers {
        let source = project.page_source(page)?;
        let mut scene = compose(&project, &project.parse_page(page, &source)?)?;
        pdf.add_page(&scene)?;
        if bleed {
            print::check(&mut scene);
        }
        fonts.add(&scene.fonts);
        pages.push(PageReport { page, version: Some(version(&source)), diagnostics: scene.diagnostics });
    }
    let path = output.unwrap_or_else(|| root.join("out").join("book.pdf"));
    create_parent(&path)?;
    std::fs::write(&path, pdf.finish()?).with_context(|| format!("{} に書けません", path.display()))?;
    fonts.record(root, false)?;
    let complete = pages.iter().all(|p| complete(&p.diagnostics));
    Ok(Exported { path, pages, complete })
}

/// 編集できなかった理由。版が違ったときは、すぐ編集し直せるように、`current` で作る今の内容も入れる
pub fn refusal(e: &ApplyError, current: impl FnOnce(&str) -> Option<Value>) -> Value {
    let (kind, current) = match e {
        ApplyError::Stale { current: source, .. } => ("stale-version", current(source)),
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
            view["all_pages"] = Project { root: root.into(), book }.page_numbers().unwrap_or_default().into();
        }
        Err(e) => view["error"] = e.to_string().into(),
    }
    view
}

pub fn read_book(root: &Path) -> anyhow::Result<String> {
    let path = root.join(BOOK_FILE);
    std::fs::read_to_string(&path).with_context(|| format!("{} を読めません", path.display()))
}

/// ページを足す。中身を省くとひな形になる
pub fn add_page(root: &Path, page: Option<u32>, source: Option<&str>) -> anyhow::Result<(Project, u32)> {
    let project = Project::open(root)?;
    let page = project.create_page(page, source.unwrap_or(starter::PAGE))?;
    Ok((project, page))
}

/// 書き出したファイルの場所。作品フォルダからの相対パスと、WSLなら、Windowsのアプリから開けるパスも入れる
pub fn location(root: &Path, path: &Path) -> Value {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let mut out = json!({ "path": full.display().to_string() });
    if let Ok(file) = path.strip_prefix(root) {
        out["file"] = file.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/").into();
    }
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default().to_lowercase();
    if kernel.contains("microsoft")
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
