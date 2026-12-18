//! From the keyboard and the mouse to the bytes of a terminal.

use protocol::keys::{Key, Modes, Modifiers, Mouse};
use ui::prelude::{Keystroke, actions};

actions!(terminal, [Copy, Paste, PageOlder, PageNewer, Oldest, Newest]);

pub const CONTEXT: &str = "Terminal";

/// `None` for a text: the input method of the system gives it, with its accents.
pub fn key_of(stroke: &Keystroke) -> Option<(Key, Modifiers)> {
    let held = stroke.modifiers;
    if held.platform || held.function {
        return None;
    }
    let modifiers = Modifiers { shift: held.shift, alt: held.alt, ctrl: held.control };
    let key = match stroke.key.as_str() {
        "enter" => Key::Enter,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "escape" => Key::Escape,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "insert" => Key::Insert,
        "delete" => Key::Delete,
        "space" if held.control || held.alt => Key::Char(' '),
        name => {
            if let Some(number) = name.strip_prefix('f').and_then(|number| number.parse().ok()) {
                return Some((Key::F(number), modifiers));
            }
            if !held.control && !held.alt {
                return None;
            }
            let shifted = stroke.key_char.as_deref().filter(|_| !held.control);
            let mut chars = shifted.unwrap_or(name).chars();
            match (chars.next(), chars.next()) {
                (Some(char), None) if held.shift => Key::Char(char.to_ascii_uppercase()),
                (Some(char), None) => Key::Char(char),
                _ => return None,
            }
        }
    };
    Some((key, modifiers))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseEvent {
    Down(u8),
    Up(u8),
    /// The button that is down, if there is one.
    Move(Option<u8>),
    WheelUp,
    WheelDown,
}

/// The report of the mouse for a program that asks for it. `None` if it does not want this event.
pub fn mouse_report(event: MouseEvent, (col, row): (u16, u16), held: Modifiers, modes: Modes) -> Option<Vec<u8>> {
    let (button, released) = match (event, modes.mouse) {
        (_, Mouse::Off) => return None,
        (MouseEvent::Move(_), Mouse::Click) | (MouseEvent::Move(None), Mouse::Drag) => return None,
        (MouseEvent::Down(button), _) => (button, false),
        (MouseEvent::Up(button), _) => (button, true),
        (MouseEvent::Move(button), _) => (32 + button.unwrap_or(3), false),
        (MouseEvent::WheelUp, _) => (64, false),
        (MouseEvent::WheelDown, _) => (65, false),
    };
    let held = u8::from(held.shift) << 2 | u8::from(held.alt) << 3 | u8::from(held.ctrl) << 4;
    let (col, row) = (col + 1, row + 1);
    if modes.sgr_mouse {
        let end = if released { 'm' } else { 'M' };
        return Some(format!("\x1b[<{};{col};{row}{end}", button | held).into_bytes());
    }
    let button = if released { 3 } else { button } | held;
    let mut bytes = b"\x1b[M".to_vec();
    bytes.push(32 + button);
    for place in [col, row] {
        let value = 32 + place;
        if modes.utf8_mouse {
            let char = char::from_u32(u32::from(value))?;
            bytes.extend(char.encode_utf8(&mut [0; 4]).as_bytes());
        } else {
            bytes.push(u8::try_from(value).ok()?);
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(text: &'static str) -> Keystroke {
        Keystroke::parse(text).unwrap()
    }

    #[test]
    fn a_text_goes_through_the_input_method() {
        assert_eq!(key_of(&stroke("a")), None);
        assert_eq!(key_of(&stroke("shift-a")), None);
        assert_eq!(key_of(&stroke("space")), None);
    }

    #[test]
    fn a_key_with_a_modifier_is_a_key_of_the_shell() {
        let ctrl = Modifiers { ctrl: true, ..Default::default() };
        assert_eq!(key_of(&stroke("ctrl-r")), Some((Key::Char('r'), ctrl)));
        assert_eq!(key_of(&stroke("ctrl-space")), Some((Key::Char(' '), ctrl)));
        assert_eq!(key_of(&stroke("f5")), Some((Key::F(5), Modifiers::default())));
        assert_eq!(key_of(&stroke("f")), None);
        assert_eq!(key_of(&stroke("cmd-k")), None);
        let alt = Modifiers { alt: true, ..Default::default() };
        assert_eq!(key_of(&stroke("alt-b")), Some((Key::Char('b'), alt)));
    }

    #[test]
    fn the_mouse_reports_follow_the_mode() {
        let held = Modifiers::default();
        let at = (4, 9);
        let report = |event, mouse, sgr| {
            let modes = Modes { mouse, sgr_mouse: sgr, ..Default::default() };
            mouse_report(event, at, held, modes).map(|bytes| String::from_utf8(bytes).unwrap())
        };
        assert_eq!(report(MouseEvent::Down(0), Mouse::Off, true), None);
        assert_eq!(report(MouseEvent::Down(0), Mouse::Click, true).as_deref(), Some("\x1b[<0;5;10M"));
        assert_eq!(report(MouseEvent::Up(0), Mouse::Click, true).as_deref(), Some("\x1b[<0;5;10m"));
        assert_eq!(report(MouseEvent::Move(None), Mouse::Drag, true), None);
        assert_eq!(report(MouseEvent::Move(Some(0)), Mouse::Drag, true).as_deref(), Some("\x1b[<32;5;10M"));
        assert_eq!(report(MouseEvent::WheelUp, Mouse::Click, true).as_deref(), Some("\x1b[<64;5;10M"));
        assert_eq!(report(MouseEvent::Down(0), Mouse::Click, false).as_deref(), Some("\x1b[M %*"));
    }
}
