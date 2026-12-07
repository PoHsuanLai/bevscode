#![cfg(feature = "pty")]
//! PTY session lifecycle.

use std::io::Read;
use std::sync::Arc;
use std::thread::JoinHandle;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::ui::ComputedNode;
use parking_lot::Mutex;
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};

use crate::backend;
use crate::messages::{TerminalReady, TerminalSpawnFailed};
use crate::plugin::TerminalApplyStateSet;
use crate::shell_integration::ShellIntegrationComponent;
use crate::text::{
    TerminalConfig, TerminalScreen, TerminalScrollback, TerminalSession, TerminalView,
};
use crate::viewport::{cells_from_viewport, MIN_COLS, MIN_ROWS};

pub(crate) struct ReaderHandle {
    pub join: JoinHandle<()>,
    /// Waits on the child: it, not the PTY closing, says the shell exited
    /// (a background job can hold the PTY open after the shell is gone).
    pub waiter: JoinHandle<()>,
    /// The child's exit code, sent once when it exits.
    pub exited: crossbeam_channel::Receiver<Option<u32>>,
    /// Whether [`TerminalExited`](crate::messages::TerminalExited) was
    /// written, so a finished handle isn't polled again.
    pub exit_reported: bool,
    pub killer: Box<dyn ChildKiller + Send + Sync>,
    pub pty_master: Mutex<Box<dyn MasterPty + Send>>,
}

#[derive(Resource, Default)]
pub struct TerminalEventLoopRegistry {
    pub(crate) handles: HashMap<Entity, ReaderHandle>,
}

/// On a terminal whose PTY or shell failed to start, with the error. The
/// terminal entity stays (it is the host's); remove this to try again.
#[derive(Component, Clone, Debug, Reflect)]
#[reflect(Component, Debug)]
pub struct TerminalSessionFailed {
    pub error: String,
}

#[derive(bevy::ecs::query::QueryData)]
pub(crate) struct PendingSessionRow {
    entity: Entity,
    computed: &'static ComputedNode,
    cell: crate::metrics::CellMetrics,
    config: Option<&'static TerminalConfig>,
    scrollback: Option<&'static TerminalScrollback>,
    integration: Option<&'static ShellIntegrationComponent>,
}

/// Terminals still waiting for a session that hasn't failed. A view the host
/// gave a screen or session of its own is left alone.
type PendingFilter = (
    With<TerminalView>,
    Without<TerminalScreen>,
    Without<TerminalSession>,
    Without<TerminalSessionFailed>,
);

#[allow(clippy::too_many_arguments)]
pub(crate) fn open_pending_sessions(
    pending: Query<PendingSessionRow, PendingFilter>,
    mut commands: Commands,
    mut registry: ResMut<TerminalEventLoopRegistry>,
    mut ready_w: MessageWriter<TerminalReady>,
    mut failed_w: MessageWriter<TerminalSpawnFailed>,
    rem_size: Option<Res<bevy::text::RemSize>>,
) {
    let rem = crate::metrics::rem(&rem_size);

    for row in &pending {
        let (entity, computed, config, scrollback, integration) = (
            row.entity,
            row.computed,
            row.config,
            row.scrollback,
            row.integration,
        );
        let (char_width, line_height) = row.cell.resolve(rem);
        let Some((cols, rows)) = cells_from_viewport(computed, char_width, line_height) else {
            continue;
        };
        if cols < MIN_COLS || rows < MIN_ROWS {
            continue;
        }
        let size = crate::viewport::terminal_size(
            cols,
            rows,
            char_width,
            line_height,
            computed.inverse_scale_factor(),
        );
        let scrollback_lines = scrollback.cloned().unwrap_or_default().max_lines;
        let cmd = build_command(config);

        match build_session(size, scrollback_lines, cmd) {
            Ok((screen, session, reader_handle)) => {
                if let Some(si) = integration {
                    si.0.inject(&session.input);
                }
                registry.handles.insert(entity, reader_handle);
                commands.entity(entity).insert((screen, session));
                ready_w.write(TerminalReady { entity, cols, rows });
            }
            Err(err) => {
                let error = err.to_string();
                error!("bevy_terminal: PTY spawn failed for {entity:?}: {error}");
                failed_w.write(TerminalSpawnFailed {
                    entity,
                    error: error.clone(),
                });
                // Not despawned: the entity is the host's. Marked, so it
                // isn't retried every frame.
                commands
                    .entity(entity)
                    .insert(TerminalSessionFailed { error });
            }
        }
    }
}

