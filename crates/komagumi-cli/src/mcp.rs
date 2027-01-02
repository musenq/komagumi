//! MCPサーバー。標準入出力で動き、作品フォルダの中だけを読み書きする。
//!
//! 標準出力は通信に使うので、ここから何も表示しない。

use komagumi_core::{tr, trf};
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
use komagumi_core::{Project, activity, arrange, format_guide, lines, locale, schema, starter};
use komagumi_render::export::{self, Export, Recipient};
use komagumi_render::tone::Tone;
use komagumi_render::{Area, Format, Options, render};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::ToolCallContext;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListResourcesResult,
    PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource,
    ResourceContents, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::layouts::layouts;
use crate::work::{self, At, Kind, PageReport};

fn instructions() -> &'static str {
    tr!(
        "\
マンガ原稿（TOML）を組版するツールです。起動時に指定された1つの作品フォルダのみを操作します。
基本的な進め方:
1. 最初に get_format で原稿フォーマットを確認する（スタイル・色・フキダシ装飾は section に \"book\" を指定）
2. get_page で原稿と計算後のレイアウト座標を取得し、render_page で仕上がり画像を確認する（ids: true でID、grid: true で at のグリッドを重ねて表示可能）
3. apply_edits で編集する。version には直前に取得した版をそのまま渡す。テンプレートから新規作成する場合など全文を書き換える際は replace_page を使用し、原稿ファイルは直接書き換えない
   新しくページを組むときとコマ割りを変えるときは、先に get_format（section: \"layout\"）で演出の指針を読み、get_layouts で候補を見てから決める。選んだコマ割りと理由は、ユーザーに一言で伝える。ユーザーの指定があれば優先する。セリフの修正など、コマ割りに関係ない作業では読まなくてよい
   絵がまだないときは、先にネームを組む。コマ割りは絵の形ではなく場面に合わせて決め、各コマの art に描く内容を書く。組めたら get_art_list の balloons（フキダシが重なる範囲）と art を見比べ、人物の顔や手を置く場所が空いているか確かめる。重なるならフキダシを動かすか、art に書いた人物の位置を変える（この重なりは check では分からない）。そのあと render_page と render_overview（art: true）の画像をユーザーに見せて止まり、確認を待つ。確認の前に、絵の用意や仕上げへ進まない。確認が済んだら get_art_list で必要な絵の一覧を出す。画像生成ツールを使えるなら、縦横比、おすすめの大きさ（pixels の color_suggested か mono_suggested）、art、フキダシの範囲（balloons）をもとに依頼文を作り、顔や指先を端から離すことも書く。絵を image に入れたら keepout を登録し、check と render_page で確かめる。縦横比や解像度が必要な条件と合わない絵は check に出ないことがあるので、get_art_list の notes も見て、あればユーザーに伝える。絵がそろっている作品では、この手順は要らない
4. check でエラーを0件にする。返される fixes の要素は apply_edits の edits にそのまま渡せる
5. 最後に必ず render_page で目視確認し、顔や手が隠れていないか・読む順が自然かを確かめる。複数ページある場合は render_overview で見開き全体の流れも確認する
全ページのセリフを一覧する場合は get_lines、表記の一括統一には replace_text を使用する。
編集を取り消す際は手動で書き戻さず undo を使用する。複数ページを戻す場合は get_history で履歴を確認する。
ページの追加は create_page、移動は move_page、削除は remove_page を使用する。途中に挿入する場合は末尾に追加してから移動する。いずれも undo（target: \"pages\"）で元に戻せる。
判型・スタイル・色・フキダシ装飾・影・ページ番号の変更には get_book と apply_book_edits を使用する。
locked が true のページは完成済みとして編集ロックされており、編集・削除は拒否される。修正が必要な場合はユーザーに理由を伝えてロック解除を依頼すること（自分で解除したりファイルを直接編集したりしない）。
日本語作品の英語版を作成する場合は、get_lines（edition: \"en\"）で原文（original）と未翻訳箇所を確認し、\
ページごとに apply_edits（edition: \"en\"）で text を訳文に更新する。確認時は check と render_page にも edition: \"en\" を指定する。これらの変更は英語版にのみ反映され、日本語版には影響しない。\
コマ割りと画像は共通のため、変更する場合は edition を指定せずに編集する。英語版のタイトルやフォント設定は get_format（section: \"book\"）を参照。
書き出しには export を使用する。PDFのほか、format で電子書籍（epub）・ページごとの画像・レイヤー分けPSDを出力できる。
フォーマット解説に記載の `komagumi check` 等のコマンドは、対応するMCPツールに読み替えて使用する。",
        "\
Typesets manga and comic manuscripts (TOML). All operations are scoped to the single project folder given at startup.
Basic workflow:
1. Start by calling get_format to review the manuscript format (set section to \"book\" for styles, colors, and balloon styling).
2. Call get_page to inspect the manuscript and computed layout coordinates, and render_page to view the rendered page (use ids: true to overlay IDs and grid: true to overlay the coordinate grid for at).
3. Make changes with apply_edits, passing the latest version string. To rewrite an entire page (e.g., when starting from a template), use replace_page. Never edit manuscript files directly.
   Before laying out a new page or changing a layout, read the guidance in get_format (section: \"layout\") and browse candidates with get_layouts. Tell the user in one sentence which layout you chose and why. If the user specifies a layout, follow it. Skip this for work that does not affect the layout, such as fixing dialogue.
   If the artwork does not exist yet, build a storyboard first: choose layouts to fit the scene rather than the shape of any picture, and describe what to draw in each panel's art. Then compare art with balloons (the areas covered by balloons) in get_art_list to make sure there is room for each character's face and hands. If not, move the balloon or change where art places the character (check cannot detect this). After that, show the user the render_page and render_overview images (art: true), stop, and wait for their approval. Do not prepare artwork or start finishing before they approve. Once approved, call get_art_list for the list of artwork needed. If you can use an image generation tool, write prompts using the aspect ratio, suggested size (color_suggested or mono_suggested in pixels), art, and balloon areas (balloons), and ask it to keep faces and fingertips away from the edges. After setting image, register keepout areas and verify with check and render_page. check may not report pictures that do not have the needed aspect ratio or resolution, so also look at notes in get_art_list and tell the user about any. Skip all this when the artwork is already there.
4. Run check until there are 0 errors. Entries in the returned fixes array can be passed directly to apply_edits in edits.
5. Always inspect the final result visually with render_page to verify that faces and hands are not obscured and the reading order feels natural. For multi-page projects, also check spread flow with render_overview.
Use get_lines to list dialogue across all pages, and replace_text for batch find-and-replace.
To revert changes, use undo instead of manually editing content back. Check history across pages with get_history.
Use create_page, move_page, and remove_page to manage pages. To insert a page in the middle, append it at the end and move it into place. All page operations can be undone with undo (target: \"pages\").
Use get_book and apply_book_edits to change page size, styles, colors, balloon styling, shadows, and page numbers.
Pages with locked: true are finalized and locked against edits and removal. If changes are needed, explain why and ask the user to unlock the page (do not unlock it yourself or edit the file directly).
To create an English edition of a Japanese project, inspect original text and untranslated lines with get_lines (edition: \"en\"), \
then translate each page using apply_edits (edition: \"en\") to update text. Pass edition: \"en\" to check and render_page as well. These edits only affect the English edition and leave the Japanese edition untouched. \
Because layouts and artwork are shared, omit edition when editing them. See get_format (section: \"book\") for English edition title and font settings.
Use export to produce final output: PDF by default, or use format for an e-book (epub), per-page images, or layered PSDs.
Where the format guide references CLI commands such as `komagumi check`, use the corresponding MCP tool instead."
    )
}

const FORMAT_URI: &str = "komagumi://format";
const PAGE_SCHEMA_URI: &str = "komagumi://schema/page";
const BOOK_SCHEMA_URI: &str = "komagumi://schema/book";
const SCHEMA_MIME: &str = "application/schema+json";

/// 返す画像の長い辺（px）。これより大きくしても、AIが読むときに縮められる
const LONG_SIDE: f32 = 1500.0;
/// コマを拡大するときの解像度の上限
const MAX_DPI: f32 = 300.0;
const JPEG_QUALITY: u8 = 85;
/// コマ割りの見本の解像度。全部を並べても、長い辺が1000px余りに収まる
const SAMPLE_DPI: f32 = 110.0;
/// 引数を読めなかったときに、rmcpが返す文の始まり
const UNREADABLE: &str = "failed to deserialize parameters:";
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

// 何度も使う、引数の説明

fn edition() -> &'static str {
    tr!(
        "英語版を扱うときは en。省略すると、もとの作品",
        "Set to \"en\" to target the English edition; omit for the original edition"
    )
}

fn pages() -> &'static str {
    tr!("ページ番号。省略すると全ページ", "Page numbers to process (defaults to all pages)")
}

fn page_version() -> &'static str {
    tr!(
        "読んだ時点の版。get_page、check、apply_edits が返す",
        "Version string from the last read (returned by get_page, check, and apply_edits)"
    )
}

