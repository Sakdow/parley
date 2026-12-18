use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Key {
    /// The character of the key with Shift applied: `A`, not `a` with Shift.
    Char(char),
    Enter,
    Tab,
    Backspace,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    /// 1 to 20.
    F(u8),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Modifiers {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

/// What the program asks the window to do with the keys, the mouse and the focus.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Modes {
    pub app_cursor: bool,
    pub app_keypad: bool,
    /// Enter sends a carriage return and a line feed.
    pub newline: bool,
    pub bracketed_paste: bool,
    pub alt_screen: bool,
    /// On the alternate screen, without mouse reports, the wheel sends arrow keys.
    pub alternate_scroll: bool,
    /// Send `ESC [ I` when the terminal gets the focus and `ESC [ O` when it loses it.
    pub focus: bool,
    pub mouse: Mouse,
    /// The mouse reports use the SGR format: `ESC [ < button ; column ; row M`.
    pub sgr_mouse: bool,
    pub utf8_mouse: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mouse {
    /// The mouse selects text.
    #[default]
    Off,
    Click,
    /// Clicks, and the moves while a button is down.
    Drag,
    /// Clicks and all the moves.
    Motion,
}

/// The bytes that xterm sends for a key.
pub fn encode_key(key: Key, modifiers: Modifiers, modes: Modes) -> Vec<u8> {
    let Modifiers { shift, alt, ctrl } = modifiers;
    match key {
        Key::Char(char) => escaped(alt, if ctrl { control(char) } else { None }.map_or(text(char), |byte| vec![byte])),
        Key::Enter => escaped(alt, if modes.newline { b"\r\n".to_vec() } else { b"\r".to_vec() }),
        Key::Tab if shift => b"\x1b[Z".to_vec(),
        Key::Tab => escaped(alt, b"\t".to_vec()),
        Key::Backspace => escaped(alt, vec![if ctrl { 0x08 } else { 0x7f }]),
        Key::Escape => escaped(alt, vec![0x1b]),
        Key::Up => letter('A', modifiers, modes.app_cursor),
        Key::Down => letter('B', modifiers, modes.app_cursor),
        Key::Right => letter('C', modifiers, modes.app_cursor),
        Key::Left => letter('D', modifiers, modes.app_cursor),
        Key::Home => letter('H', modifiers, modes.app_cursor),
        Key::End => letter('F', modifiers, modes.app_cursor),
        Key::Insert => tilde(2, modifiers),
        Key::Delete => tilde(3, modifiers),
        Key::PageUp => tilde(5, modifiers),
        Key::PageDown => tilde(6, modifiers),
        Key::F(number @ 1..=4) => letter(char::from(b'P' + number - 1), modifiers, true),
        Key::F(number @ 5..=20) => {
            const CODES: [u8; 16] = [15, 17, 18, 19, 20, 21, 23, 24, 25, 26, 28, 29, 31, 32, 33, 34];
            tilde(CODES[usize::from(number - 5)], modifiers)
        }
        Key::F(_) => Vec::new(),
    }
}

/// The bytes of a pasted text. A bracketed paste loses its escape characters, so the text cannot end the paste and type
/// a command.
pub fn encode_paste(text: &str, modes: Modes) -> Vec<u8> {
    if modes.bracketed_paste {
        let text = text.replace(['\x1b', '\x03'], "");
        [b"\x1b[200~", text.as_bytes(), b"\x1b[201~"].concat()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

fn text(char: char) -> Vec<u8> {
    char.to_string().into_bytes()
}

fn escaped(alt: bool, mut bytes: Vec<u8>) -> Vec<u8> {
    if alt {
        bytes.insert(0, 0x1b);
    }
    bytes
}

fn control(char: char) -> Option<u8> {
    Some(match char {
        'a'..='z' | 'A'..='Z' => char as u8 & 0x1f,
        ' ' | '@' | '2' => 0x00,
        '[' | '{' | '3' => 0x1b,
        '\\' | '|' | '4' => 0x1c,
        ']' | '}' | '5' => 0x1d,
        '^' | '~' | '6' => 0x1e,
        '_' | '/' | '7' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return None,
    })
}

fn parameter(modifiers: Modifiers) -> Option<u8> {
    let Modifiers { shift, alt, ctrl } = modifiers;
    let bits = u8::from(shift) | u8::from(alt) << 1 | u8::from(ctrl) << 2;
    (bits > 0).then_some(bits + 1)
}

fn letter(letter: char, modifiers: Modifiers, application: bool) -> Vec<u8> {
    match parameter(modifiers) {
        Some(parameter) => format!("\x1b[1;{parameter}{letter}"),
        None if application => format!("\x1bO{letter}"),
        None => format!("\x1b[{letter}"),
    }
    .into_bytes()
}

fn tilde(code: u8, modifiers: Modifiers) -> Vec<u8> {
    match parameter(modifiers) {
        Some(parameter) => format!("\x1b[{code};{parameter}~"),
        None => format!("\x1b[{code}~"),
    }
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers { shift: false, alt: false, ctrl: false };
    const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };
    const ALT: Modifiers = Modifiers { alt: true, ..NONE };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };

    fn sent(key: Key, modifiers: Modifiers) -> String {
        String::from_utf8(encode_key(key, modifiers, Modes::default())).unwrap()
    }

    fn sent_in_app_mode(key: Key, modifiers: Modifiers) -> String {
        String::from_utf8(encode_key(key, modifiers, Modes { app_cursor: true, ..Default::default() })).unwrap()
    }

    #[test]
    fn arrows_follow_the_cursor_mode() {
        for (key, letter) in [(Key::Up, 'A'), (Key::Down, 'B'), (Key::Right, 'C'), (Key::Left, 'D')] {
            assert_eq!(sent(key, NONE), format!("\x1b[{letter}"));
            assert_eq!(sent_in_app_mode(key, NONE), format!("\x1bO{letter}"));
        }
        assert_eq!(sent(Key::Home, NONE), "\x1b[H");
        assert_eq!(sent(Key::End, NONE), "\x1b[F");
        assert_eq!(sent_in_app_mode(Key::Home, NONE), "\x1bOH");
        assert_eq!(sent_in_app_mode(Key::End, NONE), "\x1bOF");
    }

    #[test]
    fn modifiers_of_arrows_ignore_the_cursor_mode() {
        for encode in [sent, sent_in_app_mode] {
            assert_eq!(encode(Key::Up, SHIFT), "\x1b[1;2A");
            assert_eq!(encode(Key::Left, ALT), "\x1b[1;3D");
            assert_eq!(encode(Key::Right, CTRL), "\x1b[1;5C");
            assert_eq!(encode(Key::Right, Modifiers { shift: true, alt: true, ctrl: true }), "\x1b[1;8C");
            assert_eq!(encode(Key::Home, CTRL), "\x1b[1;5H");
            assert_eq!(encode(Key::End, Modifiers { shift: true, ..CTRL }), "\x1b[1;6F");
        }
    }

    #[test]
    fn edition_keys() {
        assert_eq!(sent(Key::Insert, NONE), "\x1b[2~");
        assert_eq!(sent(Key::Delete, NONE), "\x1b[3~");
        assert_eq!(sent(Key::PageUp, NONE), "\x1b[5~");
        assert_eq!(sent(Key::PageDown, SHIFT), "\x1b[6;2~");
        assert_eq!(sent(Key::Delete, CTRL), "\x1b[3;5~");
    }

    #[test]
    fn function_keys() {
        let expected = [
            "\x1bOP", "\x1bOQ", "\x1bOR", "\x1bOS", "\x1b[15~", "\x1b[17~", "\x1b[18~", "\x1b[19~", "\x1b[20~",
            "\x1b[21~", "\x1b[23~", "\x1b[24~", "\x1b[25~", "\x1b[26~", "\x1b[28~", "\x1b[29~", "\x1b[31~", "\x1b[32~",
            "\x1b[33~", "\x1b[34~",
        ];
        for (number, expected) in (1..).zip(expected) {
            assert_eq!(sent(Key::F(number), NONE), expected);
        }
        assert_eq!(sent(Key::F(1), SHIFT), "\x1b[1;2P");
        assert_eq!(sent(Key::F(5), CTRL), "\x1b[15;5~");
        assert_eq!(sent(Key::F(0), NONE), "");
        assert_eq!(sent(Key::F(21), NONE), "");
    }

    #[test]
    fn control_characters() {
        assert_eq!(encode_key(Key::Char('c'), CTRL, Modes::default()), [3]);
        assert_eq!(encode_key(Key::Char('C'), Modifiers { shift: true, ..CTRL }, Modes::default()), [3]);
        assert_eq!(encode_key(Key::Char('z'), CTRL, Modes::default()), [26]);
        assert_eq!(encode_key(Key::Char(' '), CTRL, Modes::default()), [0]);
        assert_eq!(encode_key(Key::Char('['), CTRL, Modes::default()), [0x1b]);
        assert_eq!(encode_key(Key::Char('\\'), CTRL, Modes::default()), [0x1c]);
        assert_eq!(encode_key(Key::Char('/'), CTRL, Modes::default()), [0x1f]);
        assert_eq!(encode_key(Key::Char('?'), CTRL, Modes::default()), [0x7f]);
        assert_eq!(encode_key(Key::Char('1'), CTRL, Modes::default()), b"1");
    }

    #[test]
    fn alt_sends_an_escape_first() {
        assert_eq!(sent(Key::Char('b'), ALT), "\x1bb");
        assert_eq!(sent(Key::Char('é'), ALT), "\x1bé");
        assert_eq!(encode_key(Key::Char('c'), Modifiers { alt: true, ..CTRL }, Modes::default()), [0x1b, 3]);
        assert_eq!(sent(Key::Backspace, ALT), "\x1b\x7f");
        assert_eq!(sent(Key::Enter, ALT), "\x1b\r");
        assert_eq!(sent(Key::Escape, ALT), "\x1b\x1b");
    }

    #[test]
    fn simple_keys() {
        assert_eq!(sent(Key::Char('a'), NONE), "a");
        assert_eq!(sent(Key::Char('日'), NONE), "日");
        assert_eq!(sent(Key::Enter, NONE), "\r");
        assert_eq!(encode_key(Key::Enter, NONE, Modes { newline: true, ..Default::default() }), b"\r\n");
        assert_eq!(sent(Key::Tab, NONE), "\t");
        assert_eq!(sent(Key::Tab, SHIFT), "\x1b[Z");
        assert_eq!(sent(Key::Backspace, NONE), "\x7f");
        assert_eq!(sent(Key::Backspace, CTRL), "\x08");
        assert_eq!(sent(Key::Escape, NONE), "\x1b");
    }

    #[test]
    fn a_paste_cannot_leave_its_brackets() {
        let bracketed = Modes { bracketed_paste: true, ..Default::default() };
        assert_eq!(encode_paste("a\nb", bracketed), b"\x1b[200~a\nb\x1b[201~");
        assert_eq!(encode_paste("a\x1b[201~\x03rm", bracketed), b"\x1b[200~a[201~rm\x1b[201~");
        assert_eq!(encode_paste("a\r\nb\nc", Modes::default()), b"a\rb\rc");
    }
}
