mod mcp;
mod work;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, bail};
use clap::{Args, Parser, Subcommand};
use komagumi_core::compose::Guides;
use komagumi_core::diagnostic::{Rule, Severity};
use komagumi_core::edit::{ApplyError, Request, apply_request, version};
use komagumi_core::edit_book::apply_book_request;
use komagumi_core::history::{self, Step, Target};
use komagumi_core::manuscript::{BOOK_FILE, Language, Side};
use komagumi_core::pages::{Rearranged, move_page, remove_pages};
use komagumi_core::protect::set_locked;
use komagumi_core::show::{BalloonView, PageView, show};
use komagumi_core::{Diagnostic, Project, lines, lock, schema, starter};
use komagumi_render::export::{Export, Recipient};
use komagumi_render::tone::Tone;
use komagumi_render::{Format, save};
use serde::de::DeserializeOwned;

use komagumi_render::export::record_fonts as record;
use work::{At, Drawing, Kind, UsedFonts};

/// AIと人が同じ原稿を扱えるマンガ組版ツール
#[derive(Parser)]
#[command(name = "komagumi", version, about)]
struct Cli {
    /// 作品フォルダ
    #[arg(short, long, global = true, default_value = ".")]
    project: PathBuf,
    /// 英語版（en）を読む、直す、描く、書き出す。省略すると、もとの作品
    #[arg(long, global = true, value_parser = ["ja", "en"])]
    edition: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 新しい作品フォルダを作る
    New {
        /// 作るフォルダ
        dir: PathBuf,
        /// 作品の言葉。ja は日本語、en は英語（横書き、左から右へ読む、アメリカのコミックスの大きさ）
        #[arg(long, default_value = "ja", value_parser = ["ja", "en"])]
        language: String,
    },
    /// ページを画像（PNG、JPEG、WebP、レイヤーの分かれたPSD）に書き出す
    Render(RenderArgs),
    /// 全ページを見開きの形に並べて、1枚の画像にする（流れの確認用）
    Overview {
        /// ページ番号。省略すると全ページ
        pages: Vec<u32>,
        /// 書き出し先のファイル。省略すると out/overview.png
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// 解像度。大きくすると細かい所まで見える
        #[arg(long, default_value_t = 60.0, value_parser = dpi)]
        dpi: f32,
        /// 1ページ目を置く側。右から読む作品では、right で1と2、left で2と3が向かい合う。省略すると作品の設定
        #[arg(long, value_enum)]
        first_side: Option<FirstSide>,
    },
    /// 1冊のPDFか、電子書籍（EPUB）か、印刷所に出すファイルに書き出す
    Export(ExportArgs),
    /// 原稿を検査する。エラーがあると終了コードが1になる
    Check {
        /// ページ番号。省略すると全ページ
        pages: Vec<u32>,
        /// 印刷して本にするときだけ困ることも調べる（とじる側の断ち切り、余白のセリフ、ページ数、白黒の絵の粗さ）
        #[arg(long)]
        print: bool,
        /// JSONで出す
        #[arg(long)]
        json: bool,
    },
    /// ページを足す。今あるページは書き換えない
    Add {
        /// ページ番号。省略すると最後に足す
        page: Option<u32>,
        /// 原稿（TOML）のファイル。`-` で標準入力から読む。省略するとひな形
        #[arg(long)]
        from: Option<PathBuf>,
    },
    /// ページを別の位置へ動かし、間のページの番号をずらす
    Move {
        /// 動かすページ番号
        page: u32,
        /// 動かした後のページ番号
        to: u32,
    },
    /// ページを消し、続きの番号を詰める。komagumi undo で戻せる
    Remove {
        /// 消すページ番号
        #[arg(required = true)]
        pages: Vec<u32>,
    },
    /// ページに編集ロックをかける。仕上がったページを、人もAIも、誤って変えたり消したりしないようにする
    Protect {
        /// ロックするページ番号
        #[arg(required = true)]
        pages: Vec<u32>,
        /// ロックを外す
        #[arg(long)]
        off: bool,
    },
    /// ページの構造と、計算後の位置を表示する
    Show {
        /// ページ番号。book と書くと komagumi.toml
        page: Target,
        /// JSONで出す
        #[arg(long)]
        json: bool,
    },
    /// 全ページのセリフを、読む順に並べて表示する
    Lines {
        /// ページ番号。省略すると全ページ
        pages: Vec<u32>,
        /// この文を含むセリフだけを出す。ルビと改行をまたいで探す
        #[arg(long, value_name = "文")]
        find: Option<String>,
        /// JSONで出す
        #[arg(long)]
        json: bool,
    },
    /// 全ページのセリフの言葉を、まとめて置き換える。ルビの付いた言葉は、読みごと置き換わる
    Replace {
        /// 探す文
        from: String,
        /// 置き換える文。"" なら消す
        to: String,
        /// ページ番号。省略すると全ページ
        pages: Vec<u32>,
        /// 確かめるだけで、原稿を書き換えない
        #[arg(long)]
        dry_run: bool,
    },
    /// 編集命令（JSON）をまとめて適用する。1つでも失敗したら何も変えない
    Apply {
        /// ページ番号。book と書くと komagumi.toml
        page: Target,
        /// 編集命令のファイル。`-` で標準入力から読む
        edits: PathBuf,
        /// 結果をJSONで出す
        #[arg(long)]
        json: bool,
        /// 確かめるだけで、原稿を書き換えない
        #[arg(long)]
        dry_run: bool,
    },
    /// 編集を1つ元に戻す。繰り返すと、さらに前へ戻る
    Undo {
        /// ページ番号。book は komagumi.toml、pages はページの並び（足す、動かす、消す）。省略すると、最後に編集したもの
        page: Option<Target>,
        /// この版にする。版は komagumi history で分かる
        #[arg(long, value_name = "版", requires = "page")]
        to: Option<String>,
    },
    /// 元に戻した編集を1つやり直す
    Redo {
        /// ページ番号。book は komagumi.toml、pages はページの並び。省略すると、最後に戻したもの
        page: Option<Target>,
    },
    /// 編集の履歴を新しい順に表示する
    History {
        /// ページ番号。book は komagumi.toml、pages はページの並び。省略すると作品全体
        page: Option<Target>,
        /// JSONで出す
        #[arg(long)]
        json: bool,
    },
    /// 今のフォントを fonts.lock に記録し直す
    Lock,
    /// 原稿の書き方を表示する
    Format,
    /// 原稿形式のJSON Schemaを表示する。エディタの補完と、書き間違いの検査に使う
    Schema {
        /// page は pages/ の原稿、book は komagumi.toml
        #[arg(value_enum, default_value = "page")]
        kind: SchemaKind,
    },
    /// AIから使うMCPサーバーを、標準入出力で動かす。触るのは作品フォルダ（-p）の中だけ
    Mcp,
}

