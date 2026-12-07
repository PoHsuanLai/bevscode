//! Drain PTY bytes + wezterm alerts into ECS state.

use bevy::prelude::*;

use crate::backend;
use crate::messages::*;
use crate::text::{
    TerminalGridSnapshot, TerminalInputMode, TerminalScreen, TerminalSession, TerminalShellInfo,
};

/// A screen, its session if it has one, and the state mirrored from it.
type DrainRow<'a> = (
    Entity,
    Option<&'a TerminalSession>,
    &'a TerminalScreen,
    &'a mut TerminalShellInfo,
    &'a mut TerminalInputMode,
    &'a mut TerminalGridSnapshot,
);

#[allow(clippy::too_many_arguments)]
pub fn drain_pty_events(
    mut q: Query<DrainRow>,
    mut title_w: MessageWriter<TerminalTitleChanged>,
    mut bell_w: MessageWriter<TerminalBell>,
    mut cwd_w: MessageWriter<TerminalCwdChanged>,
) {
    for (entity, session, screen, mut shell, mut mode, mut snapshot) in q.iter_mut() {
        {
            // A screen without a session (a replay fed directly) still
            // gets its notifications drained below.
            if let Some(session) = session {
                let mut term = screen.vt.lock();
                while let Ok(bytes) = session.output.try_recv() {
                    term.advance_bytes(&bytes);
                }
            }
        }

        while let Ok(alert) = screen.alerts.try_recv() {
            match alert {
                backend::Alert::Bell => {
                    bell_w.write(TerminalBell { entity });
                }
                backend::Alert::WindowTitleChanged(title) if shell.title != title => {
                    shell.title = title.clone();
                    title_w.write(TerminalTitleChanged { entity, title });
                }
                backend::Alert::CurrentWorkingDirectoryChanged => {
                    let term = screen.vt.lock();
                    if let Some(url) = term.get_current_dir() {
                        let cwd = url.path().to_string();
                        if shell.cwd.as_deref() != Some(&cwd) {
                            shell.cwd = Some(cwd.clone());
                            cwd_w.write(TerminalCwdChanged { entity, cwd });
                        }
                    }
                }
                _ => {}
            }
        }

        let term = screen.vt.lock();
        let new_mode = TerminalInputMode {
            cursor_key_application: false,
            keypad_application: false,
            bracketed_paste: term.bracketed_paste_enabled(),
            alt_screen: term.is_alt_screen_active(),
            mouse_reporting: term.is_mouse_grabbed(),
            kitty_keyboard: matches!(
                term.get_keyboard_encoding(),
                backend::KeyboardEncoding::Kitty(_)
            ),
        };
        if *mode != new_mode {
            *mode = new_mode;
        }
        let seqno = term.current_seqno() as u64;
        if snapshot.version != seqno {
            snapshot.version = seqno;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::Arc;

    use bevy::ecs::system::RunSystemOnce;
    use parking_lot::Mutex;

    use super::*;
    use crate::clipboard::handle_write_bytes;

    /// Bytes written to the screen's writer, for the test to read back.
    #[derive(Clone, Default)]
    struct Sent(Arc<Mutex<Vec<u8>>>);

    impl Write for Sent {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// D18: a screen and a session the host supplies, with no PTY: output
    /// feeds the screen, input goes out through the session.
    #[test]
    fn a_host_supplied_session_drives_the_screen() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<TerminalTitleChanged>()
            .add_message::<TerminalBell>()
            .add_message::<TerminalCwdChanged>()
            .add_message::<TerminalWriteBytes>();
        let sent = Sent::default();
        let size = backend::TerminalSize {
            rows: 4,
            cols: 20,
            ..Default::default()
        };
        let config = Arc::new(backend::DefaultConfig::default());
        let (screen, input) = TerminalScreen::new(size, config, Box::new(sent.clone()));
        let (tx, output) = crossbeam_channel::unbounded();
        let entity = app
            .world_mut()
            .spawn((
                screen,
                TerminalSession { input, output },
                TerminalShellInfo::default(),
                TerminalInputMode::default(),
                TerminalGridSnapshot::default(),
            ))
            .id();

        tx.send(b"hi\x1b]0;remote\x07".to_vec()).unwrap();
        app.world_mut().run_system_once(drain_pty_events).unwrap();
        let world = app.world();
        let cursor = world
            .get::<TerminalScreen>(entity)
            .unwrap()
            .vt
            .lock()
            .cursor_pos();
        assert_eq!(cursor.x, 2, "the output reached the screen");
        assert_eq!(
            world.get::<TerminalShellInfo>(entity).unwrap().title,
            "remote"
        );

        app.world_mut().write_message(TerminalWriteBytes {
            entity,
            bytes: b"ls\r".to_vec(),
        });
        app.world_mut().run_system_once(handle_write_bytes).unwrap();
        assert_eq!(&*sent.0.lock(), b"ls\r", "the input went out");
    }

    /// Review of #61: a screen with no session (fed directly) lost its
    /// title, bell and cwd notifications.
    #[test]
    fn a_screen_without_a_session_still_reports_its_title() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<TerminalTitleChanged>()
            .add_message::<TerminalBell>()
            .add_message::<TerminalCwdChanged>();
        let config = Arc::new(backend::DefaultConfig::default());
        let (screen, _input) =
            TerminalScreen::new(Default::default(), config, Box::new(std::io::sink()));
        screen.vt.lock().advance_bytes(b"\x1b]0;replay\x07");
        let entity = app
            .world_mut()
            .spawn((
                screen,
                TerminalShellInfo::default(),
                TerminalInputMode::default(),
                TerminalGridSnapshot::default(),
            ))
            .id();
        app.world_mut().run_system_once(drain_pty_events).unwrap();
        assert_eq!(
            app.world().get::<TerminalShellInfo>(entity).unwrap().title,
            "replay"
        );
    }
}
