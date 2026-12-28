use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use komagumi_core::{Project, compose};
use komagumi_render::{Options, render};

/// AIと人が同じ原稿を扱えるマンガ組版ツール
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// 作品フォルダ
    #[arg(short, long, global = true, default_value = ".")]
    project: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 新しい作品フォルダを作る
    New { dir: PathBuf },
    /// ページをPNGに書き出す
    Render {
        /// ページ番号。省略すると全ページ
        pages: Vec<u32>,
        /// 書き出し先のファイル（1ページのときだけ）。省略すると out/001.png など
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// 解像度。確認用は150、印刷用は350〜600が目安
        #[arg(long, default_value_t = 150.0, value_parser = dpi)]
        dpi: f32,
        /// 塗り足しまで含めて書き出す（印刷用）
        #[arg(long)]
        bleed: bool,
    },
    /// 原稿の書き方を表示する
    Format,
}

fn dpi(s: &str) -> Result<f32, String> {
    match s.parse::<f32>() {
        Ok(v) if (10.0..=2400.0).contains(&v) => Ok(v),
        _ => Err("10〜2400の数で指定してください".into()),
    }
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::New { dir } => new(&dir),
        Command::Render { pages, output, dpi, bleed } => {
            render_pages(&cli.project, pages, output, Options { dpi, bleed })
        }
        Command::Format => {
            print!("{}", komagumi_core::FORMAT_GUIDE);
            Ok(())
        }
    }
}

fn render_pages(root: &Path, mut pages: Vec<u32>, output: Option<PathBuf>, options: Options) -> anyhow::Result<()> {
    let project = Project::open(root)?;
    if pages.is_empty() {
        pages = project.page_numbers()?;
    }
    if pages.is_empty() {
        bail!("pages フォルダにページがありません");
    }
    if output.is_some() && pages.len() > 1 {
        bail!("--output は1ページだけ書き出すときに使えます");
    }
    for n in pages {
        let scene = compose(&project, &project.page(n)?)?;
        let result = render(&scene, options)?;
        let path = output.clone().unwrap_or_else(|| root.join("out").join(format!("{n:03}.png")));
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("{} を作れません", dir.display()))?;
        }
        result.save_png(&path)?;
        println!("{}（{}×{}px）", path.display(), result.width, result.height);
        for w in scene.warnings.iter().chain(&result.warnings) {
            eprintln!("注意: {n}ページ {w}");
        }
    }
    Ok(())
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
編集したら `komagumi render <ページ番号>` で描き、`out/` の画像を見て、文字のはみ出しや顔へのかぶりがないか確かめる。\n";

fn new(dir: &Path) -> anyhow::Result<()> {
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
    println!("{} に作品を作りました", dir.display());
    println!("次は: komagumi -p {} render 1", dir.display());
    Ok(())
}
