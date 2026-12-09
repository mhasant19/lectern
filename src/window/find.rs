//! Find and replace for a document window.
//!
//! The find bar searches whatever the user is reading: the Markdown source in
//! edit mode, the rendered preview in view mode. Only that pane shows
//! matches. Replacing always edits the source, so opening the replace row
//! switches to edit mode.

use adw::prelude::*;

use super::LecternWindow;
use crate::find_bar::FindStatus;

/// Re-runs the search when the query changes, keeps the editor's match count
/// current, and clears the matches when the bar closes.
pub fn connect(window: &LecternWindow) {
    let find_bar = &window.inner.widgets.find_bar;

    find_bar.connect_query_changed(window.weak_handler(LecternWindow::refresh_find));
    find_bar.connect_closed(window.weak_handler(LecternWindow::close_find));

    let show_count = window.weak_handler(|window| {
        if window.is_editing() && window.inner.widgets.find_bar.is_open() {
            window.show_find_status(&window.inner.editor.find_status());
        }
    });
    window.inner.editor.connect_find_changed(show_count);
}

impl LecternWindow {
    /// Opens the find bar; with `replace` it also shows the replace row and
    /// switches to edit mode first.
    pub(super) fn open_find(&self, replace: bool) {
        if replace && !self.is_editing() {
            self.inner
                .widgets
                .window
                .change_action_state("edit-mode", &true.to_variant());
        }
        self.inner.widgets.find_bar.open(replace);
        self.refresh_find();
    }

    /// Called when edit mode changes, because the searched pane changes too.
    pub(super) fn on_find_target_changed(&self) {
        let find_bar = &self.inner.widgets.find_bar;
        if !self.is_editing() {
            find_bar.set_replace_visible(false);
        }
        if find_bar.is_open() {
            self.refresh_find();
        }
    }

    pub(super) fn find_step(&self, forward: bool) {
        if !self.inner.widgets.find_bar.is_open() {
            return self.open_find(false);
        }

        if self.is_editing() {
            self.inner.editor.find_step(forward);
            self.show_find_status(&self.inner.editor.find_status());
        } else {
            let find_bar = self.inner.widgets.find_bar.clone();
            self.inner
                .preview
                .find_step(forward, move |status| find_bar.show_status(&status));
        }
    }

    pub(super) fn replace_current(&self) {
        let replacement = self.inner.widgets.find_bar.replace_entry.text();
        let result = self.inner.editor.replace_current(&replacement);
        self.report(result.map_err(Into::into));
        self.show_find_status(&self.inner.editor.find_status());
    }

    pub(super) fn replace_all(&self) {
        let replacement = self.inner.widgets.find_bar.replace_entry.text();
        match self.inner.editor.replace_all(&replacement) {
            Ok(count) => {
                log::info!("replaced {count} matches");
                self.toast(&format!("Replaced {count} matches"));
            }
            Err(error) => self.report(Err(error.into())),
        }
    }

    /// Searches the active pane with the current query and clears the other.
    fn refresh_find(&self) {
        let query = self.inner.widgets.find_bar.query();
        let editor = &self.inner.editor;
        let preview = &self.inner.preview;

        if query.text.is_empty() || !self.inner.widgets.find_bar.is_open() {
            editor.clear_find();
            preview.clear_find();
            return self.show_find_status(&FindStatus::Idle);
        }

        log::debug!(
            "find {query:?} in the {}",
            if self.is_editing() {
                "editor"
            } else {
                "preview"
            }
        );
        if self.is_editing() {
            preview.clear_find();
            editor.find(&query);
            self.show_find_status(&editor.find_status());
        } else {
            editor.clear_find();
            let find_bar = self.inner.widgets.find_bar.clone();
            preview.find(&query, move |status| find_bar.show_status(&status));
        }
    }

    fn close_find(&self) {
        self.refresh_find();
        if self.is_editing() {
            self.inner.editor.focus();
        }
    }

    fn show_find_status(&self, status: &FindStatus) {
        self.inner.widgets.find_bar.show_status(status);
    }

    fn is_editing(&self) -> bool {
        self.inner.editor.widget().is_visible()
    }
}
