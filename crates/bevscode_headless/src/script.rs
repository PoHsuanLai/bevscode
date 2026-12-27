//! Scripted runs: real key and pointer input, waits and screenshots, one
//! step per line. With `BEVSCODE_SCRIPT=tour.txt`, [`headless_from_env`]
//! runs the app headless and plays the script; the app exits when it ends
//! (status 1, naming the line, if a step fails).
//!
//! ```text
//! # Comments and blank lines are skipped.
//! until server-ready 120   # a condition the app registers, with a timeout (s)
//! key ctrl+g               # a chord, held for one frame
//! type 22\n                # text; \n is Enter, \t Tab, \\ a backslash,
//!                          # \s a space (the text is trimmed), \# a `#`
//!                          # (a ` #` starts a comment)
//! wait 0.5                 # seconds
//! move 400 300             # the pointer, in the window's logical pixels
//! click 400 300            # move, press and release the primary button
//! rclick 400 300           # the same with the secondary button
//! drag 400 300 500 300     # press at the first point, release at the second
//! wheel -3                 # lines, at the pointer (negative scrolls down)
//! shot completion.png      # save a frame
//! ```
//!
//! Input goes in as `KeyboardInput` and `PointerInput` messages, as winit
//! would send them, so the keymap, focus and UI picking all take part.
//! Shots are saved under `BEVSCODE_SCRIPT_OUT`, else beside the script.
//!
//! [`headless_from_env`]: crate::headless_from_env

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bevy::camera::{ImageRenderTarget, NormalizedRenderTarget};
use bevy::ecs::system::SystemId;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::MouseScrollUnit;
use bevy::input::touch::TouchPhase;
use bevy::input::ButtonState;
use bevy::picking::pointer::{Location, PointerAction, PointerButton, PointerId, PointerInput};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::window::PrimaryWindow;

use crate::keys::{chord, typing, Chord, Press};
use crate::screenshot::{fail, save_png, HeadlessTarget};

/// One step of a script.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    Wait(f32),
    Until { condition: String, timeout: f32 },
    Key(Chord),
    Type(String),
    Move(Vec2),
    Click(Vec2, PointerButton),
    Drag(Vec2, Vec2),
    Wheel(f32),
    Shot(PathBuf),
}

/// A parsed script: its steps, each with its line number.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Script {
    steps: Vec<(usize, Step)>,
}

/// The default timeout of `until`, in seconds.
const UNTIL_TIMEOUT: f32 = 30.0;

impl Script {
    /// Parse `text`; an error names the line.
    pub fn parse(text: &str) -> Result<Script, String> {
        let mut steps = Vec::new();
        for (index, raw) in text.lines().enumerate() {
            let line = index + 1;
            let content = match raw.find(" #") {
                Some(at) => &raw[..at],
                None => raw,
            };
            let content = content.trim();
            if content.is_empty() || content.starts_with('#') {
                continue;
            }
            let step = parse_step(content).map_err(|e| format!("line {line}: {e}"))?;
            steps.push((line, step));
        }
        Ok(Script { steps })
    }
}

fn parse_step(line: &str) -> Result<Step, String> {
    let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = rest.trim();
    let number = |s: &str| {
        s.parse::<f32>()
            .map_err(|_| format!("`{s}` isn't a number"))
    };
    let point = |s: &str| -> Result<Vec2, String> {
        let mut parts = s.split_whitespace();
        match (parts.next(), parts.next(), parts.next()) {
            (Some(x), Some(y), None) => Ok(Vec2::new(number(x)?, number(y)?)),
            _ => Err(format!("`{verb}` takes x and y")),
        }
    };
    match verb {
        "wait" => Ok(Step::Wait(number(rest)?)),
        "until" => {
            let mut parts = rest.split_whitespace();
            let condition = parts.next().ok_or("`until` takes a condition")?.to_string();
            let timeout = parts.next().map_or(Ok(UNTIL_TIMEOUT), number)?;
            Ok(Step::Until { condition, timeout })
        }
        "key" => Ok(Step::Key(chord(rest)?)),
        "type" => Ok(Step::Type(unescape(rest)?)),
        "move" => Ok(Step::Move(point(rest)?)),
        "click" => Ok(Step::Click(point(rest)?, PointerButton::Primary)),
        "rclick" => Ok(Step::Click(point(rest)?, PointerButton::Secondary)),
        "drag" => {
            let numbers = rest
                .split_whitespace()
                .map(number)
                .collect::<Result<Vec<_>, _>>()?;
            match numbers[..] {
                [x0, y0, x1, y1] => Ok(Step::Drag(Vec2::new(x0, y0), Vec2::new(x1, y1))),
                _ => Err("`drag` takes two points, x0 y0 x1 y1".into()),
            }
        }
        "wheel" => Ok(Step::Wheel(number(rest)?)),
        "shot" if !rest.is_empty() => Ok(Step::Shot(PathBuf::from(rest))),
        "shot" => Err("`shot` takes a file name".into()),
        _ => Err(format!("unknown step `{verb}`")),
    }
}