#[derive(Args)]
struct ExportArgs {
    /// ページ番号。省略すると全ページ
    pages: Vec<u32>,
    /// 提出先に合わせて、形式、細かさ、塗り足し、隠しノンブルを全部決める。できるものは out/print-mono などに入る
    #[arg(long = "for", value_enum, value_name = "提出先",
        conflicts_with_all = ["format", "bleed", "marks", "hidden_numbers", "color", "dpi", "lossless", "height"])]
    recipient: Option<To>,
    /// 形式。省略すると、-o の拡張子から決めるか、pdf
    #[arg(short, long, value_enum)]
    format: Option<BookFormat>,
    /// 書き出し先のファイル（pdf と epub だけ）。省略すると out/book.pdf か out/book.epub
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// 塗り足しまで含めて書き出す（印刷用）
    #[arg(long)]
    bleed: bool,
    /// トンボを付ける（印刷用）。塗り足しも入る
    #[arg(long)]
    marks: bool,
    /// 番号の見えないページに、隠しノンブルを入れる（印刷用）。画像のファイル名もノンブルと同じ番号になり、out/print に入る
    #[arg(long)]
    hidden_numbers: bool,
    /// 画像の色。gray はグレースケール、bw は黒と白だけ（2値。灰色は網点にする）。bw では600dpi以上にする
    #[arg(long, value_enum)]
    color: Option<Ink>,
    /// 画像の解像度。省略すると150、psd と psd-flat では350
    #[arg(long, value_parser = dpi)]
    dpi: Option<f32>,
    /// 絵を劣化させずに入れる。省略すると、高画質のJPEGにする（PDFでは、小さくなる絵だけ）
    #[arg(long)]
    lossless: bool,
    /// 電子書籍の、ページの絵の高さ（px）。省略すると2560
    #[arg(long, value_name = "PX")]
    height: Option<u32>,
}

