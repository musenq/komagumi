//! コマンドとMCPで共通の仕事。結果は値で返し、表示は呼ぶ側に任せる。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use komagumi_core::diagnostic::{Rule, Severity};
use komagumi_core::edit::{ApplyError, version};
use komagumi_core::font::Fonts;
use komagumi_core::history::{self, Target};
use komagumi_core::manuscript::{BOOK_FILE, Direction, parse_book};
use komagumi_core::overview::overview as lay_out;
use komagumi_core::show::show;
use komagumi_core::{Diagnostic, Project, arrange, compose, lock};
use komagumi_render::pdf::{self, Pdf};
use komagumi_render::{Area, Options, Rendered, print, render};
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
        let diagnostics = result.map(|a| a.diagnostics).unwrap_or_else(|e| {
            vec![Diagnostic::new(
                Rule::InvalidManuscript,
                "page",
                e.to_string(),
                "komagumi format で書き方を確かめてください",
            )]
        });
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

/// ページを見開きの形に並べて、1枚の絵にする。解像度は、並べた大きさ（mm）から `dpi` で決める
pub fn overview(root: &Path, pages: Vec<u32>, dpi: impl Fn([f32; 2]) -> f32) -> anyhow::Result<Overview> {
    let (project, numbers) = open(root, pages)?;
    let setup = &project.book.page;
    let plan = lay_out(&numbers, setup.size, setup.direction)?;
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
    let page = project.create_page(page, source.unwrap_or(PAGE))?;
    Ok((project, page))
}

const BOOK: &str = r#"schema = 1
title = "新しい作品"

[page]
size = [182, 257]        # B5
bleed = 3
direction = "rtl"

[styles.normal]
font = "antique"
size = 20

[styles.shout]
font = "gothic"
size = 28
line_height = 1.25
"#;

const PAGE: &str = r#"schema = 1

[layout]
rows = [
  { height = 3, panels = ["p1"], slant = 8 },
  { height = 2, panels = ["p2", "p3"] },
]

[[panel]]
id = "p1"
# image = "assets/cut01.png"

[[panel]]
id = "p2"

[[panel]]
id = "p3"

[[balloon]]
id = "b1"
panel = "p1"
at = [0.75, 0.40]
tail_to = [0.45, 0.70]
text = """
ここに
セリフを
書きます。"""
"#;

const GUIDE: &str = "# マンガの原稿\n\n\
komagumi の作品フォルダ。`komagumi format` で原稿の書き方を確認してから `pages/` を編集する。\n\
編集したら `komagumi check` で検査し、`komagumi render <ページ番号>` で描いて `out/` の画像を目で確かめる。\n";

/// ひな形を作る
pub fn create(dir: &Path) -> anyhow::Result<()> {
    if dir.join(komagumi_core::manuscript::BOOK_FILE).exists() {
        bail!("{} には、すでに作品があります", dir.display());
    }
    for d in ["pages", "assets"] {
        let d = dir.join(d);
        std::fs::create_dir_all(&d).with_context(|| format!("{} を作れません", d.display()))?;
    }
    for (name, body) in [
        ("komagumi.toml", BOOK),
        ("pages/001.toml", PAGE),
        ("AGENTS.md", GUIDE),
        ("CLAUDE.md", "@AGENTS.md\n"),
        (".gitignore", "out/\n"),
    ] {
        let path = dir.join(name);
        // 既にあるファイルは書き換えない
        if !path.exists() {
            std::fs::write(&path, body).with_context(|| format!("{} に書けません", path.display()))?;
        }
    }
    Ok(())
}
