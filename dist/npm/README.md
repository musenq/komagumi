# komagumi

[English](#english)

AIと人が同じ原稿ファイルを扱えるマンガ組版ツールです。イラストとセリフを用意すれば、コマ割り・フキダシ配置・縦書き写植からPDF・EPUB・PSDの書き出しまでをコマンドやAIから行えます。

![見本ページ](https://raw.githubusercontent.com/musenq/komagumi/main/examples/sample/preview.png)

このパッケージには `komagumi` コマンドとMCPサーバーが含まれます（対応OS：Windows x64・macOS・Linux x64）。マウス操作で編集できるGUIエディタは、[GitHub Releases](https://github.com/musenq/komagumi/releases)からダウンロードできます。

## AIクライアントから使う

お使いのクライアントに合わせて、次のコマンドを実行してください。

```sh
# Claude Code（作品フォルダで実行）
claude mcp add komagumi -- npx -y komagumi@latest mcp

# Codex
codex mcp add komagumi -- npx -y komagumi@latest mcp

# Antigravity（作品フォルダのパスを指定）
agy mcp add komagumi -- npx -y komagumi@latest -p /path/to/my-manga mcp
```

Claude CodeとCodexでは開いているフォルダが対象になります。別のフォルダを指定したい場合は `mcp` の前に `-p <作品フォルダ>` を付けてください（Antigravityでは `-p` の指定が必須です）。空のフォルダで始めて、AIに「新しい作品を作って」と依頼することもできます。

## コマンドとして使う

```sh
npm install -g komagumi
komagumi new my-manga        # 新しい作品フォルダを作成
komagumi -p my-manga render  # 全ページを out/ に画像として書き出し
komagumi --help
```

詳しい使い方は[マニュアル](https://github.com/musenq/komagumi/blob/main/docs/manual.md)をご覧ください。不具合の報告は[Issues](https://github.com/musenq/komagumi/issues)で受け付けています。

## ライセンス

MITとApache-2.0のデュアルライセンスです。内蔵フォントはSIL Open Font License 1.1です。依存ライブラリのライセンス表記は、各OS向けパッケージ（`@musenq/komagumi-win32-x64` など）の `licenses/` に収録しています。

## English

A comic and manga typesetting tool where AI and people work on the same manuscript files. Bring your artwork and dialogue, and you can lay out the panels, place the balloons, set the text, and export PDF, EPUB, and PSD files with commands or through an AI. It supports both English comics and Japanese manga with vertical text. Messages are in English unless your OS is set to Japanese (set `KOMAGUMI_LANG` to `en` or `ja` to choose).

This package contains the `komagumi` command and the MCP server (Windows x64, macOS, and Linux x64). An editor for working with the mouse is available from [GitHub Releases](https://github.com/musenq/komagumi/releases).

### Use it from an AI client

```sh
# Claude Code (run in the project folder)
claude mcp add komagumi -- npx -y komagumi@latest mcp

# Codex
codex mcp add komagumi -- npx -y komagumi@latest mcp

# Antigravity (set the path of the project folder)
agy mcp add komagumi -- npx -y komagumi@latest -p /path/to/my-comic mcp
```

Claude Code and Codex work on the folder that is open. To use another folder, add `-p <project folder>` before `mcp` (always needed for Antigravity). You can also start in an empty folder and ask the AI to create a new project.

### Use it as a command

```sh
npm install -g komagumi
komagumi new my-comic --language en  # create a project folder for a comic in English
komagumi -p my-comic render          # export all pages as images in out/
komagumi --help
```

See the [manual](https://github.com/musenq/komagumi/blob/main/docs/manual.en.md) for details, and report problems in [Issues](https://github.com/musenq/komagumi/issues).

Licensed under either MIT or Apache-2.0, at your option. The built-in fonts are under the SIL Open Font License 1.1. License notices of the libraries are in `licenses/` of the package for each OS (such as `@musenq/komagumi-win32-x64`).
