// Smoke test for the embedded editor in headless Chrome, with Node 22's
// built-in fetch and WebSocket (no npm packages). Build first
// (`../build.sh`), then from this directory:
//
//   node smoke.mjs [screenshot.png]
//
// It opens index.html and checks through the DevTools protocol that the
// editor mounts and fills its element, that text set from JS reads back,
// that typing reaches it and calls onChange, that a second editor mounts
// and takes typing (the `webgpu` build) or is refused cleanly (WebGL2),
// that destroy and remount work, and that switching language raises no
// error. Set CHROME to the browser binary if it isn't `google-chrome`.

import { spawn } from "node:child_process";
import { writeFile, mkdtemp } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";

const here = new URL(".", import.meta.url).pathname;
const shot = process.argv[2];
// Loaded from file:// (Chrome allowed to read files), so no server is
// needed; in some sandboxes Chrome can't reach a localhost server anyway.
const url = `file://${here}index.html`;

const profile = await mkdtemp(join(tmpdir(), "bevscode-smoke-"));
const chrome = spawn(process.env.CHROME ?? "google-chrome", [
  "--headless=new",
  // It loads only the page served above; Chrome's sandbox doesn't start in
  // some containers.
  "--no-sandbox",
  "--allow-file-access-from-files",
  "--remote-debugging-port=0",
  `--user-data-dir=${profile}`,
  "--window-size=900,820",
  // Software rendering, so it runs without a GPU: WebGL2 (ANGLE) and
  // WebGPU both on SwiftShader's Vulkan. With ANGLE's own SwiftShader
  // instead, headless Chrome destroys every WebGPU device after its first
  // frame, and Bevy quits.
  "--enable-features=Vulkan",
  "--use-angle=vulkan",
  "--use-vulkan=swiftshader",
  "--enable-unsafe-swiftshader",
  "--enable-unsafe-webgpu",
  "about:blank",
], { stdio: ["ignore", "ignore", "pipe"] });

const failures = [];
const check = (ok, what) => {
  console.log(`${ok ? "ok  " : "FAIL"} ${what}`);
  if (!ok) failures.push(what);
};

