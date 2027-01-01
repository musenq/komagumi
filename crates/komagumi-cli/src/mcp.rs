//! MCPサーバー。標準入出力で動き、作品フォルダの中だけを読み書きする。
//!
//! 標準出力は通信に使うので、ここから何も表示しない。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::bail;
use base64::Engine;
use komagumi_core::compose::{Guides, scene};
use komagumi_core::edit::{Edit, Request, apply_request, replace_page, version};
use komagumi_core::edit_book::{BookEdit, apply_book_request};
use komagumi_core::history::{self, Step, Target};
use komagumi_core::manuscript::{Language, Side};
use komagumi_core::pages::{Rearranged, move_page, remove_pages};
use komagumi_core::show::show;
use komagumi_core::{FORMAT_GUIDE, Project, activity, arrange, lines, schema, starter};
use komagumi_render::export::{Export, Recipient};
use komagumi_render::tone::Tone;
use komagumi_render::{Area, Format, Options, render};
use rmcp::handler::server::tool::ToolCallContext;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorCode, Implementation,
    ListResourcesResult, PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult,
    Resource, ResourceContents, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::work::{self, At, Kind, PageReport};

const INSTRUCTIONS: &str = "\
マンガの原稿（TOML）を組版するツール。開いている作品フォルダ1つだけを扱う。
進め方:
1. get_format で原稿の書き方を読む（最初に1回。書体、色、フキダシの塗りと線は section を book にして読む）
2. get_page で原稿と計算後の位置を読み、render_page で絵を見る。ids を true にするとIDが、grid を true にすると at の目盛りが重なる
3. apply_edits で直す。version には、最後に読んだ版をそのまま渡す。ひな形から組み始めるときなど、全文を書き直すなら replace_page を使う。原稿のファイルを直接書き換えない
4. check でエラーを0件にする。fixes の1つを apply_edits の edits にそのまま入れられる
5. 最後に必ず render_page で見て、顔や手が隠れていないか、読む順が自然かを確かめる。ページが2つ以上あれば、render_overview で並べて流れも見る
全ページのセリフを通して読むときは get_lines、名前や表記をまとめて変えるときは replace_text を使う。
編集を取り消すときは undo を使う。前の内容を自分で書き直さない。何ページもまとめて戻すときは get_history で確かめる。
ページを足すときは create_page、順番を変えるときは move_page、消すときは remove_page を使う。間に入れるなら、最後に足してから動かす。どれも undo（target は \"pages\"）で戻せる。
判型、書体スタイル、色、フキダシの塗りと線と余白、影、ページ番号を変えるときは get_book と apply_book_edits を使う。
locked が true のページは、人が仕上がったと決めて編集ロックをかけたもので、編集も、消すことも断られる。直す必要があれば、理由を人に伝えて、外してもらう。自分で外したり、ファイルを直接書き換えたりしない。
日本語の作品を英語版にもするときは、get_lines に edition を \"en\" と渡して、もとのセリフ（original）と、まだ訳していない所を読み、\
ページごとに apply_edits（edition は \"en\"）で text を訳文にする。check と render_page も edition を \"en\" にして確かめる。この編集は英語版だけに入り、日本語版は変わらない。\
コマ割りと絵は共通なので、edition を付けずに直す。英語版の題名と文字の大きさは get_format の book にある。
仕上がりは export で書き出す。1冊のPDFのほか、format で電子書籍（epub）、1ページずつの画像、レイヤーの分かれたPSDにもできる。
書き方の説明にある `komagumi check` などのコマンドは、同じ働きのツールに読み替える。";

const FORMAT_URI: &str = "komagumi://format";
const PAGE_SCHEMA_URI: &str = "komagumi://schema/page";
const BOOK_SCHEMA_URI: &str = "komagumi://schema/book";
const SCHEMA_MIME: &str = "application/schema+json";

/// 返す画像の長い辺（px）。これより大きくしても、AIが読むときに縮められる
const LONG_SIDE: f32 = 1500.0;
/// コマを拡大するときの解像度の上限
const MAX_DPI: f32 = 300.0;
const JPEG_QUALITY: u8 = 85;
/// 一覧で、これより幅が狭いと絵の中身を見分けにくい（px）
const SMALL_PAGE: u32 = 180;

pub fn serve(root: &Path) -> anyhow::Result<()> {
    let server = Server { root: root.into(), busy: Arc::default() };
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        server.serve(rmcp::transport::stdio()).await?.waiting().await?;
        Ok(())
    })
}