/// Write [`TerminalExited`](crate::messages::TerminalExited) for each shell
/// that exited, once.
pub(crate) fn emit_exits(
    mut registry: ResMut<TerminalEventLoopRegistry>,
    mut exited_w: MessageWriter<crate::messages::TerminalExited>,
) {
    for (&entity, handle) in registry.handles.iter_mut() {
        if handle.exit_reported {
            continue;
        }
        if let Ok(exit_code) = handle.exited.try_recv() {
            handle.exit_reported = true;
            exited_w.write(crate::messages::TerminalExited { entity, exit_code });
        }
    }
}

pub fn sync_pty_size(
    q: Query<(Entity, &TerminalScreen), Changed<TerminalScreen>>,
    registry: Res<TerminalEventLoopRegistry>,
) {
    for (entity, screen) in &q {
        let Some(handle) = registry.handles.get(&entity) else {
            continue;
        };
        let _ = handle.pty_master.lock().resize(pty_size(&screen.size));
    }
}

fn build_session(
    size: backend::TerminalSize,
    scrollback_lines: usize,
    cmd: CommandBuilder,
) -> std::io::Result<(TerminalScreen, TerminalSession, ReaderHandle)> {
    let pty_system = native_pty_system();
    let pty_pair = pty_system.openpty(pty_size(&size)).map_err(io_error)?;

    let writer = pty_pair.master.take_writer().map_err(io_error)?;

    let config = Arc::new(backend::DefaultConfig {
        scrollback: scrollback_lines,
        ..Default::default()
    }) as Arc<dyn backend::TerminalConfiguration + Send + Sync>;

    let (screen, input) = TerminalScreen::new(size, config, writer);

    let mut child = pty_pair.slave.spawn_command(cmd).map_err(io_error)?;
    let killer = child.clone_killer();

    let mut reader = pty_pair.master.try_clone_reader().map_err(io_error)?;

    let (tx, rx) = crossbeam_channel::unbounded::<Vec<u8>>();
    let (exit_tx, exited) = crossbeam_channel::bounded::<Option<u32>>(1);
    let waiter = std::thread::Builder::new()
        .name("bevy_terminal_child_waiter".into())
        .spawn(move || {
            let code = child.wait().ok().map(|status| status.exit_code());
            let _ = exit_tx.send(code);
        })?;
    let join = std::thread::Builder::new()
        .name("bevy_terminal_pty_reader".into())
        .spawn(move || {
            let mut buf = vec![0u8; 4096];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if tx.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        })?;

    Ok((
        screen,
        TerminalSession { input, output: rx },
        ReaderHandle {
            join,
            waiter,
            exited,
            exit_reported: false,
            killer,
            pty_master: Mutex::new(pty_pair.master),
        },
    ))
}

fn pty_size(size: &backend::TerminalSize) -> PtySize {
    PtySize {
        cols: size.cols as u16,
        rows: size.rows as u16,
        // Physical pixels can pass u16 on a large grid at a high scale.
        pixel_width: size.pixel_width.min(u16::MAX as usize) as u16,
        pixel_height: size.pixel_height.min(u16::MAX as usize) as u16,
    }
}

fn io_error<E: std::fmt::Display>(e: E) -> std::io::Error {
    std::io::Error::other(e.to_string())
}

fn build_command(config: Option<&TerminalConfig>) -> CommandBuilder {
    let shell = config
        .and_then(|c| c.shell.clone())
        .unwrap_or_else(default_shell);
    let mut cmd = CommandBuilder::new(shell);

    if let Some(c) = config {
        cmd.args(&c.args);
        for (k, v) in &c.env {
            cmd.env(k, v);
        }
    }

    let cwd = config
        .and_then(|c| c.cwd.clone())
        .or_else(|| std::env::var("HOME").ok());
    if let Some(cwd) = cwd {
        cmd.cwd(cwd);
    }
    cmd
}