fn edits() -> &'static str {
    tr!(
        "上から順に適用する。1つでも失敗すると何も変わらない",
        "Edit commands applied in order. Rolls back all changes if any command fails"
    )
}

fn dry_run() -> &'static str {
    tr!("真なら、確かめるだけで書き換えない", "If true, validate changes without modifying the manuscript")
}

fn art_guide() -> &'static str {
    tr!(
        "true の場合、絵がまだないコマにIDと描く内容（art）を薄く重ねて表示する（ネームの確認用）",
        "If true, show the panel ID and art description (art) faintly in panels that have no image yet (for reviewing a storyboard)"
    )
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ArtArgs {
    #[schemars(description = pages())]
    #[serde(default)]
    pages: Vec<u32>,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PageArgs {
    #[schemars(description = tr!("ページ番号", "Page number"))]
    page: u32,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CheckArgs {
    #[schemars(description = pages())]
    #[serde(default)]
    pages: Vec<u32>,
    #[schemars(description = tr!(
        "印刷・製本向けのチェックも行うか（のど側の断ち切り、余白へのセリフはみ出し、ページ数、モノクロ解像度、絵の入れ忘れ）",
        "Include print and binding checks (spine-side bleed, text in margins, page count, black-and-white resolution, panels still awaiting art)"
    ))]
    #[serde(default)]
    print: bool,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OverviewArgs {
    #[schemars(description = pages())]
    #[serde(default)]
    pages: Vec<u32>,
    #[schemars(description = tr!(
        "1ページ目の配置側（left / right）。右開きでは right で1-2、left で2-3が見開きになる。\n省略時は作品設定（komagumi.toml の first_side）",
        "Which side page 1 starts on (left or right). For right-to-left reading, right pairs pages 1-2 and left pairs 2-3.\nDefaults to first_side in komagumi.toml"
    ))]
    #[serde(default)]
    first_side: Option<Side>,
    #[schemars(description = art_guide())]
    #[serde(default)]
    art: bool,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ApplyArgs {
    #[schemars(description = tr!("ページ番号", "Page number"))]
    page: u32,
    #[schemars(description = page_version())]
    version: String,
    #[schemars(description = edits())]
    edits: Vec<Edit>,
    #[schemars(description = dry_run())]
    #[serde(default)]
    dry_run: bool,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReplacePageArgs {
    #[schemars(description = tr!("ページ番号", "Page number"))]
    page: u32,
    #[schemars(description = page_version())]
    version: String,
    #[schemars(description = tr!("新しい原稿（TOML）の全文", "Full replacement manuscript (TOML)"))]
    source: String,
    #[schemars(description = dry_run())]
    #[serde(default)]
    dry_run: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LinesArgs {
    #[schemars(description = pages())]
    #[serde(default)]
    pages: Vec<u32>,
    #[schemars(description = tr!(
        "この文を含むセリフだけを返す。ルビの読みと改行は無視して探す",
        "Return only lines containing this text (ignores ruby and line breaks)"
    ))]
    #[serde(default)]
    find: Option<String>,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReplaceTextArgs {
    #[schemars(description = tr!(
        "探す文。ルビの読みと改行は無視して探し、ルビの付いた言葉は読みごと置き換える",
        "Text to search for. Ignores ruby and line breaks; words with ruby are replaced together with their ruby"
    ))]
    find: String,
    #[schemars(description = tr!(
        "置き換える文。空なら消す。ルビも書ける",
        "Replacement text (empty string deletes matches). Supports ruby notation"
    ))]
    replace: String,
    #[schemars(description = pages())]
    #[serde(default)]
    pages: Vec<u32>,
    #[schemars(description = dry_run())]
    #[serde(default)]
    dry_run: bool,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = tr!("フォーマット解説の取得セクション", "Format guide section to retrieve"))]
