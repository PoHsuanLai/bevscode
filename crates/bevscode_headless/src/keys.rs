//! Key names for scripts: `ctrl+space`, `f2`, `shift+alt+f`, and the keys
//! that type a char.

use bevy::input::keyboard::{Key, NativeKeyCode};
use bevy::prelude::KeyCode;

/// One key: its physical code, its logical key, and the text it types.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Press {
    pub code: KeyCode,
    pub logical: Key,
    pub text: Option<String>,
}

/// Modifiers held around a key.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Chord {
    pub modifiers: Vec<Press>,
    pub key: Press,
}

const LETTERS: [KeyCode; 26] = [
    KeyCode::KeyA,
    KeyCode::KeyB,
    KeyCode::KeyC,
    KeyCode::KeyD,
    KeyCode::KeyE,
    KeyCode::KeyF,
    KeyCode::KeyG,
    KeyCode::KeyH,
    KeyCode::KeyI,
    KeyCode::KeyJ,
    KeyCode::KeyK,
    KeyCode::KeyL,
    KeyCode::KeyM,
    KeyCode::KeyN,
    KeyCode::KeyO,
    KeyCode::KeyP,
    KeyCode::KeyQ,
    KeyCode::KeyR,
    KeyCode::KeyS,
    KeyCode::KeyT,
    KeyCode::KeyU,
    KeyCode::KeyV,
    KeyCode::KeyW,
    KeyCode::KeyX,
    KeyCode::KeyY,
    KeyCode::KeyZ,
];

const DIGITS: [KeyCode; 10] = [
    KeyCode::Digit0,
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

const FUNCTION_KEYS: [(KeyCode, Key); 12] = [
    (KeyCode::F1, Key::F1),
    (KeyCode::F2, Key::F2),
    (KeyCode::F3, Key::F3),
    (KeyCode::F4, Key::F4),
    (KeyCode::F5, Key::F5),
    (KeyCode::F6, Key::F6),
    (KeyCode::F7, Key::F7),
    (KeyCode::F8, Key::F8),
    (KeyCode::F9, Key::F9),
    (KeyCode::F10, Key::F10),
    (KeyCode::F11, Key::F11),
    (KeyCode::F12, Key::F12),
];

/// The key that types `c` (Enter for a newline, Tab for a tab), with `c`
/// as its text. Chars whose key needs Shift, or that have no key here,
/// press `KeyCode::Unidentified` with no Shift held: they type through
/// their text, which is what text input reads, but can't trigger a
/// binding on a physical key.
pub(crate) fn typing(c: char) -> Press {
    let named = |code, logical| Press {
        code,
        logical,
        text: None,
    };
    match c {
        '\n' => return named(KeyCode::Enter, Key::Enter),
        '\t' => return named(KeyCode::Tab, Key::Tab),
        _ => {}
    }
    let code = match c {
        'a'..='z' => LETTERS[(c as u8 - b'a') as usize],
        'A'..='Z' => LETTERS[(c as u8 - b'A') as usize],
        '0'..='9' => DIGITS[(c as u8 - b'0') as usize],
        ' ' => KeyCode::Space,
        '.' => KeyCode::Period,
        ',' => KeyCode::Comma,
        ';' => KeyCode::Semicolon,
        '/' => KeyCode::Slash,
        '-' => KeyCode::Minus,
        '=' => KeyCode::Equal,
        _ => KeyCode::Unidentified(NativeKeyCode::Unidentified),
    };
    let text = c.to_string();
    Press {
        code,
        logical: Key::Character(text.as_str().into()),
        text: Some(text),
    }
}

/// A key by name, as a script spells it: a char, or `space`, `enter`,
/// `escape`, `tab`, `backspace`, `delete`, `up`/`down`/`left`/`right`,
/// `home`, `end`, `pageup`, `pagedown`, `f1`–`f12`, `period`, `backquote`.
fn key(name: &str) -> Option<Press> {
    let named = |code, logical| {
        Some(Press {
            code,
            logical,
            text: None,
        })
    };
    let lower = name.to_ascii_lowercase();
    if let Some(n) = lower
        .strip_prefix('f')
        .and_then(|n| n.parse::<usize>().ok())
    {
        let (code, logical) = FUNCTION_KEYS.get(n.checked_sub(1)?)?.clone();
        return named(code, logical);
    }
    match lower.as_str() {
        "space" => Some(typing(' ')),
        "enter" | "return" => named(KeyCode::Enter, Key::Enter),
        "escape" | "esc" => named(KeyCode::Escape, Key::Escape),
        "tab" => named(KeyCode::Tab, Key::Tab),
        "backspace" => named(KeyCode::Backspace, Key::Backspace),
        "delete" | "del" => named(KeyCode::Delete, Key::Delete),
        "up" => named(KeyCode::ArrowUp, Key::ArrowUp),
        "down" => named(KeyCode::ArrowDown, Key::ArrowDown),
        "left" => named(KeyCode::ArrowLeft, Key::ArrowLeft),
        "right" => named(KeyCode::ArrowRight, Key::ArrowRight),
        "home" => named(KeyCode::Home, Key::Home),
        "end" => named(KeyCode::End, Key::End),
        "pageup" => named(KeyCode::PageUp, Key::PageUp),
        "pagedown" => named(KeyCode::PageDown, Key::PageDown),
        "period" => Some(typing('.')),
        "backquote" => Some(Press {
            code: KeyCode::Backquote,
            logical: Key::Character("`".into()),
            text: Some("`".into()),
        }),
        _ => {
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Some(typing(c)),
                _ => None,
            }
        }
    }
}