fn unescape(text: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('s') => out.push(' '),
            Some('\\') => out.push('\\'),
            Some('#') => out.push('#'),
            other => return Err(format!("unknown escape `\\{}`", other.unwrap_or(' '))),
        }
    }
    Ok(out)
}

/// Named conditions an `until` step waits for, registered by the app with
/// [`ScriptConditionsAppExt::add_script_condition`].
#[derive(Resource, Default)]
pub struct ScriptConditions(HashMap<String, SystemId<(), bool>>);

/// Registering script conditions on an [`App`].
pub trait ScriptConditionsAppExt {
    /// Let a script's `until name` wait for `condition` to return true.
    fn add_script_condition<M>(
        &mut self,
        name: &str,
        condition: impl IntoSystem<(), bool, M> + 'static,
    ) -> &mut Self;
}

impl ScriptConditionsAppExt for App {
    fn add_script_condition<M>(
        &mut self,
        name: &str,
        condition: impl IntoSystem<(), bool, M> + 'static,
    ) -> &mut Self {
        let id = self.world_mut().register_system(condition);
        self.world_mut()
            .get_resource_or_init::<ScriptConditions>()
            .0
            .insert(name.to_string(), id);
        self
    }
}

/// Plays a [`Script`] against the app, then exits. Needs
/// [`HeadlessTarget`] for pointer input and shots
/// ([`HeadlessRenderPlugin`](crate::HeadlessRenderPlugin)).
pub struct ScriptPlugin {
    pub script: Script,
    /// Where shots are saved.
    pub out: PathBuf,
}

impl ScriptPlugin {
    /// From `BEVSCODE_SCRIPT` (and `BEVSCODE_SCRIPT_OUT`), if set. A script
    /// that can't be read or parsed exits the process with status 1.
    pub fn from_env() -> Option<Self> {
        let path = PathBuf::from(std::env::var_os("BEVSCODE_SCRIPT")?);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| fail(format!("{}: {e}", path.display())));
        let script =
            Script::parse(&text).unwrap_or_else(|e| fail(format!("{}: {e}", path.display())));
        let out = std::env::var_os("BEVSCODE_SCRIPT_OUT")
            .map(PathBuf::from)
            .unwrap_or_else(|| path.parent().map_or(PathBuf::new(), Path::to_path_buf));
        Some(Self { script, out })
    }
}

impl Plugin for ScriptPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ScriptConditions>()
            .insert_resource(ScriptRun {
                steps: self.script.steps.clone(),
                out: self.out.clone(),
                ..default()
            })
            .add_systems(Update, play_script);
    }
}

/// Where a script run is.
#[derive(Resource, Default)]
struct ScriptRun {
    steps: Vec<(usize, Step)>,
    out: PathBuf,
    index: usize,
    /// Seconds in the current step.
    since: f32,
    /// The current step has done its first frame (a key or click is half
    /// way).
    begun: bool,
    /// Frames the current step has done.
    frame: u32,
    pointer: Vec2,
    /// Shots taken but not saved yet.
    saving: usize,
    checked: bool,
}

