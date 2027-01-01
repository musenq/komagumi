# komagumi

[日本語](README.md)

A comic and manga typesetting tool where AI and people work on the same manuscript files. Bring your artwork and dialogue, and you can lay out the panels, place the balloons, and set the text with commands or through an AI, then fine-tune the pages in an editor with a graphical interface. It supports both English comics and Japanese manga with vertical text.

![Sample page](examples/sample/preview.png)

Manuscripts are simple [TOML files](examples/sample/pages/001.toml). AI clients such as Claude Code, Codex, and Antigravity can edit and draw them directly, and adjust the layout while looking at the result.

If this is your first time, see the [manual](docs/manual.en.md). It walks you through installing komagumi, making your first page, working with an AI, and exporting.

The editor, commands, messages, and documents are in English and Japanese. The language follows your OS, and you can change it in the editor or with the environment variable `KOMAGUMI_LANG` (`en` or `ja`).

## Installation

### Use it from an AI client (npx)

If you have [Node.js](https://nodejs.org/) (18 or later), add komagumi to your client with one of these commands. You do not need to install it first.

```sh
# Claude Code (run in the project folder)
claude mcp add komagumi -- npx -y komagumi@latest mcp

# Codex
codex mcp add komagumi -- npx -y komagumi@latest mcp

# Antigravity (set the path of the project folder)
agy mcp add komagumi -- npx -y komagumi@latest -p /path/to/my-comic mcp
```

For more, such as using a settings file, see ["Connect the MCP server" in the manual](docs/manual.en.md#connect-the-mcp-server).

### Install the command (npm)

```sh
npm install -g komagumi
```

The npm version contains only the `komagumi` command and the MCP server (Windows x64, macOS, and Linux x64), not the editor.

### Use the editor, or install without Node.js

Download the files for Windows, macOS, or Linux from [Releases](https://github.com/musenq/komagumi/releases). The steps are in ["Installation" in the manual](docs/manual.en.md#2-installation).

### Build from source

You need [Rust](https://rustup.rs/). On Windows, you also need the C++ build tools of Visual Studio (rustup guides you through installing them).

```sh
cargo install --path crates/komagumi-cli      # the komagumi command
cargo install --path crates/komagumi-editor   # the editor
```

## Basic use

```sh
komagumi new my-comic --language en          # create a project folder for a comic in English
komagumi -p my-comic render                  # export all pages as images in out/
komagumi -p my-comic export                  # export all pages as one PDF
komagumi -p my-comic export --format epub    # export a fixed-layout e-book (EPUB)
komagumi -p my-comic export --for kdp        # export a PDF for an Amazon KDP paperback
komagumi -p my-comic export --for print-mono # export PSD files for a printer (600 dpi, with bleed area)
komagumi -p my-comic overview                # export one image with all pages laid out as spreads
komagumi -p my-comic check                   # find cut-off text and other problems (--json for AI)
komagumi -p my-comic show 1                  # show the calculated positions on a page
komagumi -p my-comic apply 1 edits.json      # apply edit commands (JSON) at once
komagumi -p my-comic undo                    # undo an edit (redo does it again, history lists the edits)
komagumi -p my-comic add                     # add a page
komagumi -p my-comic move 5 2                # move page 5 to page 2 (remove 3 removes page 3)
komagumi format                              # show the guide to the manuscript format
komagumi schema page                         # print the JSON Schema of the format (for completion in text editors)
```

To check a layout, enlarge one panel with `render 1 --panel p2`, or overlay the IDs of panels and balloons with `render 1 --ids`.

To draw the sample project (a manga in Japanese), run `komagumi -p examples/sample render`.

To edit your pages with the mouse, open them in the editor with `komagumi-editor my-comic`. See ["Edit in the editor" in the manual](docs/manual.en.md#5-edit-in-the-editor).

Every key of the manuscript format is described in [format.en.md](crates/komagumi-core/src/format.en.md).

## Working with AI clients (MCP)

`komagumi mcp` runs as an MCP server on standard input and output (stdio). To use an installed `komagumi`, add it like this (for Codex, replace `claude` with `codex`; for Antigravity, with `agy`).

```sh
claude mcp add komagumi -- komagumi -p /path/to/my-comic mcp
```

In a settings file (JSON), write the following. On Windows, double the backslashes in the path, as in `C:\\Users\\…`.

```json
{
  "mcpServers": {
    "komagumi": {
      "command": "komagumi",
      "args": ["-p", "/path/to/my-comic", "mcp"]
    }
  }
}
```

To run it from npm without installing it, use `npx -y komagumi@latest` instead of `komagumi`. Without `-p`, Claude Code and Codex work on the folder that is open. For Antigravity, always set the project folder with `-p`.

Then just say, for example, "make panel 3 on page 1 bigger", and the layout is adjusted. komagumi reads and writes only inside the project folder you set (the one exception is font files: a path outside the folder works if you write it in `komagumi.toml` yourself).

## Features

- **Panel layout**: rows and ratios, slanted frames, bleeds, free polygons, tall panels across rows, and images that continue across a spread
- **Images**: point of focus (`focus`), magnification (`zoom`), mirroring, and breakout images that cross the frame (transparent PNG / WebP)
- **Balloons**: seven kinds (ellipse, burst, cloud, wavy, flash, box, and text only). They take the size of the text, and can be connected or clipped to the panel
- **English and Japanese typesetting**: for English, horizontal text, left-to-right pages, comic fonts, all capitals, and line breaks that fit the shape of the balloon. For Japanese, vertical text, ruby (furigana), line breaks between phrases, and separate fonts for kanji and kana. Text can have outlines and shadows, and a Japanese project can hold an English edition too
- **Export**: PNG, JPEG, WebP, PDF (with embedded fonts), fixed-layout EPUB, and PSD with layers or flattened. For print, bleed area, crop marks, hidden page numbers, grayscale, and 1-bit black and white with halftone (opening the PSD files in paint software and the EPUB files in reader apps has not been tested)
- **Overview and automatic check**: `overview` shows all pages as spreads, and `check` finds cut-off text, overlaps, covered faces, low-resolution images, and more, with suggested fixes
- **Editing and history**: edits keep the comments and order of the TOML files, a version check keeps people and AI from overwriting each other, page edits, settings, and page order can all be undone and redone, and finished pages can be locked
- **Font check**: `fonts.lock` records the fonts in use, so that differences between PCs or changed files are found
- **MCP server**: AI clients can manage pages, edit, check, preview, and export
- **Editor (`komagumi-editor`)**: edit dialogue, drag balloons, tails, images, and panel borders, split panels, use layout templates, list all dialogue, import scripts, and edit settings and styles. Changes made by an AI appear right away

## Crates

| Crate | Purpose |
| --- | --- |
| `komagumi-core` | Reads and edits manuscripts, lays out panels and text, and runs the check (makes a `Scene` that does not depend on how it is drawn) |
| `komagumi-render` | Turns a `Scene` into PNG, JPEG, WebP, PDF, PSD, and EPUB |
| `komagumi-cli` | The `komagumi` command and the MCP server |
| `komagumi-editor` | The editor |

The [design](docs/design.md) and the [roadmap](docs/roadmap.md) are in Japanese. Issues are welcome in English or Japanese.

Run the tests with `cargo test`. They compare the sample pages with reference images. If you change the look on purpose, run them with `UPDATE_GOLDEN=1` to update the reference images.

## License

The source code is licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

The built-in fonts are provided under the [SIL Open Font License 1.1](crates/komagumi-core/fonts).

- [Shippori Antique](https://github.com/fontdasu/ShipporiAntique)
- [Zen Kaku Gothic New](https://github.com/googlefonts/zen-kakugothic)
- [Comic Neue](https://github.com/crozynski/comicneue)
- [Bangers](https://github.com/googlefonts/bangers)

Japanese line breaking uses the trained model of [BudouX](https://github.com/google/budoux) ([Apache-2.0](crates/komagumi-core/src/phrase/README.md)).