#[derive(Args)]
struct RenderArgs {
    /// ページ番号。省略すると全ページ
    pages: Vec<u32>,
    /// 書き出し先のファイル（1ページのときだけ）。省略すると out/001.png など
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// 画像の形式。省略すると --output の拡張子か、PNG。webp は劣化なし、psd は絵、枠線、フキダシ、文字のレイヤー分け
    #[arg(long, value_enum)]
    format: Option<ImageFormat>,
    /// 解像度。確認用は150、印刷用は350〜600が目安。省略すると150、psd では350
    #[arg(long, value_parser = dpi)]
    dpi: Option<f32>,
    /// 塗り足しまで含めて書き出す（印刷用）
    #[arg(long, conflicts_with = "panel")]
    bleed: bool,
    /// このIDのコマだけを描く（1ページのときだけ）
    #[arg(long, value_name = "ID")]
    panel: Option<String>,
    /// コマとフキダシのID、keepout の範囲を重ねる（確認用）
    #[arg(long)]
    ids: bool,
    /// コマごとに、at の0.1ごとの目盛りを重ねる（確認用）
    #[arg(long)]
    grid: bool,
    /// 印刷や製本で切れない、安全な範囲の線を重ねる（確認用）。仕上がりから5mm、とじる側は10mm内側
    #[arg(long)]
    safe: bool,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum ImageFormat {
    Png,
    #[value(alias = "jpg")]
    Jpeg,
    Webp,
    Psd,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum FirstSide {
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, clap::ValueEnum)]
enum BookFormat {
    Pdf,
    /// 固定レイアウトの電子書籍
    Epub,
    /// 1ページずつの画像
    Png,
    #[value(alias = "jpg")]
    Jpeg,
    Webp,
    /// レイヤー分け
    Psd,
    /// レイヤーを1枚にまとめたPSD。印刷所に出すときに使う
    PsdFlat,
}

impl BookFormat {
    /// 1ページずつの画像なら、その形式
    fn image(self) -> Option<Format> {
        match self {
            Self::Pdf | Self::Epub => None,
            Self::Png => Some(Format::Png),
            Self::Jpeg => Some(Format::Jpeg),
            Self::Webp => Some(Format::Webp),
            Self::Psd => Some(Format::Psd),
            Self::PsdFlat => Some(Format::PsdFlat),
        }
    }
}

/// 提出先
#[derive(Clone, Copy, clap::ValueEnum)]
enum To {
    /// 印刷所に出す、白黒の本文。600dpiのグレースケールのPSD
    PrintMono,
    /// 印刷所に出す、カラーの本文。350dpiのPSD
    PrintColor,
    /// Amazonのペーパーバック。1冊のPDF
    Kdp,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Ink {
    Gray,
    Bw,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum SchemaKind {
    Page,
    Book,
}

fn dpi(s: &str) -> Result<f32, String> {
    match s.parse::<f32>() {
        Ok(v) if (10.0..=2400.0).contains(&v) => Ok(v),
        _ => Err("10〜2400の数で指定してください".into()),
    }
}

fn main() -> anyhow::Result<ExitCode> {
    let cli = Cli::parse();
    let root = &cli.project;
    let at = At { root, edition: cli.edition.as_deref().map(language) };
    let ok = match cli.command {
        Command::New { dir, language } => new(&dir, &language).map(|()| true),
        Command::Render(args) => render_pages(at, args),
        Command::Overview { pages, output, dpi, first_side } => overview(at, pages, output, dpi, first_side),
        Command::Export(args) => export(at, args),
        Command::Check { pages, print, json } => check(at, pages, print, json),
        Command::Add { page, from } => add(root, page, from.as_deref()),
        Command::Move { page, to } => {
            Ok(rearranged(&move_page(&Project::open(root)?, page, to, None)?, &format!("{page}ページを動かしました")))
        }
        Command::Remove { pages } => {
            let done = remove_pages(&Project::open(root)?, &pages, None)?;
            Ok(rearranged(&done, "ページを消しました"))
        }
        Command::Protect { pages, off } => protect(root, &pages, !off),
        Command::Show { page: Target::Book, json } => show_book(root, json),
        Command::Show { page: Target::Pages, .. } | Command::Apply { page: Target::Pages, .. } => {
            bail!("ページ番号か book を指定してください。並びを変えるなら komagumi move と komagumi remove を使います")
        }
        Command::Show { page: Target::Page(n), json } => show_page(at, n, json),
        Command::Lines { pages, find, json } => show_lines(at, pages, find.as_deref(), json),
        Command::Replace { from, to, pages, dry_run } => replace_lines(at, &from, &to, pages, dry_run),
        Command::Apply { page, edits, json, dry_run } => apply(at, page, &edits, json, dry_run),
        Command::Undo { page, to } => {
            let target = page.or_else(|| history::last_edited(root)).context("元に戻せる編集がありません")?;
            travel(root, target, to.as_deref().map_or(Step::Undo, Step::To))
        }
        Command::Redo { page } => {
            let target = page.or_else(|| history::last_undone(root)).context("やり直せる編集がありません")?;
            travel(root, target, Step::Redo)
        }
        Command::History { page, json } => show_history(root, page, json),
        Command::Lock => record_fonts(root),
        Command::Format => {
            print!("{}", komagumi_core::FORMAT_GUIDE);
            Ok(true)
        }
        Command::Schema { kind } => {
            let schema = match kind {
                SchemaKind::Page => schema::page(),
                SchemaKind::Book => schema::book(),
            };
            println!("{}", serde_json::to_string_pretty(&schema)?);
            Ok(true)
        }
        Command::Mcp => mcp::serve(root).map(|()| true),
    }?;
    Ok(if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn print_diagnostics(page: u32, diagnostics: &[Diagnostic]) {
    for d in diagnostics {
        let label = match d.severity {
            Severity::Error => "エラー",
            Severity::Warning => "注意",
        };
        eprintln!("{label}: {page}ページ {d}");
    }
}

fn render_pages(at: At, args: RenderArgs) -> anyhow::Result<bool> {
    let root = at.root;
    let RenderArgs { pages, output, format, dpi, bleed, panel, ids, grid, safe } = args;
    let format = match format {
        Some(ImageFormat::Png) => Format::Png,
        Some(ImageFormat::Jpeg) => Format::Jpeg,
        Some(ImageFormat::Webp) => Format::Webp,
        Some(ImageFormat::Psd) => Format::Psd,
        None => output.as_deref().and_then(Format::of).unwrap_or(Format::Png),
    };
    let dpi = dpi.unwrap_or(format.usual_dpi());
    let (project, pages) = work::open(at, pages)?;
    work::remember(root, &pages);
    if pages.len() > 1 && (output.is_some() || panel.is_some()) {
        bail!("--output と --panel は1ページだけ書き出すときに使えます");
    }
    let mut ok = true;
    let mut fonts = UsedFonts::default();
    let how = Drawing { dpi, bleed, panel, guides: Guides { ids, grid, safe } };
    for n in pages {
        let (scene, options) = how.plan(&project, &project.page(n)?, &mut fonts)?;
        let path = output.clone().unwrap_or_else(|| {
            // 確認用の表示で、仕上がりの画像を上書きしない
            let panel = how.panel.as_ref().map(|p| format!("-{p}")).unwrap_or_default();
            let guides = [(ids, "-ids"), (grid, "-grid"), (safe, "-safe")];
            let guides = guides.map(|(on, name)| if on { name } else { "" }).concat();
            project.out().join(format!("{n:03}{panel}{guides}.{}", format.extension()))
        });
        work::create_parent(&path)?;
        let [width, height] = save(&scene, options, &path, format)?;
        println!("{}（{width}×{height}px）", path.display());
        print_diagnostics(n, &scene.diagnostics);
        ok &= work::complete(&scene.diagnostics);
    }
    fonts.record(root, false)?;
    Ok(ok)
}

fn overview(
    at: At,
    pages: Vec<u32>,
    output: Option<PathBuf>,
    dpi: f32,
    first_side: Option<FirstSide>,
) -> anyhow::Result<bool> {
    let first_side = first_side.map(|side| match side {
        FirstSide::Left => Side::Left,
        FirstSide::Right => Side::Right,
    });
    let result = work::overview(at, pages, first_side, |_| dpi)?;
    let path = match output {
        Some(path) => path,
        None => at.project()?.out().join("overview.png"),
    };
    work::create_parent(&path)?;
    result.image.save_png(&path)?;
    // 流れを見るためのものなので、絵が欠けたことだけを知らせる。ほかは check で調べる
    let mut ok = true;
    for p in &result.pages {
        let missing: Vec<_> = p.diagnostics.iter().filter(|d| d.rule == Rule::ImageUnreadable).cloned().collect();
        print_diagnostics(p.page, &missing);
        ok &= missing.is_empty();
    }
    println!("{}（{}ページ、{}×{}px）", path.display(), result.pages.len(), result.image.width, result.image.height);
    Ok(ok)
}

fn export(at: At, args: ExportArgs) -> anyhow::Result<bool> {
    let ExportArgs { pages, recipient, format, output, bleed, marks, hidden_numbers, color, dpi, lossless, height } =
        args;
    let out = at.project()?.out();
    let mut how = if let Some(to) = recipient {
        let to = match to {
            To::PrintMono => Recipient::PrintMono,
            To::PrintColor => Recipient::PrintColor,
            To::Kdp => Recipient::Kdp,
        };
        Export::to(to, &out)
    } else {
        let named = output.as_ref().and_then(|o| o.extension()).is_some_and(|e| e.eq_ignore_ascii_case("epub"));
        let format = format.unwrap_or(if named { BookFormat::Epub } else { BookFormat::Pdf });
        let tone = match color {
            None => Tone::Full,
            Some(Ink::Gray) => Tone::Gray,
            Some(Ink::Bw) => Tone::Bw,
        };
        let kind = match format.image() {
            Some(format) => work::image_kind(format, dpi, lossless, height)?,
            None if dpi.is_some() => {
                bail!("--dpi は画像（png など）だけで使えます。電子書籍の絵の細かさは --height で決めます")
            }
            None => work::book_kind(format == BookFormat::Epub, lossless, height)?,
        };
        work::printed(Export::new(kind, out), bleed, marks, hidden_numbers, tone)
    };
    if output.is_some() && matches!(how.kind, Kind::Pages { .. }) {
        bail!("--output は、1冊にまとめる形式（pdf と epub）だけで使えます");
    }
    how.file = output;
    let result = work::export(at, pages, how)?;
    for p in &result.pages {
        print_diagnostics(p.page, &p.diagnostics);
    }
    result.notes.iter().for_each(|n| eprintln!("{n}"));
    match &result.files[..] {
        [file] => println!("{}（{}ページ）", file.display(), result.pages.len()),
        files => files.iter().for_each(|f| println!("{}", f.display())),
    }
    Ok(result.complete())
}

fn check(at: At, pages: Vec<u32>, print: bool, as_json: bool) -> anyhow::Result<bool> {
    let report = work::check(at, pages, print)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        for p in &report.pages {
            print_diagnostics(p.page, &p.diagnostics);
        }
        println!("{}ページを検査しました（エラー{}件、注意{}件）", report.pages.len(), report.errors, report.warnings);
    }
    Ok(report.errors == 0)
}

fn protect(root: &Path, pages: &[u32], on: bool) -> anyhow::Result<bool> {
    let project = Project::open(root)?;
    for page in pages {
        match (set_locked(&project, *page, on)?, on) {
            (true, true) => {
                println!("{page}ページに、編集ロックをかけました。外すには: komagumi protect {page} --off");
            }
            (true, false) => println!("{page}ページの編集ロックを外しました"),
            (false, true) => println!("{page}ページは、もうロックしてあります"),
            (false, false) => println!("{page}ページは、ロックしてありません"),
        }
    }
    Ok(true)
}

fn show_page(at: At, page: u32, as_json: bool) -> anyhow::Result<bool> {
    let project = at.project()?;
    let view = show(&project, page, &project.page_source(page)?)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&view)?);
    } else {
        print_view(&view);
    }
    Ok(true)
}

fn show_book(root: &Path, as_json: bool) -> anyhow::Result<bool> {
    let source = work::read_book(root)?;
    let view = work::book_view(root, &source);
    if as_json {
        println!("{}", serde_json::to_string_pretty(&view)?);
    } else {
        println!("# 版 {}\n{source}", version(&source));
    }
    Ok(view["error"].is_null())
}

/// 改行を「／」にして、1行にする
fn one_line(text: &str) -> String {
    text.trim().replace('\n', "／")
}

fn show_lines(at: At, pages: Vec<u32>, find: Option<&str>, as_json: bool) -> anyhow::Result<bool> {
    let (project, pages) = work::open(at, pages)?;
    let found = lines::lines(&project, &pages, find)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&found)?);
        return Ok(true);
    }
    for page in found.iter().filter(|p| !p.lines.is_empty()) {
        println!("{}ページ", page.page);
        for l in &page.lines {
            println!(
                "  {} {}",
                l.target,
                if l.text.is_empty() { "（まだ訳していません）".into() } else { one_line(&l.text) }
            );
            l.original.iter().for_each(|o| println!("    もと: {}", one_line(o)));
        }
    }
    let count: usize = found.iter().map(|p| p.lines.len()).sum();
    println!("セリフ{count}個（{}ページ）", found.iter().filter(|p| !p.lines.is_empty()).count());
    Ok(true)
}

