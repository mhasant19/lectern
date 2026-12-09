//! Window actions (`win.*`), their keyboard shortcuts, and the window-level
//! signal handlers (close guard, drag and drop, default-app banner).

use adw::prelude::*;
use gtk::{gio, glib};

use super::LecternWindow;
use crate::default_app_service;
use crate::export::{self, ExportRequest};
use crate::settings::Settings;

/// Keyboard shortcuts for window actions. The first entry of each list is
/// the one shown in menus.
const ACCELS: &[(&str, &[&str])] = &[
    ("win.open", &["<Control>o"]),
    ("win.save", &["<Control>s"]),
    ("win.reload", &["<Control>r"]),
    ("win.edit-mode", &["<Control>e"]),
    ("win.export-pdf", &["<Control><Shift>e"]),
    ("win.find", &["<Control>f"]),
    ("win.find-replace", &["<Control>h"]),
    ("win.find-next", &["<Control>g"]),
    ("win.find-previous", &["<Control><Shift>g"]),
    (
        "win.zoom-in",
        &["<Control>plus", "<Control>equal", "<Control>KP_Add"],
    ),
    ("win.zoom-out", &["<Control>minus", "<Control>KP_Subtract"]),
    ("win.zoom-reset", &["<Control>0", "<Control>KP_0"]),
    ("window.close", &["<Control>w"]),
];

/// The shortcut menus display for `action`, if it has one.
pub fn primary_accel(action: &str) -> Option<&'static str> {
    let (_, accels) = ACCELS.iter().find(|(name, _)| *name == action)?;
    accels.first().copied()
}

/// Actions that need an open document.
const DOCUMENT_ACTIONS: [&str; 13] = [
    "save",
    "reload",
    "edit-mode",
    "export-pdf",
    "find",
    "find-replace",
    "find-next",
    "find-previous",
    "replace",
    "replace-all",
    "zoom-in",
    "zoom-out",
    "zoom-reset",
];

pub fn install(window: &LecternWindow) {
    let gtk_window = &window.inner.widgets.window;

    gtk_window.add_action(&simple(window, "open", LecternWindow::choose_file));
    gtk_window.add_action(&simple(window, "save", |w| w.report(w.save())));
    gtk_window.add_action(&simple(window, "reload", LecternWindow::reload));
    gtk_window.add_action(&simple(window, "export-pdf", LecternWindow::choose_export));
    gtk_window.add_action(&simple(window, "make-default", LecternWindow::make_default));
    gtk_window.add_action(&simple(window, "zoom-in", |w| w.inner.preview.zoom(1)));
    gtk_window.add_action(&simple(window, "zoom-out", |w| w.inner.preview.zoom(-1)));
    gtk_window.add_action(&simple(window, "zoom-reset", |w| w.inner.preview.zoom(0)));
    gtk_window.add_action(&simple(window, "find", |w| w.open_find(false)));
    gtk_window.add_action(&simple(window, "find-replace", |w| w.open_find(true)));
    gtk_window.add_action(&simple(window, "find-next", |w| w.find_step(true)));
    gtk_window.add_action(&simple(window, "find-previous", |w| w.find_step(false)));
    gtk_window.add_action(&simple(window, "replace", LecternWindow::replace_current));
    gtk_window.add_action(&simple(window, "replace-all", LecternWindow::replace_all));
    gtk_window.add_action(&edit_mode_action(window));

    for (action, accels) in ACCELS {
        window.inner.app.set_accels_for_action(action, accels);
    }

    connect_close_guard(window);
    connect_file_drop(window);
    offer_default_app_once(window);
    update_enabled(window);
}

/// Enables document actions only once a document is loaded.
pub fn update_enabled(window: &LecternWindow) {
    let has_document = !window.is_empty();
    for name in DOCUMENT_ACTIONS {
        let action = window.inner.widgets.window.lookup_action(name);
        if let Some(action) = action.and_downcast::<gio::SimpleAction>() {
            action.set_enabled(has_document);
        }
    }
}

impl LecternWindow {
    fn choose_file(&self) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Markdown"));
        filter.add_mime_type("text/markdown");
        filter.add_suffix("md");
        filter.add_suffix("markdown");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);

        let dialog = gtk::FileDialog::builder()
            .title("Open Markdown File")
            .filters(&filters)
            .build();
        let this = self.clone();
        dialog.open(
            Some(&self.inner.widgets.window),
            None::<&gio::Cancellable>,
            move |result| {
                if let Some(path) = result.ok().and_then(|file| file.path()) {
                    this.open_here_or_new(&path);
                }
            },
        );
    }

    /// Reuses this window if it is still empty, otherwise opens another one.
    fn open_here_or_new(&self, path: &std::path::Path) {
        if self.is_empty() {
            self.open(path);
        } else {
            Self::open_in_new_window(&self.inner.app, path);
        }
    }

    fn set_edit_mode(&self, editing: bool) {
        let widgets = &self.inner.widgets;
        self.inner.editor.widget().set_visible(editing);

        if editing {
            widgets.paned.set_position(widgets.paned.width() / 2);
            self.inner.editor.focus();
        }
        self.on_find_target_changed();
        log::debug!("edit mode: {editing}");
    }

    fn choose_export(&self) {
        let defaults = Settings::load().pdf;
        let source = self.inner.path.borrow().clone();
        let this = self.clone();

        export::present_dialog(
            &self.inner.widgets.window,
            defaults,
            source.as_deref(),
            move |request| {
                this.run_export(request);
            },
        );
    }

    fn run_export(&self, request: ExportRequest) {
        if request.remember {
            let settings = Settings {
                pdf: request.options,
                ..Settings::load()
            };
            self.report(settings.save());
        }

        let this = self.clone();
        let target = request.target.clone();
        self.export_pdf(
            request.options,
            request.target,
            move |result| match result {
                Ok(()) => this.toast_exported(&target),
                Err(error) => this.report(Err(error)),
            },
        );
    }

    fn toast_exported(&self, target: &std::path::Path) {
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        let toast = adw::Toast::builder()
            .title(format!("Exported “{name}”"))
            .button_label("Open")
            .build();

        let file = gio::File::for_path(target);
        let window = self.inner.widgets.window.clone();
        toast.connect_button_clicked(move |_| {
            gtk::FileLauncher::new(Some(&file)).launch(
                Some(&window),
                None::<&gio::Cancellable>,
                |_| {},
            );
        });
        self.inner.widgets.toasts.add_toast(toast);
    }

    /// Re-reads the file from disk, e.g. after another program changed it.
    /// Unsaved edits are only thrown away after the user agrees.
    fn reload(&self) {
        if self.inner.editor.is_modified() {
            confirm_reload(self);
        } else {
            self.reload_now();
        }
    }

    fn reload_now(&self) {
        let Some(path) = self.inner.path.borrow().clone() else {
            return;
        };
        log::info!("reloading {}", path.display());
        self.open(&path);
    }

    fn make_default(&self) {
        let result = default_app_service::make_default();
        let succeeded = result.is_ok();
        self.report(result);

        if succeeded {
            self.inner.widgets.banner.set_revealed(false);
            self.toast("Lectern now opens Markdown files");
        }
    }
}