/// Advance the script a frame; a failed step ends the process.
fn play_script(world: &mut World) {
    if let Err(message) = advance(world) {
        fail(format!("script {message}"));
    }
}

fn advance(world: &mut World) -> Result<(), String> {
    let dt = world.resource::<Time>().delta_secs();
    world.resource_scope(|world, mut run: Mut<ScriptRun>| {
        if !run.checked {
            run.checked = true;
            let conditions = world.resource::<ScriptConditions>();
            for (line, step) in &run.steps {
                if let Step::Until { condition, .. } = step {
                    if !conditions.0.contains_key(condition) {
                        return Err(format!("line {line}: no condition `{condition}`"));
                    }
                }
            }
        }
        run.since += dt;
        let Some((line, step)) = run.steps.get(run.index).cloned() else {
            // Done once every shot is on disk.
            if run.saving == 0 {
                world.write_message(AppExit::Success);
            }
            return Ok(());
        };
        let done = do_step(world, &mut run, &step).map_err(|e| format!("line {line}: {e}"))?;
        if done {
            run.index += 1;
            run.since = 0.0;
            run.begun = false;
            run.frame = 0;
        } else {
            run.begun = true;
            run.frame += 1;
        }
        Ok(())
    })
}

/// Do `step`'s part for this frame; true when it is finished.
fn do_step(world: &mut World, run: &mut ScriptRun, step: &Step) -> Result<bool, String> {
    let window = world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(world)
        .map_err(|_| "no primary window")?;
    match step {
        Step::Wait(seconds) => Ok(run.since >= *seconds),
        Step::Until { condition, timeout } => {
            let id = world.resource::<ScriptConditions>().0[condition];
            let met = world
                .run_system(id)
                .map_err(|e| format!("`{condition}`: {e}"))?;
            if !met && run.since > *timeout {
                return Err(format!("`{condition}` not true after {timeout} s"));
            }
            Ok(met)
        }
        // Held across a frame: the keymap reads which keys are down.
        Step::Key(chord) => {
            let state = if run.begun {
                ButtonState::Released
            } else {
                ButtonState::Pressed
            };
            let mut presses: Vec<&Press> = chord.modifiers.iter().collect();
            presses.push(&chord.key);
            if run.begun {
                presses.reverse();
            }
            for press in presses {
                world.write_message(keyboard(window, press, state));
            }
            Ok(run.begun)
        }
        Step::Type(text) => {
            for c in text.chars() {
                let press = typing(c);
                world.write_message(keyboard(window, &press, ButtonState::Pressed));
                world.write_message(keyboard(window, &press, ButtonState::Released));
            }
            Ok(true)
        }
        Step::Move(at) => {
            pointer(world, run, *at, None)?;
            Ok(true)
        }
        Step::Click(at, button) => {
            let action = if run.begun {
                PointerAction::Release(*button)
            } else {
                PointerAction::Press(*button)
            };
            if !run.begun {
                pointer(world, run, *at, None)?;
            }
            pointer(world, run, *at, Some(action))?;
            Ok(run.begun)
        }
        // The pointer rests on the start for a frame, so picking has what
        // is under it, then presses, moves and releases, a frame each.
        Step::Drag(from, to) => {
            let button = PointerButton::Primary;
            match run.frame {
                0 => pointer(world, run, *from, None)?,
                1 => pointer(world, run, *from, Some(PointerAction::Press(button)))?,
                2 => pointer(world, run, *to, None)?,
                _ => pointer(world, run, *to, Some(PointerAction::Release(button)))?,
            }
            Ok(run.frame >= 3)
        }
        Step::Wheel(lines) => {
            let at = run.pointer;
            let action = PointerAction::Scroll {
                unit: MouseScrollUnit::Line,
                x: 0.0,
                y: *lines,
                phase: TouchPhase::Moved,
            };
            pointer(world, run, at, Some(action))?;
            Ok(true)
        }
        Step::Shot(name) => {
            let image = target(world)?;
            let path = run.out.join(name);
            run.saving += 1;
            world.spawn(Screenshot::image(image)).observe(
                move |captured: On<ScreenshotCaptured>, mut run: ResMut<ScriptRun>| {
                    if let Err(err) = save_png(&captured.image, &path) {
                        fail(format!("{}: {err}", path.display()));
                    }
                    info!("script shot: {}", path.display());
                    run.saving -= 1;
                },
            );
            Ok(true)
        }
    }
}