fn modifier(name: &str) -> Option<Press> {
    let (code, logical) = match name.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => (KeyCode::ControlLeft, Key::Control),
        "shift" => (KeyCode::ShiftLeft, Key::Shift),
        "alt" | "option" => (KeyCode::AltLeft, Key::Alt),
        "super" | "cmd" | "meta" => (KeyCode::SuperLeft, Key::Super),
        _ => return None,
    };
    Some(Press {
        code,
        logical,
        text: None,
    })
}

/// `ctrl+shift+f12` and the like. A key held with Ctrl, Alt or Super types
/// nothing; with Shift alone, a letter types its capital.
pub(crate) fn chord(spelled: &str) -> Result<Chord, String> {
    if spelled == "+" {
        return Ok(Chord {
            modifiers: Vec::new(),
            key: typing('+'),
        });
    }
    let mut parts: Vec<&str> = spelled.split('+').collect();
    // `ctrl++`: the key is `+`.
    if spelled.ends_with("++") {
        parts.pop();
        parts.pop();
        parts.push("+");
    }
    let (last, held) = parts.split_last().ok_or("no key")?;
    let modifiers = held
        .iter()
        .map(|m| modifier(m).ok_or_else(|| format!("unknown modifier `{m}`")))
        .collect::<Result<Vec<_>, _>>()?;
    let mut key = key(last).ok_or_else(|| format!("unknown key `{last}`"))?;
    let commands = modifiers.iter().any(|m| m.code != KeyCode::ShiftLeft);
    if commands {
        key.text = None;
    } else if !modifiers.is_empty() {
        key.text = key.text.map(|t| t.to_uppercase());
    }
    Ok(Chord { modifiers, key })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_are_spelled_as_in_a_keymap() {
        let c = chord("ctrl+space").unwrap();
        assert_eq!(c.modifiers[0].code, KeyCode::ControlLeft);
        assert_eq!((c.key.code, c.key.text), (KeyCode::Space, None));

        let c = chord("shift+a").unwrap();
        assert_eq!(c.key.text.as_deref(), Some("A"));

        let c = chord("F2").unwrap();
        assert!(c.modifiers.is_empty());
        assert_eq!(c.key.logical, Key::F2);

        assert_eq!(chord("ctrl++").unwrap().key.text, None);
        assert_eq!(chord("+").unwrap().key.text.as_deref(), Some("+"));
        assert!(chord("hyper+a").is_err());
        assert!(chord("ctrl+nope").is_err());
    }

    #[test]
    fn typing_uses_the_key_of_each_char() {
        assert_eq!(typing('g').code, KeyCode::KeyG);
        assert_eq!(typing('G').text.as_deref(), Some("G"));
        assert_eq!(typing('\n').code, KeyCode::Enter);
        assert_eq!(typing('(').text.as_deref(), Some("("));
    }
}
