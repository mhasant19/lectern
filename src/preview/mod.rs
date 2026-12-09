//! The rendered-document view: a locked-down WebKitGTK WebView that shows
//! sanitized HTML and runs the bundled KaTeX/Mermaid page.
//!
//! Rust owns the state (HTML, theme); the page is a pure function of it.
//! Every change calls `lectern.update(html, dark)` in the page and counts the
//! request; the page's promise resolving marks it done. "Ready" therefore
//! means *every* requested render has finished, which is what PDF export waits
//! for.

mod scheme;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;
use webkit6::javascriptcore::Value;
use webkit6::prelude::*;
use webkit6::{LoadEvent, NavigationPolicyDecision, PolicyDecisionType, WebContext, WebView};

use crate::find_bar::{FindQuery, FindStatus};

pub use scheme::DocumentDir;

const ZOOM_STEP: f64 = 0.1;

/// Cheap to clone; all clones drive the same WebView.
#[derive(Clone)]
pub struct Preview {
    view: WebView,
    state: Rc<State>,
}

#[derive(Default)]
struct State {
    document_dir: DocumentDir,
    html: RefCell<String>,
    dark: Cell<bool>,
    page_loaded: Cell<bool>,
    requested: Cell<u64>,
    completed: Cell<u64>,
    ready_waiters: RefCell<Vec<Box<dyn FnOnce()>>>,
}

impl Preview {
    /// Creates the WebView. `open_markdown` is called when the user clicks a
    /// link to another local Markdown file.
    pub fn new(open_markdown: impl Fn(PathBuf) + 'static) -> Self {
        let state = Rc::new(State::default());

        // A context per window: the scheme handler is bound to this window's
        // document directory.
        let context = WebContext::new();
        scheme::register(&context, state.document_dir.clone());

        let view = WebView::builder()
            .web_context(&context)
            .hexpand(true)
            .vexpand(true)
            .build();
        let settings = WebViewExt::settings(&view).expect("web view has settings");
        settings.set_enable_developer_extras(cfg!(debug_assertions));
        settings.set_enable_back_forward_navigation_gestures(false);

        let preview = Self { view, state };
        preview.connect_page_loaded();
        preview.connect_navigation_policy(open_markdown);
        preview.view.load_uri(scheme::PAGE_URI);

        preview
    }

    pub fn widget(&self) -> &WebView {
        &self.view
    }

    /// Points `lectern://doc/` (and so relative links/images) at `dir`.
    pub fn set_document_dir(&self, dir: Option<&Path>) {
        *self.state.document_dir.borrow_mut() = dir.map(Path::to_path_buf);
    }

    /// Shows an already sanitized HTML fragment.
    pub fn show_html(&self, html: String) {
        *self.state.html.borrow_mut() = html;
        self.render();
    }

    pub fn set_dark(&self, dark: bool) {
        self.state.dark.set(dark);
        self.render();
    }

    /// Runs `callback` once every requested render has completed (math,
    /// diagrams and fonts included). Runs immediately if nothing is pending.
    pub fn when_ready(&self, callback: impl FnOnce() + 'static) {
        if self.is_ready() {
            callback();
        } else {
            self.state
                .ready_waiters
                .borrow_mut()
                .push(Box::new(callback));
        }
    }

    /// Scrolls so the same fraction of the document is at the top as in the editor.
    pub fn scroll_to_fraction(&self, fraction: f64) {
        if !self.state.page_loaded.get() {
            return;
        }
        let args = glib::VariantDict::new(None);
        args.insert("fraction", fraction);
        self.call("lectern.scrollToFraction(fraction)", &args.end(), |_| {});
    }

    /// Highlights every match of `query` in the rendered text and scrolls to
    /// the first one on or below the visible area. The page keeps the query
    /// and re-applies it after each render.
    pub fn find(&self, query: &FindQuery, done: impl FnOnce(FindStatus) + 'static) {
        if !self.state.page_loaded.get() {
            return done(FindStatus::Idle);
        }
        let args = glib::VariantDict::new(None);
        args.insert("query", query.text.as_str());
        // Booleans travel as 0/1, see `render`.
        args.insert("caseSensitive", i32::from(query.case_sensitive));
        args.insert("regex", i32::from(query.regex));
        self.call(
            "return lectern.find(query, caseSensitive === 1, regex === 1)",
            &args.end(),
            |value| done(find_status(value)),
        );
    }

    /// Moves to the next (or previous) match, wrapping around.
    pub fn find_step(&self, forward: bool, done: impl FnOnce(FindStatus) + 'static) {
        if !self.state.page_loaded.get() {
            return done(FindStatus::Idle);
        }
        let args = glib::VariantDict::new(None);
        args.insert("step", if forward { 1 } else { -1 });
        self.call("return lectern.findStep(step)", &args.end(), |value| {
            done(find_status(value))
        });
    }

    pub fn clear_find(&self) {
        if self.state.page_loaded.get() {
            let no_args = glib::VariantDict::new(None).end();
            self.call("lectern.clearFind()", &no_args, |_| {});
        }
    }

    /// Changes zoom by `steps` (positive = larger); `0` resets to 100 %.
    pub fn zoom(&self, steps: i32) {
        let level = match steps {
            0 => 1.0,
            _ => (self.view.zoom_level() + f64::from(steps) * ZOOM_STEP).clamp(0.3, 5.0),
        };
        self.view.set_zoom_level(level);
    }

