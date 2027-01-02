# komagumi Manual

[日本語](manual.md)

Bring your artwork and dialogue, and komagumi typesets them into comic pages. Panel layouts and dialogue positions live in a "manuscript", a plain-text TOML file that you can edit by hand or hand off to an AI.

If you're new to komagumi, follow the chapters in order. By the end of chapter 3, you'll have your first finished page.

1. [What you need](#1-what-you-need)
2. [Installation](#2-installation)
3. [Make your first page](#3-make-your-first-page)
4. [Work with an AI](#4-work-with-an-ai)
5. [Edit in the editor](#5-edit-in-the-editor)
6. [Undo edits](#6-undo-edits)
7. [Finish and export](#7-finish-and-export)
8. [Quick reference](#8-quick-reference)
9. [Troubleshooting](#9-troubleshooting)

## 1. What you need

- A computer running Windows, macOS, or Linux
- Artwork (PNG, JPEG, or WebP), one image per panel. If you don't have images ready, you can follow chapter 3 using the bundled sample images
- A text editor (such as Notepad or VS Code)

komagumi does not draw, apply screentones, or generate images. You build pages using terminal commands (PowerShell on Windows) or through AI, and you can fine-tune the result in the [GUI editor](#5-edit-in-the-editor).

## 2. Installation

Download the archive for your OS from the [download page](https://github.com/musenq/komagumi/releases).

| OS | File name |
| --- | --- |
| Windows (x64) | `komagumi-<version>-windows-x64.zip` |
| macOS (Intel / Apple Silicon) | `komagumi-<version>-macos.tar.gz` |
| Linux (x64) | `komagumi-<version>-linux-x64.tar.gz` |

### Windows

1. Right-click the downloaded ZIP file and select "Extract All..."
2. Rename the extracted `komagumi-<version>-windows-x64` folder to `komagumi` and move it to `C:\Users\<your name>`. Confirm that `komagumi.exe` and `komagumi-editor.exe` are inside
3. Search for "environment variables" in the Start menu and open "Edit environment variables for your account"
4. Select `Path` in the upper list, click "Edit", then "New", add `C:\Users\<your name>\komagumi`, and click "OK" to close both dialogs
5. Open a new PowerShell window and run the following (the first line clears the security block Windows places on downloaded files)

   ```powershell
   Unblock-File "$HOME\komagumi\*.exe"
   komagumi --version
   ```

`komagumi.exe` is a command-line tool, so run it from PowerShell rather than double-clicking it. You can launch the GUI editor (`komagumi-editor.exe`) by double-clicking it.

### macOS

1. Double-click the downloaded archive to extract it
2. Open Terminal and navigate to the extracted folder (type `cd `, then drag the folder onto the Terminal window to insert its path)
3. Run the following (the first line removes the macOS quarantine attribute from the downloaded files; you'll be prompted for your Mac password)

   ```sh
   xattr -dr com.apple.quarantine komagumi komagumi-editor.app
   sudo mkdir -p /usr/local/bin
   sudo cp komagumi /usr/local/bin/
   komagumi --version
   ```

   If the first line prints `No such xattr`, no restriction is set and you can continue to the next line
4. Move `komagumi-editor` to your Applications folder

### Linux

Run the following in the folder containing the downloaded archive:

```sh
tar -xzf komagumi-*-linux-x64.tar.gz
sudo cp komagumi-*-linux-x64/komagumi komagumi-*-linux-x64/komagumi-editor /usr/local/bin/
komagumi --version
```

The GUI editor (`komagumi-editor`) requires Ubuntu 22.04, Debian 12, or later (the `komagumi` CLI works on older distributions as well).

On any OS, installation is complete once you see output like `komagumi 0.5.2`. Keep the extracted folder handy; it contains sample images used in the next chapter.

### Installing with npm

With [Node.js](https://nodejs.org/) 18 or later, you can install the `komagumi` CLI and MCP server directly from npm:

```sh
npm install -g komagumi
komagumi --version
```

To update, run `npm install -g komagumi@latest`. The npm package does not include the GUI editor or sample images, so download them from the releases page above if you need them.

### Building from source

With [Rust](https://rustup.rs/) installed, run `cargo install --path crates/komagumi-cli` from the repository root. To build the GUI editor as well, run `cargo install --path crates/komagumi-editor`.

## 3. Make your first page

![The finished page](images/manual-en-3.png)

In this chapter, you'll build the sample page above.

### Create a project folder

Each project lives in its own folder. Run the following wherever you want to store your comic:

```sh
komagumi new my-comic --language en
cd my-comic
```

These are the four main files and folders you'll work with:

| Path | Purpose |
| --- | --- |
| `assets/` | Artwork images |
| `pages/001.toml` | Manuscript for page 1 (page 2 is `002.toml`, and so on) |
| `komagumi.toml` | Project-wide settings such as page size and styles |
| `out/` | Exported images and PDFs (created automatically) |

Passing `--language en` initializes the project with English defaults: horizontal text, left-to-right reading order, and US comic book trim size. For Japanese manga (vertical text, right-to-left, B5), pass `--language ja`. If `--language` is omitted, komagumi uses your current display language. See "Comics in English" in `komagumi format` for details on English dialogue formatting. To add an English edition to an existing Japanese project, see [chapter 7](#make-an-english-edition-of-a-japanese-project).

Run the remaining commands from inside the `my-comic` folder. To run commands from another directory, specify the project folder with `-p` (for example, `komagumi -p my-comic render`).

### Lay out the panels and place the images

Copy the six images `cut01.png` through `cut06.png` into `assets/`. They are in `sample/assets/` in the archive you extracted during installation (or `examples/sample/assets/` if you built from source). This chapter uses four of them.

Open `pages/001.toml` and replace its contents with the following:

```toml
schema = 1

[layout]
rows = [
  { height = 3, panels = ["p1"] },
  { height = 3, panels = ["p2", "p3"], widths = [3, 2], lean = [7] },
  { height = 3, panels = ["p4"] },
]

[[panel]]
id = "p1"
image = "assets/cut01.png"
focus = [0.5, 0.35]

[[panel]]
id = "p2"
image = "assets/cut02.png"
focus = [0.5, 0.3]
keepout = [{ label = "face", rect = [0.40, 0.165, 0.22, 0.165] }]

[[panel]]
id = "p3"
image = "assets/cut03.png"

[[panel]]
id = "p4"
image = "assets/cut06.png"
focus = [0.5, 0.27]
```

- `rows` defines the rows from top to bottom. `height` sets each row's relative height, so all three rows here are equal
- `panels` lists panel IDs **in reading order**. Because this project reads left to right, `p2` is placed on the left and `p3` on the right in the second row
- `focus` sets which point of the image appears at the center of the panel (`[0, 0]` is the image's top-left, `[1, 1]` its bottom-right; the image center if omitted). Here it is set toward the top to keep the faces in view
- `widths` sets relative panel widths within the row, and `lean` slants the border between them
- `keepout` marks a protected area that balloons shouldn't cover. `rect` is `[left, top, width, height]` relative to the image's top-left corner, using values from 0 to 1

Save the file and render it to an image:

```sh
komagumi render
```

This generates `out/001.png`. Open it to inspect the layout.

![The page with images](images/manual-en-1.png)

### Place the dialogue

Append the following to the end of `pages/001.toml`:

```toml
[[balloon]]
id = "b1"
panel = "p1"
at = [0.18, 0.40]
text = "I finally got some melon bread!"

[[balloon]]
id = "b2"
panel = "p2"
shape = "burst"
at = [0.30, 0.35]
text = "Wait, rain?!"

[[balloon]]
id = "b3"
panel = "p4"
at = [0.82, 0.40]
text = "Hey, the rain **stopped!**"
```

- `panel` specifies which panel the balloon belongs to
- `at` sets the balloon center relative to the panel (`[0, 0]` is top-left, `[1, 1]` is bottom-right)
- `text` is the dialogue. Write it in normal mixed case; the built-in comic font renders it in all caps. Lines wrap to fit the balloon shape, and the balloon sizes automatically to fit the text. Wrap words in `**` for emphasis
- `shape = "burst"` draws a spiky shout balloon. `komagumi.toml` automatically applies the bold `shout` style to burst balloons

Run `komagumi render` again. You'll see this warning:

```text
warning: page 1, p2/b2 [covers-keepout] Covers 26% of protected area (keepout) "face" in panel "p2". Move it with at, or shrink it with font_scale or size
```

![The page with a balloon over the face](images/manual-en-2.png)

Balloon `b2` in panel `p2` overlaps the `face` region defined in `keepout`. Whenever komagumi detects layout issues, it flags them and suggests how to fix them.

### Fix the warning

Update `at` on `b2` to move the balloon up and to the left:

```toml
at = [0.17, 0.20]
```

Run `komagumi render` again. Once the warning disappears, you have the finished page shown at the top of this chapter.

To add a new page, run `komagumi add` (this creates the next sequentially numbered file in `pages/`).

Use these commands to reorder or delete pages. Remaining pages are renumbered automatically.

| Action | Command |
| --- | --- |
| Move page 5 to page 2 | `komagumi move 5 2` |
| Remove page 3 | `komagumi remove 3` |
| Insert a page in the middle | Run `komagumi add` to append it, then move it with `komagumi move` |

Existing files in `out/` keep their old page numbers, so run `komagumi render` afterward to refresh them.

Once you have multiple pages, run `komagumi overview` to export a single spread overview image (`out/overview.png`) so you can review pacing and page turns. You can also pass specific page numbers to inspect them larger, such as `komagumi overview 2 3`. By default, page 1 stands alone like a printed book; to pair pages 1 and 2 as a spread, pass `--first-side left` (or `right` for right-to-left books).

## 4. Work with an AI

Instead of editing manuscripts by hand, you can ask an AI things like "move this balloon slightly to the left." The AI edits the TOML file, inspects the rendered page, and resolves check warnings automatically.

### Connect the MCP server

komagumi works with any AI client that supports MCP (Model Context Protocol). Follow the setup for your client below.

With [Node.js](https://nodejs.org/) 18 or later, you can register komagumi with a single command. You don't need to install `komagumi` first, and it automatically runs the latest version.

#### Claude Code

Run this inside your project folder:

```sh
claude mcp add komagumi -- npx -y komagumi@latest mcp
```

komagumi targets the folder currently open in Claude Code. Register it once per project folder.

#### Codex

Run this command once:

```sh
codex mcp add komagumi -- npx -y komagumi@latest mcp
```

komagumi targets the folder currently open in Codex. Because the registration is global, it works across all your projects without re-adding. Launch Codex in a project folder and type `/mcp` to verify that `komagumi` is listed.

#### Antigravity

Replace `/path/to/my-comic` with your actual project folder path and run:

```sh
agy mcp add komagumi -- npx -y komagumi@latest -p /path/to/my-comic mcp
```

Antigravity does not automatically pass the open folder to MCP servers, so always specify the project folder with `-p`. To switch projects, run the command again with the new path to overwrite the registration.

To configure Antigravity via `mcp_config.json` instead of the `agy` CLI, add the following. On Windows, double the backslashes in paths (for example, `C:\\Users\\name\\my-comic`); this isn't needed when using the CLI command.

```json
{
  "mcpServers": {
    "komagumi": {
      "command": "npx",
      "args": ["-y", "komagumi@latest", "-p", "/path/to/my-comic", "mcp"]
    }
  }
}
```

Open the config file as follows. If other servers are already configured, add only the `komagumi` entry inside `mcpServers`.

- **Antigravity (app)**: click "Copy Config File Path" next to the "MCP Servers" heading and open the file
- **Antigravity IDE**: from the "..." menu at the top of the agent panel, select "MCP Servers" → "Manage MCP Servers" → "View raw config"

To keep per-project settings, save the same JSON to `.agents/mcp_config.json` inside your project folder. It takes effect once you trust the folder in Antigravity.

#### Other clients

Add the same `mcp_config.json` snippet above to your client's MCP configuration. Check your client's documentation for the exact file path and format.

#### Using an installed komagumi

If you don't use Node.js, replace `npx -y komagumi@latest` with `komagumi` in the commands above. For example, with Codex:

```sh
codex mcp add komagumi -- komagumi mcp
```

In a JSON config file, set `command` to `komagumi` and `args` to `["-p", "/path/to/my-comic", "mcp"]`. In Claude Code, you can also place this in `.mcp.json` at the root of your project folder.

#### After setup

Start a new conversation and approve the `komagumi` tool permissions when prompted.

### What to ask for

When laying out a page from scratch, give the AI your image filenames, story beats, and dialogue direction:

> Lay out page 1 using cut01.png, cut02.png, cut03.png, and cut06.png in assets, in order. A girl is about to eat melon bread on the school roof when it starts to rain: in panel 2 she is surprised by the rain, in panel 3 a friend arrives with an umbrella, and in panel 4 the rain has stopped. Feel free to write the dialogue.

If you don't specify a layout, the AI picks one that fits the scene and the artwork and tells you why. If you do, such as "use 4 panels" or "make panel 3 tall", it follows your instructions.

After reviewing the output, ask for targeted adjustments:

- "Make panel 3 bigger"
- "Suggest 3 layouts for this page and explain why"
- "Change the layout so the moment of the jump stands out most"
- "Change the last line to 'Made it!'"
- "Fix any balloons covering a face"
- "Check all pages as spreads and point out where the flow feels awkward"
- "Move page 5 before page 2"
- "Check every page and resolve all errors and warnings"
- "Undo the last change"
- "Review dialogue across all pages for inconsistent spelling or tone"
- "Replace 'grey' with 'gray' on every page"
- "Add a title across the top of the page"
- "Make 'SCREECH!!' light blue and tilt it slightly"
- "Put the title on a pale green banner with rounded corners"
- "Give 'BA-DUMP' a vertical gradient from yellow to red"
- "Connect the two consecutive balloons"
- "Show page numbers, except on the title page"
- "Export all pages as 300 dpi PNGs"
- "Export page 3 as a layered PSD for finishing touches"
- "Set the author and cover image, then export an EPUB"
- "Create an English edition of this project, translate the dialogue, and check all pages"

To preview the result, run `komagumi render` and open the images in `out/`, or view the pages live in the GUI editor.

### Start before you have the artwork

If you prepare the artwork first, its shape mostly decides the layout. Start with a storyboard (a draft with only the layout and dialogue) so you can pick layouts that fit the scene and make the artwork to match.

1. **Ask for a storyboard**: describe only the story.

   > I don't have any artwork yet. Make a 2-page storyboard: a girl is about to eat melon bread on the school roof when it starts to rain, and a friend holds out an umbrella.

   The AI describes what to draw in each panel's `art`, lays out the panels and dialogue, and shows you the result. To write it yourself, add `art = "Rooftop. A girl laughing, waist up"` to a panel and leave out `image`

2. **Review and adjust**: in the editor, panels without an image show their description faintly. Select a panel to edit its description in the right panel. Also check that balloons leave room for the characters. To share it with others, run `komagumi export --storyboard` to make a PDF (`out/storyboard.pdf`)

3. **List the artwork you need**: ask the AI to "list the artwork we need", or run the command below. For each panel, it lists the description, aspect ratio, pixel size, and areas covered by balloons, ready to hand to an artist. Use the suggested size, which still works if you later adjust the panel slightly

   ```sh
   komagumi art -o out/art.md
   ```

4. **Add the artwork and finish**: put the files in `assets/`, then either ask the AI to assign them or place them yourself in the editor. Run the checks afterward and adjust balloons around faces. Run `komagumi art` again to find pictures that lose more than half their width or height because the aspect ratio is far off, or that are below the 350 dpi needed for color printing

Descriptions never appear in finished images or PDFs. `komagumi check --print` and exports warn about panels that still have no artwork. Breakout images (`cutout`) are not included in the list, so prepare them separately if you need them.

### Good to know

- **Every edit is reversible**: ask the AI to "undo the last change", or run `komagumi undo` (see [chapter 6](#6-undo-edits))
- **Conflict protection**: if you edit a manuscript manually, save it before prompting the AI. If a file changes after the AI reads it, komagumi blocks the write and asks the AI to reload the latest version (applies when editing via MCP or CLI)
- **Scoped file access**: the MCP server can only read and write inside the specified project folder

## 5. Edit in the editor

`komagumi-editor` lets you lay out and fine-tune pages interactively while viewing the exact rendered output.

Double-click the app icon on Windows or macOS, or run `komagumi-editor` on Linux. Drag and drop a project folder onto the window to open it, or click "New..." on the left side of the toolbar to create a new project.

### Create, add, and delete

| Action | How |
| --- | --- |
| Create a project | Click "New..." and set the title, language (Japanese or English), and destination folder |
| Add a page | Click "Page" at the top left (inserts a page immediately after the selected one) |
| Move or delete a page | Use the arrows, move menu, and trash icon under the selected page in the left sidebar. If you make a mistake, click "Undo pages" at the top left |
| Lock a finished page | Click the lock icon at the bottom right of the selected page in the sidebar, or click "Lock this page" in the right panel (click again to unlock) |
| Duplicate the current page | With nothing selected, click "Edit source (TOML)..." → "Add as next page" in the right panel |
| Place an image in a panel | Select a panel and click "Choose image..." in the right panel (or drag and drop an image file while the panel is selected) |
| Continue an image across a spread | Place the image in a panel touching the spine side, then click "Continue across the spread" in the right panel. Adjust framing by dragging the image in the starting panel |
| Split a panel | Toggle "Split" above the canvas and drag a cut line across the panel (vertical, horizontal, or slanted; supports consecutive splits, press `Esc` to exit). You can also right-click and choose "Split left/right here" or "Split top/bottom here" |
| Apply a layout template | Select a template from the right panel with nothing selected, or via "Panel" → "Layout templates..." above the canvas. Includes templates with tall panels spanning multiple rows; existing images and balloons carry over in reading order (panels with balloons used only in the English edition also count as filled and are kept) |
| Place a breakout image | Select a panel, click "Choose breakout image..." in the right panel, and pick a transparent PNG or WebP. Choose which edges it may cross and drag it into place (if the image contains separate parts, you can isolate individual ones) |
| Mark protected areas (faces, hands, etc.) | Select a panel, click "Drag to add an area" in the right panel, and draw a box around faces or key details. Automated checks warn if balloons overlap them or if they get cropped |
| Batch-import images into the project | With nothing selected, click "Image..." above the canvas (files are copied into `assets/`) |
| Add a balloon | Right-click the desired spot and select "Add balloon here", or select a panel and click "Balloon" above the canvas |
| Add an adjacent panel | Select a panel and click a direction arrow in the "Panel" menu above the canvas or in the right panel (splits the selected panel or row in two) |
| Add an inset panel | Right-click the desired spot and select "Add inset panel here" (drag corners to reshape, or drag the border to move) |
| Add a title | Click "Title" above the canvas (adds horizontal text in the header area above the panels) |
| Create an English edition | Click "Settings" → "Create an English edition". Switch editions anytime using "Japanese" and "English edition" in the toolbar (see [Make an English edition of a Japanese project](#make-an-english-edition-of-a-japanese-project)) |
| Import dialogue from a script | Click "Dialogue" in the toolbar, click "Import script...", and paste your script (see [Script format](#script-format) below) |
| Delete a balloon or panel | Select it and click "Delete" in the right panel, or use the right-click menu (deleting a panel also deletes balloons inside it) |

#### Script format

By default, each line becomes one balloon. Pasting a script opens a side-by-side preview where you can override individual page and panel assignments.

```text
PAGE ONE
Panel 1
MIA: Good morning!
KEN (thinking): So sleepy...
Panel 2
CAPTION: Later that day.
SFX: CRASH
```

Japanese scripts are supported as well (using headings like `1ページ` and `1コマ目`, and lines like `太郎「おはよう」`).

- Speaker names are stripped from the balloon text
- `(thinking)` maps to a cloud balloon, `CAPTION:` to a box, and `SFX:` to text only
- Lines without a speaker are treated as stage directions and skipped (listed at the bottom of the preview)
- Empty placeholder balloons (such as from templates) are filled first; extra balloons are added as needed
- If the script has more pages than the project, click "Add missing pages" to generate pages matching the panel count
- Newly added balloons are roughly positioned clear of existing balloons and protected areas. Fine-tune them using the check results after importing

### Edit, adjust, and view

| Action | How |
| --- | --- |
| Edit dialogue | Click a balloon and type in the right panel |
| View and edit all dialogue | Click "Dialogue" in the toolbar (edit inline, or click any ID to jump directly to that balloon) |
| Find and replace dialogue | Press `Ctrl+F` (`Command+F` on macOS) to open the dialogue list, enter search and replacement terms, and click "Replace all" (click "Undo all" right afterward to revert) |
| Move a balloon | Drag it. It snaps to nearby balloon edges and centers, panel centers, and margins with guide lines (hold `Ctrl` or `Command` while dragging to disable snapping) |
| Select multiple balloons | `Shift+click`, or `Shift+drag` a selection box. Press `Ctrl+A` (`Command+A` on macOS) to select all balloons on the page, or `Esc` to deselect |
| Bulk-edit selected balloons | Drag or use arrow keys to move them together, batch-change shape, style, or text scale in the right panel, or press `Delete` to remove them |
| Align or distribute balloons | Select multiple balloons and use the "Align and distribute" icons in the right panel (even spacing becomes available with three or more selected) |
| Copy, paste, and duplicate balloons | Copy with `Ctrl+C` and paste with `Ctrl+V` on the target page (`Command` on macOS). If a panel is selected, balloons paste into it. You can also right-click and select "Paste balloon here", or duplicate with `Ctrl+D` |
| Nudge with the keyboard | Select a balloon or polygon panel, click it again to unfocus the text field, and press arrow keys to move by 0.5 mm (`Shift` + arrow for 5 mm) |
| Resize a balloon | Drag its corner handles, or enter exact dimensions under "Size" in the right panel (click "Auto" to reset to auto-sizing) |
| Control text wrapping | Under "Wrap" in the right panel, choose "Auto", "Don't wrap", or "Set length" |
| Change reading or stacking order | Drag items in the "Reading order and stacking" list in the right panel, available when viewing page settings or a selected balloon (lower items are read later and drawn on top) |
| Move a balloon to another panel | Select a panel from the "Placed in" dropdown in the right panel |
| Adjust a balloon tail | Select the balloon and drag the handle at the tip of the tail. Add or remove tails via the right panel or right-click menu |
| Point a tail at a speaker's face | Register the face as a protected area on the panel first, then select it under "Tail points to" in the balloon's right panel. Adjust clearance with "Set gap to target" |
| Move or resize a protected area | Select the panel, then drag an edge of the green box to move it or a corner to resize it |
| Auto-assign a style by balloon shape | Open "Settings" → "Styles", choose a style, and enable shapes like Burst under "Use for shapes" |
| Change balloon shape, style, or text scale | Select the balloon and adjust it in the right panel |
| Change page size, margins, gutters, borders, or page numbers | Open "Settings" → "Pages and panels" in the toolbar (drag number fields left/right, or click to type) |
| Create or edit styles | Open "Settings" → "Styles" for a live preview (also accessible via the pencil icon in a balloon's right panel) |
| Clip a balloon to its panel | Toggle between "Cross border" and "Clip to panel" in the right panel or right-click menu |
| Connect balloons | Select the second balloon in reading order and choose the first under "Connected to" in the right panel |
| Set horizontal text or rotation | Use "Horizontal text" and "Rotation" in the right panel (rotation applies when the shape is "Text only") |
| Describe what to draw in a panel without artwork | Select the panel and fill in "What to draw" in the right panel (shown faintly in panels without an image; toggle it with "Guides" → "Art descriptions") |
| Pan and zoom an image inside a panel | Select the panel and drag the image to reposition it; use the "Zoom" slider in the right panel to scale |
| Adjust panel border position, slant, or gutter | Drag any border to reposition it. Click a border to select it, then adjust slant and gutter using the right-panel sliders or endpoint handles |
| Swap contents of two adjacent panels | Select a panel and click a direction arrow under "Swap with a neighbor" in the right panel (swaps both images and balloons) |
| Convert panels to free-form polygons | Select a panel and click "Convert to free polygons" in the right panel. Drag vertices to reshape, or drag an edge midpoint to insert a vertex (switches the entire page to polygon mode, disabling standard border dragging) |
| Customize a single page's background, header space, or page number | Click the page margin to deselect everything, then adjust page settings in the right panel |
| Rename a panel or balloon ID | Select it and click the tag icon next to its ID in the right panel |
| Set mirroring, borders, or bleeds | Select the panel and configure it in the right panel |
| Review and apply check fixes | Click an entry in the bottom check panel to jump to it; click its fix button if available to apply automatically. You can also click warning badges in the page list |
| Enable print checks | Check "Include print checks" in the check results panel |
| Set e-book authors, cover, and chapters | Set authors and cover under "Settings" → "Pages and panels". For the table of contents, enter a "Chapter title" in the page settings of each chapter's opening page |
| Undo or restore from history | Click the toolbar arrows or press `Ctrl+Z` (`Command+Z` on macOS). Click the clock icon to open edit history and click "Restore" on any version |
| Edit raw manuscript TOML | Click "Edit source (TOML)..." in page settings (syntax errors are reported and blocked from saving) |
| Export PDF, EPUB, images, or PSDs | Click "Export..." at the top right of the toolbar, then choose preset or format, page range (e.g., `1-3, 5`), and resolution |
| View all pages as spreads | Click the four-square icon at the top left (click "Save as image" to write `out/overview.png`) |
| Toggle IDs, grid, safe area, art description, or reading order guides | Use the "Guides" menu above the canvas (guides never appear in exported files) |
| Zoom and fit to view | Hold `Ctrl` (`Command` on macOS) and scroll, or use the toolbar zoom buttons. Double-click the canvas to fit the whole page |
| Edit facing pages side by side | Toggle "Spread" above the canvas (the page outlined in blue is active; click the opposite page to switch) |
| Resize side panels | Drag the divider along the page list or the right panel |

### More about the editor

- **Current version**: shown in the window title bar, such as `komagumi 0.5.2`. It also appears on the start screen and at the bottom of "Settings", where you can click to copy it. Builds you compile yourself also show a commit ID. The command your AI uses (MCP) is a separate program; check it in a terminal with `komagumi --version` (or `npx -y komagumi@latest --version` if you installed it with npx)
- **Display language**: defaults to Japanese if your OS language is Japanese, and English otherwise. Switch it using "表示言語 / Display language" on the start screen or the globe icon at the top right of "Settings". The CLI and MCP server on the same machine follow this setting (project languages are unaffected)
- **Toolbar in narrow windows**: when space is short, "Settings", "Dialogue", "Follow AI", and "Export..." shrink to icons. Hover over an icon to see its name
- **Auto-save**: dialogue saves automatically whenever you click outside the text field or switch applications
- **Real-time collaboration with AI**: edits made by an AI appear immediately with changed areas highlighted. If both you and the AI modify the same spot simultaneously, komagumi prompts you to choose which version to keep rather than silently overwriting
- **AI activity indicator and follow mode**: while an AI operates via MCP, the toolbar displays "AI at work" and the active page shows an "AI" badge (persisting for about 20 seconds after the last tool call to account for thinking time). With "Follow AI" enabled, the editor automatically switches to pages the AI starts editing (without interrupting active typing, dragging, or manual navigation)
- **Page lock**: locked pages cannot be edited or deleted by either you or an AI (exporting and reordering still work, and global "Settings" changes still apply; direct edits in external text editors cannot be blocked)
- **External images and fonts**: selecting an image outside the project folder copies it to `assets/`, and selecting an external font copies it to `fonts/` (original files stay untouched, and copies remain even if you undo)
- **Undo scope**: "Undo" in the toolbar reverts edits on the current page one step at a time, including AI edits. To undo adding, moving, or deleting pages, use "Undo pages" at the top left. While "Settings" is open, Undo reverts settings changes
- **Output folder**: exports go to `out/` inside the project folder by default (click "Change..." in the export dialog to pick another destination)

## 6. Undo edits

Every manuscript edit is automatically saved to history, so you can revert at any time.

| Action | Command |
| --- | --- |
| Undo the last edit (repeatable) | `komagumi undo` |
| Undo edits on page 6 only | `komagumi undo 6` |
| Undo adding, moving, or removing pages | `komagumi undo pages` |
| Redo an undone edit | `komagumi redo` |
| View edit history | `komagumi history` / `komagumi history 6` |
| Restore a specific version | `komagumi undo 6 --to <version>` |

`<version>` is an ID like `3019742257c6`, printed at the start of each line in `komagumi history`.

- Batch changes applied by an AI in a single MCP or CLI call are undone together in one step
- Manual edits made in a text editor are snapshotted on the next `komagumi render` or edit command
- Pages deleted via `komagumi remove` can be restored, but manually deleting or renaming files in `pages/` bypasses history
- Replacing image files is not tracked in history
- History is stored in `.komagumi/` inside your project folder. Deleting it won't harm your project, though you'll lose past versions and the ability to restore deleted pages

## 7. Finish and export

Before exporting, run a full check across all pages:

```sh
komagumi check
```

**Errors** indicate issues that break the output (such as cut-off text) and should always be fixed. **Warnings** can be left as-is if intentional.

| Target | Command | Output |
| --- | --- | --- |
| Web publishing | `komagumi render` | `out/001.png`, etc. (994 px wide at US comic book size) |
| Smaller web images | `komagumi render --format jpeg` | `out/001.jpg`, etc. (`--format webp` outputs lossless WebP) |
| Reading PDF | `komagumi export` | `out/book.pdf` |
| E-book stores | `komagumi export --format epub` | `out/book.epub` (fixed-layout EPUB) |
| Print (black and white) | `komagumi export --for print-mono` | 600 dpi grayscale PSD files in `out/print-mono/` |
| Print (color) | `komagumi export --for print-color` | 350 dpi PSD files in `out/print-color/` |
| Amazon KDP paperback | `komagumi export --for kdp` | `out/kdp/book.pdf` |
| Storyboard PDF for review | `komagumi export --storyboard` | `out/storyboard.pdf` (shows art descriptions in panels that have no image yet) |
| Finishing in paint apps | `komagumi render --format psd --bleed` | 350 dpi layered PSD files (`out/001.psd`, etc.) |

"Export..." in the GUI editor produces the exact same outputs.

### Sending files to a printer

`--for` ("Send to" in the editor) configures format, DPI, and bleed area in one step. The `print-mono` and `print-color` presets follow common Japanese manga print-shop conventions and automatically apply two extra features:

- **Hidden page numbers**: pages without visible numbering receive a tiny number along the spine-side edge to prevent missing or misordered pages (barely visible once bound)
- **Page-number filenames**: if page 1 starts at number 3, the exported file is named `003.psd`. Set the starting number in "Settings" → "Page numbers". To hide page numbers on regular pages, set placement to "Hidden (for print only)"

Print specifications vary by shop. If your printer has different requirements, skip `--for` (choose "Custom (set by hand)" in the editor) and specify options manually:

| Printer requirement | Options |
| --- | --- |
| 1-bit black and white | `--format psd-flat --color bw --dpi 600 --bleed --hidden-numbers` (grays are halftoned) |
| Crop marks | `--marks` (often unnecessary; not accepted by Amazon KDP) |
| PNG instead of PSD | `--format png` |

For example, to export 1-bit black and white with crop marks, run `komagumi export --format psd-flat --color bw --dpi 600 --marks --hidden-numbers`.

To verify the safe area where text and faces won't get lost during trimming or binding, enable "Guides" → "Safe area" in the editor or run `komagumi render --safe` (guides appear 5 mm inside the trim edge, and 10 mm on the spine side).

Before submitting files, run `komagumi check --print` to catch print-specific issues (spine-side bleeds, dialogue extending into margins, page count requirements, etc.). Keep the following points in mind as well:

- **Bleed area**: defaults to 3.175 mm (1/8 in) on each side for English projects and 3 mm for Japanese projects. Override it via `bleed` under `[page]` in `komagumi.toml`. For panels whose art should extend to the paper edge, set `bleed` on the panel in the page manuscript (see [chapter 8](#8-quick-reference))
- **Amazon KDP**: requires at least 24 pages and an even page count. Exporting warns you if your page count is too low or margins are too narrow
- **Screentones and moire**: converting artwork that already contains halftone screentones into 1-bit black and white can introduce moire. If you plan to export 1-bit files, keep source artwork in grayscale
- **Color mode**: color exports use RGB and cannot be submitted directly to printers that require CMYK
- **Black-and-white resolution**: print exports warn if monochrome artwork has low resolution. For crisp line art, prepare images at 600 dpi at final print size (roughly 4000 px wide for a US comic book page)
- **PDF image compression**: to keep file sizes reasonable, `komagumi export` may re-encode color images as high-quality JPEG (monochrome line art remains lossless). Pass `--lossless` to embed all images without lossy compression
- **PSD files**: images, borders, balloons, and text are exported as separate layers for finishing touches in CLIP STUDIO PAINT or Photoshop (not yet verified in those apps). Text is rasterized, so finalize dialogue in komagumi before exporting; edits made inside a PSD cannot be synced back to the manuscript
- **No PDF/X support**: exported PDFs do not conform to PDF/X. If your printer requires PDF/X, check whether they accept high-resolution PSD or PNG files instead

### Making an e-book (EPUB)

- Set `title` and `authors` in `komagumi.toml` (or "Settings" in the editor)
- If the story starts on page 1, supply a dedicated cover image with `cover = "assets/cover.png"` (otherwise page 1 is used as the cover). For US comic book size, 1655 × 2560 px fits without letterboxing
- Before publishing, always inspect your EPUB in Kindle Previewer or an e-book reader to verify page order, spreads, and legibility
- On Kindle, the storefront cover image (2560 × 1600 px recommended) is uploaded separately from the EPUB
- Some stores recommend smaller page dimensions; adjust the output height with an option like `--height 1600`
- Store guidelines change over time, so verify current submission requirements before uploading

### Make an English edition of a Japanese project

You can maintain an English edition inside the same project folder as your Japanese manga. Artwork and panel layouts are shared while dialogue stays separate per edition. Japanese dialogue remains intact, and right-to-left reading direction is preserved, following standard English manga publishing conventions.

In the editor:

1. Click "Settings" → "Create an English edition" and enter the English title in the right panel
2. Open "Dialogue" and enter translations below each Japanese line (you can also click balloons directly on the page or batch-import an English script via "Import script...")
3. Preview the pages and adjust balloon positions and sizes (the Japanese edition stays untouched)
4. Click "Export..." (English edition files export to `out/en/`)

Switch between editions anytime using "Japanese" and "English edition" in the toolbar.

- Artwork, panel layouts, and page size are shared. Switch to "Japanese" to edit them, and the English edition updates automatically
- Balloon sizes are automatically recalculated for English text, and fonts are mapped from your Japanese styles. To customize them, switch to the English edition and open "Settings" → "Styles"
- For balloons that should appear in only one edition (such as sound effects or translator notes), use "Show in" in the right panel. Clicking "Remove" in the English edition leaves the Japanese balloon intact
- Reading order is shared across both editions
- Untranslated lines display in Japanese and trigger a warning during checks
- Page locks and Undo apply to both editions together

On the command line, add `--edition en` to target the English edition:

```sh
komagumi --edition en lines
komagumi --edition en check
komagumi --edition en export
```

To let an AI handle it, ask it to "make an English edition." Be sure to review the translation yourself or have a native speaker proofread it.

### Not tested yet

We haven't yet been able to test the following in real-world apps or storefronts. Run a small test batch of pages before final printing or publication.

- **PSD (not tested)**: opening exported PSDs in CLIP STUDIO PAINT or Photoshop and submitting them to print shops (automated tests verify that the flattened PSD composite matches the PNG output)
- **EPUB (not tested)**: viewing in Kindle Previewer, store preview tools, and e-book reader apps (EPUBCheck passes with zero errors or warnings)
- **Amazon KDP paperback PDF (not tested)**: uploading to KDP and verifying in KDP's previewer

## 8. Quick reference

Common keys used in page manuscripts (`pages/001.toml`, etc.):

| Action | Manuscript syntax |
| --- | --- |
| Describe the artwork before you have it | `art = "Rooftop. A girl laughing"` on the panel (run `komagumi art` to list the artwork you need) |
| Adjust image framing inside a panel | `focus = [0.4, 0.3]` on the panel (increase `zoom` if it hits the image edge) |
| Zoom in on an image | `zoom = 1.3` on the panel |
| Mirror an image horizontally | `flip = true` on the panel |
| Slant the border between rows | `slant = 8` on the row |
| Slant borders between panels in a row | `lean = [6]` on the row |
| Create a tall panel spanning rows | `["p1", { rows = [{ height = 1, panels = ["p2"] }, { height = 1, panels = ["p3"] }] }]` in the row's `panels` |
| Override a single gutter | `gap_below = 12` for space below a row, or `gap_between = [0]` between panels in a row (`0` makes borders touch) |
| Change gutters for the whole page | `gutter = { rows = 4, panels = 2 }` in `[layout]` |
| Add a breakout image crossing the frame | `cutout = { image = "assets/boy.png", edges = ["top"], height = 1.3 }` on the panel (transparent background) |
| Bleed a panel to the page edge | `bleed = ["top", "right"]` on the panel |
| Continue an image across a spread | `continues = "p1"` on the continuation panel (ID of the starting panel) |
| Point a tail toward a speaker | `tail_to = "face"` on the balloon (matching a `keepout` label on the panel) |
| Create a thought balloon (cloud) | `shape = "cloud"` on the balloon |
| Create a trembling or weak voice (wavy) | `shape = "wavy"` on the balloon |
| Create a strong shock balloon (radiating lines) | `shape = "flash"` on the balloon |
| Connect two balloons | `connect_to = "b1"` on the second balloon in reading order |
| Clip a balloon inside its panel | `clip = true` on the balloon |
| Create a caption box | `shape = "box"` on the balloon |
| Create a sound effect (text only) | `shape = "none"` on the balloon |
| Tilt a sound effect | `angle = -12` on a balloon with `shape = "none"` (positive values rotate clockwise) |
| Use horizontal text in a Japanese project | `horizontal = true` on the balloon |
| Place a page title | `top = 12` in `[layout]`, plus a balloon with `panel = "header"` and `at = [0.5, 0.5]` |
| Scale text size | `font_scale = 1.2` on the balloon |
| Add an e-book table-of-contents chapter | `chapter = "Chapter 1"` in `[layout]` on the chapter's starting page |
| Emphasize words | `**really**` in text (italic in English, bold gothic in Japanese) |
| Add ruby (furigana) to Japanese text | `漢字《かんじ》` or `｜漢字《かんじ》` in text |
| Configure a project for English | `language = "en"` in `komagumi.toml` |
| Add English dialogue to a Japanese project | `en = { text = "Good morning!" }` on the balloon (export with `--edition en`) |
| Limit a balloon to one edition | `only = "ja"` or `only = "en"` on the balloon |
| Set the default style for a balloon shape | `shapes = ["burst"]` on the style in `komagumi.toml` (omit `style` on the balloon) |

Run `komagumi lines` to list dialogue across all pages, or `komagumi replace grey gray` to batch-replace text (add `--dry-run` to preview changes first).

Tails work best in panels with two or more characters. When only one speaker is visible, omitting the tail keeps the artwork cleaner.

Configure page size, background color, margins, styles, text colors, border colors, balloon decorations, and page numbers in `komagumi.toml` (or "Settings" in the editor).

Run `komagumi format` for a full reference of all keys and check rules, or `komagumi --help` to list all commands.

When editing manuscripts manually, overlaying IDs and a coordinate grid makes positioning much easier:

```sh
komagumi render 1 --ids --grid
```

## 9. Troubleshooting

| Problem | Solution |
| --- | --- |
| `komagumi` command not found | Open a new terminal. If it still isn't found, re-check [chapter 2](#2-installation); on Windows, verify that `komagumi.exe` is inside the folder you added to `Path` |
| CLI or MCP server uses the wrong language | Both follow your OS language by default. Change it under "Display language" in the editor, or set `KOMAGUMI_LANG` to `en` or `ja`. On WSL without a Linux locale set, komagumi falls back to the Windows display language |
| OS blocks komagumi from an unverified developer | Run the unblock or quarantine removal command from [chapter 2](#2-installation) (binaries are not code-signed yet, and Windows Smart App Control may block them) |
| "No project settings (komagumi.toml) found" | `cd` into your project folder, or specify it with `-p` |
| "pages/002.toml does not exist" | Create new pages with `komagumi add` (filenames use three digits, such as `002.toml`) |
| "Cannot load image ..." | Check filename spelling and case sensitivity. Image files must reside inside the project folder |
| "The manuscript is not valid TOML" | Inspect the line number mentioned in the error; missing `"` or `]` characters or misspelled keys are the usual causes |
| Image paths fail on Windows | Use forward slashes `/` instead of `\`, such as `assets/cut01.png` |
| "File is not valid UTF-8" | Re-save the file with UTF-8 encoding in your text editor |
| "Image resolution is low" | Replace the image with a higher-resolution version or shrink the panel. For web-only publishing, you can safely ignore this warning |
| `komagumi-editor` says "The window could not be opened" | Update your graphics driver. Remote desktop sessions and virtual machines without OpenGL support may not be able to launch the editor |
| Exported PDF is too large | Remove `--lossless` if specified. If the file is still large, downscale the source artwork |
| AI client can't connect to komagumi | Set `command` in your MCP config to the full path of `komagumi` (find it with `which komagumi` on macOS/Linux or `where.exe komagumi` on Windows) |
| AI doesn't call the komagumi tools | Start a new conversation and explicitly say "use the komagumi MCP tools." If it still fails, double-check the project folder path in your MCP config |
| AI operates on the wrong folder or reports no project | Pass `-p <project folder>` before `mcp` when registering the server (always required for Antigravity) |
