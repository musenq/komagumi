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

A comic and manga typesetting tool built for both humans and AI to work on the same manuscript files. Bring your artwork and dialogue to lay out panels, place balloons, typeset text, and export PDF, EPUB, and PSD files via CLI or AI. Supports both English comics and Japanese vertical-text manga. Output defaults to English unless your OS is set to Japanese (override with `KOMAGUMI_LANG=en` or `ja`).

![Sample page](https://raw.githubusercontent.com/musenq/komagumi/main/examples/sample/preview-en.png)

This package includes the `komagumi` CLI and MCP server for Windows (x64), macOS, and Linux (x64). For the GUI editor, download prebuilt binaries from [GitHub Releases](https://github.com/musenq/komagumi/releases).

### Use with an AI client

```sh
# Claude Code (run inside your project folder)
claude mcp add komagumi -- npx -y komagumi@latest mcp

# Codex
codex mcp add komagumi -- npx -y komagumi@latest mcp

# Antigravity (specify the project folder path)
agy mcp add komagumi -- npx -y komagumi@latest -p /path/to/my-comic mcp
```

Claude Code and Codex target the currently open folder. To target a different folder, pass `-p <project folder>` before `mcp` (always required for Antigravity). You can also start in an empty folder and ask the AI to create a new project.

### Use as a CLI

```sh
npm install -g komagumi
komagumi new my-comic --language en  # create a new English comic project
komagumi -p my-comic render          # render all pages as images in out/
komagumi --help
```

See the [manual](https://github.com/musenq/komagumi/blob/main/docs/manual.en.md) for full documentation, and report issues on [GitHub Issues](https://github.com/musenq/komagumi/issues).

Dual-licensed under MIT or Apache-2.0, at your option. Built-in fonts are licensed under the SIL Open Font License 1.1. Third-party license notices are included in the `licenses/` directory of each platform package (e.g., `@musenq/komagumi-win32-x64`).
