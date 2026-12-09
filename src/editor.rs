//! The Markdown source editor (GtkSourceView 5).
//!
//! The buffer is the single source of truth for the document text and its
//! modified flag; the window reads both from here rather than keeping copies.

use gtk::prelude::*;
use sourceview5::prelude::*;

use crate::find_bar::{FindQuery, FindStatus};

#[derive(Clone)]
pub struct Editor {
    scroller: gtk::ScrolledWindow,
    view: sourceview5::View,
    buffer: sourceview5::Buffer,
    /// Find and replace state. Matches are highlighted only while a query is set.
    search: sourceview5::SearchContext,
}

impl Editor {
    pub fn new() -> Self {
        let language = sourceview5::LanguageManager::default().language("markdown");
        let buffer = sourceview5::Buffer::builder()
            .highlight_syntax(true)
            .build();
        buffer.set_language(language.as_ref());

        let view = sourceview5::View::builder()
            .buffer(&buffer)
            .monospace(true)
            .wrap_mode(gtk::WrapMode::WordChar)
            .show_line_numbers(true)
            .highlight_current_line(true)
            .auto_indent(true)
            .insert_spaces_instead_of_tabs(true)
            .tab_width(4)
            .top_margin(12)
            .bottom_margin(12)
            .left_margin(8)
            .right_margin(12)
            .build();

        let scroller = gtk::ScrolledWindow::builder()
            .child(&view)
            .hexpand(true)
            .vexpand(true)
            .build();

        let search_settings = sourceview5::SearchSettings::builder()
            .wrap_around(true)
            .build();
        let search = sourceview5::SearchContext::new(&buffer, Some(&search_settings));
        search.set_highlight(false);

        Self {
            scroller,
            view,
            buffer,
            search,
        }
    }

    pub fn widget(&self) -> &gtk::ScrolledWindow {
        &self.scroller
    }

    pub fn text(&self) -> String {
        let (start, end) = self.buffer.bounds();
        self.buffer.text(&start, &end, true).into()
    }

    /// Replaces the content without creating an undo step and marks it unmodified.
    pub fn load_text(&self, text: &str) {
        self.buffer.begin_irreversible_action();
        self.buffer.set_text(text);
        self.buffer.end_irreversible_action();
        self.buffer.place_cursor(&self.buffer.start_iter());
        self.buffer.set_modified(false);
    }

    pub fn is_modified(&self) -> bool {
        self.buffer.is_modified()
    }

    pub fn mark_saved(&self) {
        self.buffer.set_modified(false);
    }

    pub fn focus(&self) {
        self.view.grab_focus();
    }

    /// Follows the libadwaita light/dark style with GtkSourceView's matching schemes.
    pub fn set_dark(&self, dark: bool) {
        let name = if dark { "Adwaita-dark" } else { "Adwaita" };
        let scheme = sourceview5::StyleSchemeManager::default().scheme(name);
        self.buffer.set_style_scheme(scheme.as_ref());
    }

    pub fn connect_changed(&self, callback: impl Fn() + 'static) {
        self.buffer.connect_changed(move |_| callback());
    }

    pub fn connect_modified_changed(&self, callback: impl Fn(bool) + 'static) {
        self.buffer
            .connect_modified_changed(move |buffer| callback(buffer.is_modified()));
    }

    /// Reports the scroll position as a fraction (0 = top, 1 = bottom).
    pub fn connect_scrolled(&self, callback: impl Fn(f64) + 'static) {
        self.scroller
            .vadjustment()
            .connect_value_changed(move |adjustment| {
                let range = adjustment.upper() - adjustment.page_size() - adjustment.lower();
                if range > 0.0 {
                    callback((adjustment.value() - adjustment.lower()) / range);
                }
            });
    }

    /// Highlights every match of `query` and selects the first one at or
    /// after the cursor, so refining the query while typing keeps the
    /// selection on the same spot.
    pub fn find(&self, query: &FindQuery) {
        let settings = self.search.settings();
        settings.set_case_sensitive(query.case_sensitive);
        settings.set_regex_enabled(query.regex);
        settings.set_search_text(Some(query.text.as_str()).filter(|text| !text.is_empty()));
        self.search.set_highlight(true);

        let (start, _) = self.selection_or_cursor();
        self.select_match(self.search.forward(&start));
    }

    /// Selects the next (or previous) match, wrapping around the document.
    pub fn find_step(&self, forward: bool) {
        let (start, end) = self.selection_or_cursor();
        let found = if forward {
            self.search.forward(&end)
        } else {
            self.search.backward(&start)
        };
        self.select_match(found);
    }

    /// Replaces the selected match and moves to the next one. When the
    /// selection is not a match it only moves to the next match, so the
    /// user always sees what will be replaced first. With a regex query,
    /// `\0`…`\9` in `replacement` insert the captured groups.
    pub fn replace_current(&self, replacement: &str) -> Result<(), gtk::glib::Error> {
        if let Some((mut start, mut end)) = self.buffer.selection_bounds()
            && self.search.occurrence_position(&start, &end) > 0
        {
            self.search.replace(&mut start, &mut end, replacement)?;
            // Continue after the inserted text so it is never matched again.
            self.buffer.place_cursor(&end);
        }

        self.find_step(true);
        Ok(())
    }

    /// Replaces every match as one undo step and returns how many were replaced.
    pub fn replace_all(&self, replacement: &str) -> Result<u32, gtk::glib::Error> {
        self.search.replace_all(replacement)
    }

    /// Removes the query and its highlighting.
    pub fn clear_find(&self) {
        self.search.settings().set_search_text(None);
        self.search.set_highlight(false);
    }

    pub fn find_status(&self) -> FindStatus {
        if let Some(error) = self.search.regex_error() {
            return FindStatus::Error(error.message().into());
        }

        // -1 while GtkSourceView is still scanning the buffer; the
        // count-changed signal fires once it is done.
        let Ok(total) = u32::try_from(self.search.occurrences_count()) else {
            return FindStatus::Idle;
        };
        let current = self
            .buffer
            .selection_bounds()
            .map(|(start, end)| self.search.occurrence_position(&start, &end))
            .and_then(|position| u32::try_from(position).ok())
            .unwrap_or(0);

        FindStatus::Matches { current, total }
    }

    /// Calls `callback` when the match count or the pattern's validity
    /// changes, both of which are computed asynchronously.
    pub fn connect_find_changed(&self, callback: impl Fn() + 'static) {
        let callback = std::rc::Rc::new(callback);
        let on_count = callback.clone();
        self.search
            .connect_occurrences_count_notify(move |_| on_count());
        self.search.connect_regex_error_notify(move |_| callback());
    }

    fn selection_or_cursor(&self) -> (gtk::TextIter, gtk::TextIter) {
        self.buffer.selection_bounds().unwrap_or_else(|| {
            let cursor = self.buffer.iter_at_mark(&self.buffer.get_insert());
            (cursor, cursor)
        })
    }

    fn select_match(&self, found: Option<(gtk::TextIter, gtk::TextIter, bool)>) {
        let Some((start, end, _wrapped)) = found else {
            return;
        };
        self.buffer.select_range(&start, &end);
        self.view
            .scroll_to_mark(&self.buffer.get_insert(), 0.25, false, 0.0, 0.0);
    }
}
