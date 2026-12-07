//! Keyboard → wezterm key encoding via `FocusedInput<KeyboardInput>` observer.
//!
//! The actual `key_down` call lives in the `clipboard::on_key_input`
//! observer, so synthetic and physical keystrokes share one code path.

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::ButtonState;
use bevy::input_focus::FocusedInput;
use bevy::prelude::*;

use crate::backend;
use crate::messages::{TerminalCopySelection, TerminalKeyInput, TerminalPaste};
use crate::text::{TerminalInput, TerminalScreen};
use bevy_instanced_text::Clipboard;

pub fn on_focused_terminal_keyboard(
    trigger: On<FocusedInput<KeyboardInput>>,
    screens: Query<Has<TerminalInput>, With<TerminalScreen>>,
    keyboard: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    mut clipboard: ResMut<Clipboard>,
) {
    let entity = trigger.event().focused_entity;
    let Ok(takes_input) = screens.get(entity) else {
        return;
    };
    let event = &trigger.event().input;
    if event.state != ButtonState::Pressed {
        return;
    }

    let ctrl = keyboard.pressed(KeyCode::ControlLeft) || keyboard.pressed(KeyCode::ControlRight);
    let alt = keyboard.pressed(KeyCode::AltLeft) || keyboard.pressed(KeyCode::AltRight);
    let shift = keyboard.pressed(KeyCode::ShiftLeft) || keyboard.pressed(KeyCode::ShiftRight);
    let cmd = keyboard.pressed(KeyCode::SuperLeft) || keyboard.pressed(KeyCode::SuperRight);

    let copy_combo = (cmd && event.key_code == KeyCode::KeyC)
        || (ctrl && shift && event.key_code == KeyCode::KeyC);
    let paste_combo = (cmd && event.key_code == KeyCode::KeyV)
        || (ctrl && shift && event.key_code == KeyCode::KeyV);
    // Copying works on a read-only view too (one without `TerminalInput`):
    // it is what a log or replay view is for.
    if copy_combo {
        commands.trigger(TerminalCopySelection { entity });
        return;
    }
    if !takes_input {
        return;
    }
    if paste_combo {
        let mut read = clipboard.fetch_text();
        match read.poll_result() {
            Some(Ok(text)) => {
                commands.trigger(TerminalPaste { entity, text });
            }
            Some(Err(err)) => warn!("terminal paste failed: {err}"),
            None => {
                commands
                    .entity(entity)
                    .insert(crate::clipboard::PendingTerminalPaste(read));
            }
        }
        return;
    }
    if cmd {
        return;
    }

    let mods = modifiers(ctrl, alt, shift);
    let Some(wezterm_key) = encode_key(event.key_code, &event.logical_key) else {
        return;
    };

    commands.trigger(TerminalKeyInput {
        entity,
        key: wezterm_key,
        mods,
    });
}

fn modifiers(ctrl: bool, alt: bool, shift: bool) -> backend::KeyModifiers {
    let mut mods = backend::KeyModifiers::NONE;
    if shift {
        mods |= backend::KeyModifiers::SHIFT;
    }
    if alt {
        mods |= backend::KeyModifiers::ALT;
    }
    if ctrl {
        mods |= backend::KeyModifiers::CTRL;
    }
    mods
}

/// The VT key a Bevy key press is, or `None` for keys the terminal doesn't
/// take. Pure: the bytes come from the screen
/// ([`TerminalKeyInput`](crate::TerminalKeyInput)), because they depend on
/// modes only the VT knows (application cursor keys, newline mode,
/// modifyOtherKeys), which wezterm keeps private.
pub fn encode_key(code: KeyCode, logical: &Key) -> Option<backend::KeyCode> {
    use backend::KeyCode as W;
    use KeyCode as K;

    let key = match code {
        K::Enter | K::NumpadEnter => W::Enter,
        K::Backspace => W::Backspace,
        K::Tab => W::Tab,
        K::Escape => W::Escape,
        K::ArrowUp => W::UpArrow,
        K::ArrowDown => W::DownArrow,
        K::ArrowLeft => W::LeftArrow,
        K::ArrowRight => W::RightArrow,
        K::Home => W::Home,
        K::End => W::End,
        K::PageUp => W::PageUp,
        K::PageDown => W::PageDown,
        K::Delete => W::Delete,
        K::Insert => W::Insert,
        K::F1 => W::Function(1),
        K::F2 => W::Function(2),
        K::F3 => W::Function(3),
        K::F4 => W::Function(4),
        K::F5 => W::Function(5),
        K::F6 => W::Function(6),
        K::F7 => W::Function(7),
        K::F8 => W::Function(8),
        K::F9 => W::Function(9),
        K::F10 => W::Function(10),
        K::F11 => W::Function(11),
        K::F12 => W::Function(12),
        _ => {
            let ch = match logical {
                Key::Character(s) => s.chars().next()?,
                Key::Space => ' ',
                _ => return None,
            };
            W::Char(ch)
        }
    };
    Some(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use backend::KeyCode as W;

    #[test]
    fn named_keys_and_characters_encode() {
        assert_eq!(encode_key(KeyCode::Enter, &Key::Enter), Some(W::Enter));
        assert_eq!(
            encode_key(KeyCode::ArrowUp, &Key::ArrowUp),
            Some(W::UpArrow)
        );
        assert_eq!(encode_key(KeyCode::F5, &Key::F5), Some(W::Function(5)));
        assert_eq!(
            encode_key(KeyCode::KeyA, &Key::Character("a".into())),
            Some(W::Char('a'))
        );
        assert_eq!(encode_key(KeyCode::Space, &Key::Space), Some(W::Char(' ')));
        assert_eq!(encode_key(KeyCode::ShiftLeft, &Key::Shift), None);
    }
}