    /// Sends the current state to the page. Before the page has loaded the
    /// state is only stored; `connect_page_loaded` renders it on load.
    fn render(&self) {
        if !self.state.page_loaded.get() {
            return;
        }

        let generation = self.state.requested.get() + 1;
        self.state.requested.set(generation);

        let args = glib::VariantDict::new(None);
        args.insert("html", self.state.html.borrow().as_str());
        // WebKit rejects boolean variants as call arguments, so the theme is
        // passed as 0/1.
        args.insert("dark", i32::from(self.state.dark.get()));

        let preview = self.clone();
        self.call(
            "return lectern.update(html, dark === 1)",
            &args.end(),
            move |_| {
                preview.finish_render(generation);
            },
        );
    }

    fn finish_render(&self, generation: u64) {
        self.state
            .completed
            .set(self.state.completed.get().max(generation));
        if !self.is_ready() {
            return;
        }

        let waiters = self.state.ready_waiters.take();
        for waiter in waiters {
            waiter();
        }
    }

    fn is_ready(&self) -> bool {
        self.state.page_loaded.get() && self.state.completed.get() == self.state.requested.get()
    }

    /// Calls page JavaScript and hands its return value to `done` (`None` if
    /// the script failed). Script errors are logged, never shown, since the
    /// page itself degrades gracefully (KaTeX/Mermaid render error text).
    fn call(&self, body: &str, args: &glib::Variant, done: impl FnOnce(Option<Value>) + 'static) {
        self.view.call_async_javascript_function(
            body,
            Some(args),
            None,
            None,
            None::<&gtk::gio::Cancellable>,
            move |result| {
                if let Err(error) = &result {
                    log::error!("preview script failed: {error}");
                }
                done(result.ok());
            },
        );
    }

    fn connect_page_loaded(&self) {
        let preview = self.clone();
        self.view.connect_load_changed(move |_, event| {
            if event == LoadEvent::Finished {
                log::debug!("preview page loaded");
                preview.state.page_loaded.set(true);
                preview.render();
            }
        });
    }

    /// The WebView never navigates away from the page shell. External links
    /// open in the user's browser, links to local Markdown files open in
    /// lectern, everything else is ignored.
    fn connect_navigation_policy(&self, open_markdown: impl Fn(PathBuf) + 'static) {
        let state = self.state.clone();
        self.view
            .connect_decide_policy(move |view, decision, kind| {
                let is_navigation = matches!(
                    kind,
                    PolicyDecisionType::NavigationAction | PolicyDecisionType::NewWindowAction
                );
                let Some(uri) = navigation_uri(decision).filter(|_| is_navigation) else {
                    return false;
                };
                if uri == scheme::PAGE_URI {
                    return false;
                }

                decision.ignore();
                handle_link(view, &uri, &state.document_dir, &open_markdown);
                true
            });
    }
}

/// Reads the `{ current, total, error }` object returned by `lectern.find`.
fn find_status(value: Option<Value>) -> FindStatus {
    let Some(value) = value.filter(|value| value.is_object()) else {
        return FindStatus::Idle;
    };
    let field = |name| value.object_get_property(name);

    if let Some(error) = field("error").filter(Value::is_string) {
        return FindStatus::Error(error.to_str().into());
    }
    let number = |name| field(name).map_or(0, |v| u32::try_from(v.to_int32()).unwrap_or(0));
    FindStatus::Matches {
        current: number("current"),
        total: number("total"),
    }
}

fn navigation_uri(decision: &webkit6::PolicyDecision) -> Option<String> {
    let decision = decision.downcast_ref::<NavigationPolicyDecision>()?;
    let request = decision.navigation_action()?.request()?;
    request.uri().map(String::from)
}

fn handle_link(
    view: &WebView,
    uri: &str,
    document_dir: &DocumentDir,
    open_markdown: &dyn Fn(PathBuf),
) {
    // `#heading` and footnote links resolve against <base> to
    // lectern://doc/#id. page.js scrolls for mouse clicks, but keyboard and
    // screen-reader activation arrive here as a navigation instead.
    if let Some(anchor) = uri.strip_prefix("lectern://doc/#") {
        scroll_to_anchor(view, anchor);
        return;
    }

    if let Some(relative) = uri.strip_prefix("lectern://doc/") {
        let Some(dir) = document_dir.borrow().clone() else {
            return;
        };
        // `other.md#section` opens `other.md`; the anchor is not kept.
        let relative = relative.split(['#', '?']).next().unwrap_or_default();
        let decoded = glib::Uri::unescape_string(relative, None::<&str>).unwrap_or_default();
        let path = dir.join(decoded.as_str());
        let is_markdown = path
            .extension()
            .is_some_and(|ext| ext == "md" || ext == "markdown");

        if is_markdown && path.is_file() {
            log::info!("opening linked document {}", path.display());
            open_markdown(path);
        }
        return;
    }

    if ["http://", "https://", "mailto:"]
        .iter()
        .any(|prefix| uri.starts_with(prefix))
    {
        log::info!("opening external link {uri}");
        let window = view.root().and_downcast::<gtk::Window>();
        gtk::UriLauncher::new(uri).launch(
            window.as_ref(),
            None::<&gtk::gio::Cancellable>,
            |result| {
                if let Err(error) = result {
                    log::warn!("could not open link: {error}");
                }
            },
        );
    } else {
        log::warn!("blocked navigation to {uri}");
    }
}

/// Scrolls the preview to the element with the (percent-encoded) id `anchor`.
fn scroll_to_anchor(view: &WebView, anchor: &str) {
    let id = glib::Uri::unescape_string(anchor, None::<&str>).unwrap_or_default();
    log::debug!("scrolling preview to #{id}");

    let args = glib::VariantDict::new(None);
    args.insert("id", id.as_str());
    view.call_async_javascript_function(
        "document.getElementById(id)?.scrollIntoView({ behavior: 'smooth' })",
        Some(&args.end()),
        None,
        None,
        None::<&gtk::gio::Cancellable>,
        |result| {
            if let Err(error) = result {
                log::error!("preview script failed: {error}");
            }
        },
    );
}
