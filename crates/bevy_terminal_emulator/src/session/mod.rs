#![cfg(feature = "pty")]
//! PTY session lifecycle.

use std::io::Read;
use std::sync::Arc;
use std::thread::JoinHandle;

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

/// The native PTY behind a terminal: the child, its threads and the PTY
/// master. Dropping it (the terminal despawned, or its view removed) hangs
/// up on the child from a detached thread, which kills it if it hasn't
/// exited within [`KILL_GRACE`]. Nothing is joined, so a child that ignores
/// the hang-up can't stall the frame (B7).
#[derive(Component)]
pub(crate) struct PtyHandle {
    /// Reads the PTY into the session's output. Never joined: a background
    /// job of the shell can hold the PTY open after the shell is gone.
    pub _reader: JoinHandle<()>,
    /// Waits on the child: it, not the PTY closing, says the shell exited.
    /// Never joined either: the child may ignore the hang-up.
    pub _waiter: JoinHandle<()>,
    /// The child's exit code, sent once when it exits.
    pub exited: crossbeam_channel::Receiver<Option<u32>>,
    /// Whether [`TerminalExited`](crate::messages::TerminalExited) was
    /// written, so a finished handle isn't polled again.
    pub exit_reported: bool,
    /// Taken by `Drop`.
    pub killer: Option<Box<dyn ChildKiller + Send + Sync>>,
    /// The child's pid, for the kill after the grace period.
    pub pid: Option<u32>,
    pub pty_master: Mutex<Box<dyn MasterPty + Send>>,
}

/// How long a hung-up child has to exit before it is killed.
pub(crate) const KILL_GRACE: std::time::Duration = std::time::Duration::from_secs(1);

impl Drop for PtyHandle {
    fn drop(&mut self) {
        // Already exited (and reaped by the waiter): its pid may belong to
        // another process by now, so signal nothing.
        if self.exit_reported || self.exited.try_recv().is_ok() {
            return;
        }
        let Some(mut killer) = self.killer.take() else {
            return;
        };
        let exited = self.exited.clone();
        let pid = self.pid;
        let reaper = std::thread::Builder::new()
            .name("bevy_terminal_reaper".into())
            .spawn(move || {
                // `kill` is a hang-up (SIGHUP) on Unix and a termination on
                // Windows.
                if let Err(e) = killer.kill() {
                    if e.kind() != std::io::ErrorKind::InvalidInput
                        && e.kind() != std::io::ErrorKind::NotFound
                    {
                        warn!("bevy_terminal: hanging up on the shell failed: {e}");
                    }
                }
                // The waiter sends once the child is reaped; until then
                // the pid is still the child's.
                if exited.recv_timeout(KILL_GRACE).is_err() {
                    force_kill(pid);
                }
            });
        if let Err(e) = reaper {
            warn!("bevy_terminal: couldn't start the reaper thread: {e}");
        }
    }
}

#[cfg(unix)]
fn force_kill(pid: Option<u32>) {
    if let Some(pid) = pid {
        // SAFETY: plain syscall; the waiter hasn't reaped `pid` yet.
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGKILL);
        }
    }
}

#[cfg(not(unix))]
fn force_kill(_pid: Option<u32>) {
    // `ChildKiller::kill` already terminated the process.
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

pub(crate) fn open_pending_sessions(
    pending: Query<PendingSessionRow, PendingFilter>,
    mut commands: Commands,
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
        let opened =
            build_command(config).and_then(|cmd| build_session(size, scrollback_lines, cmd));

        match opened {
            Ok((screen, session, pty)) => {
                if let Some(si) = integration {
                    si.0.inject(&session.input);
                }
                commands.entity(entity).insert((screen, session, pty));
                commands.trigger(TerminalReady { entity, cols, rows });
            }
            Err(err) => {
                let error = err.to_string();
                error!("bevy_terminal: PTY spawn failed for {entity:?}: {error}");
                // Not despawned: the entity is the host's. Marked, so it
                // isn't retried every frame; marked first, so an observer of
                // the failure sees the marker and can remove it to retry.
                commands.entity(entity).insert(TerminalSessionFailed {
                    error: error.clone(),
                });
                commands.trigger(TerminalSpawnFailed { entity, error });
            }
        }
    }
}