fn replace_lines(at: At, from: &str, to: &str, pages: Vec<u32>, dry_run: bool) -> anyhow::Result<bool> {
    let (project, pages) = work::open(at, pages)?;
    let done = lines::replace(&project, &pages, from, to, dry_run)?;
    for (page, c) in done.pages.iter().flat_map(|r| r.changes.iter().map(move |c| (r.page, c))) {
        println!("{page}ページ {}\n  {}\n  → {}", c.target, one_line(&c.before), one_line(&c.after));
    }
    if !done.locked.is_empty() {
        let pages = done.locked.iter().map(u32::to_string).collect::<Vec<_>>().join("、");
        println!("{pages}ページにもありますが、編集ロック中なので変えません");
    }
    let count: usize = done.pages.iter().flat_map(|r| &r.changes).map(|c| c.count).sum();
    match (count, dry_run) {
        (0, _) if !done.locked.is_empty() => {}
        (0, _) => println!("「{from}」は見つかりません"),
        (_, true) => println!("{count}か所を置き換えます（まだ書き換えていません）"),
        (_, false) => {
            println!("{count}か所を置き換えました");
            let pages = done.pages.iter().map(|r| format!("komagumi undo {}", r.page)).collect::<Vec<_>>();
            println!("元に戻すには、ページごとに: {}", pages.join("、"));
        }
    }
    Ok(true)
}