/// A stateless `win.<name>` action calling `f` on this window.
fn simple(
    window: &LecternWindow,
    name: &str,
    f: impl Fn(&LecternWindow) + 'static,
) -> gio::SimpleAction {
    let action = gio::SimpleAction::new(name, None);
    let handler = window.weak_handler(f);
    action.connect_activate(move |_, _| handler());
    action
}

/// Boolean state drives the header toggle button and Ctrl+E alike.
fn edit_mode_action(window: &LecternWindow) -> gio::SimpleAction {
    let action = gio::SimpleAction::new_stateful("edit-mode", None, &false.to_variant());
    let weak = std::rc::Rc::downgrade(&window.inner);

    action.connect_change_state(move |action, value| {
        let Some(inner) = weak.upgrade() else { return };
        let editing = value.and_then(bool::from_variant).unwrap_or(false);
        action.set_state(&editing.to_variant());
        LecternWindow { inner }.set_edit_mode(editing);
    });
    action
}

/// Asks before closing a window with unsaved edits, and owns the window's
/// state for as long as the window is open.
///
/// Every other handler holds the state weakly (to avoid reference cycles), so
/// something must hold it strongly or it is freed as soon as the window is
/// created and every action silently stops working. That owner is this
/// handler: it keeps a strong reference until the close actually proceeds,
/// then releases it so the state can be freed.
fn connect_close_guard(window: &LecternWindow) {
    let owner = std::cell::RefCell::new(Some(window.clone()));

    window.inner.widgets.window.connect_close_request(move |_| {
        let Some(window) = owner.borrow().clone() else {
            return glib::Propagation::Proceed;
        };

        let may_close = window.inner.close_confirmed.get() || !window.inner.editor.is_modified();
        if !may_close {
            confirm_discard(&window);
            return glib::Propagation::Stop;
        }

        log::debug!("closing window, releasing its state");
        owner.take();
        glib::Propagation::Proceed
    });
}

fn confirm_discard(window: &LecternWindow) {
    let dialog = adw::AlertDialog::new(
        Some("Save Changes?"),
        Some("Unsaved changes will be lost if you close now."),
    );
    dialog.add_responses(&[
        ("cancel", "_Cancel"),
        ("discard", "_Discard"),
        ("save", "_Save"),
    ]);
    dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
    dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("save"));
    dialog.set_close_response("cancel");

    let this = window.clone();
    dialog.connect_response(None, move |_, response| {
        let close = match response {
            "save" => this.save().map_err(|error| this.report(Err(error))).is_ok(),
            "discard" => true,
            _ => false,
        };
        if close {
            this.inner.close_confirmed.set(true);
            this.close();
        }
    });
    dialog.present(Some(&window.inner.widgets.window));
}

fn confirm_reload(window: &LecternWindow) {
    let dialog = adw::AlertDialog::new(
        Some("Reload File?"),
        Some("Unsaved changes will be lost if you reload the file from disk."),
    );
    dialog.add_responses(&[("cancel", "_Cancel"), ("reload", "_Reload")]);
    dialog.set_response_appearance("reload", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");

    let this = window.clone();
    dialog.connect_response(Some("reload"), move |_, _| this.reload_now());
    dialog.present(Some(&window.inner.widgets.window));
}

/// Dropping a file on the window opens it.
fn connect_file_drop(window: &LecternWindow) {
    let target = gtk::DropTarget::new(gio::File::static_type(), gtk::gdk::DragAction::COPY);
    let weak = std::rc::Rc::downgrade(&window.inner);

    target.connect_drop(move |_, value, _, _| {
        let Some(inner) = weak.upgrade() else {
            return false;
        };
        let Some(path) = value.get::<gio::File>().ok().and_then(|file| file.path()) else {
            return false;
        };
        LecternWindow { inner }.open_here_or_new(&path);
        true
    });
    window.inner.widgets.window.add_controller(target);
}

/// Shows the default-app banner on the first launch only, and only when
/// lectern is installed but not yet the default.
fn offer_default_app_once(window: &LecternWindow) {
    let mut settings = Settings::load();
    if settings.default_app_prompt_shown || !default_app_service::can_become_default() {
        return;
    }

    window.inner.widgets.banner.set_revealed(true);
    settings.default_app_prompt_shown = true;
    window.report(settings.save());
}