try {
  const wsUrl = await new Promise((ok, err) => {
    let log = "";
    chrome.stderr.on("data", (d) => {
      log += d;
      const m = log.match(/DevTools listening on (ws:\/\/\S+)/);
      if (m) ok(m[1]);
    });
    chrome.on("exit", () => err(new Error(`chrome exited:\n${log}`)));
    setTimeout(() => err(new Error(`chrome didn't start:\n${log}`)), 30000);
  });
  const browser = new WebSocket(wsUrl);
  await new Promise((ok) => browser.addEventListener("open", ok));
  let next = 0;
  const pending = new Map();
  const errors = [];
  browser.addEventListener("message", (e) => {
    const msg = JSON.parse(e.data);
    if (msg.id !== undefined && pending.has(msg.id)) {
      pending.get(msg.id)(msg);
      pending.delete(msg.id);
    } else if (msg.method === "Runtime.exceptionThrown") {
      errors.push(msg.params.exceptionDetails.exception?.description ?? msg.params.exceptionDetails.text);
    } else if (msg.method === "Runtime.consoleAPICalled") {
      const text = msg.params.args.map((a) => a.value ?? a.description).join(" ");
      // Bevy logs its errors (a lost GPU device, say) with console.log and
      // a styled "ERROR" prefix.
      if (msg.params.type === "error" || /^(%c)?\s*ERROR\b/.test(text)) errors.push(text);
    }
  });
  const send = (method, params = {}, sessionId) =>
    new Promise((ok, err) => {
      const id = ++next;
      pending.set(id, (msg) => (msg.error ? err(new Error(`${method}: ${msg.error.message}`)) : ok(msg.result)));
      browser.send(JSON.stringify({ id, method, params, sessionId }));
    });

  const { targetId } = await send("Target.createTarget", { url: "about:blank" });
  const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
  const page = (method, params) => send(method, params, sessionId);
  await page("Runtime.enable");
  await page("Page.enable");
  const evaluate = async (expression) => {
    const { result, exceptionDetails } = await page("Runtime.evaluate", {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
    return result.value;
  };
  const until = async (expression, ms, what) => {
    const end = Date.now() + ms;
    while (Date.now() < end) {
      if (await evaluate(expression).catch(() => false)) return true;
      await new Promise((r) => setTimeout(r, 100));
    }
    throw new Error(`timed out: ${what}`);
  };
  const frames = (n) => evaluate(`new Promise(r => { let k = ${n}; const f = () => --k ? requestAnimationFrame(f) : r(); requestAnimationFrame(f); })`);

  const started = Date.now();
  await page("Page.navigate", { url });
  await until("!!window.bevscode", 60000, "the page's editors");
  console.log(`     loaded and mounted in ${Date.now() - started} ms`);
  await frames(30);

  const editor = "window.bevscode.editor";
  check((await evaluate(`${editor}.text`)).includes("Hello from bevscode"), "the editor has its text");
  check((await evaluate("document.querySelectorAll('canvas').length")) === 1, "one canvas");
  const size = await evaluate("(c => [c.width, c.height])(document.querySelector('#editor canvas'))");
  check(size[0] > 300 && size[1] > 200 && size[1] < 400, `the canvas fills its element (${size})`);

  await evaluate(`${editor}.text = "abc\\n"`);
  check((await evaluate(`${editor}.text`)) === "abc\n", "text set from JS reads back at once");
  await frames(10);
  check((await evaluate(`${editor}.text`)) === "abc\n", "and after the editor applied it");
  check((await evaluate("document.getElementById('status').textContent")).startsWith("ready"), "setting text doesn't call onChange");

  const many = await evaluate("window.bevscode.BevscodeEditor.manyEditors()");
  // Click into the editor, then type. The click is in the gutter, where two
  // of its parts meet: it focuses the editor all the same.
  {
    // A listener that adds another listener while being called.
    await evaluate(`${editor}.onChange(() => { if (!window.reentered) { window.reentered = true; ${editor}.onChange(() => {}); } })`);
    const box = await evaluate("(r => [r.x + 80, r.y + 20])(document.querySelector('#editor canvas').getBoundingClientRect())");
    for (const type of ["mouseMoved", "mousePressed", "mouseReleased"]) {
      await page("Input.dispatchMouseEvent", { type, x: box[0], y: box[1], button: "left", clickCount: 1 });
    }
    await frames(5);
    for (const ch of "xyz") {
      await page("Input.dispatchKeyEvent", { type: "keyDown", key: ch, text: ch, code: `Key${ch.toUpperCase()}` });
      await page("Input.dispatchKeyEvent", { type: "keyUp", key: ch, code: `Key${ch.toUpperCase()}` });
    }
    // Bevy's frames can be much slower than the page's with a software
    // renderer: wait for the result rather than a frame count.
    await until(`${editor}.text.includes("xyz")`, 10000, "the typed text").catch(() => {});
    const now = await evaluate(`${editor}.text`);
    check(now.includes("xyz"), `typing reaches the editor (${JSON.stringify(now)})`);
    check((await evaluate("document.getElementById('status').textContent")).includes("edits"), "typing calls onChange");
    check(await evaluate("window.reentered === true"), "a listener can add listeners");
  }
  const typed = await evaluate(`${editor}.text`);

  await evaluate("document.getElementById('add').click()");
  await frames(20);
  if (many) {
    // The WebGPU build draws a second editor next to the first.
    check((await evaluate("window.bevscode.second && window.bevscode.second.text")) === '{\n  "second": "editor"\n}\n', "a second editor mounts with its own text");
    check((await evaluate("document.querySelectorAll('canvas').length")) === 2, "in a canvas of its own");
    check((await evaluate(`${editor}.text`)) === typed, "the first editor is untouched");
    // Typing goes to the editor clicked, in its own window.
    const second = await evaluate("(r => [r.x + 200, r.y + 20])(document.querySelectorAll('canvas')[1].getBoundingClientRect())");
    for (const type of ["mouseMoved", "mousePressed", "mouseReleased"]) {
      await page("Input.dispatchMouseEvent", { type, x: second[0], y: second[1], button: "left", clickCount: 1 });
    }
    await frames(5);
    await page("Input.dispatchKeyEvent", { type: "keyDown", key: "q", text: "q", code: "KeyQ" });
    await page("Input.dispatchKeyEvent", { type: "keyUp", key: "q", code: "KeyQ" });
    await until(`window.bevscode.second.text.includes("q")`, 10000, "the second editor's typed text").catch(() => {});
    check((await evaluate("window.bevscode.second.text")).includes("q"), "typing reaches the second editor");
    check((await evaluate(`${editor}.text`)) === typed, "and not the first");
    await evaluate("window.bevscode.second.destroy(); window.bevscode.second = null");
    await frames(5);
  } else {
    // The WebGL2 build refuses a second editor at once with an error, not a crash.
    const second = await evaluate("document.getElementById('second').textContent");
    check(second.includes("one editor per page"), `a second editor is refused clearly (${JSON.stringify(second.slice(0, 60))})`);
  }

  // Destroy and mount again: the new editor takes over the canvas.
  await evaluate("document.getElementById('remount').click()");
  await frames(20);
  check((await evaluate(`${editor}.text`)) === typed, "a remounted editor keeps the text it was given");
  check((await evaluate("document.querySelectorAll('canvas').length")) === 1, "and leaves one canvas");

  await evaluate(`${editor}.text = "def f(x):\\n    return x + 1\\n"; ${editor}.setLanguage("python")`);
  await frames(20);
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join(" | ")}` : ""}`);

  if (shot) {
    const { data } = await page("Page.captureScreenshot", { format: "png" });
    await writeFile(shot, Buffer.from(data, "base64"));
    console.log(`     screenshot: ${shot}`);
  }
} catch (err) {
  check(false, err.message);
} finally {
  chrome.kill();
}
process.exit(failures.length ? 1 : 0);
