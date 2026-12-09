//! Builds the window's widget tree. Behaviour lives in `actions.rs`; widgets
//! only reference actions by name (`win.open`, `win.edit-mode`, …).

use adw::prelude::*;
use gtk::gio;

use crate::APP_ID;
use crate::editor::Editor;
use crate::find_bar::FindBar;
use crate::preview::Preview;

/// Widgets the window needs to reach after construction.
pub struct Widgets {
    pub window: adw::ApplicationWindow,
    pub toasts: adw::ToastOverlay,
    pub title: adw::WindowTitle,
    pub banner: adw::Banner,
    pub stack: gtk::Stack,
    pub paned: gtk::Paned,
    pub find_bar: FindBar,
}

impl Widgets {
    pub fn build(app: &adw::Application, editor: &Editor, preview: &Preview) -> Self {
        let title = adw::WindowTitle::new("Lectern", "");

        let banner = adw::Banner::builder()
            .title("Lectern is not your default app for Markdown files")
            .button_label("Make Default")
            .action_name("win.make-default")
            .build();

        let paned = gtk::Paned::builder()
            .orientation(gtk::Orientation::Horizontal)
            .start_child(editor.widget())
            .end_child(preview.widget())
            .shrink_start_child(false)
            .shrink_end_child(false)
            .wide_handle(true)
            .build();
        editor.widget().set_visible(false);

        let stack = gtk::Stack::new();
        stack.add_named(&empty_page(), Some("empty"));
        stack.add_named(&paned, Some("document"));

        let content = adw::ToolbarView::new();
        content.add_top_bar(&header_bar(&title));
        content.add_top_bar(&banner);
        let find_bar = FindBar::new();
        content.add_top_bar(&find_bar.bar);
        content.set_content(Some(&stack));

        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&content));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Lectern")
            .icon_name(APP_ID)
            .default_width(1000)
            .default_height(760)
            .content(&toasts)
            .build();

        Self {
            window,
            toasts,
            title,
            banner,
            stack,
            paned,
            find_bar,
        }
    }
}

fn header_bar(title: &adw::WindowTitle) -> adw::HeaderBar {
    let header = adw::HeaderBar::builder().title_widget(title).build();

    let open = icon_button("document-open-symbolic", "Open (Ctrl+O)", "win.open");
    header.pack_start(&open);

    let menu_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text("Main Menu")
        .menu_model(&main_menu())
        .primary(true)
        .build();
    header.pack_end(&menu_button);

    let edit = gtk::ToggleButton::builder()
        .icon_name("document-edit-symbolic")
        .tooltip_text("Edit (Ctrl+E)")
        .action_name("win.edit-mode")
        .build();
    header.pack_end(&edit);

    let save = icon_button("document-save-symbolic", "Save (Ctrl+S)", "win.save");
    header.pack_end(&save);

    header
}

fn main_menu() -> gio::Menu {
    let document = gio::Menu::new();
    document.append_item(&menu_item("Reload", "win.reload"));
    document.append_item(&menu_item("Export PDF…", "win.export-pdf"));

    let find = gio::Menu::new();
    find.append_item(&menu_item("Find…", "win.find"));
    find.append_item(&menu_item("Find and Replace…", "win.find-replace"));

    let view = gio::Menu::new();
    view.append_item(&menu_item("Zoom In", "win.zoom-in"));
    view.append_item(&menu_item("Zoom Out", "win.zoom-out"));
    view.append_item(&menu_item("Reset Zoom", "win.zoom-reset"));

    let app = gio::Menu::new();
    app.append_item(&menu_item("Make Default Markdown App", "win.make-default"));
    app.append_item(&menu_item("About Lectern", "app.about"));

    let menu = gio::Menu::new();
    menu.append_section(None, &document);
    menu.append_section(None, &find);
    menu.append_section(None, &view);
    menu.append_section(None, &app);
    menu
}

/// A menu entry that also displays its keyboard shortcut. GTK did not show
/// the zoom shortcuts when left to look them up itself, so the shortcut is
/// attached explicitly from the same table that registers it.
fn menu_item(label: &str, action: &str) -> gio::MenuItem {
    let item = gio::MenuItem::new(Some(label), Some(action));

    if let Some(accel) = super::actions::primary_accel(action) {
        item.set_attribute_value("accel", Some(&accel.to_variant()));
    }

    item
}

/// Shown until a document is opened.
fn empty_page() -> adw::StatusPage {
    let open = gtk::Button::builder()
        .label("Open…")
        .action_name("win.open")
        .halign(gtk::Align::Center)
        .css_classes(["pill", "suggested-action"])
        .build();

    adw::StatusPage::builder()
        .icon_name(APP_ID)
        .title("Open a Markdown File")
        .description("Press Ctrl+O or drop a file here")
        .child(&open)
        .build()
}

fn icon_button(icon: &str, tooltip: &str, action: &str) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .action_name(action)
        .build()
}