fn add(root: &Path, page: Option<u32>, from: Option<&Path>) -> anyhow::Result<bool> {
    let source = from.map(read_input).transpose()?;
    let (project, page) = work::add_page(root, page, source.as_deref())?;
    println!("{} を作りました", project.page_path(page).display());
    Ok(true)
}

fn rearranged(done: &Rearranged, what: &str) -> bool {
    println!("{what}。全{}ページです", done.pages.len());
    done.renumbered.iter().for_each(|[from, to]| println!("  {from}ページ → {to}ページ"));
    println!("{STALE_IMAGES}");
    println!("元に戻すには: komagumi undo pages");
    true
}

/// 並びを変えたあとの案内
const STALE_IMAGES: &str = "out/ の画像とPDFは前の並びのままです。使うなら書き出し直してください";

/// ファイルか、`-` なら標準入力を読む
fn read_input(path: &Path) -> anyhow::Result<String> {
    if path == Path::new("-") {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).context("標準入力を読めません")?;
        return Ok(s);
    }
    std::fs::read_to_string(path).with_context(|| format!("{} を読めません", path.display()))
}

fn request<E: DeserializeOwned>(body: &str) -> Result<Request<E>, ApplyError> {
    serde_json::from_str(body).map_err(|e| {
        ApplyError::Failed(komagumi_core::Error::Edit(format!(
            "編集命令を読めません: {e}。{{ \"version\": \"…\", \"edits\": [ … ] }} の形で書いてください"
        )))
    })
}

