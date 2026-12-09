# Lectern

A GNOME Markdown viewer and editor written in Rust with GTK 4, libadwaita and WebKitGTK 6.

- Opens `.md` files rendered, in view mode.
- **Ctrl+E** (or the pencil button) switches to edit mode: an editor and a live preview side by side.
- Find (**Ctrl+F**) in the rendered page or, in edit mode, in the source, with Match Case and regular-expression options. Find and Replace (**Ctrl+H**) edits the source.
- Renders math with KaTeX (`$x$`, `$$…$$`, `` $`x`$ ``, ```` ```math ````) and Mermaid diagrams (```` ```mermaid ````).
- Exports to PDF (**Ctrl+Shift+E**) with selectable text and embedded fonts. Page size defaults to A4; Letter, Legal, A3, A5, landscape, margins and font size (6–24 pt, default 11) can be chosen per export or saved as the default.
- Can make itself the default app for Markdown files, and always appears in Files' "Open With".

## Install

### Debian / Ubuntu package

Download `lectern_*_amd64.deb` from the [latest release](https://github.com/mhasant19/lectern/releases/latest), then:

```sh
sudo apt install ./lectern_*_amd64.deb
```

Requires Ubuntu 24.04 or newer, or Debian 13 or newer. To build the package yourself, run `make deb`; it is written to `target/debian/`.

On first launch Lectern offers to become the default Markdown app. You can also do this later from the main menu.

### Manual build

```sh
make install                 # installs to /usr/local and makes Lectern the default for Markdown
make install PREFIX=~/.local # per-user install
make uninstall
```

### Build dependencies

Ubuntu 24.04 or newer, Debian 13 or newer, or Fedora 40 or newer:

```sh
# Debian/Ubuntu
sudo apt install libgtk-4-dev libadwaita-1-dev libwebkitgtk-6.0-dev libgtksourceview-5-dev poppler-utils
# Fedora
sudo dnf install gtk4-devel libadwaita-devel webkitgtk6.0-devel gtksourceview5-devel poppler-utils

cargo install cargo-deb
```

`poppler-utils` is only needed for `make check-pdf`.

## Usage

```sh
lectern notes.md                         # open in a window
lectern --export-pdf notes.pdf notes.md  # export with the saved PDF defaults and exit
```

| Shortcut | Action |
|---|---|
| Ctrl+O | Open |
| Ctrl+S | Save |
| Ctrl+R | Reload the file from disk |
| Ctrl+E | Toggle edit mode |
| Ctrl+Shift+E | Export PDF |
| Ctrl+F / Ctrl+H | Find / Find and Replace |
| Enter, Ctrl+G / Shift+Enter, Ctrl+Shift+G | Next / previous match |
| Escape | Close the find bar |
| Ctrl+plus / Ctrl+minus / Ctrl+0 | Zoom preview |
| Ctrl+W / Ctrl+Q | Close window / Quit |

Settings are stored in `~/.config/lectern/settings.ini`. Set `RUST_LOG=debug` for verbose logs.

## Development

| Command | Purpose |
|---|---|
| `make run ARGS=file.md` | Run a debug build |
| `make test` | Unit tests |
| `make lint` / `make fmt` | Clippy / rustfmt |
| `make check-pdf` | Export the kitchen-sink sample and check fonts, text and page size |
| `make vendor` / `make vendor-verify` | Re-download / verify the pinned KaTeX and Mermaid builds |

See [docs/architecture.md](docs/architecture.md) for how it fits together.

## License

GPL-3.0-or-later. Bundled KaTeX and Mermaid are MIT-licensed; their licenses are in `web/vendor/`.