enum Section {
    #[schemars(description = tr!("ページ原稿の記述方法", "How to write page manuscripts"))]
    Page,
    #[schemars(description = tr!(
        "komagumi.toml の記述方法（判型・余白・スタイル・色）",
        "How to write komagumi.toml (page size, margins, styles, colors)"
    ))]
    Book,
    #[schemars(description = tr!(
        "コマ割りの演出（場面に合うコマ割りの選び方、めくり、前後のページとの比べ方）",
        "Layout direction (choosing layouts that fit the scene, page turns, comparing with nearby pages)"
    ))]
    Layout,
    #[schemars(description = tr!("自動検査のルールと修正方法", "Automatic check rules and how to fix issues"))]
    Check,
    #[schemars(description = tr!("編集コマンド・履歴・ページ操作", "Edit commands, history, and page operations"))]
    Edit,
    #[schemars(description = tr!("すべて", "All sections"))]
    All,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FormatArgs {
    #[schemars(description = tr!("取得するセクション（省略時は page）", "Section to retrieve (default: page)"))]
    #[serde(default)]
    section: Option<Section>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LayoutsArgs {
    #[schemars(description = tr!("コマ数で絞る。省略すると全部", "Only list templates with this many panels (defaults to all)"))]
    #[serde(default)]
    count: Option<usize>,
    #[schemars(description = tr!(
        "今あるページの番号。指定すると、そのページのコマを読む順に当てはめる編集命令（edits）と version を返す。\n新しく作るページでは省略する",
        "Number of an existing page. Returns edits that place its panels in reading order, plus its version.\nOmit for a page you have not created yet"
    ))]
    #[serde(default)]
    page: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ApplyBookArgs {
    #[schemars(description = tr!(
        "読んだ時点の版。get_book か apply_book_edits が返す",
        "Version string from the last read (returned by get_book and apply_book_edits)"
    ))]
    version: String,
    #[schemars(description = edits())]
    edits: Vec<BookEdit>,
    #[schemars(description = dry_run())]
    #[serde(default)]
    dry_run: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateProjectArgs {
    #[schemars(description = tr!(
        "作品の言語（ja: 日本語［既定］、en: 英語／横書き・左開き・アメコミ判）",
        "Project language (ja: Japanese; en: English [default], horizontal text, left-to-right, US comic size)"
    ))]
    #[serde(default)]
    language: Option<Language>,
    #[schemars(description = tr!("作品名（省略時はデフォルト名）", "Project title (uses a default title if omitted)"))]
    #[serde(default)]
    title: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreatePageArgs {
    #[schemars(description = tr!("ページ番号。省略すると最後に足す", "Page number to add (appends at the end if omitted)"))]
    #[serde(default)]
    page: Option<u32>,
    #[schemars(description = tr!(
        "原稿（TOML）の全文。省略するとひな形になる",
        "Full TOML manuscript (uses a template if omitted)"
    ))]
    #[serde(default)]
    source: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MovePageArgs {
    #[schemars(description = tr!("動かすページ番号", "Page number to move"))]
    page: u32,
    #[schemars(description = tr!(
        "動かすページの、読んだ時点の版。get_page、check、apply_edits が返す",
        "Version string of the page being moved (returned by get_page, check, and apply_edits)"
    ))]
    version: String,
    #[schemars(description = tr!(
        "動かした後のページ番号。今あるページ番号のどれか",
        "Target page number (must be an existing page number)"
    ))]
    to: u32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemovePageArgs {
    #[schemars(description = tr!("消すページ番号", "Page number to remove"))]
    page: u32,
    #[schemars(description = tr!(
        "消すページの、読んだ時点の版。get_page、check、apply_edits が返す",
        "Version string of the page being removed (returned by get_page, check, and apply_edits)"
    ))]
    version: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenderArgs {
    #[schemars(description = tr!("ページ番号", "Page number"))]
    page: u32,
    #[schemars(description = tr!("このIDのコマだけを拡大して描く", "Render only the specified panel ID, zoomed in"))]
    #[serde(default)]
    panel: Option<String>,
    #[schemars(description = tr!(
        "true の場合、コマ・フキダシのIDと保護領域（keepout）を重ねて表示する",
        "If true, overlay panel/balloon IDs and protected areas (keepout)"
    ))]
    #[serde(default)]
    ids: bool,
    #[schemars(description = tr!(
        "true の場合、コマごとに at の座標グリッド（0.1刻み）を重ねて表示する",
        "If true, overlay a 0.1-step coordinate grid for at on each panel"
    ))]
    #[serde(default)]
    grid: bool,
    #[schemars(description = tr!(
        "true の場合、印刷・製本時の安全領域（仕上がりから5mm、のど側10mm内側）を重ねて表示する",
        "If true, overlay the print safe area (5 mm inside trim, 10 mm on the spine side)"
    ))]
    #[serde(default)]
    safe: bool,
    #[schemars(description = art_guide())]
    #[serde(default)]
    art: bool,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Clone, Copy, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = tr!("書き出す形式", "Export format"))]
enum Output {
    #[schemars(description = tr!("1冊のPDF", "Single PDF"))]
    #[default]
    Pdf,
    #[schemars(description = tr!("1冊の電子書籍（固定レイアウトのEPUB）", "Single e-book (fixed-layout EPUB)"))]
    Epub,
    #[schemars(description = tr!("1ページずつのPNG", "One PNG per page"))]
    Png,
    #[schemars(description = tr!("1ページずつのJPEG", "One JPEG per page"))]
    #[serde(alias = "jpg")]
    Jpeg,
    #[schemars(description = tr!("1ページずつのWebP（劣化なし）", "One lossless WebP per page"))]
    Webp,
    #[schemars(description = tr!("1ページずつのPSD（レイヤー分け）", "One layered PSD per page"))]
    Psd,
    #[schemars(description = tr!(
        "1ページずつの、レイヤーを1枚にまとめたPSD。印刷所に出すときに使う",
        "One flattened single-layer PSD per page (for print submission)"
    ))]
    #[serde(rename = "psd-flat")]
    PsdFlat,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(description = tr!("提出先", "Recipient preset"))]
