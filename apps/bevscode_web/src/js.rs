//! The JavaScript API: `BevscodeEditor`, built by `wasm-bindgen`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use bevy::prelude::*;
use bevy::window::ExitCondition;
use wasm_bindgen::prelude::*;

use crate::{EditorPlugins, EmbedBridge, EmbedCommand, EmbedId, EmbedPlugin};

thread_local! {
    /// The page's app, started by the first editor.
    static BRIDGE: RefCell<Option<EmbedBridge>> = const { RefCell::new(None) };
    static NEXT_ID: Cell<EmbedId> = const { Cell::new(1) };
    /// `onChange` callbacks by editor. JS functions aren't `Send`, so they
    /// stay here, not in the app's world; the browser has one thread.
    static LISTENERS: RefCell<HashMap<EmbedId, Vec<js_sys::Function>>> = RefCell::new(HashMap::new());
    /// Editors mounted and not destroyed.
    static LIVE: Cell<u32> = const { Cell::new(0) };
    /// The id of the first editor's canvas, the app's primary window, which
    /// the app keeps for the page's lifetime.
    static PRIMARY_CANVAS: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The primary canvas while no editor has it, kept for the next editor:
    /// under WebGL2 the renderer can only ever draw into it, and with WebGPU
    /// reusing it keeps its window from idling.
    static SPARE: RefCell<Option<web_sys::HtmlCanvasElement>> = const { RefCell::new(None) };
}

/// Whether this build can draw several editors at once. WebGL2 ties the
/// renderer to the canvas it started on; WebGPU doesn't.
const MANY_EDITORS: bool = cfg!(feature = "webgpu");

/// The bridge to the page's app. The first editor starts the app, with its
/// canvas as the primary window: on the web, Bevy's renderer needs one when
/// the app is built.
fn bridge(first_canvas: &str) -> EmbedBridge {
    BRIDGE.with(|cell| {
        cell.borrow_mut()
            .get_or_insert_with(|| {
                console_error_panic_hook::set_once();
                PRIMARY_CANVAS.set(Some(first_canvas.to_string()));
                start_app(first_canvas)
            })
            .clone()
    })
}

fn start_app(first_canvas: &str) -> EmbedBridge {
    let bridge = EmbedBridge::default();
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(crate::embed_window(first_canvas.to_string())),
        // Editors come and go; with none open, keep running.
        exit_condition: ExitCondition::DontExit,
        close_when_requested: false,
        ..default()
    }))
    .add_plugins((EditorPlugins, EmbedPlugin))
    .insert_resource(bridge.clone())
    .insert_resource(bevy::feathers::theme::UiTheme(bevscode::dark_theme()))
    .add_systems(Last, call_listeners.after(crate::report_changes));
    // On the web, winit hands the loop to the browser and `run` returns.
    app.run();
    bridge
}

/// Call the `onChange` callbacks of editors whose text the user changed.
fn call_listeners(bridge: Res<EmbedBridge>) {
    let changed = std::mem::take(&mut bridge.lock().changed);
    if changed.is_empty() {
        return;
    }
    // Copied out first: a listener may call `onChange` or `destroy`, which
    // change the table.
    let called: Vec<js_sys::Function> = LISTENERS.with(|listeners| {
        let listeners = listeners.borrow();
        changed
            .iter()
            .flat_map(|id| listeners.get(id).into_iter().flatten().cloned())
            .collect()
    });
    for listener in called {
        if let Err(err) = listener.call0(&JsValue::NULL) {
            error!("bevscode: an onChange listener threw {err:?}");
        }
    }
}

fn new_canvas(
    parent: &web_sys::HtmlElement,
    id: EmbedId,
) -> Result<web_sys::HtmlCanvasElement, JsValue> {
    let document = parent
        .owner_document()
        .ok_or_else(|| JsValue::from_str("the element is not in a document"))?;
    let canvas: web_sys::HtmlCanvasElement = document.create_element("canvas")?.dyn_into()?;
    canvas.set_id(&format!("bevscode-editor-{id}"));
    // Focusable, so the keyboard reaches the editor after a click.
    canvas.set_tab_index(0);
    let style = canvas.style();
    style.set_property("display", "block")?;
    style.set_property("outline", "none")?;
    Ok(canvas)
}

/// Options for a new editor (a plain JS object; every field optional).
#[derive(Default)]
struct Options {
    text: String,
    language: Option<String>,
}

