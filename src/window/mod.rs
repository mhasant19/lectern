//! A lectern document window.
//!
//! Layout (libadwaita):
//!
//! ```text
//! AdwApplicationWindow
//! └─ AdwToastOverlay
//!    └─ AdwToolbarView
//!       ├─ AdwHeaderBar   [Open] title [Save] [Edit] [Menu]
//!       ├─ AdwBanner      "make lectern the default" (first launch only)
//!       ├─ GtkSearchBar   find and replace (Ctrl+F, Ctrl+H)
//!       └─ GtkStack
//!          ├─ "empty"     AdwStatusPage with an Open button
//!          └─ "document"  GtkPaned: editor (edit mode only) | preview
//! ```
//!
//! View mode shows only the preview; edit mode (Ctrl+E) adds the editor on the
//! left with the preview updating live on the right.

mod actions;
mod find;
mod widgets;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

use adw::prelude::*;
use anyhow::Result;
use gtk::glib;

use crate::document::document_service;
use crate::editor::Editor;
use crate::markdown::markdown_to_safe_html;
use crate::preview::Preview;

/// Delay between the last keystroke and re-rendering the live preview.
const RENDER_DEBOUNCE: Duration = Duration::from_millis(150);

#[derive(Clone)]
pub struct LecternWindow {
    inner: Rc<Inner>,
}

struct Inner {
    app: adw::Application,
    widgets: widgets::Widgets,
    editor: Editor,
    preview: Preview,
    path: RefCell<Option<PathBuf>>,
    pending_render: RefCell<Option<glib::SourceId>>,
    /// Set once the user agreed to close despite unsaved changes.
    close_confirmed: Cell<bool>,
}

impl LecternWindow {
    pub fn new(app: &adw::Application) -> Self {
        let editor = Editor::new();

        let open_app = app.clone();
        let preview = Preview::new(move |path| {
            Self::open_in_new_window(&open_app, &path);
        });

        let widgets = widgets::Widgets::build(app, &editor, &preview);
        let inner = Rc::new(Inner {
            app: app.clone(),
            widgets,
            editor,
            preview,
            path: RefCell::default(),
            pending_render: RefCell::default(),
            close_confirmed: Cell::new(false),
        });

        let window = Self { inner };
        window.follow_style();
        window.connect_editor();
        find::connect(&window);
        actions::install(&window);
        window
    }

    /// Opens `path` in a fresh window (used for files from Files/CLI and
    /// links between documents).
    pub fn open_in_new_window(app: &adw::Application, path: &Path) -> Self {
        let window = Self::new(app);
        window.open(path);
        window.present();
        window
    }

    pub fn present(&self) {
        self.inner.widgets.window.present();
    }

    pub fn close(&self) {
        self.inner.widgets.window.close();
    }

    /// Loads `path` into this window; failures are reported as a toast.
    pub fn open(&self, path: &Path) {
        let result = self.try_open(path);
        self.report(result);
    }

    fn try_open(&self, path: &Path) -> Result<()> {
        let path = std::path::absolute(path)?;
        let loaded = document_service::load(&path)?;

        self.inner.preview.set_document_dir(path.parent());
        *self.inner.path.borrow_mut() = Some(path);
        self.inner.editor.load_text(&loaded.text);
        self.render_now();
        self.inner.widgets.stack.set_visible_child_name("document");
        self.update_title();
        actions::update_enabled(self);

        if loaded.had_invalid_utf8 {
            self.toast("File is not valid UTF-8; invalid bytes are shown as �");
        }
        Ok(())
    }

    /// Whether this window shows nothing yet and can take a document.
    fn is_empty(&self) -> bool {
        self.inner.path.borrow().is_none()
    }

    fn save(&self) -> Result<()> {
        let Some(path) = self.inner.path.borrow().clone() else {
            return Ok(());
        };

        document_service::save(&path, &self.inner.editor.text())?;
        self.inner.editor.mark_saved();
        Ok(())
    }

    /// Prints the rendered document to `target` once rendering has settled,
    /// then calls `done` with the outcome.
    pub fn export_pdf(
        &self,
        options: crate::export::PdfOptions,
        target: PathBuf,
        done: impl FnOnce(Result<()>) + 'static,
    ) {
        let view = self.inner.preview.widget().clone();
        self.inner.preview.when_ready(move || {
            crate::export::export_pdf(&view, options, &target, done);
        });
    }

    /// The window's error sink: every fallible user action ends here, so
    /// failures are logged once and shown to the user as a toast.
    fn report(&self, result: Result<()>) {
        if let Err(error) = result {
            log::error!("{error:#}");
            self.toast(&error.to_string());
        }
    }

    fn toast(&self, message: &str) {
        self.inner
            .widgets
            .toasts
            .add_toast(adw::Toast::new(message));
    }

    fn update_title(&self) {
        let path = self.inner.path.borrow();
        let Some(path) = path.as_deref() else { return };

        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let marker = if self.inner.editor.is_modified() {
            "• "
        } else {
            ""
        };
        let folder = path
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();

        self.inner
            .widgets
            .title
            .set_title(&format!("{marker}{name}"));
        self.inner.widgets.title.set_subtitle(&folder);
        self.inner.widgets.window.set_title(Some(&name));
    }

    /// Keeps the editor and preview in the system light/dark style.
    fn follow_style(&self) {
        let style = adw::StyleManager::default();
        let apply = self.weak_handler(|window| {
            let dark = adw::StyleManager::default().is_dark();
            window.inner.editor.set_dark(dark);
            window.inner.preview.set_dark(dark);
        });
        apply();
        style.connect_dark_notify(move |_| apply());
    }

    fn connect_editor(&self) {
        let schedule = self.weak_handler(Self::schedule_render);
        self.inner.editor.connect_changed(schedule);

        let retitle = self.weak_handler(Self::update_title);
        self.inner
            .editor
            .connect_modified_changed(move |_| retitle());

        let preview = self.inner.preview.clone();
        let paned = self.inner.widgets.paned.downgrade();
        self.inner.editor.connect_scrolled(move |fraction| {
            // Only sync while both panes are visible.
            if paned
                .upgrade()
                .is_some_and(|paned| paned.start_child().is_some_and(|c| c.is_visible()))
            {
                preview.scroll_to_fraction(fraction);
            }
        });
    }

    /// Debounces live-preview renders while typing.
    fn schedule_render(&self) {
        if let Some(source) = self.inner.pending_render.take() {
            source.remove();
        }

        let render = self.weak_handler(|window| {
            window.inner.pending_render.take();
            window.render_now();
        });
        let source = glib::timeout_add_local_once(RENDER_DEBOUNCE, render);
        *self.inner.pending_render.borrow_mut() = Some(source);
    }

    fn render_now(&self) {
        if let Some(source) = self.inner.pending_render.take() {
            source.remove();
        }
        let html = markdown_to_safe_html(&self.inner.editor.text());
        self.inner.preview.show_html(html);
    }

    /// Wraps `f` in a closure that holds the window weakly, so signal
    /// handlers stored inside the window's widgets do not keep it alive.
    fn weak_handler(&self, f: impl Fn(&Self) + 'static) -> impl Fn() + 'static {
        let weak: Weak<Inner> = Rc::downgrade(&self.inner);
        move || {
            if let Some(inner) = weak.upgrade() {
                f(&Self { inner });
            }
        }
    }
}