enum To {
    #[schemars(description = tr!(
        "印刷所に出す、白黒の本文。600dpiのグレースケールのPSD",
        "Print submission, monochrome pages (600 dpi grayscale PSD)"
    ))]
    PrintMono,
    #[schemars(description = tr!("印刷所に出す、カラーの本文。350dpiのPSD", "Print submission, color pages (350 dpi PSD)"))]
    PrintColor,
    #[schemars(description = tr!("Amazonのペーパーバック。1冊のPDF", "Amazon KDP paperback (single PDF)"))]
    Kdp,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = tr!("画像の色", "Image color mode"))]
enum Ink {
    #[schemars(description = tr!("グレースケール", "Grayscale"))]
    Gray,
    #[schemars(description = tr!(
        "黒と白だけ（2値）。灰色は網点にする。dpi は600以上にする",
        "1-bit black and white (gray is converted to halftone; set dpi to 600 or higher)"
    ))]
    Bw,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportArgs {
    #[schemars(description = tr!(
        "提出先プリセット。指定すると形式・解像度・塗り足し・隠しノンブルが一括設定されるため、pages 以外は指定不可。\n印刷所入稿ではまずこれを指定し、入稿規定が異なる場合のみ個別オプションで調整する",
        "Recipient preset. Configures format, resolution, bleed area, and hidden page numbers automatically; cannot be combined with options other than pages.\nUse this first for print submissions, and fall back to individual options only if the printer requires different specs"
    ))]
    #[serde(default, rename = "for")]
    recipient: Option<To>,
    #[schemars(description = tr!(
        "出力形式（pdf / epub / png / jpeg / webp / psd / psd-flat、省略時は pdf）。epub は固定レイアウト電子書籍（作者・表紙は komagumi.toml、目次は各ページの layout.chapter から生成）。\npsd は画像・枠線・フキダシ・文字がレイヤー分けされ、ペイントソフトでの仕上げ加筆に使える（文字もラスタライズされる）",
        "Output format (pdf, epub, png, jpeg, webp, psd, or psd-flat; default: pdf). epub produces a fixed-layout e-book (author and cover from komagumi.toml; table of contents from each page's layout.chapter).\npsd separates images, panel frames, balloons, and text into layers for touch-ups in paint software (text is rasterized)"
    ))]
    #[serde(default)]
    format: Output,
    #[schemars(description = tr!(
        "画像解像度（10〜1200dpi、省略時は 150、psd は 350）。Web公開は 150、印刷用は 350 以上が目安。PDF・EPUBでは指定不可",
        "Image resolution (10-1200 dpi; default: 150, or 350 for psd). Use ~150 for web and 350+ for print. Not supported for PDF or EPUB"
    ))]
    #[serde(default)]
    dpi: Option<f32>,
    #[schemars(description = tr!("対象ページ番号（省略時は全ページ）", "Page numbers to export (defaults to all pages)"))]
    #[serde(default)]
    pages: Vec<u32>,
    #[schemars(description = tr!("塗り足しを含める（印刷用）", "Include bleed area (for printing)"))]
    #[serde(default)]
    bleed: bool,
    #[schemars(description = tr!(
        "トンボを付ける（印刷用・塗り足しも自動的に含まれる）",
        "Add crop marks (for printing; automatically includes bleed area)"
    ))]
    #[serde(default)]
    marks: bool,
    #[schemars(description = tr!(
        "ページ番号が非表示のページに隠しノンブルを入れる（印刷用。ファイル名もノンブル基準になり out/print に出力）",
        "Add hidden page numbers on unnumbered pages (for printing; names files by page number in out/print)"
    ))]
    #[serde(default)]
    hidden_numbers: bool,
    #[schemars(description = tr!("カラーモード（省略時は元のまま）", "Color mode (preserves original colors if omitted)"))]
    #[serde(default)]
    color: Option<Ink>,
    #[schemars(description = tr!(
        "PDF・EPUB専用。true で画像を無劣化のまま埋め込む（ファイルサイズ増）。省略時は高画質JPEGを使用。\nKindle向けEPUBではJPEGのみ対応のため true にしないこと",
        "PDF and EPUB only. If true, embed lossless images (larger files); defaults to high-quality JPEG.\nKeep false for Kindle EPUB, which only supports JPEG"
    ))]
    #[serde(default)]
    lossless: bool,
    #[schemars(description = tr!(
        "EPUB専用のページ画像の高さ（px、省略時は 2560）",
        "EPUB only. Page image height in px (default: 2560)"
    ))]
    #[serde(default)]
    height: Option<u32>,
    #[schemars(description = tr!(
        "true の場合、ネーム（絵がまだないコマに描く内容を重ねた確認用PDF）を out/storyboard.pdf に出力する。pages 以外とは一緒に指定不可",
        "If true, write a storyboard to out/storyboard.pdf: a review PDF with art descriptions in panels that have no image yet. Cannot be combined with options other than pages"
    ))]
    #[serde(default)]
    storyboard: bool,
    #[schemars(description = edition())]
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
    #[schemars(description = tr!(
        "ページ番号（\"6\" など）、\"book\"（komagumi.toml）、\"pages\"（ページの並び）のどれか。省略すると作品全体",
        "Target: a page number (e.g. \"6\"), \"book\" (komagumi.toml), or \"pages\" (page order). Defaults to the whole project"
    ))]
    #[serde(default, deserialize_with = "some_target")]
    #[schemars(with = "Option<String>")]
    target: Option<Target>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UndoArgs {
    #[schemars(description = tr!(
        "ページ番号（\"6\" など）、\"book\"（komagumi.toml）、\"pages\"（ページを足す、動かす、消す操作）のどれか",
        "Target: a page number (e.g. \"6\"), \"book\" (komagumi.toml), or \"pages\" (page add/move/remove operations)"
    ))]
    #[serde(deserialize_with = "target")]
    #[schemars(with = "String")]
    target: Target,
    #[schemars(description = tr!(
        "読んだ時点の版。get_page、get_book、apply_edits、undo などが返す。\"pages\" の版は move_page、remove_page、\nget_history が返す",
        "Version string from the last read (returned by get_page, get_book, apply_edits, undo, etc.; for \"pages\", returned by move_page, remove_page, and get_history)"
    ))]
    version: String,
    #[schemars(description = tr!(
        "この版にする。get_history で分かる。省略すると、1つ前の状態に戻す",
        "Target version to restore (from get_history). Undoes one step if omitted"
    ))]
    #[serde(default)]
    to: Option<String>,
}