fn print_balloon(b: &BalloonView) {
    println!(
        "  {} {} 中心[{:.1}, {:.1}] 大きさ{:.1}×{:.1} {}級 「{}」",
        b.id,
        b.shape,
        b.center[0],
        b.center[1],
        b.size[0],
        b.size[1],
        b.font_size,
        b.lines.join("／")
    );
}

fn print_view(v: &PageView) {
    let facing = v.facing.map(|n| format!("、向かいは{n}ページ")).unwrap_or_default();
    let locked = if v.locked { "、編集ロック中" } else { "" };
    let edition = if v.edition.is_some() { "の英語版" } else { "" };
    println!("{}ページ{edition} {}×{}mm{facing}{locked}（版 {}）", v.page, v.size[0], v.size[1], v.version);
    for p in &v.panels {
        let [l, t, r, b] = p.frame;
        print!("コマ {} [{l:.1}, {t:.1}]〜[{r:.1}, {b:.1}]", p.id);
        match (&p.image, &p.joined) {
            (_, Some(j)) if j.continues => println!(" {}ページのコマ {} の絵の続き", j.page, j.panel),
            (Some(i), joined) => {
                let to = joined.as_ref().map(|j| format!("、{}ページのコマ {} に続く", j.page, j.panel));
                println!(" {}（約{}dpi{}）", i.path, i.dpi, to.unwrap_or_default());
            }
            (None, _) => println!(" 画像なし"),
        }
        if let Some(c) = &p.cutout {
            let [x, y] = c.at;
            println!("  飛び出す人物 {} 中心[{x:.2}, {y:.2}] 高さ{:.2}（約{}dpi）", c.path, c.height, c.dpi);
        }
        v.balloons.iter().filter(|b| b.panel == p.id).for_each(print_balloon);
    }
    let mut rest = v.balloons.iter().filter(|b| v.panels.iter().all(|p| p.id != b.panel)).peekable();
    if rest.peek().is_some() {
        println!("ページ全体");
        rest.for_each(print_balloon);
    }
    print_diagnostics(v.page, &v.diagnostics);
}