/// Trigger [`TerminalExited`](crate::messages::TerminalExited) for each shell
/// that exited, once.
pub(crate) fn emit_exits(mut ptys: Query<(Entity, &mut PtyHandle)>, mut commands: Commands) {
    for (entity, mut pty) in &mut ptys {
        if pty.exit_reported {
            continue;
        }
        if let Ok(exit_code) = pty.exited.try_recv() {
            pty.exit_reported = true;
            commands.trigger(crate::messages::TerminalExited { entity, exit_code });
        }
    }
}

pub(crate) fn sync_pty_size(q: Query<(&TerminalScreen, &PtyHandle), Changed<TerminalScreen>>) {
    for (screen, pty) in &q {
        let _ = pty.pty_master.lock().resize(pty_size(&screen.size));
    }
}

fn build_session(
    size: backend::TerminalSize,
    scrollback_lines: usize,
    cmd: CommandBuilder,
) -> std::io::Result<(TerminalScreen, TerminalSession, PtyHandle)> {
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
    let pid = child.process_id();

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
        PtyHandle {
            _reader: join,
            _waiter: waiter,
            exited,
            exit_reported: false,
            killer: Some(killer),
            pid,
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

/// The command from the host's [`TerminalConfig`]. There is no default
/// shell (design D9): a terminal without one fails to open, saying so. A
/// missing `cwd` is the app's own working directory, as with
/// `std::process::Command` (portable-pty would pick `$HOME`).
fn build_command(config: Option<&TerminalConfig>) -> std::io::Result<CommandBuilder> {
    let shell = config
        .and_then(|c| c.shell.as_deref())
        .filter(|s| !s.trim().is_empty());
    let (Some(config), Some(shell)) = (config, shell) else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "no shell: set `TerminalConfig::shell` on the terminal",
        ));
    };
    let mut cmd = CommandBuilder::new(shell);
    cmd.args(&config.args);
    for (k, v) in &config.env {
        cmd.env(k, v);
    }
    match &config.cwd {
        Some(cwd) => cmd.cwd(cwd),
        // Unreadable (deleted, say): fail rather than let portable-pty
        // fall back to `$HOME`.
        None => cmd.cwd(std::env::current_dir()?),
    }
    Ok(cmd)
}

/// Removing the view closes its PTY (dropping [`PtyHandle`] kills the
/// child). Despawning drops it anyway.
pub(crate) fn on_terminal_removed(trigger: On<Remove<TerminalView>>, mut commands: Commands) {
    if let Ok(mut entity) = commands.get_entity(trigger.entity) {
        entity.try_remove::<PtyHandle>();
    }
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
        app.add_systems(
            Update,
            (
                open_pending_sessions,
                sync_pty_size.after(open_pending_sessions),
            )
                .in_set(TerminalApplyStateSet),
        )
        .register_type::<TerminalSessionFailed>()
        .add_systems(Update, emit_exits.in_set(TerminalApplyStateSet))
        .add_observer(on_terminal_removed)
        .add_observer(on_send_signal);
    }
}

#[cfg(unix)]
pub(crate) fn on_send_signal(ev: On<crate::messages::TerminalSendSignal>, ptys: Query<&PtyHandle>) {
    let Ok(pty) = ptys.get(ev.entity) else {
        return;
    };
    let pgid = pty.pty_master.lock().process_group_leader();
    if let Some(pgid) = pgid {
        // SAFETY: plain syscall on the PTY's foreground process group.
        unsafe {
            libc::killpg(pgid as libc::pid_t, ev.signal);
        }
    }
}