fn keyboard(window: Entity, press: &Press, state: ButtonState) -> KeyboardInput {
    KeyboardInput {
        key_code: press.code,
        logical_key: press.logical.clone(),
        state,
        text: match state {
            ButtonState::Pressed => press.text.as_deref().map(Into::into),
            ButtonState::Released => None,
        },
        repeat: false,
        window,
    }
}

fn target(world: &World) -> Result<Handle<Image>, String> {
    world
        .get_resource::<HeadlessTarget>()
        .map(|t| t.image.clone())
        .ok_or_else(|| "no HeadlessTarget (add HeadlessRenderPlugin)".into())
}

/// Move the pointer to `at` (a move when `action` is `None`).
fn pointer(
    world: &mut World,
    run: &mut ScriptRun,
    at: Vec2,
    action: Option<PointerAction>,
) -> Result<(), String> {
    let handle = target(world)?;
    let action = action.unwrap_or(PointerAction::Move {
        delta: at - run.pointer,
    });
    run.pointer = at;
    world.write_message(PointerInput::new(
        PointerId::Mouse,
        Location {
            target: NormalizedRenderTarget::Image(ImageRenderTarget {
                handle,
                scale_factor: 1.0,
            }),
            position: at,
        },
        action,
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::message::Messages;

    #[test]
    fn a_script_parses_line_by_line() {
        let script = Script::parse(
            "# a tour\n\nuntil ready 5\nkey ctrl+g\ntype 22\\n  # go\nclick 10 20\nshot a.png\n",
        )
        .unwrap();
        let steps: Vec<_> = script.steps.iter().map(|(line, _)| *line).collect();
        assert_eq!(steps, [3, 4, 5, 6, 7]);
        assert_eq!(
            script.steps[0].1,
            Step::Until {
                condition: "ready".into(),
                timeout: 5.0
            }
        );
        assert_eq!(script.steps[2].1, Step::Type("22\n".into()));
        assert_eq!(
            script.steps[3].1,
            Step::Click(Vec2::new(10.0, 20.0), PointerButton::Primary)
        );

        assert_eq!(
            Script::parse("wait 1\nfly away").unwrap_err(),
            "line 2: unknown step `fly`"
        );
        // Review of #78: spaces at the ends and a `#` can be typed.
        assert_eq!(
            Script::parse("type \\sa \\#1\\s # note").unwrap().steps[0].1,
            Step::Type(" a #1 ".into())
        );
        assert!(Script::parse("click 1").is_err());
        assert_eq!(
            Script::parse("drag 1 2 3 4").unwrap().steps[0].1,
            Step::Drag(Vec2::new(1.0, 2.0), Vec2::new(3.0, 4.0))
        );
        assert!(Script::parse("drag 1 2 3").is_err());
        assert!(Script::parse("key ctrl+nope").is_err());
    }

    fn app(script: &str) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<KeyboardInput>()
            .add_message::<PointerInput>()
            .add_message::<AppExit>()
            .insert_resource(HeadlessTarget {
                image: Handle::default(),
            })
            .add_plugins(ScriptPlugin {
                script: Script::parse(script).unwrap(),
                out: PathBuf::new(),
            });
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app
    }

    /// The messages of type `M` written since the last call.
    struct Reader<M: Message>(bevy::ecs::message::MessageCursor<M>);

    impl<M: Message + Clone> Reader<M> {
        fn new() -> Self {
            Self(default())
        }

        fn read(&mut self, app: &App) -> Vec<M> {
            let messages = app.world().resource::<Messages<M>>();
            self.0.read(messages).cloned().collect()
        }
    }

    fn keys(reader: &mut Reader<KeyboardInput>, app: &App) -> Vec<(KeyCode, ButtonState)> {
        reader
            .read(app)
            .into_iter()
            .map(|k| (k.key_code, k.state))
            .collect()
    }

    /// A drag presses at its start and releases at its end, moving between.
    #[test]
    fn a_drag_goes_from_its_start_to_its_end() {
        let mut app = app("drag 10 20 50 20");
        let mut reader = Reader::<PointerInput>::new();
        let mut seen = Vec::new();
        for _ in 0..6 {
            app.update();
            seen.extend(reader.read(&app));
        }
        let button = PointerButton::Primary;
        let seen: Vec<_> = seen
            .into_iter()
            .map(|p| (p.location.position, format!("{:?}", p.action)))
            .collect();
        let (from, to) = (Vec2::new(10.0, 20.0), Vec2::new(50.0, 20.0));
        assert_eq!(
            seen,
            [
                (from, format!("{:?}", PointerAction::Move { delta: from })),
                (from, format!("{:?}", PointerAction::Press(button))),
                (
                    to,
                    format!("{:?}", PointerAction::Move { delta: to - from })
                ),
                (to, format!("{:?}", PointerAction::Release(button))),
            ]
        );
    }

    /// A chord is down for a frame (the keymap sees it held), then up.
    #[test]
    fn a_key_step_holds_its_chord_for_a_frame() {
        let mut app = app("key ctrl+space");
        let mut reader = Reader::new();
        app.update();
        assert_eq!(
            keys(&mut reader, &app),
            [
                (KeyCode::ControlLeft, ButtonState::Pressed),
                (KeyCode::Space, ButtonState::Pressed)
            ]
        );
        app.update();
        assert_eq!(
            keys(&mut reader, &app),
            [
                (KeyCode::Space, ButtonState::Released),
                (KeyCode::ControlLeft, ButtonState::Released)
            ]
        );
    }

    #[derive(Resource, Default)]
    struct Ready(bool);

    /// `until` waits for the app's condition, then the script goes on and
    /// ends the app.
    #[test]
    fn until_waits_for_the_apps_condition() {
        let mut app = app("until ready\ntype x");
        app.init_resource::<Ready>()
            .add_script_condition("ready", |ready: Res<Ready>| ready.0);
        let mut reader = Reader::new();
        app.update();
        app.update();
        assert!(keys(&mut reader, &app).is_empty());
        app.world_mut().resource_mut::<Ready>().0 = true;
        app.update();
        app.update();
        assert_eq!(
            keys(&mut reader, &app),
            [
                (KeyCode::KeyX, ButtonState::Pressed),
                (KeyCode::KeyX, ButtonState::Released)
            ]
        );
        let mut exits = Reader::<AppExit>::new();
        assert!(exits.read(&app).is_empty());
        app.update();
        assert_eq!(exits.read(&app), [AppExit::Success]);
    }

    /// A click goes in as picking input at the point: press, then release
    /// on the next frame.
    #[test]
    fn a_click_is_pointer_input() {
        let mut app = app("click 30 40");
        let mut reader = Reader::<PointerInput>::new();
        let mut actions = |app: &App| -> Vec<(Vec2, String)> {
            reader
                .read(app)
                .into_iter()
                .map(|p| (p.location.position, format!("{:?}", p.action)))
                .collect()
        };
        app.update();
        let first = actions(&app);
        assert_eq!(first.len(), 2);
        assert!(first[0].1.starts_with("Move"), "{first:?}");
        assert_eq!(first[1].1, "Press(Primary)");
        app.update();
        assert_eq!(
            actions(&app),
            [(Vec2::new(30.0, 40.0), "Release(Primary)".to_string())]
        );
    }

    #[test]
    fn rclick_presses_the_secondary_button() {
        let mut app = app("rclick 30 40");
        let mut reader = Reader::<PointerInput>::new();
        app.update();
        let actions: Vec<String> = reader
            .read(&app)
            .into_iter()
            .map(|p| format!("{:?}", p.action))
            .collect();
        assert_eq!(actions.last().map(String::as_str), Some("Press(Secondary)"));
    }
}