fn default_shell() -> String {
    if cfg!(windows) {
        "powershell.exe".into()
    } else {
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into())
    }
}

pub fn on_terminal_removed(
    trigger: On<Remove<TerminalView>>,
    mut registry: ResMut<TerminalEventLoopRegistry>,
) {
    let entity = trigger.entity;
    let Some(mut handle) = registry.handles.remove(&entity) else {
        return;
    };
    if let Err(e) = handle.killer.kill() {
        if e.kind() != std::io::ErrorKind::InvalidInput && e.kind() != std::io::ErrorKind::NotFound
        {
            warn!("bevy_terminal: kill failed for {entity:?}: {e}");
        }
    }
    if let Err(panic) = handle.waiter.join() {
        warn!("bevy_terminal: child waiter thread panicked for {entity:?}: {panic:?}");
    }
    // Not joined: a background job of the shell can hold the PTY open, and
    // the reader ends only when the PTY closes or its next read finds the
    // channel gone. Joining would stall the frame until then.
    drop(handle.join);
}

pub struct TerminalPtyPlugin;

impl Plugin for TerminalPtyPlugin {
    fn finish(&self, app: &mut App) {
        crate::plugin::require_plugin::<crate::plugin::TerminalPlugin>(
            app,
            "TerminalPtyPlugin",
            "`TerminalPlugin` (or `TerminalPlugins`)",
        );
    }

    fn build(&self, app: &mut App) {
        app.init_resource::<TerminalEventLoopRegistry>()
            .add_systems(
                Update,
                (
                    open_pending_sessions,
                    sync_pty_size.after(open_pending_sessions),
                )
                    .in_set(TerminalApplyStateSet),
            )
            .register_type::<TerminalSessionFailed>()
            .add_systems(
                Update,
                (handle_send_signal, emit_exits).in_set(TerminalApplyStateSet),
            )
            .add_observer(on_terminal_removed);
    }
}

#[cfg(unix)]
pub fn handle_send_signal(
    mut events: MessageReader<crate::messages::TerminalSendSignal>,
    q: Query<Entity, With<TerminalSession>>,
    registry: Res<TerminalEventLoopRegistry>,
) {
    for ev in events.read() {
        if q.get(ev.entity).is_err() {
            continue;
        }
        let Some(handle) = registry.handles.get(&ev.entity) else {
            continue;
        };
        let pgid = handle.pty_master.lock().process_group_leader();
        if let Some(pgid) = pgid {
            unsafe {
                libc::killpg(pgid as libc::pid_t, ev.signal);
            }
        }
    }
}