#[cfg(not(unix))]
pub(crate) fn on_send_signal(_ev: On<crate::messages::TerminalSendSignal>) {}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::messages::{TerminalExited, TerminalSpawnFailed};
    use crate::test_support::Seen;
    use bevy::ecs::system::RunSystemOnce;
    use std::time::{Duration, Instant};

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        Seen::<TerminalReady>::watch(&mut app);
        Seen::<TerminalSpawnFailed>::watch(&mut app);
        Seen::<TerminalExited>::watch(&mut app);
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

    /// The `E`s triggered since last asked.
    fn seen<E: bevy::ecs::event::EntityEvent + Clone>(app: &mut App) -> Vec<E> {
        Seen::<E>::take(app)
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
        assert_eq!(seen::<TerminalSpawnFailed>(&mut app).len(), 1);

        app.world_mut()
            .run_system_once(open_pending_sessions)
            .unwrap();
        assert!(
            seen::<TerminalSpawnFailed>(&mut app).is_empty(),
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
        assert!(seen::<TerminalReady>(&mut app).is_empty());
        assert!(app.world().get::<PtyHandle>(entity).is_none());
    }

    /// B7: despawning a terminal joined the child's waiter on the main
    /// thread, so a shell that ignores the hang-up stalled the frame until
    /// it exited.
    #[test]
    fn despawning_a_terminal_whose_shell_ignores_the_hang_up_does_not_block() {
        let mut app = app();
        app.add_observer(on_terminal_removed);
        let entity = terminal(&mut app, "/bin/sh", &["-c", "trap '' HUP; sleep 10"]);
        app.world_mut()
            .run_system_once(open_pending_sessions)
            .unwrap();
        app.world_mut().flush();
        assert!(app.world().get::<PtyHandle>(entity).is_some());
        // Let the shell set its trap.
        std::thread::sleep(Duration::from_millis(200));
        let start = Instant::now();
        app.world_mut().despawn(entity);
        app.world_mut().flush();
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "despawn blocked for {:?}",
            start.elapsed()
        );
    }

    /// Review of #63: the hang-up was all a child got, so one that ignores
    /// it kept running after the terminal was gone.
    #[test]
    fn a_shell_that_ignores_the_hang_up_is_killed_after_the_grace_period() {
        let mut app = app();
        let entity = terminal(&mut app, "/bin/sh", &["-c", "trap '' HUP; sleep 10"]);
        app.world_mut()
            .run_system_once(open_pending_sessions)
            .unwrap();
        app.world_mut().flush();
        let pid = app.world().get::<PtyHandle>(entity).unwrap().pid.unwrap() as libc::pid_t;
        std::thread::sleep(Duration::from_millis(200));
        app.world_mut().despawn(entity);
        let deadline = Instant::now() + KILL_GRACE + Duration::from_secs(3);
        // Gone once the waiter has reaped it.
        while unsafe { libc::kill(pid, 0) } == 0 {
            assert!(Instant::now() < deadline, "the shell is still running");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Review of #63: an empty shell went on to an obscure spawn error.
    #[test]
    fn an_empty_shell_is_no_shell() {
        let mut app = app();
        let entity = terminal(&mut app, "  ", &[]);
        app.world_mut()
            .run_system_once(open_pending_sessions)
            .unwrap();
        app.world_mut().flush();
        let failed = app.world().get::<TerminalSessionFailed>(entity).unwrap();
        assert!(
            failed.error.contains("TerminalConfig::shell"),
            "{}",
            failed.error
        );
    }

    /// D9: there is no default shell; a terminal without one says so.
    #[test]
    fn a_terminal_without_a_shell_fails_saying_so() {
        let mut app = app();
        let entity = terminal(&mut app, "/bin/sh", &[]);
        app.world_mut()
            .entity_mut(entity)
            .remove::<TerminalConfig>();
        app.world_mut()
            .run_system_once(open_pending_sessions)
            .unwrap();
        app.world_mut().flush();
        let failed = app.world().get::<TerminalSessionFailed>(entity).unwrap();
        assert!(
            failed.error.contains("TerminalConfig::shell"),
            "{}",
            failed.error
        );
        assert!(app.world().get::<PtyHandle>(entity).is_none());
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

    /// Review of #64: the failure was triggered before the marker was
    /// queued, so an observer removing the marker to retry was undone.
    #[test]
    fn an_observer_of_a_failed_spawn_can_retry() {
        let mut app = app();
        app.add_observer(
            |ev: On<TerminalSpawnFailed>,
             marked: Query<(), With<TerminalSessionFailed>>,
             mut commands: Commands| {
                assert!(marked.contains(ev.entity), "marked when observed");
                commands.entity(ev.entity).remove::<TerminalSessionFailed>();
            },
        );
        let entity = terminal(&mut app, "/nonexistent/shell", &[]);
        app.world_mut()
            .run_system_once(open_pending_sessions)
            .unwrap();
        app.world_mut().flush();
        assert_eq!(seen::<TerminalSpawnFailed>(&mut app).len(), 1);
        assert!(
            app.world().get::<TerminalSessionFailed>(entity).is_none(),
            "the observer's removal stuck"
        );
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
            let exits = seen::<TerminalExited>(&mut app);
            if !exits.is_empty() || Instant::now() > deadline {
                break exits;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(exits.len(), 1, "one exit");
        assert_eq!(exits[0].entity, entity);
        // And only once.
        app.world_mut().run_system_once(emit_exits).unwrap();
        assert!(seen::<TerminalExited>(&mut app).is_empty());
        exits[0].exit_code
    }
}
