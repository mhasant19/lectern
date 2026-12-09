# Architecture

Lectern is a native GNOME application. Rust and GTK own the window, the editor and all state. A WebKitGTK view displays the rendered document. Markdown is parsed in Rust, and the web view only does what needs a browser engine: typesetting math, drawing diagrams and printing.

## Components

```mermaid
flowchart LR
    Files[Files or command line] --> App[Application]
    App --> Window[Document window]
    Window --> Editor[Source editor]
    Window --> FindBar[Find bar]
    Window --> Preview[Preview web view]
    Window --> Document[Document service]
    Window --> Export[PDF export]
    Editor -- text --> Markdown[Markdown renderer]
    Markdown -- sanitized HTML --> Preview
    Preview -- assets and images --> Scheme[lectern scheme handler]
    Export -- prints --> Preview
    Window --> DefaultApp[Default app service]
    Export --> Settings[Settings file]
```

| Component | Responsibility |
|---|---|
| Application | Command line, opening files (one window per file), app actions, `--export-pdf` mode |
| Document window | libadwaita layout, view and edit modes, actions and shortcuts, reloading the file from disk, unsaved-changes guard (on close and on reload). Every user-visible error passes through its single error sink, which logs and shows a toast. |
| Source editor | GtkSourceView buffer. It is the single source of truth for the document text and its modified flag. It also searches and replaces in the source. |
| Find bar | Collects the query (text, match case, regular expression) and shows the match count. It does no searching itself. |
| Markdown renderer | comrak (GitHub-flavoured Markdown, math, front matter), then ammonia. It has no GTK dependency and is unit-tested. |
| Preview web view | Shows the HTML, counts render requests and reports when every render has finished. It also decides what happens to links. |
| lectern scheme handler | Serves the embedded web assets, plus files from the open document's directory only |
| Document service | Lossy UTF-8 loading and atomic saving |
| PDF export | Export dialog and WebKitGTK print-to-file |
| Settings file | PDF defaults and whether the default-app banner has been shown |
| Default app service | Checks and sets the default handler for Markdown types through GIO |

## Rendering

```mermaid
sequenceDiagram
    participant Editor
    participant Window
    participant Renderer as Markdown renderer
    participant Page as Preview page
    Editor->>Window: text changed
    Window->>Window: wait 150 ms for more typing
    Window->>Renderer: render text
    Renderer-->>Window: sanitized HTML
    Window->>Page: update with HTML and theme
    Page->>Page: KaTeX, then Mermaid, then fonts
    Page-->>Window: update finished
```

- The page shell, KaTeX, Mermaid and fonts are compiled into the binary and served from `lectern://app/`. The preview works offline, and every install method serves the same files.
- The page base URL is `lectern://doc/`, which maps to the document's directory, so relative images work. The handler refuses any path that resolves outside that directory. The web view has no `file://` access.
- Untrusted Markdown is protected in two ways. Ammonia removes scripts, event handlers and `javascript:` links. The page's Content Security Policy only allows scripts from `lectern://app/`.
- The web view never navigates away from the page. Web and mail links open in the browser, links to local Markdown files open in a new window, and links to a heading or footnote in the same document scroll the preview, whether activated by mouse, keyboard or a screen reader. Everything else is blocked.

## Find and replace

The find bar searches the pane the user is reading. In edit mode that is the Markdown source, and in view mode it is the rendered page. Only that pane shows matches. Replacing always edits the source, so Ctrl+H switches to edit mode.

```mermaid
flowchart LR
    Bar[Find bar] -- query --> Window
    Window -- edit mode --> Editor[GtkSourceView search]
    Window -- view mode --> Page[Page script find]
    Editor -- match count --> Bar
    Page -- match count --> Bar
```

- The editor uses GtkSourceView's search context. Regular expressions use PCRE syntax, and `\0` to `\9` in the replacement insert captured groups. Replace All is a single undo step.
- The page joins the visible text and maps each match back to DOM ranges, so a match can span inline formatting such as bold text. Text in different blocks is separated by a line break, so a match never runs from one paragraph into the next. Regular expressions use JavaScript syntax. Hidden MathML copies of formulas are skipped.
- Matches are painted with the CSS Custom Highlight API, so the DOM is never modified. The page keeps the query and re-applies it after each render. WebKitGTK versions without that API (before 2.44) show only the current match, as the selection.
- The print stylesheet makes the highlight colours transparent, so an open find bar never marks up an exported PDF.

## PDF export

The export waits until every requested render has finished. It then prints the web view with WebKitGTK's print operation to GTK's "Print to File" backend, with no dialog. Paper size, orientation and margins come from a GTK page setup, and the print stylesheet sets no page size of its own. The chosen font size is set as the print stylesheet's base size just before printing; headings, code and math are sized relative to it, so they scale with it, while Mermaid diagrams keep their size and the on-screen preview is unaffected. Three choices keep diagrams and equations intact:

- Mermaid runs with HTML labels turned off, so labels are SVG text rather than HTML embedded in SVG.
- KaTeX fonts are embedded locally, and printing waits for fonts to finish loading.
- Fonts fall back to Noto, including CJK and emoji, so every glyph is embedded.

`make check-pdf` checks the result: every font is embedded, a diagram label, CJK text and a math symbol can be extracted, the page is A4, and an 18 pt export takes more pages than the default.

## Default application

Packages must not change a user's MIME defaults. Lectern therefore offers to become the default itself: a banner on the first launch, and a menu item after that. It writes the same per-user setting that Files writes. `make install` sets it directly for the installing user. The desktop entry declares the Markdown types, so every install method adds Lectern to "Open With".

## Packaging

| Format | How |
|---|---|
| deb | `make deb` (cargo-deb). Library dependencies are computed from the binary. |
| Manual | `make install` / `make uninstall`, supporting `PREFIX` and `DESTDIR` |
| rpm, AppImage | Planned. See the plan document. |
