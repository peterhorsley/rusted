# rusted

A minimal, fast, cross-platform GUI text editor written in Rust (egui/eframe).

UI zoom (Ctrl++/Ctrl+-/Ctrl+0) is remembered between runs, independently of
the operating system's display scaling.

On Windows the editor uses the installed Consolas font; if it cannot be loaded,
RustEd reports the error and uses its default font.

## File browser

The Open browser selects the current directory path for typing or pasting.
The tab bar and editor toolbar are hidden while Open or Save As is displayed.
Existing directories are listed as the path changes; an incomplete path leaves
the last valid directory visible. Click a column header to sort, click it again
to reverse the order, and drag the header dividers to resize columns. Sort order
and column widths are remembered while RustEd is running. Dates use local time.
Top goes to the drive list on Windows or the filesystem root elsewhere. Press
Enter in the Open path field to open an existing file path. Otherwise, Tab or
Enter selects the first entry; use the arrow keys and Enter to navigate or open
it. Click an entry to select it, or double-click
to open it. Use [..] or Backspace in the listing to go to the parent directory
and Shift+Tab to return from the listing to the path field. Type filename characters
in the listing to select the first matching name; typing pauses of 500 ms
start a new match.

## Large-file performance

The editor lays out only visible lines.
Use Word wrap (or Ctrl+D) to wrap text. Wrapped scroll geometry is
estimated for unvisited lines and refined as they are viewed, so the scrollbar
and distant drag positions can shift. Resizing or changing the font rebuilds
that geometry, retaining the current logical line.
Use the wheel, scrollbar, arrow keys, Page Up/Down, Ctrl+Home/End or Go to line
to navigate. Drag to select text, or Alt-drag for rectangular selection;
Shift with arrow keys or Home/End extends a linear selection. Ctrl+A selects
the whole document, and Ctrl+C or Edit > Copy copies it. Ctrl+Left/Right moves
by words, Ctrl+Up/Down moves to the document start/end, and Shift extends the
selection with these shortcuts. Ctrl+Backspace/Delete deletes by word.
Ctrl+K or Edit > Delete line removes the primary caret's logical line, including
its line break, and can be undone.
Double-click selects a word and triple-click selects the logical line.
The status bar shows the primary caret's logical line and column (both
one-based). Columns count Unicode characters; a tab
counts as one character, and virtual space beyond a line is not counted.
Rectangular selection uses visual rows when wrapped and can take time to copy
across many lines.
Find results can be searched and opened, and tailing still reads the original
file. Search matches and the selected Find-result line are highlighted in the
visible text. Show hidden characters displays spaces, tabs and real line
endings without modifying the document. A wrapped line ending may occupy an
additional visual row when it does not fit; rectangular copying includes an
empty row when the selection crosses it. The editor
shows only the first 10 KiB (10,240 bytes) of a long line, with an ellipsis
and a warning when the document contains truncated lines; mouse and
rectangular selection cannot target the hidden remainder, although Ctrl+A
copies it. Typing, deletion, paste, cut, selection replacement and undo/redo
are supported, including rectangular selections; tailing remains read-only.
Word navigation and multi-click selection are restricted to the visible portion
of a truncated line.
Tailing follows new content at the bottom; scrolling the editor stops tailing.
Rectangular edits operate on visual rows, pad short rows with spaces when
inserting, and leave column carets for continued editing. Single-line paste
is repeated on each row; multiline paste must have exactly one line per row.
Each rectangular operation is undone or redone as one step. Editing beyond
the visible long-line boundary is blocked, and overlapping column carets are
rejected rather than editing the same text twice.
Ctrl+A can still replace the entire document. Find results also wrap when Word
wrap is enabled. Wrapped Find-result heights are estimated
until viewed, so scrollbar positions can shift. Wrapped results show at most
the first 10 KiB of each matching line, with an ellipsis.
IME preedit is drawn as an overlay rather than reflowing wrapped text; IME
surrounding-text deletion with a selection or column carets is not supported.

Range edits and tail appends update the sparse document line index incrementally;
arbitrary mutable access and whole-document replacement still invalidate it.
The document remains a contiguous string, so edits can move the following text,
and indexing an edited line can scan that entire line. Responsive editing,
wrapping and tailing of 100 MB files are not yet established.
Replace All and Format JSON scan the whole document and retain the old and new
text for undo, so they can take time and use substantial memory on large files.