fn apply(at: At, target: Target, edits: &Path, as_json: bool, dry_run: bool) -> anyhow::Result<bool> {
    let body = read_input(edits)?;
    let (root, project) = (at.root, || at.project());
    let (result, path) = match target {
        Target::Book => (request(&body).and_then(|r| apply_book_request(root, &r, dry_run)), root.join(BOOK_FILE)),
        Target::Page(n) => {
            let project = project()?;
            (request(&body).and_then(|r| apply_request(&project, n, &r, dry_run)), project.page_path(n))
        }
        Target::Pages => unreachable!("呼ぶ前に断っている"),
    };
    let view = |source: &str| match target {
        Target::Book => Some(work::book_view(root, source)),
        Target::Page(n) => project().ok().and_then(|p| work::page_view(&p, n, source)),
        Target::Pages => None,
    };
    match result {
        Ok(source) if as_json => println!("{}", serde_json::to_string_pretty(&view(&source))?),
        Ok(source) => {
            let done = if dry_run {
                "編集できます（まだ書き換えていません）"
            } else {
                "書き換えました"
            };
            println!("{} を{done}。版は {} です", path.display(), version(&source));
            if let Target::Page(n) = target {
                print_diagnostics(n, &show(&project()?, n, &source)?.diagnostics);
            }
        }
        Err(e) if as_json => {
            println!("{}", serde_json::to_string_pretty(&work::refusal(&e, view))?);
            return Ok(false);
        }
        Err(e) => return Err(e.into()),
    }
    Ok(true)
}

