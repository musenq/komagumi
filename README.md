![komagumi](assets/banner.png)

# komagumi

[English](README.en.md)

AIと人が同じ原稿ファイルを扱えるマンガ組版ツールです。イラストとセリフを用意すれば、コマ割り・フキダシ配置・縦書き写植までをコマンドやAIから仕上げられ、専用のGUIエディタで微調整できます。

![見本ページ](examples/sample/preview.png)

原稿はシンプルな[TOMLファイル](examples/sample/pages/001.toml)で管理します。Claude Code・Codex・AntigravityなどのAIクライアントから直接編集・描画でき、出力画像を確認しながらレイアウトを調整できます。

初めて使う方は[マニュアル](docs/manual.md)をご覧ください。インストールから最初の1ページの作成、AI連携、書き出しまでを順に解説しています。

## インストール

### AIクライアントから使う（npx）

[Node.js](https://nodejs.org/)（18以降）があれば、事前にインストールしなくても、お使いのクライアントに次のコマンドで登録できます。

```sh
# Claude Code（作品フォルダで実行）
claude mcp add komagumi -- npx -y komagumi@latest mcp

# Codex
codex mcp add komagumi -- npx -y komagumi@latest mcp

# Antigravity（作品フォルダのパスを指定）
agy mcp add komagumi -- npx -y komagumi@latest -p /path/to/my-manga mcp
```

設定ファイルで登録する方法など、詳しくは[マニュアルの「MCPサーバーを接続する」](docs/manual.md#mcpサーバーを接続する)を参照してください。

### コマンドとしてインストールする（npm）

```sh
npm install -g komagumi
```

npm版に含まれるのは `komagumi` コマンドとMCPサーバーのみです（Windows x64・macOS・Linux x64対応）。GUIエディタは含まれません。

### GUIエディタを使う／Node.jsを使わない場合

[Releases](https://github.com/musenq/komagumi/releases)からWindows・macOS・Linux向けのバイナリをダウンロードできます。手順は[マニュアルのインストール手順](docs/manual.md#2-インストール)を参照してください。

### ソースからビルドする

[Rust](https://rustup.rs/)が必要です。WindowsではVisual StudioのC++ビルドツールも必要になります（rustupの案内に従ってインストールできます）。

```sh
cargo install --path crates/komagumi-cli      # komagumi コマンド
cargo install --path crates/komagumi-editor   # GUIエディタ
```

## 基本的な使い方

```sh
komagumi new my-manga                       # 新しい作品フォルダを作成
komagumi -p my-manga render                 # 全ページを out/ に画像として書き出し
komagumi -p my-manga export --for print-mono # 印刷所入稿用PSDを書き出し（600dpi・塗り足し込み）
komagumi -p my-manga export                 # 全ページを1冊のPDFに書き出し
komagumi -p my-manga export --format epub   # 固定レイアウト電子書籍（EPUB）を書き出し
komagumi -p my-manga overview               # 全ページを見開き一覧画像として書き出し
komagumi -p my-manga check                  # 文字はみ出し等を自動検査（--json でAI向け出力）
komagumi -p my-manga show 1                 # 計算後のレイアウト座標を表示
komagumi -p my-manga apply 1 edits.json     # 編集コマンド（JSON）を一括適用
komagumi -p my-manga undo                   # 編集を元に戻す（redo でやり直し、history で履歴表示）
komagumi -p my-manga add                    # ページを追加
komagumi -p my-manga move 5 2               # 5ページ目を2ページ目に移動（削除は remove 3）
komagumi format                             # 原稿フォーマットの解説を表示
komagumi schema page                        # 原稿フォーマットのJSON Schemaを出力（エディタ補完用）
```

レイアウト確認用として、`render 1 --panel p2` で特定コマを拡大描画したり、`render 1 --ids` でコマ・フキダシのIDを重ねて表示したりできます。

付属のサンプル「メロンパンと傘」を描画するには `komagumi -p examples/sample render` を実行します。`--edition en` を付けると英語版を描画します。

作成したページをマウスで編集するには、`komagumi-editor my-manga` でエディタを起動します。操作方法は[マニュアルの「エディタで編集する」](docs/manual.md#5-エディタで編集する)を参照してください。

原稿フォーマットの全項目は[format.md](crates/komagumi-core/src/format.md)にまとめています。

## AIクライアントとの連携（MCP）

`komagumi mcp` は標準入出力（stdio）ベースのMCPサーバーとして動作します。インストール済みの `komagumi` を使う場合は次のように登録します（Codexでは `claude` を `codex` に、Antigravityでは `agy` に置き換えてください）。

```sh
claude mcp add komagumi -- komagumi -p /path/to/my-manga mcp
```

設定ファイル（JSON）で登録する場合は次のように記述します。Windowsのパスは `C:\\Users\\…` のようにバックスラッシュを二重にしてください。

```json
{
  "mcpServers": {
    "komagumi": {
      "command": "komagumi",
      "args": ["-p", "/path/to/my-manga", "mcp"]
    }
  }
}
```

事前にインストールせずnpmから実行する場合は、`komagumi` の代わりに `npx -y komagumi@latest` を指定します。`-p` を省略すると、Claude CodeとCodexでは開いているフォルダが対象になります。Antigravityでは必ず `-p` で作品フォルダを指定してください。

登録すると、「1ページ目の3コマ目をもっと大きくして」のように指示するだけでレイアウトを調整できます。komagumiが読み書きするのは指定した作品フォルダ内のみです（フォントファイルに限り、`komagumi.toml` に直接記述すれば外部パスも利用できます）。

## 主な機能

- **コマ割り**：段と比率によるレイアウト、斜め枠線、断ち切り、自由多角形（ポリゴン）コマ、段またぎ縦長コマ、見開き連結に対応
- **画像配置**：注目点（`focus`）、拡大率（`zoom`）、左右反転、コマ枠外への飛び出し画像（透過PNG/WebP）
- **フキダシ**：楕円・トゲ・雲・ゆれ・フラッシュ・四角・文字のみの7種類。文字量に応じた自動サイズ調整、フキダシ連結、コマ枠内クリップに対応
- **日本語・英語の組版**：縦書き・縦中横・ルビ・文節単位の自動改行（禁則処理付き）・漢字／かな混植・白フチや影の装飾。英語作品（横書き・左開き・アメコミ用フォント・オールキャップス・フキダシ形状に合わせた自動折り返し）および日本語作品の英語版管理にも対応
- **書き出し**：PNG・JPEG・WebP・PDF（フォント埋め込み）・固定レイアウトEPUB・レイヤー分けPSD／レイヤー統合PSD。印刷所入稿向けの塗り足し・トンボ・隠しノンブル・グレースケール・モノクロ2値（網点化）にも対応（※PSDのペイントソフト読み込みおよびEPUBのリーダー表示は未確認）
- **見開き一覧・自動検査**：全ページを見開きで俯瞰する `overview`、文字はみ出し・重なり・保護領域の干渉・解像度不足などを修正候補付きで検出する `check`
- **編集と履歴管理**：コメントや並び順を保ったTOML編集、楽観ロックによる上書き事故防止、ページ編集・設定変更・ページ構成変更の履歴管理（Undo/Redo）、完成ページの編集ロック
- **フォント整合性チェック**：`fonts.lock` で使用フォントを記録し、環境差やファイル変更を検出
- **MCPサーバー**：AIクライアントからページ操作・編集・検査・プレビュー描画・書き出しまで実行可能
- **GUIエディタ（`komagumi-editor`）**：セリフ編集、フキダシ・しっぽ・画像・コマ境界のドラッグ調整、コマ分割・テンプレート適用、セリフ一覧・台本流し込み、作品設定・スタイル編集。AIによる変更もリアルタイムに反映

## クレート構成

| crate | 役割 |
| --- | --- |
| `komagumi-core` | 原稿の読み込み・編集、コマ割り、組版、自動検査（描画非依存の `Scene` を生成） |
| `komagumi-render` | `Scene` からPNG・JPEG・WebP・PDF・PSD・EPUBへ書き出し |
| `komagumi-cli` | `komagumi` CLIコマンドおよびMCPサーバー |
| `komagumi-editor` | GUIエディタ |

設計の詳細は[docs/design.md](docs/design.md)、開発状況と今後の予定は[docs/roadmap.md](docs/roadmap.md)を参照してください。

テストは `cargo test` で実行できます。サンプルページの出力を基準画像（ゴールデン画像）と比較して検証します。見た目を意図的に変更した場合は、`UPDATE_GOLDEN=1` を付けてテストを実行すると基準画像を更新できます。

## ライセンス

ソースコードは[MIT](LICENSE-MIT)と[Apache-2.0](LICENSE-APACHE)のデュアルライセンスです。

見本「メロンパンと傘」の絵（マニュアルの画像を含みます）は対象外で、見本としての利用に限ります。詳しくは[見本の絵の利用条件](examples/sample/LICENSE.md)を参照してください。

内蔵フォントは[SIL Open Font License 1.1](crates/komagumi-core/fonts)で提供されています。

- [しっぽりアンチック](https://github.com/fontdasu/ShipporiAntique)
- [Zen角ゴシック New](https://github.com/googlefonts/zen-kakugothic)
- [Comic Neue](https://github.com/crozynski/comicneue)
- [Bangers](https://github.com/googlefonts/bangers)

日本語の自動改行には[BudouX](https://github.com/google/budoux)の学習済みモデル（[Apache-2.0](crates/komagumi-core/src/phrase/README.md)）を使用しています。