To profile the optional local sample, use
`cargo test --release --locked profile_virtual_preview -- --ignored --nocapture`
to measure the editor, including its Find results panel.
Use `cargo test --release --locked profile_wrapped_virtual_preview -- --ignored --nocapture`
to measure the wrapped preview.
Use `cargo test --release --locked profile_preview_wrapped_find -- --ignored --nocapture`
to measure the wrapped Find results.
Use `cargo test --release --locked profile_preview_rectangular_copy -- --ignored --nocapture`
to measure a rectangular copy across 10,000 synthetic lines.
Use `cargo test --release --locked profile_virtual_preview_long_lines -- --ignored --nocapture`
to measure the preview with 10,000- and 100,000-byte synthetic lines.
Use `cargo test --release --locked profile_document_edits -- --ignored --nocapture`
to measure character-indexed and byte-range edits on the ASCII sample and a
tenfold copy, plus edits within 10 KB, 100 KB and 10 MB lines. This measures
the document model, not interactive editing.
Use `cargo test --release --locked profile_virtual_editing -- --ignored --nocapture`
to measure headless editing frames on the sample and a tenfold copy, with and
without an active search.
Use `cargo test --release --locked profile_virtual_rectangular_editing -- --ignored --nocapture`
to measure rectangular edits and wheel scrolling on synthetic 10 MB and 100 MB
documents with wrapping and search on or off.
Use `cargo test --release --locked profile_virtual_tailing -- --ignored --nocapture`
to measure tail polling and redraws with the same document sizes and options.
The normal-editor benchmark checks that wheel input changes the visible gutter lines and
reports both the input frame and the subsequent scrolled frame. It measures
headless egui frames, not GPU rendering or end-to-end UI latency.
To profile a different sufficiently long file, set `RUSTED_PROFILE_FILE` to
its path before running the command. The search workload uses `response` and
reports its match count.

## Building a Windows exe

### Prerequisites

1. **Rust toolchain** (stable, MSVC target). Install with winget or from <https://rustup.rs>:

   ```powershell
   winget install --id Rustlang.Rustup -e
   rustup default stable
   ```

2. **MSVC build tools**: Visual Studio or Build Tools with the
   "Desktop development with C++" workload (provides the linker).

3. **Git for Windows**, including Git Bash. Builds run `gitversion-fast.sh`
   from a Git checkout to determine the version.

Open a new terminal afterwards so `cargo` is on your `PATH`.

### Build

From the project folder:

```powershell
cargo build --release
```

The executable is written to:

```
target\release\RustEd.exe
```

It is a single self-contained file: copy it anywhere and run it. The release
profile uses LTO and strips symbols for fast startup and a small binary. The
first build downloads and compiles dependencies and takes a few minutes;
later builds are much faster.

The build uses `gitversion-fast.sh` to set the About dialog and executable
file and product versions from Git tags and the current branch. Windows' numeric
version fields contain the major, minor and patch numbers; the full version,
including any prerelease suffix, is stored in the version strings.

The Windows executable embeds `src\assets\app.ico`, derived from
`src\assets\app.png`. Regenerate the ICO if the PNG changes; Pillow can do so:

```powershell
py -c "from PIL import Image; im=Image.open(r'src\assets\app.png').convert('RGBA'); sizes=[16,24,32,48,64,128,256]; frames=[im.resize((n,n), Image.Resampling.LANCZOS) for n in sizes]; frames[-1].save(r'src\assets\app.ico', sizes=[(n,n) for n in sizes], append_images=frames[:-1])"
```

A debug build (`cargo build`) goes to `target\debug\RustEd.exe` and is slower
at runtime.

If the build fails with "Access is denied" removing `RustEd.exe`, close any
running copy of the editor first.

### Running tests

From the project folder, run the same tests used by GitHub Actions:

```powershell
cargo test --locked
```

To run tests matching a name, pass a filter, for example:

```powershell
cargo test --locked search
```

### Building in VS Code