fn travel(root: &Path, target: Target, step: Step) -> anyhow::Result<bool> {
    let done = history::travel(root, target, None, step)?;
    let what = match step {
        Step::Undo => "を元に戻しました",
        Step::Redo => "をやり直しました",
        Step::To(_) => "を指定の版にしました",
    };
    println!("{target}{what}。版は {} です", done.version);
    done.notes.iter().for_each(|n| println!("  {n}"));
    let page = target.name();
    match step {
        Step::Undo => println!("やり直すには: komagumi redo {page}"),
        Step::Redo => println!("元に戻すには: komagumi undo {page}"),
        Step::To(_) => println!("前の状態にするには: komagumi undo {page} --to {}", done.from),
    }
    match target {
        Target::Page(n) => print_diagnostics(n, &show(&Project::open(root)?, n, &done.source)?.diagnostics),
        Target::Pages => println!("{STALE_IMAGES}"),
        Target::Book => {}
    }
    Ok(true)
}

fn show_history(root: &Path, target: Option<Target>, as_json: bool) -> anyhow::Result<bool> {
    Project::open(root)?;
    let entries = history::list(root, target);
    if as_json {
        println!("{}", serde_json::to_string_pretty(&entries)?);
    } else if entries.is_empty() {
        println!("履歴はまだありません。komagumi で編集するか書き出すと、そのときから残ります");
    } else {
        for e in entries {
            let name = e.target.parse::<Target>().map_or(e.target.clone(), |t| t.to_string());
            let mark = if e.current { "*" } else { " " };
            let undone = if e.undone { "（取り消し済み）" } else { "" };
            println!("{mark} {} {name} {}{undone}  {}", e.version, e.note, e.ago);
        }
        println!("* が今の状態です。戻すには: komagumi undo <ページ番号か book、pages> --to <版>");
    }
    Ok(true)
}

fn record_fonts(root: &Path) -> anyhow::Result<bool> {
    let (project, _) = work::open(At { root, edition: None }, vec![])?;
    let changed = record(&project)?;
    let path = root.join(lock::LOCK_FILE);
    println!("{} {}", path.display(), if changed { "を書き直しました" } else { "は変わっていません" });
    Ok(true)
}

/// `ja` か `en`
fn language(code: &str) -> Language {
    Language::ALL.into_iter().find(|l| l.code() == code).unwrap_or_default()
}

fn new(dir: &Path, language: &str) -> anyhow::Result<()> {
    starter::create(dir, None, self::language(language))?;
    println!("{} に作品を作りました", dir.display());
    // 空白のある名前でも、そのまま貼って動くようにする
    let dir = dir.display().to_string();
    let dir = if dir.contains(char::is_whitespace) { format!("\"{dir}\"") } else { dir };
    println!("次は: komagumi -p {dir} render");
    Ok(())
}
