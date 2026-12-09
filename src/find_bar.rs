//! The find and replace bar shown under the header (Ctrl+F, Ctrl+H).
//!
//! The bar only collects the query and displays the result. It never searches
//! anything itself: the window sends the query to the editor in edit mode
//! and to the preview in view mode. Buttons trigger `win.find-*` and
//! `win.replace*` actions, so the same actions also handle the shortcuts.

use adw::prelude::*;

/// What the user is looking for.
#[derive(Clone, Debug, Default)]
pub struct FindQuery {
    pub text: String,
    pub case_sensitive: bool,
    /// Treat `text` as a regular expression. The editor uses PCRE syntax
    /// (GLib) and the preview uses JavaScript syntax; common patterns work
    /// the same in both.
    pub regex: bool,
}

/// The outcome of a search, as shown next to the entry.
#[derive(Clone, Debug, PartialEq)]
pub enum FindStatus {
    /// No query, or the matches are still being counted.
    Idle,
    /// `current` is the 1-based position of the selected match, or 0 when
    /// the selection is not on a match.
    Matches { current: u32, total: u32 },
    /// The regular expression does not compile.
    Error(String),
}

impl FindStatus {
    fn label(&self) -> String {
        match self {
            Self::Idle => String::new(),
            Self::Matches { total: 0, .. } => "No matches".into(),
            Self::Matches { current: 0, total } => format!("{total} matches"),
            Self::Matches { current, total } => format!("{current} of {total}"),
            Self::Error(_) => "Invalid pattern".into(),
        }
    }
}

/// Cheap to clone; all clones drive the same widgets.
#[derive(Clone)]
pub struct FindBar {
    pub bar: gtk::SearchBar,
    pub entry: gtk::SearchEntry,
    pub replace_entry: gtk::Entry,
    replace_row: gtk::Box,
    case_sensitive: gtk::ToggleButton,
    regex: gtk::ToggleButton,
    status: gtk::Label,
}

impl FindBar {
    pub fn new() -> Self {
        let entry = gtk::SearchEntry::builder()
            .placeholder_text("Find")
            .hexpand(true)
            .build();
        let status = gtk::Label::builder()
            .css_classes(["dim-label", "numeric"])
            .build();
        let case_sensitive = text_toggle("Aa", "Match Case");
        let regex = text_toggle(".*", "Regular Expression");

        let find_row = row();
        find_row.append(&entry);
        find_row.append(&status);
        find_row.append(&icon_button(
            "go-up-symbolic",
            "Previous Match (Shift+Enter)",
            "win.find-previous",
        ));
        find_row.append(&icon_button(
            "go-down-symbolic",
            "Next Match (Enter)",
            "win.find-next",
        ));
        find_row.append(&case_sensitive);
        find_row.append(&regex);
        find_row.append(&icon_button(
            "edit-find-replace-symbolic",
            "Replace (Ctrl+H)",
            "win.find-replace",
        ));

        let replace_entry = gtk::Entry::builder()
            .placeholder_text("Replace")
            .hexpand(true)
            .build();
        let replace_row = row();
        replace_row.append(&replace_entry);
        replace_row.append(&text_button("Replace", "win.replace"));
        replace_row.append(&text_button("Replace All", "win.replace-all"));

        let rows = gtk::Box::new(gtk::Orientation::Vertical, 6);
        rows.append(&find_row);
        rows.append(&replace_row);

        let bar = gtk::SearchBar::builder()
            .child(&adw::Clamp::builder().maximum_size(720).child(&rows).build())
            .show_close_button(true)
            .build();
        // Lets the bar close itself when Escape is pressed in the entry.
        bar.connect_entry(&entry);

        let find_bar = Self {
            bar,
            entry,
            replace_entry,
            replace_row,
            case_sensitive,
            regex,
            status,
        };
        find_bar.connect_keys();
        find_bar
    }

    pub fn query(&self) -> FindQuery {
        FindQuery {
            text: self.entry.text().into(),
            case_sensitive: self.case_sensitive.is_active(),
            regex: self.regex.is_active(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.bar.is_search_mode()
    }

    /// Reveals the bar, with or without the replace row, and focuses the
    /// find entry with its text selected so typing replaces it.
    pub fn open(&self, replace: bool) {
        self.set_replace_visible(replace);
        self.bar.set_search_mode(true);
        self.entry.grab_focus();
        self.entry.select_region(0, -1);
    }

    pub fn set_replace_visible(&self, visible: bool) {
        self.replace_row.set_visible(visible);
    }

    pub fn show_status(&self, status: &FindStatus) {
        self.status.set_label(&status.label());

        let error = match status {
            FindStatus::Error(message) => Some(message.as_str()),
            _ => None,
        };
        self.status.set_tooltip_text(error);
        if error.is_some() {
            self.entry.add_css_class("error");
        } else {
            self.entry.remove_css_class("error");
        }
    }

    /// Calls `callback` whenever the text or an option changes. The entry
    /// reports text changes after a short typing pause.
    pub fn connect_query_changed(&self, callback: impl Fn() + 'static) {
        let callback = std::rc::Rc::new(callback);

        let on_text = callback.clone();
        self.entry.connect_search_changed(move |_| on_text());
        for toggle in [&self.case_sensitive, &self.regex] {
            let on_toggle = callback.clone();
            toggle.connect_toggled(move |_| on_toggle());
        }
    }

    /// Calls `callback` when the bar is hidden (close button or Escape).
    pub fn connect_closed(&self, callback: impl Fn() + 'static) {
        self.bar.connect_search_mode_enabled_notify(move |bar| {
            if !bar.is_search_mode() {
                callback();
            }
        });
    }

    /// Enter goes to the next match and Shift+Enter to the previous one;
    /// Enter in the replace entry replaces the current match.
    fn connect_keys(&self) {
        self.entry.connect_activate(|entry| {
            let _ = entry.activate_action("win.find-next", None);
        });
        self.replace_entry.connect_activate(|entry| {
            let _ = entry.activate_action("win.replace", None);
        });

        // Capture phase: the entry's inner text widget would otherwise
        // consume Enter as a plain activation first.
        let shift_enter = gtk::EventControllerKey::new();
        shift_enter.set_propagation_phase(gtk::PropagationPhase::Capture);
        shift_enter.connect_key_pressed(|controller, key, _, modifiers| {
            let is_enter = matches!(key, gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter);
            if !is_enter || !modifiers.contains(gtk::gdk::ModifierType::SHIFT_MASK) {
                return gtk::glib::Propagation::Proceed;
            }
            if let Some(widget) = controller.widget() {
                let _ = widget.activate_action("win.find-previous", None);
            }
            gtk::glib::Propagation::Stop
        });
        self.entry.add_controller(shift_enter);
    }
}

fn row() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, 6)
}

fn text_toggle(label: &str, tooltip: &str) -> gtk::ToggleButton {
    gtk::ToggleButton::builder()
        .label(label)
        .tooltip_text(tooltip)
        .css_classes(["flat", "monospace"])
        .build()
}

fn icon_button(icon: &str, tooltip: &str, action: &str) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .action_name(action)
        .css_classes(["flat"])
        .build()
}

fn text_button(label: &str, action: &str) -> gtk::Button {
    gtk::Button::builder()
        .label(label)
        .action_name(action)
        .build()
}