struct Server {
    root: PathBuf,
    /// 仕事は1つずつ行う。同時に頼まれた編集が混ざらず、メモリも使いすぎない
    busy: Arc<Mutex<()>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PageArgs {
    /// ページ番号
    page: u32,
    /// 英語版を扱うときは en。省略すると、もとの作品
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CheckArgs {
    /// ページ番号。省略すると全ページ
    #[serde(default)]
    pages: Vec<u32>,
    /// 印刷して本にするときだけ困ることも調べるか（とじる側の断ち切り、余白のセリフ、ページ数、白黒の絵の粗さ）
    #[serde(default)]
    print: bool,
    /// 英語版を扱うときは en。省略すると、もとの作品
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OverviewArgs {
    /// ページ番号。省略すると全ページ
    #[serde(default)]
    pages: Vec<u32>,
    /// 1ページ目を置く側（left か right）。右から読む作品では、right で1と2、left で2と3が向かい合う。
    /// 省略すると、作品の設定（komagumi.toml の first_side）
    #[serde(default)]
    first_side: Option<Side>,
    /// 英語版を扱うときは en。省略すると、もとの作品
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ApplyArgs {
    /// ページ番号
    page: u32,
    /// 読んだ時点の版。get_page、check、apply_edits が返す
    version: String,
    /// 上から順に適用する。1つでも失敗すると何も変わらない
    edits: Vec<Edit>,
    /// 真なら、確かめるだけで原稿を書き換えない
    #[serde(default)]
    dry_run: bool,
    /// 英語版を扱うときは en。省略すると、もとの作品
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReplacePageArgs {
    /// ページ番号
    page: u32,
    /// 読んだ時点の版。get_page、check、apply_edits が返す
    version: String,
    /// 新しい原稿（TOML）の全文
    source: String,
    /// 真なら、確かめるだけで書き換えない
    #[serde(default)]
    dry_run: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LinesArgs {
    /// ページ番号。省略すると全ページ
    #[serde(default)]
    pages: Vec<u32>,
    /// この文を含むセリフだけを返す。ルビの読みと改行は無視して探す
    #[serde(default)]
    find: Option<String>,
    /// 英語版を扱うときは en。省略すると、もとの作品
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReplaceTextArgs {
    /// 探す文。ルビの読みと改行は無視して探し、ルビの付いた言葉は読みごと置き換える
    find: String,
    /// 置き換える文。空なら消す。ルビも書ける
    replace: String,
    /// ページ番号。省略すると全ページ
    #[serde(default)]
    pages: Vec<u32>,
    /// 真なら、確かめるだけで原稿を書き換えない
    #[serde(default)]
    dry_run: bool,
    /// 英語版を扱うときは en。省略すると、もとの作品
    #[serde(default)]
    edition: Option<Language>,
}

/// 書き方の説明の、どこを読むか
#[derive(Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Section {
    /// ページの原稿の書き方
    Page,
    /// komagumi.toml の書き方（判型、余白、書体、色）
    Book,
    /// 検査のルールと直し方
    Check,
    /// 編集命令、元に戻す、ページの並び
    Edit,
    /// 全部
    All,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FormatArgs {
    /// 読む所。省略すると page
    #[serde(default)]
    section: Option<Section>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ApplyBookArgs {
    /// 読んだ時点の版。get_book か apply_book_edits が返す
    version: String,
    /// 上から順に適用する。1つでも失敗すると何も変わらない
    edits: Vec<BookEdit>,
    /// 真なら、確かめるだけで書き換えない
    #[serde(default)]
    dry_run: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateProjectArgs {
    /// 作品の言葉。ja は日本語（省略したとき）、en は英語。en では、横書き、左から右への読む向き、アメリカのコミックスの大きさになる
    #[serde(default)]
    language: Option<Language>,
    /// 作品名。省略すると、仮の名前になる
    #[serde(default)]
    title: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreatePageArgs {
    /// ページ番号。省略すると最後に足す
    #[serde(default)]
    page: Option<u32>,
    /// 原稿（TOML）の全文。省略するとひな形になる
    #[serde(default)]
    source: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MovePageArgs {
    /// 動かすページ番号
    page: u32,
    /// 動かすページの、読んだ時点の版。get_page、check、apply_edits が返す
    version: String,
    /// 動かした後のページ番号。今あるページ番号のどれか
    to: u32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemovePageArgs {
    /// 消すページ番号
    page: u32,
    /// 消すページの、読んだ時点の版。get_page、check、apply_edits が返す
    version: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenderArgs {
    /// ページ番号
    page: u32,
    /// このIDのコマだけを拡大して描く
    #[serde(default)]
    panel: Option<String>,
    /// 真なら、コマとフキダシのID、keepout の範囲と名前を重ねる
    #[serde(default)]
    ids: bool,
    /// 真なら、コマごとに at の目盛り（0.1ごとの線）を重ねる。フキダシの置き場所を決めるときに使う
    #[serde(default)]
    grid: bool,
    /// 真なら、印刷や製本で切れない、安全な範囲の線を重ねる。仕上がりから5mm、とじる側は10mm内側
    #[serde(default)]
    safe: bool,
    /// 英語版を扱うときは en。省略すると、もとの作品
    #[serde(default)]
    edition: Option<Language>,
}

/// 書き出す形式
#[derive(Clone, Copy, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Output {
    /// 1冊のPDF
    #[default]
    Pdf,
    /// 1冊の電子書籍（固定レイアウトのEPUB）
    Epub,
    /// 1ページずつのPNG
    Png,
    /// 1ページずつのJPEG
    #[serde(alias = "jpg")]
    Jpeg,
    /// 1ページずつのWebP（劣化なし）
    Webp,
    /// 1ページずつのPSD（レイヤー分け）
    Psd,
    /// 1ページずつの、レイヤーを1枚にまとめたPSD。印刷所に出すときに使う
    #[serde(rename = "psd-flat")]
    PsdFlat,
}

/// 提出先
#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
enum To {
    /// 印刷所に出す、白黒の本文。600dpiのグレースケールのPSD
    PrintMono,
    /// 印刷所に出す、カラーの本文。350dpiのPSD
    PrintColor,
    /// Amazonのペーパーバック。1冊のPDF
    Kdp,
}

/// 画像の色
#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Ink {
    /// グレースケール
    Gray,
    /// 黒と白だけ（2値）。灰色は網点にする。dpi は600以上にする
    Bw,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportArgs {
    /// 提出先。書くと、形式、細かさ、塗り足し、隠しノンブルが全部決まるので、pages のほかは書かない。
    /// 印刷所に出すときは、まずこれを使い、印刷所の決まりと違う所があるときだけ、ほかの項目で決める
    #[serde(default, rename = "for")]
    recipient: Option<To>,
    /// pdf、epub、png、jpeg、webp、psd のどれか。省略すると pdf。epub は、ストアに出せる固定レイアウトの電子書籍。
    /// 作者と表紙は komagumi.toml の authors と cover、目次は各ページの layout の chapter から入る。psd は、絵、枠線、フキダシ、文字のレイヤーが分かれ、
    /// お絵描きソフトで仕上げの加筆ができる（文字も絵になる）
    #[serde(default)]
    format: Output,
    /// 画像の解像度（10〜1200）。省略すると150、psd では350。Webに載せるなら150、印刷用なら350以上が目安。PDFと電子書籍には使わない
    #[serde(default)]
    dpi: Option<f32>,
    /// ページ番号。省略すると全ページ
    #[serde(default)]
    pages: Vec<u32>,
    /// 塗り足しまで含める（印刷用）
    #[serde(default)]
    bleed: bool,
    /// トンボを付ける（印刷用）。塗り足しも入る
    #[serde(default)]
    marks: bool,
    /// 番号の見えないページに、隠しノンブルを入れる（印刷用）。画像のファイル名もノンブルと同じ番号になり、out/print に入る
    #[serde(default)]
    hidden_numbers: bool,
    /// 画像の色。省略すると、そのまま
    #[serde(default)]
    color: Option<Ink>,
    /// PDFと電子書籍だけで使う。真なら、絵を劣化させずに入れる（ファイルは大きくなる）。省略すると、高画質のJPEGにする（PDFでは、小さくなる絵だけ）。
    /// Kindleに出す電子書籍では真にしない（JPEGしか使えないため）
    #[serde(default)]
    lossless: bool,
    /// 電子書籍だけで使う、ページの絵の高さ（px）。省略すると2560
    #[serde(default)]
    height: Option<u32>,
    /// 英語版を扱うときは en。省略すると、もとの作品
    #[serde(default)]
    edition: Option<Language>,
}

/// 履歴の対象。ページ番号は、数で渡しても読めるようにする
fn target<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Target, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Name {
        Page(u32),
        Text(String),
    }
    match Name::deserialize(d)? {
        Name::Page(n) => Ok(Target::Page(n)),
        Name::Text(s) => s.parse().map_err(serde::de::Error::custom),
    }
}

fn some_target<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Target>, D::Error> {
    target(d).map(Some)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HistoryArgs {
    /// ページ番号（"6" など）、"book"（komagumi.toml）、"pages"（ページの並び）のどれか。省略すると作品全体
    #[serde(default, deserialize_with = "some_target")]
    #[schemars(with = "Option<String>")]
    target: Option<Target>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UndoArgs {
    /// ページ番号（"6" など）、"book"（komagumi.toml）、"pages"（ページを足す、動かす、消す操作）のどれか
    #[serde(deserialize_with = "target")]
    #[schemars(with = "String")]
    target: Target,
    /// 読んだ時点の版。get_page、get_book、apply_edits、undo などが返す。"pages" の版は move_page、remove_page、
    /// get_history が返す
    version: String,
    /// この版にする。get_history で分かる。省略すると、1つ前の状態に戻す
    #[serde(default)]
    to: Option<String>,
}

/// 書き方の説明から、頼まれた所を取り出す。1度に返す量を減らすため
fn guide(section: Section) -> String {
    let heading = match section {
        Section::All => return FORMAT_GUIDE.into(),
        Section::Page => "pages/001.toml",
        Section::Book => "komagumi.toml",
        Section::Check => "検査と直し方",
        Section::Edit => "編集命令",
    };
    let mut parts = FORMAT_GUIDE.split("\n## ");
    let intro = parts.next().unwrap_or_default();
    let Some(body) = parts.find(|p| p.starts_with(heading)) else { return FORMAT_GUIDE.into() };
    let intro = if section == Section::Page { format!("{intro}\n") } else { String::new() };
    format!(
        "{intro}## {body}\n---\nほかの説明は、section を変えて読む: page（ページの原稿）、book（komagumi.toml。書体、文字と枠線の色）、\
         check（検査のルール）、edit（編集命令）\n"
    )
}

type Answer = anyhow::Result<CallToolResult>;

fn text(value: &Value) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(value.to_string())])
}

/// 説明と、JPEGの画像
fn picture(about: &Value, jpeg: &[u8]) -> CallToolResult {
    let data = base64::engine::general_purpose::STANDARD.encode(jpeg);
    CallToolResult::success(vec![ContentBlock::text(about.to_string()), ContentBlock::image(data, "image/jpeg")])
}

/// 並べ替えた結果。番号が変わったので、続けて編集するときに迷わないよう一覧も返す
fn rearranged(done: &Rearranged) -> CallToolResult {
    let moved: Vec<_> = done.renumbered.iter().map(|[from, to]| json!({ "from": from, "to": to })).collect();
    text(&json!({ "version": done.version, "all_pages": done.pages, "renumbered": moved }))
}

fn failure(message: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

/// 結果に書いてあるページ番号
fn made_page(done: &CallToolResult) -> Option<u32> {
    let result: Value = serde_json::from_str(&done.content.first()?.as_text()?.text).ok()?;
    u32::try_from(result.get("page")?.as_u64()?).ok()
}

#[tool_router]
impl Server {
    /// 描画の間も通信が止まらないよう、別のスレッドで行う
    async fn run(&self, job: impl FnOnce(&Path) -> Answer + Send + 'static) -> CallToolResult {
        let (root, busy) = (self.root.clone(), self.busy.clone());
        let work = move || {
            // 前の仕事が途中で落ちていても、守るデータはないので続けてよい
            let _busy = busy.lock().unwrap_or_else(PoisonError::into_inner);
            job(&root)
        };
        match tokio::task::spawn_blocking(work).await {
            Ok(Ok(result)) => result,
            Ok(Err(e)) => failure(format!("{e:#}")),
            Err(e) => failure(format!("処理が途中で止まりました: {e}")),
        }
    }

    #[tool(
        description = "原稿（TOML）の書き方を返す。編集する前に1回読む。section を省くとページの書き方、\
            book で komagumi.toml（書体と色）、check で検査のルール、edit で編集命令の説明になる",
        annotations(title = "書き方を読む", read_only_hint = true, open_world_hint = false)
    )]
    async fn get_format(&self, Parameters(FormatArgs { section }): Parameters<FormatArgs>) -> String {
        guide(section.unwrap_or(Section::Page))
    }

    #[tool(
        description = "開いている作品フォルダに、1ページのひな形を作る。英語の作品は language を en にする。すでに作品があるときは何も変えずに失敗する",
        annotations(
            title = "作品を作る",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_project(&self, Parameters(args): Parameters<CreateProjectArgs>) -> CallToolResult {
        self.run(move |root| {
            starter::create(root, args.title.as_deref(), args.language.unwrap_or_default())?;
            Ok(text(&json!({ "created": root.display().to_string(), "pages": Project::open(root)?.page_numbers()? })))
        })
        .await
    }

    #[tool(
        description = "ページを1つ足し、計算後の位置と検査結果を返す。source に原稿の全文を書けば、1回で組める。\
            今あるページは書き換えない",
        annotations(
            title = "ページを足す",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_page(&self, Parameters(args): Parameters<CreatePageArgs>) -> CallToolResult {
        self.run(move |root| {
            let (project, page) = work::add_page(root, args.page, args.source.as_deref())?;
            Ok(text(&serde_json::to_value(show(&project, page, &project.page_source(page)?)?)?))
        })
        .await
    }

    #[tool(
        description = "ページを to の位置へ動かし、間のページの番号をずらす。番号が変わったページ（renumbered）と、\
            並びの版（version）を返す。戻すときは undo の target に \"pages\"、version にこの版を渡す",
        annotations(
            title = "ページを動かす",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn move_page(&self, Parameters(args): Parameters<MovePageArgs>) -> CallToolResult {
        self.run(move |root| {
            let MovePageArgs { page, version, to } = args;
            let project = Project::open(root)?;
            Ok(match move_page(&project, page, to, Some(&version)) {
                Ok(done) => rearranged(&done),
                Err(e) => failure(work::refusal(&e, |s| work::page_view(&project, page, s)).to_string()),
            })
        })
        .await
    }

    #[tool(
        description = "ページを1つ消し、続きの番号を詰める。番号が変わったページ（renumbered）と、並びの版（version）を返す。\
            戻すときは undo の target に \"pages\"、version にこの版を渡す",
        annotations(
            title = "ページを消す",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn remove_page(&self, Parameters(args): Parameters<RemovePageArgs>) -> CallToolResult {
        self.run(move |root| {
            let RemovePageArgs { page, version } = args;
            let project = Project::open(root)?;
            Ok(match remove_pages(&project, &[page], Some(&version)) {
                Ok(done) => rearranged(&done),
                Err(e) => failure(work::refusal(&e, |s| work::page_view(&project, page, s)).to_string()),
            })
        })
        .await
    }

    #[tool(
        description = "作品全体の設定（komagumi.toml）の中身（source）と版、使える書体スタイル、ページの一覧を返す",
        annotations(title = "作品の設定を読む", read_only_hint = true, open_world_hint = false)
    )]
    async fn get_book(&self) -> CallToolResult {
        self.run(|root| Ok(text(&work::book_view(root, &work::read_book(root)?)))).await
    }

    #[tool(
        description = "作品全体の設定（作品名、判型、余白、書体スタイル）を編集する。全ページに効くので、\
            全ページの検査結果（check）も返す。どれかのページが読めなくなる編集は拒否する",
        annotations(
            title = "作品の設定を編集する",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn apply_book_edits(&self, Parameters(args): Parameters<ApplyBookArgs>) -> CallToolResult {
        self.run(move |root| {
            let ApplyBookArgs { version, edits, dry_run } = args;
            Ok(match apply_book_request(root, &Request { version, edits }, dry_run) {
                Ok(source) => {
                    let mut view = work::book_view(root, &source);
                    let pages = view["all_pages"].as_array().is_some_and(|p| !p.is_empty());
                    // 書き換えていないときの検査は、前の設定の結果になってしまう
                    if pages && !dry_run {
                        view["check"] = serde_json::to_value(work::check(At { root, edition: None }, vec![], false)?)?;
                    }
                    text(&view)
                }
                Err(e) => failure(work::refusal(&e, |s| Some(work::book_view(root, s))).to_string()),
            })
        })
        .await
    }

    #[tool(
        description = "ページの原稿（source）と版（version）、コマとフキダシの計算後の位置（mm）、検査結果を返す",
        annotations(title = "ページを読む", read_only_hint = true, open_world_hint = false)
    )]
    async fn get_page(&self, Parameters(PageArgs { page, edition }): Parameters<PageArgs>) -> CallToolResult {
        self.run(move |root| {
            let project = Project::open_as(root, edition)?;
            let source = project.page_source(page)?;
            // 書き間違いで組めないときも、直せるように原稿は返す
            let mut result = match show(&project, page, &source) {
                Ok(view) => serde_json::to_value(view)?,
                Err(e) => json!({ "page": page, "version": version(&source), "error": e.to_string() }),
            };
            result["source"] = source.into();
            result["all_pages"] = json!(project.page_numbers()?);
            Ok(text(&result))
        })
        .await
    }

    #[tool(
        description = "ページに編集命令をまとめて適用し、新しい版と計算後の位置、検査結果を返す。\
            1つでも失敗すると何も変わらない。版が違うときは拒否し、今の内容を返す",
        annotations(
            title = "ページを編集する",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn apply_edits(&self, Parameters(args): Parameters<ApplyArgs>) -> CallToolResult {
        self.run(move |root| {
            let ApplyArgs { page, version, edits, dry_run, edition } = args;
            let project = Project::open_as(root, edition)?;
            Ok(match apply_request(&project, page, &Request { version, edits }, dry_run) {
                Ok(source) => text(&serde_json::to_value(show(&project, page, &source)?)?),
                Err(e) => failure(work::refusal(&e, |s| work::page_view(&project, page, s)).to_string()),
            })
        })
        .await
    }

    #[tool(
        description = "ページの原稿の全文を source に置き換え、新しい版と計算後の位置、検査結果を返す。ひな形から組み始めるときや、\
            大きく作り直すときに使う。undo で戻せる。読めない原稿や、版が違うときは拒否し、何も変えない",
        annotations(
            title = "ページを書き直す",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn replace_page(&self, Parameters(args): Parameters<ReplacePageArgs>) -> CallToolResult {
        self.run(move |root| {
            let ReplacePageArgs { page, version, source, dry_run } = args;
            let project = Project::open(root)?;
            Ok(match replace_page(&project, page, &version, &source, dry_run) {
                Ok(()) => text(&serde_json::to_value(show(&project, page, &source)?)?),
                Err(e) => failure(work::refusal(&e, |s| work::page_view(&project, page, s)).to_string()),
            })
        })
        .await
    }

    #[tool(
        description = "全ページ（pages で絞れる）のセリフを、読む順に返す。話の流れや、言葉づかい、表記のゆれを確かめるときに使う。\
            find に文を渡すと、それを含むものだけを返す",
        annotations(title = "セリフを読む", read_only_hint = true, open_world_hint = false)
    )]
    async fn get_lines(&self, Parameters(LinesArgs { pages, find, edition }): Parameters<LinesArgs>) -> CallToolResult {
        self.run(move |root| {
            let (project, pages) = work::open(At { root, edition }, pages)?;
            Ok(text(&json!({ "pages": lines::lines(&project, &pages, find.as_deref())? })))
        })
        .await
    }

    #[tool(
        description = "全ページ（pages で絞れる）のセリフの言葉を、まとめて置き換える。人の名前や表記をそろえるときに使う。\
            先に dry_run で確かめるとよい。ページごとに、変えたセリフと新しい版を返す。編集ロック中なので変えなかったページは locked に入る。\
            undo で、ページごとに戻せる",
        annotations(
            title = "セリフを置き換える",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn replace_text(&self, Parameters(args): Parameters<ReplaceTextArgs>) -> CallToolResult {
        self.run(move |root| {
            let ReplaceTextArgs { find, replace, pages, dry_run, edition } = args;
            let (project, pages) = work::open(At { root, edition }, pages)?;
            Ok(text(&serde_json::to_value(lines::replace(&project, &pages, &find, &replace, dry_run)?)?))
        })
        .await
    }

    #[tool(
        description = "編集の履歴を新しい順に返す（最大50件）。人が直接書き換えた分も入る。current が今の状態、\
            undone は取り消し済み。version を undo の to に渡すと、その状態にできる",
        annotations(title = "履歴を見る", read_only_hint = true, open_world_hint = false)
    )]
    async fn get_history(&self, Parameters(HistoryArgs { target }): Parameters<HistoryArgs>) -> CallToolResult {
        self.run(move |root| {
            Project::open(root)?;
            let entries = history::list(root, target);
            Ok(text(&json!({ "total": entries.len(), "entries": entries.iter().take(50).collect::<Vec<_>>() })))
        })
        .await
    }

    #[tool(
        description = "編集を元に戻す。to を省くと1つ前の状態に、to に版を渡すとその状態にする。\
            まとめて適用した編集は、まとめて戻る。取り消した編集（undone）と戻す前の版（previous_version）を返し、\
            to に previous_version を渡せばやり直せる。版が違うときは拒否し、今の内容を返す",
        annotations(
            title = "元に戻す",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn undo(&self, Parameters(args): Parameters<UndoArgs>) -> CallToolResult {
        self.run(move |root| {
            let UndoArgs { target, version, to } = args;
            let step = to.as_deref().map_or(Step::Undo, Step::To);
            let view = |source: &str| match target {
                Target::Book => Some(work::book_view(root, source)),
                Target::Page(n) => work::page_view(&Project::open(root).ok()?, n, source),
                Target::Pages => Some(json!({ "all_pages": Project::open(root).ok()?.page_numbers().ok()? })),
            };
            Ok(match history::travel(root, target, Some(&version), step) {
                Ok(done) => {
                    let mut result = view(&done.source).unwrap_or_default();
                    result["version"] = done.version.into();
                    result["undone"] = json!(done.notes);
                    result["previous_version"] = done.from.into();
                    if target == Target::Book {
                        result["check"] =
                            serde_json::to_value(work::check(At { root, edition: None }, vec![], false)?)?;
                    }
                    text(&result)
                }
                Err(e) => failure(work::refusal(&e, view).to_string()),
            })
        })
        .await
    }

    #[tool(
        description = "原稿を検査し、エラーと注意を、対象のIDと直し方の候補（fixes）を付けて返す",
        annotations(title = "検査する", read_only_hint = true, open_world_hint = false)
    )]
    async fn check(&self, Parameters(CheckArgs { pages, print, edition }): Parameters<CheckArgs>) -> CallToolResult {
        self.run(move |root| Ok(text(&serde_json::to_value(work::check(At { root, edition }, pages, print)?)?))).await
    }

    #[tool(
        description = "ページを描いて画像で返す。ファイルには保存しない。panel でコマ1つを拡大し、\
            ids でIDを、grid で at の目盛りを重ねる",
        annotations(title = "ページを描く", read_only_hint = true, open_world_hint = false)
    )]
    async fn render_page(&self, Parameters(args): Parameters<RenderArgs>) -> CallToolResult {
        self.run(move |root| {
            let RenderArgs { page, panel, ids, grid, safe, edition } = args;
            let project = Project::open_as(root, edition)?;
            let source = project.page_source(page)?;
            let a = arrange(&project, &project.parse_page(page, &source)?)?;
            let shown = match &panel {
                Some(id) => a.area_of(id)?,
                None => [0.0, 0.0, a.size[0], a.size[1]],
            };
            let long = (shown[2] - shown[0]).max(shown[3] - shown[1]);
            let dpi = (LONG_SIDE / long * 25.4).min(MAX_DPI);
            let scene = scene(a, Guides { ids, grid, safe })?;
            let image = render(&scene, Options { dpi, area: Area::Rect(shown) })?.jpeg(JPEG_QUALITY)?;
            let problems: Vec<_> = scene.diagnostics.iter().map(ToString::to_string).collect();
            let about = json!({
                "page": page,
                "version": version(&source),
                "shown_mm": shown.map(|v| komagumi_core::edit::round(v, 1)),
                "diagnostics": problems,
            });
            Ok(picture(&about, &image))
        })
        .await
    }

    #[tool(
        description = "全ページ（pages で絞れる）を見開きの形に並べた1枚の画像を返す。ファイルには保存しない。\
            ページをまたいだ流れ、コマ割りの変化、めくりを確かめるときに使う。文字や細かい所は render_page で見る",
        annotations(title = "全ページを並べて見る", read_only_hint = true, open_world_hint = false)
    )]
    async fn render_overview(&self, Parameters(args): Parameters<OverviewArgs>) -> CallToolResult {
        self.run(move |root| {
            let fit = |[w, h]: [f32; 2]| (LONG_SIDE / w.max(h) * 25.4).min(MAX_DPI);
            let OverviewArgs { pages, first_side, edition } = args;
            let done = work::overview(At { root, edition }, pages, first_side, fit)?;
            let mut about = json!({
                "pages": done.pages.iter().map(|p| p.page).collect::<Vec<_>>(),
                "complete": done.pages.iter().all(|p| work::complete(&p.diagnostics)),
            });
            if done.page_width < SMALL_PAGE {
                about["note"] = "1ページが小さいので、pages で範囲を絞ると見やすくなります".into();
            }
            Ok(picture(&about, &done.image.jpeg(JPEG_QUALITY)?))
        })
        .await
    }

    #[tool(
        description = "作品を out/ に書き出す。省略すると1冊のPDF（out/book.pdf）、format に epub を書くと電子書籍（out/book.epub）、png、jpeg、webp、psd を書くと\
            1ページずつの画像（out/001.png など）になる。psd はレイヤーが分かれ、お絵描きソフトで加筆できる。\
            印刷所かAmazonのペーパーバックに出すときは for に提出先を書く。英語版（edition が en）は out/en に入る。前に書き出したものは置き換える",
        annotations(
            title = "書き出す",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn export(&self, Parameters(args): Parameters<ExportArgs>) -> CallToolResult {
        self.run(move |root| {
            let ExportArgs {
                recipient,
                format,
                dpi,
                pages,
                bleed,
                marks,
                hidden_numbers,
                color,
                lossless,
                height,
                edition,
            } = args;
            let at = At { root, edition };
            let image = match format {
                Output::Pdf | Output::Epub => None,
                Output::Png => Some(Format::Png),
                Output::Jpeg => Some(Format::Jpeg),
                Output::Webp => Some(Format::Webp),
                Output::Psd => Some(Format::Psd),
                Output::PsdFlat => Some(Format::PsdFlat),
            };
            let out = at.project()?.out();
            let tone = match color {
                None => Tone::Full,
                Some(Ink::Gray) => Tone::Gray,
                Some(Ink::Bw) => Tone::Bw,
            };
            let how = if let Some(to) = recipient {
                let more = dpi.is_some() || height.is_some() || color.is_some();
                if more || image.is_some() || format == Output::Epub || bleed || marks || hidden_numbers || lossless {
                    bail!("for を書くと、ほかの決め方は全部決まります。pages のほかの項目を消すか、for を消してください。何も書き出していません");
                }
                let to = match to {
                    To::PrintMono => Recipient::PrintMono,
                    To::PrintColor => Recipient::PrintColor,
                    To::Kdp => Recipient::Kdp,
                };
                Export::to(to, &out)
            } else if let Some(format) = image {
                if dpi.is_some_and(|dpi| !(10.0..=1200.0).contains(&dpi)) {
                    bail!("dpi は10〜1200の数にしてください。何も書き出していません");
                }
                let kind = work::image_kind(format, dpi, lossless, height)?;
                work::printed(Export::new(kind, out), bleed, marks, hidden_numbers, tone)
            } else {
                if dpi.is_some() {
                    bail!("dpi は画像だけで使えます。電子書籍の絵の細かさは height で、画像にするなら format に png、jpeg、webp、psd のどれかを書いてください");
                }
                let kind = work::book_kind(format == Output::Epub, lossless, height)?;
                work::printed(Export::new(kind, out), bleed, marks, hidden_numbers, tone)
            };
            let kind = how.kind;
            let done = work::export(at, pages, how)?;
            let complete = done.complete();
            let mut files = done.files.iter().map(|f| work::location(root, f));
            let mut result = match kind {
                Kind::Pdf { .. } | Kind::Epub { .. } => files.next().unwrap_or_default(),
                Kind::Pages { .. } => json!({ "files": files.collect::<Vec<_>>() }),
            };
            result["complete"] = complete.into();
            result["pages"] = serde_json::to_value(done.pages.into_iter().map(PageReport::from).collect::<Vec<_>>())?;
            if !done.notes.is_empty() {
                result["notes"] = done.notes.into();
            }
            if !complete {
                result["note"] = "読めない画像があり、欠けたまま書き出しました。diagnostics を見てください".into();
            }
            Ok(text(&result))
        })
        .await
    }
}

#[tool_handler]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_resources().build())
            .with_server_info(Implementation::new("komagumi", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    /// 引数の書き間違いは、通信のエラーではなくツールの結果として返す。AIが読んで直せるようにするため
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let router = Self::tool_router();
        let tool = router.get(&request.name);
        let known = tool.is_some();
        // 編集画面に、AIが操作していることを知らせる
        let about = tool.and_then(|t| t.annotations.as_ref());
        let edits = about.is_some_and(|a| a.read_only_hint == Some(false)) && request.name != "export";
        let title = about.and_then(|a| a.title.clone());
        let page = request.arguments.as_ref().and_then(|a| {
            // 動かすときは、動かした先。戻すときの対象は、数か、数の文字
            let page = [a.get("to").filter(|_| request.name == "move_page"), a.get("page"), a.get("target")];
            let page = page.into_iter().flatten().next()?;
            page.as_u64().or_else(|| page.as_str()?.parse().ok()).and_then(|n| u32::try_from(n).ok())
        });
        let mut working = title.and_then(|title| activity::start(&self.root, &title, page, edits));
        let result = router.call(ToolCallContext::new(self, request, context)).await;
        // 最後に足したページの番号は、終わってから分かる
        if let (None, Some(working), Ok(CallToolResponse::Complete(done))) = (page, &mut working, &result)
            && let Some(page) = made_page(done)
        {
            working.on(page);
        }
        match result {
            Err(e) if known && e.code == ErrorCode::INVALID_PARAMS => {
                Ok(failure(format!("引数が正しくありません: {}。何も変えていません", e.message)).into())
            }
            result => result,
        }
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let resource = |uri, name, title, about, mime| {
            Resource::new(uri, name).with_title(title).with_description(about).with_mime_type(mime)
        };
        Ok(ListResourcesResult::with_all_items(vec![
            resource(
                FORMAT_URI,
                "format",
                "原稿の書き方",
                "原稿（TOML）の書き方、検査のルール、編集命令",
                "text/markdown",
            ),
            resource(PAGE_SCHEMA_URI, "page-schema", "ページのJSON Schema", "pages/NNN.toml の項目と型", SCHEMA_MIME),
            resource(BOOK_SCHEMA_URI, "book-schema", "設定のJSON Schema", "komagumi.toml の項目と型", SCHEMA_MIME),
        ]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let (body, mime) = match request.uri.as_str() {
            FORMAT_URI => (FORMAT_GUIDE.to_string(), "text/markdown"),
            PAGE_SCHEMA_URI => (schema::page().to_value().to_string(), SCHEMA_MIME),
            BOOK_SCHEMA_URI => (schema::book().to_value().to_string(), SCHEMA_MIME),
            uri => return Err(ErrorData::resource_not_found(format!("{uri} はありません"), None)),
        };
        Ok(ReadResourceResult::new(vec![ResourceContents::text(body, request.uri).with_mime_type(mime)]).into())
    }
}