impl Options {
    fn from_js(options: &JsValue) -> Result<Self, JsValue> {
        if options.is_undefined() || options.is_null() {
            return Ok(Self::default());
        }
        let field = |name: &str| js_sys::Reflect::get(options, &JsValue::from_str(name));
        let text = field("text")?;
        let language = field("language")?;
        Ok(Self {
            text: text.as_string().unwrap_or_default(),
            language: language.as_string(),
        })
    }
}

/// A code editor mounted in a page element. The element sizes the editor
/// (give it a height); the editor fills it and follows its resizes.
#[wasm_bindgen]
pub struct BevscodeEditor {
    id: EmbedId,
    canvas: web_sys::HtmlCanvasElement,
    bridge: EmbedBridge,
}

#[wasm_bindgen]
impl BevscodeEditor {
    /// Mount an editor in `parent`. `options`: `{ text, language }`, where
    /// `language` is one of `BevscodeEditor.languages()`.
    #[wasm_bindgen(constructor)]
    pub fn new(parent: &web_sys::HtmlElement, options: JsValue) -> Result<BevscodeEditor, JsValue> {
        let options = Options::from_js(&options)?;
        if !MANY_EDITORS && LIVE.get() > 0 {
            return Err(JsValue::from_str(
                "bevscode: this build (WebGL2) draws one editor per page at a time; \
                 destroy() the other editor first, or use the `webgpu` build",
            ));
        }
        let id = NEXT_ID.with(|next| {
            let id = next.get();
            next.set(id + 1);
            id
        });
        let canvas = match SPARE.take() {
            Some(canvas) => canvas,
            None => new_canvas(parent, id)?,
        };
        parent.append_child(&canvas)?;
        let canvas_id = canvas.id();
        let canvas_selector = format!("#{canvas_id}");
        let bridge = bridge(&canvas_selector);
        bridge.send(EmbedCommand::Mount {
            id,
            canvas: canvas_selector,
            text: options.text,
            language: options.language,
        });
        LIVE.set(LIVE.get() + 1);
        Ok(BevscodeEditor { id, canvas, bridge })
    }

    /// Whether this build draws several editors at once (the `webgpu`
    /// build). The WebGL2 build draws one per page at a time.
    #[wasm_bindgen(js_name = manyEditors)]
    pub fn many_editors() -> bool {
        MANY_EDITORS
    }

    /// The language ids `language` accepts.
    pub fn languages() -> Vec<String> {
        crate::LANGUAGES.iter().map(|l| l.to_string()).collect()
    }

    /// The editor's text.
    #[wasm_bindgen(getter)]
    pub fn text(&self) -> String {
        self.bridge
            .lock()
            .texts
            .get(&self.id)
            .cloned()
            .unwrap_or_default()
    }

    /// Replace the text. Doesn't call `onChange` listeners, which hear only
    /// the user's edits.
    #[wasm_bindgen(setter)]
    pub fn set_text(&self, text: String) {
        self.bridge
            .send(EmbedCommand::SetText { id: self.id, text });
    }

    /// Change the syntax highlighting; an unknown id or `undefined` turns it
    /// off.
    #[wasm_bindgen(js_name = setLanguage)]
    pub fn set_language(&self, language: Option<String>) {
        self.bridge.send(EmbedCommand::SetLanguage {
            id: self.id,
            language,
        });
    }

    /// Call `listener` after each frame in which the user changed the text.
    #[wasm_bindgen(js_name = onChange)]
    pub fn on_change(&self, listener: js_sys::Function) {
        LISTENERS.with(|listeners| {
            listeners
                .borrow_mut()
                .entry(self.id)
                .or_default()
                .push(listener)
        });
    }

    /// Give the editor keyboard focus.
    pub fn focus(&self) {
        let _ = self.canvas.focus();
        self.bridge.send(EmbedCommand::Focus { id: self.id });
    }

    /// Remove the editor and its canvas. The handle is unusable afterwards.
    pub fn destroy(self) {
        LISTENERS.with(|listeners| listeners.borrow_mut().remove(&self.id));
        self.bridge.send(EmbedCommand::Unmount { id: self.id });
        self.canvas.remove();
        LIVE.set(LIVE.get().saturating_sub(1));
        let selector = format!("#{}", self.canvas.id());
        if PRIMARY_CANVAS.with_borrow(|primary| primary.as_deref() == Some(selector.as_str())) {
            // The app keeps this canvas's window; the next editor takes both.
            SPARE.set(Some(self.canvas));
        }
    }
}
