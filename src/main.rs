//! Lectern: a GNOME Markdown viewer and editor.
//!
//! Module map (see docs/architecture.md):
//! - `markdown`  Markdown → sanitized HTML (no GTK)
//! - `preview`   WebKitGTK view and its `lectern://` scheme
//! - `editor`    GtkSourceView editor
//! - `find_bar`  find and replace bar (searching is done by editor/preview)
//! - `document`  reading/writing files
//! - `export`    PDF export dialog and printing
//! - `window`    one document window; `app` the application around them

mod app;
mod default_app_service;
mod document;
mod editor;
mod export;
mod find_bar;
mod markdown;
mod preview;
mod settings;
mod window;

/// Application ID; also the desktop file, icon and D-Bus name.
pub const APP_ID: &str = "io.github.mhasant19.Lectern";

fn main() -> gtk::glib::ExitCode {
    init_logging();

    // Icons compiled in by build.rs; GtkApplication picks them up from the
    // resource path derived from APP_ID.
    gtk::gio::resources_register_include!("lectern.gresource")
        .expect("embedded resources are valid");

    app::run()
}

/// Global logger (`RUST_LOG=debug` for more detail) and a panic hook that
/// routes panics through it, so every failure ends up in one log stream.
fn init_logging() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("panic: {info}");
        default_hook(info);
    }));
}

#[cfg(test)]
mod tests {
    use gtk::gio;

    /// The icons compiled into the binary must be the current files in
    /// data/, so every build (installed or not) shows the current logo.
    #[test]
    fn embeds_the_current_app_icons() {
        gio::resources_register_include!("lectern.gresource").unwrap();

        let icons = [
            ("scalable", "io.github.mhasant19.Lectern.svg"),
            ("symbolic", "io.github.mhasant19.Lectern-symbolic.svg"),
        ];

        for (size, name) in icons {
            let resource = format!("/io/github/mhasant19/Lectern/icons/{size}/apps/{name}");
            let embedded = gio::resources_lookup_data(&resource, gio::ResourceLookupFlags::NONE)
                .unwrap_or_else(|_| panic!("{resource} is not embedded"));

            let file = format!(
                "{}/data/icons/hicolor/{size}/apps/{name}",
                env!("CARGO_MANIFEST_DIR")
            );
            assert_eq!(embedded.as_ref(), std::fs::read(file).unwrap().as_slice());
        }
    }
}
