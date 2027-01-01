![komagumi](assets/banner-en.png)

# komagumi

[日本語](README.md)

A comic and manga typesetting tool built for both humans and AI to work on the same manuscript files. Bring your artwork and dialogue to lay out panels, place balloons, and typeset text via CLI or AI, then fine-tune pages in the dedicated GUI editor. Supports both English comics and Japanese vertical-text manga.

![Sample page](examples/sample/preview-en.png)

Manuscripts are stored as clean [TOML files](examples/sample/pages/001.toml). AI clients like Claude Code, Codex, and Antigravity can edit manuscripts, render previews, and adjust layouts while inspecting the output.

New to komagumi? Start with the [manual](docs/manual.en.md) for a step-by-step guide covering installation, creating your first page, working with AI, and exporting.

The editor, CLI, messages, and documentation are available in both English and Japanese. The interface defaults to your OS language and can be switched in the editor or via the `KOMAGUMI_LANG` environment variable (`en` or `ja`).

## Installation

### Quick start with an AI client (npx)

With [Node.js](https://nodejs.org/) 18 or later, you can register komagumi directly with your AI client, with no prior installation required:

```sh
# Claude Code (run inside your project folder)
claude mcp add komagumi -- npx -y komagumi@latest mcp

# Codex
codex mcp add komagumi -- npx -y komagumi@latest mcp

# Antigravity (specify the project folder path)
agy mcp add komagumi -- npx -y komagumi@latest -p /path/to/my-comic mcp
```

For config file setup and more details, see ["Connect the MCP server" in the manual](docs/manual.en.md#connect-the-mcp-server).

### Install the CLI (npm)

```sh
npm install -g komagumi
```

The npm package includes the `komagumi` CLI and MCP server for Windows (x64), macOS, and Linux (x64). It does not include the GUI editor.

### Download binaries (includes GUI editor)

If you want the GUI editor or prefer not to use Node.js, download prebuilt binaries for Windows, macOS, or Linux from [Releases](https://github.com/musenq/komagumi/releases). See ["Installation" in the manual](docs/manual.en.md#2-installation) for setup instructions.

### Build from source

Requires [Rust](https://rustup.rs/). On Windows, you also need the Visual Studio C++ build tools (`rustup` will guide you through installing them).

```sh
cargo install --path crates/komagumi-cli      # komagumi CLI
cargo install --path crates/komagumi-editor   # GUI editor
```

## Basic usage

```sh
komagumi new my-comic --language en          # create a new English comic project
komagumi -p my-comic render                  # render all pages as images in out/
komagumi -p my-comic export                  # export all pages as a single PDF
komagumi -p my-comic export --format epub    # export a fixed-layout e-book (EPUB)
komagumi -p my-comic export --for kdp        # export a PDF for Amazon KDP paperback
komagumi -p my-comic export --for print-mono # export print-ready PSDs (600 dpi, with bleed area)
komagumi -p my-comic overview                # export a spread overview image of all pages
komagumi -p my-comic check                   # check for cut-off text and layout issues (--json for AI)
komagumi -p my-comic show 1                  # print calculated layout coordinates for page 1
komagumi -p my-comic apply 1 edits.json      # apply batch edit commands (JSON)
komagumi -p my-comic undo                    # undo the last edit (use redo to reapply, history to list)
komagumi -p my-comic add                     # add a new page
komagumi -p my-comic move 5 2                # move page 5 to page 2 (use remove 3 to delete page 3)
komagumi format                              # print the manuscript format guide
komagumi schema page                         # output the JSON Schema for editor autocompletion
```

To inspect layouts, zoom into a single panel with `render 1 --panel p2`, or overlay panel and balloon IDs with `render 1 --ids`.

To render the bundled sample (a Japanese manga with an English edition), run `komagumi -p examples/sample --edition en render`. Leave out `--edition en` for the Japanese original.

To edit pages visually with a mouse, launch the GUI editor with `komagumi-editor my-comic`. See ["Edit in the editor" in the manual](docs/manual.en.md#5-edit-in-the-editor).

See [format.en.md](crates/komagumi-core/src/format.en.md) for the complete manuscript format reference.

## Working with AI clients (MCP)

`komagumi mcp` runs as a stdio-based MCP server. To register an installed `komagumi` binary, run the following (replace `claude` with `codex` for Codex, or `agy` for Antigravity):

```sh
claude mcp add komagumi -- komagumi -p /path/to/my-comic mcp
```

For clients configured via JSON, add the following to your config file. On Windows, escape backslashes in paths (e.g., `C:\\Users\\...`).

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

To run via npm without installing globally, replace `komagumi` with `npx -y komagumi@latest`. When `-p` is omitted, Claude Code and Codex target the currently open folder. For Antigravity, always pass `-p` with your project folder.

Once connected, you can give instructions like "Make panel 3 on page 1 bigger" to adjust layouts directly. komagumi only reads and writes files inside the specified project folder (the only exception is external font paths explicitly written in `komagumi.toml`).

## Features

- **Panel layout**: row-and-ratio layouts, slanted frames, bleeds, free polygons, tall panels spanning multiple rows, and images continuing across a spread
- **Image placement**: focal points (`focus`), magnification (`zoom`), mirroring, and breakout images crossing panel frames (transparent PNG / WebP)
- **Balloons**: seven shapes (ellipse, burst, cloud, wavy, flash, box, and text only), auto-sized to fit text, with balloon connections and panel clipping
- **English and Japanese typesetting**: English comics with horizontal text, left-to-right pages, comic fonts, all caps, and balloon-shaped line wrapping; Japanese manga with vertical text, ruby (furigana), phrase-aware line breaking, and mixed kanji/kana fonts. Supports text outlines, shadows, and managing an English edition alongside a Japanese project
- **Export**: PNG, JPEG, WebP, PDF (with embedded fonts), fixed-layout EPUB, and layered or flattened PSD. Print-ready options include bleed area, crop marks, hidden page numbers, grayscale, and 1-bit black and white with halftoning *(PSD import in paint apps and EPUB rendering in reader apps have not been tested yet)*
- **Overview and automated checks**: `overview` renders all pages as spreads; `check` detects cut-off text, overlaps, covered faces, low-resolution images, and more, returning suggested fixes
- **Safe editing and history**: preserves comments and key order in TOML files, prevents human/AI overwrite conflicts with version checks, tracks undo/redo history for page edits, settings, and page order, and supports locking finished pages
- **Font integrity checks**: `fonts.lock` tracks used fonts to catch missing or modified files across machines
- **MCP server**: lets AI clients manage pages, edit manuscripts, run checks, preview renders, and export
- **GUI editor (`komagumi-editor`)**: edit dialogue, drag balloons, tails, images, and panel borders, split panels, apply layout templates, view and search all dialogue, import scripts, and customize settings and styles. AI edits appear in real time

## Crates

| Crate | Purpose |
| --- | --- |
| `komagumi-core` | Parses and edits manuscripts, computes panel and text layout, and runs checks (outputs a renderer-agnostic `Scene`) |
| `komagumi-render` | Renders a `Scene` to PNG, JPEG, WebP, PDF, PSD, and EPUB |
| `komagumi-cli` | The `komagumi` CLI and MCP server |
| `komagumi-editor` | The GUI editor |

The [design doc](docs/design.md) and [roadmap](docs/roadmap.md) are written in Japanese. Issues are welcome in either English or Japanese.

Run `cargo test` to run the test suite, which compares rendered sample pages against golden reference images. If you intentionally change the visual output, run tests with `UPDATE_GOLDEN=1` to update the reference images.

## License

Source code is dual-licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

The artwork of the sample "Melon Bread and an Umbrella", including the images in the manual, is not covered by these licenses and may be used only as a sample. See the [terms of use for the sample artwork](examples/sample/LICENSE.md).

Built-in fonts are provided under the [SIL Open Font License 1.1](crates/komagumi-core/fonts):

- [Shippori Antique](https://github.com/fontdasu/ShipporiAntique)
- [Zen Kaku Gothic New](https://github.com/googlefonts/zen-kakugothic)
- [Comic Neue](https://github.com/crozynski/comicneue)
- [Bangers](https://github.com/googlefonts/bangers)

Japanese line breaking uses [BudouX](https://github.com/google/budoux)'s trained model ([Apache-2.0](crates/komagumi-core/src/phrase/README.md)).