Install the **rust-analyzer** extension, open the integrated terminal
(Ctrl+`) and run `cargo build --release`. Alternatively run
**Tasks: Configure Default Build Task**, choose `rust: cargo build`, and add
`"args": ["--release"]` to the task for a Ctrl+Shift+B release build.

### Automatic Windows builds

Pushes to `main` run the tests and build a Windows executable using GitHub
Actions. A successful build publishes `RustEd.exe` as a GitHub release
tagged `build-<commit SHA>`, titled `RustEd v<major>.<minor>.<patch>`, with
commit-based change notes since the previous published build. Numeric titles
may repeat until a new version tag is created. Pushes containing multiple
commits build the latest commit, and only the current `main` tip is marked
as the latest release.
The workflow uses the built-in `GITHUB_TOKEN` with contents write permission,
so no personal access token is needed. GitHub Actions must be enabled and
repository or organization policies must allow that permission.

After committing and pushing the workflow to `main`, check the repository's
Actions tab for the run and its Releases page for the executable. Standard
GitHub-hosted runners are free for public repositories. The executable is
unsigned, so Windows SmartScreen may warn before running it.

## Running

```
RustEd.exe [file] [-t]
```

An optional single argument is the path of a file to open; without it an empty
editor opens. Files can also be dragged from another application onto the window;
multiple dropped files open in separate tabs.

Use `RustEd.exe -t path\to\file` to open a file with tailing enabled. The `-t`
switch can also follow the file path. Tailing requires a file path; use a path
such as `.\-t` to open a file literally named `-t` without enabling tailing.
On Windows, launching RustEd again activates the existing window and opens the
requested file in it. If `-t` is used on an already-open file, tailing reloads
it and discards any unsaved edits.

An asterisk on a file tab marks unsaved changes; pathless Untitled tabs never
show an asterisk. Tabs wrap onto additional rows when they do not fit across
the window. Hover over a file tab to see its path, last modification time in local time and
size on disk in bytes. Right-click a tab to close it,
close all other tabs, or copy its file path. Middle-click also closes a tab.
By default, closing a file with Ctrl+W, reloading it, or quitting with Ctrl+Q
discards unsaved changes without prompting. Program > Unsaved edits > Prompt to
save enables confirmation: closing a single file offers Save, Discard changes,
or Cancel; reloading, closing all other files, and quitting offer Discard changes
or Cancel. The choice is saved for future launches.
Use Ctrl+Tab and Ctrl+Shift+Tab to cycle through open tabs.
Ctrl+mouse wheel zooms the editor text; Ctrl++, Ctrl+- and Ctrl+0 zoom or reset
the whole UI.

To use RustEd with [Total Commander](https://www.ghisler.com/), set the
RustEd.exe path under Configuration > Options > Edit/View > Editor for F4.
Then select a file and press F4. For tailing, add a button under Configuration >
Change button bar with RustEd.exe as its command and `-t "%P%N"` as its
parameters; place the cursor on a file and click the button.

The Edit menu provides undo, redo, cut, copy and paste. The Program > About
dialog shows application information, shortcuts and integration instructions.
Press Alt to show menu mnemonics, then a highlighted letter to open or activate
an item (for example, Alt+F, N creates a new file). Use Up/Down and Enter to
choose an item, or Escape to cancel. Recent files and backgrounds have
numbered or lettered entries for keyboard selection.
On Windows, Program > Transparency adjusts the editor and Find results
backgrounds live, without fading text or other controls. The range is 0–95%
transparency. The non-modal dialog leaves the rest of the app usable. OK saves
the setting for future launches; Cancel, Escape, or closing the dialog restores
the previous value.
Program > Background selects a JPEG background for the editor and Find results,
or None to restore the normal theme. The image is scaled to fill the window
without distortion and the choice is saved. Add `background-*.jpg` files to
`src/assets` and rebuild to include additional choices. The Background menu
is hidden when no matching images are bundled.
The toolbar beneath the file tabs opens Filter / Find and controls word wrap,
hidden characters and tailing for the current tab.
Word wrap and hidden-character markers also apply to the filter results.
File > Find / Replace (F4 or Ctrl+F) also offers Replace all, which uses the
current Find text and case-sensitivity setting. An empty replacement deletes
matches; an empty Find text does nothing. Replacements can be undone and are
disabled while tailing. Find and Replace each offer a dropdown of their last
10 nonempty values, shared across tabs for the current session.
The Options dropdown beside Search contains Case sensitive and Special chars.
Enable Special chars to match `^` at the start of a line and `$` at the end,
for example `^error` or `done$`. Other characters remain literal; turn the
option off to find literal `^` and `$`. Boundary-only matches are marked with
a vertical stroke. Replace all also honors these anchors:
`^` or `$` alone inserts at each line boundary, including the final empty line
after a trailing newline.
The Find bar offers five background colors for matching lines, defaulting to Dark Green. Search replaces
the previous highlights; changing the color updates the current highlights.
Matching text is white. Edited lines and Find results update immediately.
Newly tailed matches are highlighted automatically. Dark Gray uses the
editor background. The main editor is read-only while tailing.
Double-click a search result to jump to its line, shown in yellow text.
Use File > Go to line (Ctrl+G) to jump to a line and mark its line number white.
Use Ctrl+D, Ctrl+E and Ctrl+T respectively to toggle them.
Enabling tail reloads the file and discards any unsaved edits; editing actions
are disabled while tailing. Tail scrolling moves to the bottom-left of the editor.
Toolbar icons are embedded in the executable.
For `.json` files, the toolbar also offers Format JSON, which formats valid JSON
with two-space indentation. Invalid JSON is left unchanged and an error is shown
in the status bar. Formatting is undoable and is disabled while tailing.

Settings and history are stored in `%APPDATA%\rusted` (recent files and window
position).