/// 書き方の説明から、頼まれた所を取り出す。1度に返す量を減らすため
fn guide(section: Section) -> String {
    let whole = format_guide();
    let heading = match section {
        Section::All => return whole.into(),
        Section::Page => "pages/001.toml",
        Section::Book => "komagumi.toml",
        // format.md と format.en.md の見出し
        Section::Layout => tr!("コマ割りの演出", "Layout direction"),
        Section::Check => tr!("検査と修正", "Check and fix"),
        Section::Edit => tr!("編集コマンド", "Edit commands"),
    };
    let mut parts = whole.split("\n## ");
    let intro = parts.next().unwrap_or_default();
    let Some(body) = parts.find(|p| p.starts_with(heading)) else { return whole.into() };
    let intro = if section == Section::Page { format!("{intro}\n") } else { String::new() };
    trf!(
        "{intro}## {body}\n---\nその他のセクションは section を指定して取得できます: page（ページ原稿）、book（komagumi.toml：スタイル・色など）、\
         layout（コマ割りの演出）、check（自動検査のルール）、edit（編集コマンド）\n",
        "{intro}## {body}\n---\nPass section to read other parts: page (page manuscripts), book (komagumi.toml: styles, colors, etc.), layout (layout direction), check (check rules), edit (edit commands)\n"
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
            Err(e) => failure(trf!("処理が途中で止まりました: {e}", "Operation stopped unexpectedly: {e}")),
        }
    }

    #[tool(
        description = tr!(
            "原稿（TOML）のフォーマット解説を返す。編集前に1度参照する。section 省略時はページ原稿、book で \
             komagumi.toml（スタイルと色）、layout でコマ割りの演出、check で検査ルール、edit で編集コマンドの\
             解説を取得できる",
            "Returns the TOML manuscript format guide. Read once before editing. Defaults to page \
             manuscripts; set section to book (komagumi.toml styles and colors), layout (choosing layouts \
             that fit the scene), check (check rules), or edit (edit commands)"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_format(&self, Parameters(FormatArgs { section }): Parameters<FormatArgs>) -> String {
        guide(section.unwrap_or(Section::Page))
    }

    #[tool(
        description = tr!(
            "コマ割りのテンプレートを、向いている場面（good_for）と形の見本画像（番号は no）付きで返す。原稿は\
             書き換えない。新しいページでは rows を原稿に書く。今あるページでは page を指定し、返された edits と \
             version をそのまま apply_edits に渡す。適用するとコマの形が変わるので、そのあと check でフキダシの\
             位置を直す。版が違うと拒否されたら、もう一度呼んで新しい edits を使う",
            "Returns layout templates with the scenes they suit (good_for) and an image of their shapes \
             (labeled by no). Changes nothing. For a new page, write rows into the manuscript. For an \
             existing page, set page and pass the returned edits and version to apply_edits as is. Applying \
             them changes the panel shapes, so run check afterward and fix balloon positions. If the \
             version is rejected as stale, call this again for fresh edits"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_layouts(&self, Parameters(LayoutsArgs { count, page }): Parameters<LayoutsArgs>) -> CallToolResult {
        self.run(move |root| {
            let (about, samples) = layouts(root, count, page)?;
            let Some(scene) = samples else { return Ok(text(&about)) };
            let image = render(&scene, Options { dpi: SAMPLE_DPI, area: Area::Trim })?.jpeg(JPEG_QUALITY)?;
            Ok(picture(&about, &image))
        })
        .await
    }

    #[tool(
        description = tr!(
            "開いている作品フォルダに、1ページのひな形を作る。英語の作品は language を en にする。すでに作品\
             があるときは何も変えずに失敗する",
            "Creates a starter project with one page in the project folder. Set language to en for an \
             English comic. Fails without making changes if a project already exists"
        ),
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_project(&self, Parameters(args): Parameters<CreateProjectArgs>) -> CallToolResult {
        self.run(move |root| {
            starter::create(root, args.title.as_deref(), args.language.unwrap_or_else(locale::language))?;
            Ok(text(&json!({ "created": root.display().to_string(), "pages": Project::open(root)?.page_numbers()? })))
        })
        .await
    }

    #[tool(
        description = tr!(
            "ページを1つ足し、計算後の位置と検査結果を返す。source に原稿の全文を書けば、1回で組める（コマ割り\
             は get_layouts で候補を見て決める）。今あるページは書き換えない",
            "Adds a new page and returns its computed layout and check results. Pass a full TOML \
             manuscript in source to create and lay out the page in one call (browse get_layouts first to \
             choose the layout). Never overwrites existing pages"
        ),
        annotations(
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
        description = tr!(
            "ページを to の位置へ動かし、間のページの番号をずらす。番号が変わったページ（renumbered）と、並び\
             の版（version）を返す。戻すときは undo の target に \"pages\"、version にこの版を渡す",
            "Moves a page to position to and renumbers intermediate pages. Returns renumbered pages \
             (renumbered) and the page-order version (version). Undo with undo (target: \"pages\", \
             version)"
        ),
        annotations(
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
        description = tr!(
            "ページを1つ消し、続きの番号を詰める。番号が変わったページ（renumbered）と、並びの版（version）を\
             返す。戻すときは undo の target に \"pages\"、version にこの版を渡す",
            "Removes a page and renumbers following pages. Returns renumbered pages (renumbered) and the \
             page-order version (version). Undo with undo (target: \"pages\", version)"
        ),
        annotations(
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
        description = tr!(
            "作品全体の設定（komagumi.toml）のソース（source）、版、利用可能なスタイル一覧、ページ一覧を返す",
            "Returns komagumi.toml source, its version, available styles, and the list of pages"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_book(&self) -> CallToolResult {
        self.run(|root| Ok(text(&work::book_view(root, &work::read_book(root)?)))).await
    }

    #[tool(
        description = tr!(
            "作品全体の設定（作品名・判型・余白・スタイル）を編集する。全ページに影響するため、全ページの検査\
             結果（check）も返す。いずれかのページが読み込めなくなる変更は拒否する",
            "Edits project-wide settings (title, page size, margins, styles). Also returns check results \
             for all pages (check), since changes affect the entire project. Refuses edits that would \
             break any page"
        ),
        annotations(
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
        description = tr!(
            "ページの原稿（source）と版（version）、コマとフキダシの計算後の位置（mm）、検査結果を返す",
            "Returns a page's TOML manuscript (source), version, computed panel and balloon positions \
             (mm), and check results"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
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
        description = tr!(
            "ページに編集命令をまとめて適用し、新しい版と計算後の位置、検査結果を返す。1つでも失敗すると何も\
             変わらない。版が違うときは拒否し、今の内容を返す",
            "Applies a batch of edit commands to a page and returns the new version, computed positions, \
             and check results. Rolls back all changes if any command fails. Refuses stale versions and \
             returns the current content"
        ),
        annotations(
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
        description = tr!(
            "ページの原稿の全文を source に置き換え、新しい版と計算後の位置、検査結果を返す。ひな形から組み始\
             めるときや、大きく作り直すときに使う（コマ割りは get_layouts で候補を見て決める）。undo で戻せる。読めない原稿や、版が違うときは拒否し、何も\
             変えない",
            "Replaces a page's entire TOML manuscript with source and returns the new version, computed \
             positions, and check results. Use when starting from a template or rebuilding a page (browse \
             get_layouts first to choose the layout). Reversible with undo. Refuses invalid TOML or stale versions without changing anything"
        ),
        annotations(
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
        description = tr!(
            "全ページ（pages で絞れる）のセリフを、読む順に返す。話の流れや、言葉づかい、表記のゆれを確かめる\
             ときに使う。find に文を渡すと、それを含むものだけを返す",
            "Returns dialogue across all pages (or specified pages) in reading order. Useful for \
             reviewing story flow, character voice, and consistent wording. Pass find to filter for \
             matching lines"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_lines(&self, Parameters(LinesArgs { pages, find, edition }): Parameters<LinesArgs>) -> CallToolResult {
        self.run(move |root| {
            let (project, pages) = work::open(At { root, edition }, pages)?;
            Ok(text(&json!({ "pages": lines::lines(&project, &pages, find.as_deref())? })))
        })
        .await
    }

    #[tool(
        description = tr!(
            "全ページ（pages で絞れる）のセリフの言葉を、まとめて置き換える。人の名前や表記をそろえるときに使\
             う。先に dry_run で確かめるとよい。ページごとに、変えたセリフと新しい版を返す。編集ロック中なの\
             で変えなかったページは locked に入る。undo で、ページごとに戻せる",
            "Batch-replaces dialogue text across all pages (or specified pages) to unify names and \
             spelling. Running with dry_run first is recommended. Returns changed lines and the new \
             version for each modified page; skipped locked pages appear in locked. Undo per page with \
             undo"
        ),
        annotations(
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
        description = tr!(
            "編集の履歴を新しい順に返す（最大50件）。人が直接書き換えた分も入る。current が今の状態、undone \
             は取り消し済み。version を undo の to に渡すと、その状態にできる",
            "Returns up to 50 edit history entries, newest first, including manual edits. current marks \
             the active version and undone marks reverted entries. Pass a version to undo's to parameter \
             to restore it"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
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
        description = tr!(
            "編集を元に戻す。to を省くと1つ前の状態に、to に版を渡すとその状態にする。まとめて適用した編集は、\
             まとめて戻る。取り消した編集（undone）と戻す前の版（previous_version）を返し、to に \
             previous_version を渡せばやり直せる。版が違うときは拒否し、今の内容を返す",
            "Reverts edits. Omit to to undo one step, or pass a version in to to jump to that state. \
             Batch edits are undone together. Returns reverted entries (undone) and the prior version \
             (previous_version; pass it to to to redo). Refuses stale versions and returns the current \
             content"
        ),
        annotations(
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
        description = tr!(
            "原稿を自動検査し、エラーと警告を対象IDおよび修正候補（fixes）付きで返す",
            "Checks the manuscript and returns errors and warnings with target IDs and suggested fixes \
             (fixes)"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn check(&self, Parameters(CheckArgs { pages, print, edition }): Parameters<CheckArgs>) -> CallToolResult {
        self.run(move |root| Ok(text(&serde_json::to_value(work::check(At { root, edition }, pages, print)?)?))).await
    }

    #[tool(
        description = tr!(
            "ページを描画して画像で返す（ファイルには保存しない）。panel で特定コマを拡大でき、ids でID、\
             grid で at のグリッド、art で絵がまだないコマに描く内容を重ねて表示できる",
            "Renders a page and returns it as an image without writing to disk. Use panel to zoom into \
             one panel, ids to overlay IDs, grid to overlay the coordinate grid for at, and art to show \
             descriptions in panels that have no image yet"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn render_page(&self, Parameters(args): Parameters<RenderArgs>) -> CallToolResult {
        self.run(move |root| {
            let RenderArgs { page, panel, ids, grid, safe, art, edition } = args;
            let project = Project::open_as(root, edition)?;
            let source = project.page_source(page)?;
            let a = arrange(&project, &project.parse_page(page, &source)?)?;
            let shown = match &panel {
                Some(id) => a.area_of(id)?,
                None => [0.0, 0.0, a.size[0], a.size[1]],
            };
            let long = (shown[2] - shown[0]).max(shown[3] - shown[1]);
            let dpi = (LONG_SIDE / long * 25.4).min(MAX_DPI);
            let scene = scene(a, Guides { ids, grid, safe, art })?;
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
        description = tr!(
            "全ページ（pages で絞れる）を見開きの形に並べた1枚の画像を返す。ファイルには保存しない。ページを\
             またいだ流れ、コマ割りの変化、めくりを確かめるときに使う。文字や細かい所は render_page で見る",
            "Renders all pages (or specified pages) as spreads in a single image without writing to disk. \
             Use to review cross-page flow, layout variety, and page turns. Use render_page for text and \
             fine detail"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn render_overview(&self, Parameters(args): Parameters<OverviewArgs>) -> CallToolResult {
        self.run(move |root| {
            let fit = |[w, h]: [f32; 2]| (LONG_SIDE / w.max(h) * 25.4).min(MAX_DPI);
            let OverviewArgs { pages, first_side, art, edition } = args;
            let guides = Guides { art, ..Guides::default() };
            let done = work::overview(At { root, edition }, pages, first_side, guides, fit)?;
            let mut about = json!({
                "pages": done.pages.iter().map(|p| p.page).collect::<Vec<_>>(),
                "complete": done.pages.iter().all(|p| work::complete(&p.diagnostics)),
            });
            if done.page_width < SMALL_PAGE {
                about["note"] = tr!(
                    "1ページが小さいので、pages で範囲を絞ると見やすくなります",
                    "Pages appear small at this scale. Narrow the range with pages for a closer view"
                )
                .into();
            }
            Ok(picture(&about, &done.image.jpeg(JPEG_QUALITY)?))
        })
        .await
    }

    #[tool(
        description = tr!(
            "必要な絵の一覧を返す（原稿は書き換えない）。絵1枚ごとに、状態（state: waiting＝絵待ち、missing＝\
             ファイルがない・読めない、low-resolution＝解像度不足、ready＝そろっている、unwritten＝描く内容も\
             絵もない）、描く内容（art）、セリフ、縦横比、画素数（pixels。suggested は\
             コマを少し直しても足りるおすすめの大きさ、350dpi と 600dpi は最低限）と、フキダシが重なる範囲（balloons。\
             顔や手を置かない）を返す。範囲は keepout の rect と同じく画像に対する割合 [左, 上, 幅, \
             高さ]。visible と shape は、切れて見えなくなる所があるときだけ入り、その外は見えない。見開きの絵は\
             2コマで1枚とし、綴じ目の位置を fold に入れる。飛び出し画像（cutout）の絵は入らない。画像がある\
             コマでは、今の画像の縦横比（image.aspect）と見えている範囲（image.shown：今の画像に対する割合）も\
             返す。ほかの範囲は、必要な縦横比で描いた画像に対する割合。check には出ないずれは notes に入る（\
             shape-mismatch＝縦横比が大きく違い、幅か高さの半分以上が切れる／below-350dpi＝カラー印刷の目安\
             に足りない。わずかな不足は含めない）。わざとならそのままでよいので、state は変えない",
            "Returns the list of artwork the project needs, without changing anything. Each picture has \
             its state (waiting: described but no image yet; missing: file missing or unreadable; \
             low-resolution; ready; unwritten: no description and no image), description (art), \
             dialogue, aspect ratio, pixel sizes (pixels; the suggested sizes leave room for small panel \
             changes, and the 350 and 600 dpi sizes are minimums), and areas covered by balloons (balloons; keep \
             faces and hands out). Areas are [left, top, width, height] \
             relative to the image, like keepout rect. visible and shape appear only when part of the \
             picture is cut off; anything outside them is hidden. A picture continued across a spread is \
             listed once, with the spine position in fold. Breakout images (cutout) are not included. Panels \
             with an image also include their current aspect ratio (image.aspect) and the part shown \
             (image.shown, relative to the current image; all other areas are relative to a picture drawn \
             at the needed aspect ratio). notes lists mismatches that check does not report \
             (shape-mismatch: the aspect ratio is so far off that more than half the width or height is \
             cut off; below-350dpi: resolution is too low for color printing; tiny shortfalls are ignored). These can be intentional, so they do not \
             affect state"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_art_list(&self, Parameters(ArtArgs { pages, edition }): Parameters<ArtArgs>) -> CallToolResult {
        self.run(move |root| Ok(text(&serde_json::to_value(work::arts(At { root, edition }, pages)?.1)?))).await
    }

    #[tool(
        description = tr!(
            "作品を out/ に書き出す。省略時は1冊のPDF（out/book.pdf）、format に epub で電子書籍（\
             out/book.epub）、png / jpeg / webp / psd でページごとの画像（out/001.png 等）を出力する。psd は\
             レイヤー分けされペイントソフトで加筆可能。印刷所入稿やAmazon KDPペーパーバックの場合は for に提\
             出先プリセットを指定する。英語版（edition: \"en\"）は out/en に出力され、既存の出力ファイルは上\
             書きされる",
            "Exports the project to out/. Defaults to a single PDF (out/book.pdf); set format to epub for \
             an e-book (out/book.epub), or png, jpeg, webp, or psd for per-page images (out/001.png, \
             etc.). psd is layered for touch-ups in paint software. Use for with a recipient preset for \
             print shops or Amazon KDP paperbacks. The English edition (edition: \"en\") writes to out/en. \
             Overwrites existing output files"
        ),
        annotations(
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
                storyboard,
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
            let mut how = if let Some(to) = recipient {
                let more = dpi.is_some() || height.is_some() || color.is_some();
                if more || image.is_some() || format == Output::Epub || bleed || marks || hidden_numbers || lossless {
                    bail!(tr!(
                        "for を指定すると他の出力設定はすべてプリセットで決まります。pages 以外の項目を外すか、for を外してください。何も書き出していません",
                        "The for preset sets all other export options. Remove all options except pages, or omit for. Nothing was exported"
                    ));
                }
                let to = match to {
                    To::PrintMono => Recipient::PrintMono,
                    To::PrintColor => Recipient::PrintColor,
                    To::Kdp => Recipient::Kdp,
                };
                Export::to(to, &out)
            } else if let Some(format) = image {
                if dpi.is_some_and(|dpi| !(10.0..=1200.0).contains(&dpi)) {
                    bail!(tr!(
                        "dpi は 10〜1200 の範囲で指定してください。何も書き出していません",
                        "dpi must be between 10 and 1200. Nothing was exported"
                    ));
                }
                let kind = work::image_kind(format, dpi, lossless, height)?;
                work::printed(Export::new(kind, out), bleed, marks, hidden_numbers, tone)
            } else {
                if dpi.is_some() {
                    bail!(tr!(
                        "dpi は画像形式でのみ指定できます。電子書籍の解像度は height で指定するか、画像にする場合は format に png / jpeg / webp / psd を指定してください",
                        "dpi is only supported for image formats. Use height for e-books, or set format to png, jpeg, webp, or psd for images"
                    ));
                }
                let kind = work::book_kind(format == Output::Epub, lossless, height)?;
                work::printed(Export::new(kind, out), bleed, marks, hidden_numbers, tone)
            };
            how.storyboard = storyboard;
            let kind = how.kind;
            let done = work::export(at, pages, how)?;
            let complete = done.complete();
            let mut files = done.files.iter().map(|f| work::location(root, f));
            let mut result = match kind {
                Kind::Pdf { .. } | Kind::Epub { .. } => files.next().unwrap_or_default(),
                Kind::Pages { .. } => json!({ "files": files.collect::<Vec<_>>() }),
            };
            result["complete"] = complete.into();
            if !done.notes.is_empty() {
                result["notes"] = done.notes.clone().into();
            }
            let awaiting: Vec<_> =
                export::awaiting(&done.pages).iter().map(|(page, panel)| json!({ "page": page, "panel": panel })).collect();
            if !awaiting.is_empty() {
                result["note"] = tr!(
                    "絵がまだないコマ（awaiting_art）を空のまま書き出しました。仕上げるには、絵を image に入れてから書き出し直してください",
                    "Panels still awaiting art (awaiting_art) were exported empty. To finish, set their image and export again"
                ).into();
                result["awaiting_art"] = awaiting.into();
            }
            if !complete {
                result["note"] = tr!(
                    "読めない画像があり、欠けたまま書き出しました。diagnostics を見てください",
                    "Some images could not be read and were omitted from the export. See diagnostics"
                ).into();
            }
            result["pages"] = serde_json::to_value(done.pages.into_iter().map(PageReport::from).collect::<Vec<_>>())?;
            Ok(text(&result))
        })
        .await
    }
}

/// ツールの名前。編集画面にも、AIが何をしているかとして出る
fn title(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "get_format" => tr!("フォーマットを確認", "Read format guide"),
        "get_layouts" => tr!("コマ割りの候補を見る", "Browse layout templates"),
        "create_project" => tr!("作品を作る", "Create project"),
        "create_page" => tr!("ページを足す", "Add page"),
        "move_page" => tr!("ページを動かす", "Move page"),
        "remove_page" => tr!("ページを消す", "Remove page"),
        "get_book" => tr!("作品設定を取得", "Read project settings"),
        "apply_book_edits" => tr!("作品設定を編集", "Edit project settings"),
        "get_page" => tr!("ページを読む", "Read page"),
        "apply_edits" => tr!("ページを編集する", "Edit page"),
        "replace_page" => tr!("ページを書き直す", "Rewrite page"),
        "get_lines" => tr!("セリフを読む", "Read dialogue"),
        "replace_text" => tr!("セリフを置き換える", "Replace dialogue text"),
        "get_history" => tr!("履歴を見る", "Read history"),
        "undo" => tr!("元に戻す", "Undo"),
        "check" => tr!("自動検査を実行", "Run check"),
        "render_page" => tr!("ページを描画", "Render page"),
        "render_overview" => tr!("全ページを並べて見る", "View spread overview"),
        "get_art_list" => tr!("必要な絵を一覧する", "List artwork needed"),
        "export" => tr!("書き出しを実行", "Export"),
        _ => return None,
    })
}

/// ツールの一覧。`#[tool]` には決まった文しか書けない名前を、今の言葉で入れる
fn tools() -> ToolRouter<Server> {
    let mut router = Server::tool_router();
    for (name, route) in &mut router.map {
        if let Some(about) = &mut route.attr.annotations {
            about.title = title(name).map(Into::into);
        }
    }
    router
}

#[tool_handler(router = tools())]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_resources().build())
            .with_server_info(Implementation::new("komagumi", env!("CARGO_PKG_VERSION")))
            .with_instructions(instructions())
    }

    /// 引数の書き間違いは、通信のエラーではなくツールの結果として返す。AIが読んで直せるようにするため
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let router = tools();
        let tool = router.get(&request.name);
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
        // 引数の書き間違いは、ライブラリが英語の決まった文にするので、何も変えていないことも書き足す
        let Ok(CallToolResponse::Complete(done)) = &result else { return result };
        let said = done.content.first().and_then(|c| c.as_text()).map(|t| t.text.as_str());
        let wrong = said.filter(|_| done.is_error == Some(true)).and_then(|t| t.strip_prefix(UNREADABLE));
        match wrong {
            Some(reason) => Ok(failure(trf!(
                "引数が正しくありません: {}。何も変えていません",
                "Invalid arguments: {}. Nothing was changed",
                reason.trim()
            ))
            .into()),
            None => result,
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
                tr!("原稿フォーマット解説", "Manuscript format guide"),
                tr!(
                    "原稿（TOML）の記述方法、自動検査のルール、編集コマンド",
                    "TOML manuscript syntax, check rules, and edit commands"
                ),
                "text/markdown",
            ),
            resource(
                PAGE_SCHEMA_URI,
                "page-schema",
                tr!("ページのJSON Schema", "Page JSON Schema"),
                tr!("pages/NNN.toml の項目と型", "Keys and types for pages/NNN.toml"),
                SCHEMA_MIME,
            ),
            resource(
                BOOK_SCHEMA_URI,
                "book-schema",
                tr!("設定のJSON Schema", "Settings JSON Schema"),
                tr!("komagumi.toml の項目と型", "Keys and types for komagumi.toml"),
                SCHEMA_MIME,
            ),
        ]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let (body, mime) = match request.uri.as_str() {
            FORMAT_URI => (format_guide().to_string(), "text/markdown"),
            PAGE_SCHEMA_URI => (schema::page().to_value().to_string(), SCHEMA_MIME),
            BOOK_SCHEMA_URI => (schema::book().to_value().to_string(), SCHEMA_MIME),
            uri => return Err(ErrorData::resource_not_found(trf!("{uri} はありません", "{uri} not found"), None)),
        };
        Ok(ReadResourceResult::new(vec![ResourceContents::text(body, request.uri).with_mime_type(mime)]).into())
    }
}
