# bevscode_web — bevscode as an embeddable web editor

A wasm32 build of the bevscode editor with a small JavaScript API, used the
way CodeMirror or Monaco are: put it in an element, get and set its text,
hear its changes.

```js
import init, { BevscodeEditor } from "./pkg/bevscode_web.js";
await init();
const editor = new BevscodeEditor(document.getElementById("editor"), {
  text: "fn main() {}\n",
  language: "rust", // BevscodeEditor.languages()
});
editor.onChange(() => save(editor.text));
editor.text = "fn main() {\n    run();\n}\n"; // doesn't call onChange
editor.setLanguage("python");
editor.focus();
editor.destroy();
```

The element sizes the editor (give it a height); the editor fills it and
follows its resizes.

## Build and try

```sh
apps/bevscode_web/build.sh          # WebGL2 (default)
apps/bevscode_web/build.sh webgpu   # WebGPU
```

Then serve `apps/bevscode_web/web/` with any static server and open
`index.html`. `node web/smoke.mjs [shot.png]` checks the build in headless
Chrome (mounting, text in and out, typing, `onChange`, a second editor and
typing into it, destroy and remount); it loads the page from `file://`, so
it needs no server. It renders in software, WebGL2 and WebGPU both on
SwiftShader's Vulkan: with ANGLE's own SwiftShader, headless Chrome
destroys every WebGPU device after its first frame, and Bevy (which logs
its errors with `console.log`) quits its loop. The test counts those log
lines as page errors. The flags are Chrome's on Linux, whose builds ship
SwiftShader's Vulkan; elsewhere both builds fail to find an adapter, which
the test reports as a page error.

## How it works

A page can run one winit event loop, so one Bevy app serves every editor on
it. Each editor gets a `Window` bound to a canvas the constructor adds to
the element, a camera on that window, and bevscode's themed editor whose UI
targets the camera. The first editor's window is made with the app: on the
web, Bevy's renderer starts from the primary window. JavaScript talks to the
app through a queue applied at the start of each frame, and the app copies
each editor's text back when it changes.

## What we found

- **It works.** The editor runs in the browser with syntax highlighting,
  typing, selection, undo and clipboard writes, inside an ordinary page
  layout.
- **Size.** About 35 MB of wasm, 7.2 MB gzipped (the `web` profile: `opt-level
  = "z"`, fat LTO, `panic = "abort"`, name section removed). Monaco is about
  2–4 MB gzipped and CodeMirror 6 a few hundred KB. Most of it is Bevy's
  renderer, UI and text stack; the seven grammars and the font are about
  8 MB before compression. `wasm-opt -Oz` and dropping grammars would cut
  it, but not to Monaco's size while it carries a game engine.
- **Start-up.** About 0.3 s from `init()` to a mounted editor, and 0.7–0.9 s
  from navigation, in headless Chrome with a software renderer, loading from
  disk. Over a network the download dominates.
- **One editor per page with WebGL2.** wgpu's WebGL2 backend is tied to the
  canvas it started on, so the WebGL2 build draws one editor at a time: a
  second constructor throws a clear error, and `destroy()` keeps the canvas
  for the next editor. This is a known limit of Bevy on the web
  ([bevy#20453](https://github.com/bevyengine/bevy/issues/20453)): Bevy makes
  one wgpu instance, and WebGL2 needs one per canvas. The `webgpu` build
  draws any number, in browsers with WebGPU (Chrome and Edge; Firefox and
  Safari more recently). Bevy builds for one backend, so a page picks the
  package.
- **No GPU, no editor.** Bevy panics when it finds no WebGL2/WebGPU
  adapter, which ends the module. A host should check for WebGL2 (or
  `navigator.gpu`) before loading it.

## Not there yet

- **IME and mobile keyboards.** Input comes from winit's keyboard events on
  the canvas; composition (CJK input) and on-screen keyboards, which DOM
  editors get from a hidden textarea, aren't wired.
- **Accessibility.** The text is drawn on a canvas, so screen readers don't
  see it. Monaco and CodeMirror keep an accessible DOM mirror.
- **Clipboard reads.** Paste from outside the page needs the async
  Clipboard API; the editor's clipboard reads return nothing on the web.
- **Theme and fonts.** The dark theme and Bevy's default font only; options
  for both are follow-ups (the light theme comes with the style pass).
- **Language servers.** Not in this package; `examples/wasm_lsp` shows the
  editor talking to one over a WebSocket.