#[cfg(not(unix))]
pub fn handle_send_signal(mut events: MessageReader<crate::messages::TerminalSendSignal>) {
    for _ in events.read() {}
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::messages::{TerminalExited, TerminalSpawnFailed};
    use bevy::ecs::system::RunSystemOnce;
    use std::time::{Duration, Instant};

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<TerminalEventLoopRegistry>()
            .add_message::<TerminalReady>()
            .add_message::<TerminalSpawnFailed>()
            .add_message::<TerminalExited>();
        app
    }

    fn terminal(app: &mut App, shell: &str, args: &[&str]) -> Entity {
        app.world_mut()
            .spawn((
                TerminalView,
                ComputedNode {
                    size: Vec2::new(800.0, 600.0),
                    inverse_scale_factor: 1.0,
                    ..default()
                },
                TerminalConfig {
                    shell: Some(shell.into()),
                    args: args.iter().map(|a| (*a).into()).collect(),
                    ..default()
                },
            ))
            .id()
    }

    fn messages<M: Message + Clone>(app: &mut App) -> Vec<M> {
        app.world_mut()
            .resource_mut::<Messages<M>>()
            .drain()
            .collect()
    }

    /// B6: a failed spawn used to despawn the host's entity.
    #[test]
    fn a_failed_spawn_keeps_the_entity_and_is_not_retried() {
        let mut app = app();
        let entity = terminal(&mut app, "/nonexistent/shell", &[]);
        app.world_mut()
            .run_system_once(open_pending_sessions)
            .unwrap();
        assert!(app.world().get_entity(entity).is_ok(), "not despawned");
        assert!(app.world().get::<TerminalSessionFailed>(entity).is_some());
        assert_eq!(messages::<TerminalSpawnFailed>(&mut app).len(), 1);

        app.world_mut()
            .run_system_once(open_pending_sessions)
            .unwrap();
        assert!(
            messages::<TerminalSpawnFailed>(&mut app).is_empty(),
            "not retried every frame"
        );
    }

    /// D18: a view the host gave its own screen (a replay, a remote
    /// session) is not handed a PTY on top.
    #[test]
    fn a_view_with_its_own_screen_gets_no_pty() {
        let mut app = app();
        let entity = terminal(&mut app, "/bin/sh", &[]);
        let size = backend::TerminalSize::default();
        let config = Arc::new(backend::DefaultConfig::default());
        let (screen, _input) = TerminalScreen::new(size, config, Box::new(std::io::sink()));
        app.world_mut().entity_mut(entity).insert(screen);
        app.world_mut()
            .run_system_once(open_pending_sessions)
            .unwrap();
        app.world_mut().flush();
        assert!(app.world().get::<TerminalSession>(entity).is_none());
        assert!(messages::<TerminalReady>(&mut app).is_empty());
        assert!(app
            .world()
            .resource::<TerminalEventLoopRegistry>()
            .handles
            .is_empty());
    }

    /// Review of #62: physical pixel sizes past u16 wrapped to a small
    /// number in the PTY's window size.
    #[test]
    fn a_pixel_size_past_u16_is_clamped_for_the_pty() {
        let size = backend::TerminalSize {
            cols: 600,
            rows: 200,
            pixel_width: 600 * 48 * 3,
            pixel_height: 200 * 48,
            dpi: 216,
        };
        let pty = pty_size(&size);
        assert_eq!((pty.pixel_width, pty.pixel_height), (u16::MAX, 9600));
    }

    /// B5: `TerminalExited` was never written.
    #[test]
    fn the_shell_exiting_writes_terminal_exited_with_its_code() {
        assert_eq!(exit_of("exit 3", 10), Some(3));
    }

    /// The shell exiting is reported even while a background job keeps the
    /// PTY open, so the reader never sees the end of it.
    #[test]
    fn an_exit_is_reported_while_a_background_job_holds_the_pty() {
        // Well before the job ends (when the PTY would close).
        assert_eq!(exit_of("sleep 5 & exit 4", 2), Some(4));
    }

    /// Run `script` in a terminal's shell and return the exit code reported
    /// within `seconds`.
    fn exit_of(script: &str, seconds: u64) -> Option<u32> {
        let mut app = app();
        let entity = terminal(&mut app, "/bin/sh", &["-c", script]);
        app.world_mut()
            .run_system_once(open_pending_sessions)
            .unwrap();
        app.world_mut().flush();
        assert!(app.world().get::<TerminalSession>(entity).is_some());
        let deadline = Instant::now() + Duration::from_secs(seconds);
        let exits = loop {
            // The reader thread blocks until the PTY closes; keep the
            // channel drained so it can reach the end.
            if let Some(session) = app.world().get::<TerminalSession>(entity) {
                while session.output.try_recv().is_ok() {}
            }
            app.world_mut().run_system_once(emit_exits).unwrap();
            let exits = messages::<TerminalExited>(&mut app);
            if !exits.is_empty() || Instant::now() > deadline {
                break exits;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(exits.len(), 1, "one exit");
        assert_eq!(exits[0].entity, entity);
        // And only once.
        app.world_mut().run_system_once(emit_exits).unwrap();
        assert!(messages::<TerminalExited>(&mut app).is_empty());
        exits[0].exit_code
    }
}
