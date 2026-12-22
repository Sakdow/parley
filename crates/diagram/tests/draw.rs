//! Real diagrams, with the fonts of the app and without the fonts of the system.

use diagram::{Drawing, Fault, Painter, Part, Style};

const SANS: &[u8] = include_bytes!("../../ui/assets/fonts/Geist-Regular.ttf");
const MEDIUM: &[u8] = include_bytes!("../../ui/assets/fonts/Geist-Medium.ttf");
const MONO: &[u8] = include_bytes!("../../ui/assets/fonts/GeistMono-Regular.ttf");

const FLOW: &str = "flowchart LR\n  W[Window] -->|command| E{Engine}\n  E --> C([claude])\n  E --> G[(git)]\n";

fn style() -> Style {
    Style {
        dark: true,
        sans: "Geist".into(),
        mono: "Geist Mono".into(),
        canvas: [0x17, 0x18, 0x1A],
        node: [0x1F, 0x20, 0x23],
        group: [0x1B, 0x1C, 0x1F],
        note: [0x29, 0x2B, 0x2F],
        marked: [0x25, 0x30, 0x3E],
        border: [0x3B, 0x3E, 0x44],
        line: [0x92, 0x97, 0xA0],
        text: [0xD5, 0xD7, 0xDB],
        soft: [0xA8, 0xAC, 0xB3],
        accent: [0x6F, 0xA6, 0xE8],
        info: [0x7D, 0xB2, 0xF5],
        success: [0x57, 0xB9, 0x7A],
        warning: [0xD6, 0xB2, 0x5A],
        danger: [0xEC, 0x6A, 0x5E],
    }
}

fn draw(source: &str) -> Result<Drawing, Fault> {
    Painter::new(vec![SANS, MEDIUM, MONO]).draw(source, &style())
}

fn whole(drawing: &Drawing, scale: f32) -> Part {
    let side = |length: f32| (length * scale).ceil() as u32;
    Part { scale, left: 0., top: 0., width: side(drawing.width()), height: side(drawing.height()) }
}

/// How many pixels of the picture have this color, in red, green, blue.
fn count(drawing: &Drawing, [red, green, blue]: [u8; 3]) -> usize {
    let picture = drawing.picture(whole(drawing, 1.)).expect("a picture");
    picture.pixels.as_chunks().0.iter().filter(|pixel| **pixel == [blue, green, red, 255]).count()
}

#[test]
fn the_usual_kinds_give_a_picture() {
    let kinds = [
        FLOW,
        "sequenceDiagram\n  participant W as Window\n  W->>E: Send\n  E-->>W: news\n  Note over W,E: one engine\n",
        "erDiagram\n  WORKSPACE ||--o{ THREAD : has\n  THREAD {\n    string id PK\n  }\n",
        "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Running : send\n  Running --> [*]\n",
        "classDiagram\n  class Engine {\n    +run()\n  }\n  Engine <|-- Fake\n",
        "gantt\n  title Plan\n  dateFormat YYYY-MM-DD\n  section One\n  Task :a1, 2026-01-01, 3d\n",
        "pie title Time\n  \"Read\" : 40\n  \"Write\" : 60\n",
        "mindmap\n  root((App))\n    Window\n    Engine\n",
        "timeline\n  title History\n  2025 : start\n  2026 : release\n",
        "gitGraph\n  commit\n  branch topic\n  commit\n  checkout main\n  merge topic\n",
    ];
    for source in kinds {
        let drawing = draw(source).unwrap_or_else(|fault| panic!("{source}\n{fault:?}"));
        assert!(drawing.width() > 40. && drawing.height() > 40., "{source}");
        assert!(count(&drawing, style().canvas) > 100, "the ground has the color of the app: {source}");
    }
}

#[test]
fn a_picture_shows_one_part_of_the_drawing() {
    let drawing = draw(FLOW).expect("a drawing");
    let large = drawing.picture(whole(&drawing, 2.)).expect("a picture");
    assert_eq!(large.pixels.len(), (large.width * large.height * 4) as usize);
    let part = Part { scale: 2., left: 40., top: 30., width: 50, height: 20 };
    let small = drawing.picture(part).expect("a picture");
    assert_eq!((small.width, small.height), (50, 20));
    let row = |picture: &diagram::Picture, x: u32, y: u32| {
        let start = ((y * picture.width + x) * 4) as usize;
        picture.pixels[start..start + 200].to_vec()
    };
    assert_eq!(row(&small, 0, 10), row(&large, 40, 40));
    let wide = drawing.picture(Part { width: 1_000_000, height: 4, ..part }).expect("a picture");
    assert_eq!(wide.width, diagram::limits::SIDE);
}

#[test]
fn a_syntax_error_says_its_line() {
    let fault = draw("flowchart LR\n  A[Window] --> B[Engine\n  B --> C\n").err().expect("a fault");
    assert!(fault.line.is_some(), "{fault:?}");
    assert!(!fault.text.contains('\n'), "{fault:?}");
    let fault = draw("hello\n").err().expect("a fault");
    assert!(!fault.text.is_empty());
}

#[test]
fn a_light_fill_gets_a_dark_text() {
    let drawing = draw("flowchart LR\n  A[Window]\n  style A fill:#fff9c4\n").expect("a drawing");
    assert!(count(&drawing, [0xFF, 0xF9, 0xC4]) > 200, "the fill of the diagram stays");
    assert_eq!(count(&drawing, style().text), 0, "no light text on a light fill");
    assert!(count(&drawing, [0x1F, 0x20, 0x23]) > 5);
}

#[test]
fn a_diagram_opens_no_file_of_the_disk() {
    let folder = std::env::temp_dir();
    let path = folder.join(format!("diagram-{}.svg", std::process::id()));
    let red = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80"><rect width="80" height="80" fill="#FF0000"/></svg>"##;
    std::fs::write(&path, red).expect("the file");
    let source =
        format!("flowchart LR\n  A@{{ img: \"{}\", label: \"x\", w: 80, h: 80 }}\n  A --> B\n", path.display());
    let seen = draw(&source).map(|drawing| count(&drawing, [0xFF, 0, 0]));
    std::fs::remove_file(&path).expect("the file goes");
    assert_eq!(seen.unwrap_or_default(), 0);
}

#[test]
fn a_letter_without_a_shape_in_the_fonts_does_not_stop_the_drawing() {
    draw("flowchart LR\n  A[窓] --> B[🚀 Engine]\n").expect("a drawing");
}
