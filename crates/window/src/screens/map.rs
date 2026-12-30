//! The states of the map of a pull request.

use super::{
    Page, Screen,
    reviews::{MAP, PAUSE, large, new, pick_tab, pull, review},
};
use demo::Demo;
use protocol::*;
use stage::Stage;

const FILES: usize = 1;
const FUNCTIONS: usize = 2;
/// `pages/split.py` in the files of the map.
const SPLIT: usize = 2;
/// `store` in its modules, with three comments of Claude.
const STORE: usize = 4;

pub fn all() -> Vec<Screen> {
    let screen = |name, scene: fn() -> Demo, steps: fn(&mut Stage)| Screen {
        scene,
        steps,
        ..Screen::new(name, review as fn() -> Page, Vec::new())
    };
    vec![
        screen("review-map", Demo::new, open_map),
        screen("review-map-files", Demo::new, |stage| level(stage, FILES)),
        screen("review-map-functions", Demo::new, |stage| level(stage, FUNCTIONS)),
        screen("review-map-before", Demo::new, |stage| {
            open_map(stage);
            pick_version(stage, 1);
        }),
        screen("review-map-show", Demo::new, |stage| {
            open_map(stage);
            stage.click("map-version");
        }),
        screen("review-map-changed", Demo::new, |stage| {
            level(stage, FILES);
            pick_version(stage, 3);
        }),
        screen("review-map-link", Demo::new, |stage| {
            open_list(stage);
            stage.click(("point", 1usize));
        }),
        screen("review-map-reader", Demo::new, |stage| {
            open_list(stage);
            stage.click(("point", 0usize));
        }),
        screen("review-map-pick", Demo::new, |stage| {
            level(stage, FILES);
            stage.click(("map-part", SPLIT));
            stage.wait(PAUSE);
        }),
        screen("review-map-way", Demo::new, |stage| {
            open_map(stage);
            stage.click(("map-comments", STORE));
            stage.wait(PAUSE);
        }),
        screen("review-map-find", Demo::new, |stage| {
            level(stage, FILES);
            stage.click("map-find");
            stage.write("split");
        }),
        screen("review-map-aside", Demo::new, |stage| {
            open_map(stage);
            stage.click("map-aside");
        }),
        screen("review-map-large", large, open_map),
        screen("review-map-large-files", large, |stage| level(stage, FILES)),
        screen("review-map-unread", unread, |stage| level(stage, FUNCTIONS)),
        Screen { scene: one_file, steps: open_map, ..Screen::new("review-map-empty", new as fn() -> Page, Vec::new()) },
    ]
}

fn open_map(stage: &mut Stage) {
    pick_tab(stage, MAP);
    stage.wait(PAUSE);
}

/// On a small page the list of the changes is folded.
fn open_list(stage: &mut Stage) {
    open_map(stage);
    if stage.find("map-unfold").is_some() {
        stage.click("map-unfold");
        stage.wait(PAUSE);
    }
}

fn level(stage: &mut Stage, level: usize) {
    open_map(stage);
    stage.click(("map-depth", level));
    stage.wait(PAUSE);
}

fn pick_version(stage: &mut Stage, version: usize) {
    stage.click("map-version");
    stage.click(("map-version-menu", version));
    stage.wait(PAUSE);
}

fn with_map(map: ArchMap) -> Demo {
    let mut demo = Demo::new();
    demo.twist.map = Some(map);
    demo
}

/// A pull request that changes one document.
fn one_file() -> Demo {
    let path = "README.md";
    let mut demo =
        with_map(ArchMap { aside: vec![Aside { path: path.into(), why: AsideWhy::Doc }], ..Default::default() });
    let line = |old: Option<u32>, new: Option<u32>, text: &str| DiffLine { old, new, text: text.into() };
    let lines = vec![
        line(Some(3), Some(3), "## Tables"),
        line(Some(4), None, "The node reads the tables of one schema."),
        line(None, Some(4), "The node reads the tables of each schema."),
    ];
    demo.twist.diff = Some(vec![FileDiff {
        path: path.into(),
        old_path: None,
        status: FileStatus::Modified,
        added: 1,
        removed: 1,
        hunks: vec![Hunk { old_start: 3, new_start: 3, context: String::new(), lines }],
        binary: false,
        cut: false,
    }]);
    if let Some(pull) = pull(&mut demo, "pr_12") {
        demo.put(Change::Pull(Box::new(Pull { files: 1, added: 1, removed: 1, ..pull })));
    }
    demo
}

/// The engine has no parser for the language, so it knows the files and no function.
fn unread() -> Demo {
    let mut map = demo::map();
    map.functions = MapLevel::default();
    map.unread = vec!["Ruby".into()];
    with_map(map)
}

/// The map that the engine gives for many files: some new links, many that were there.
pub fn large_map(diff: &[FileDiff]) -> ArchMap {
    let source: Vec<_> = diff.iter().filter(|file| file.path.starts_with("src/")).collect();
    let module = |(index, file): (usize, &&FileDiff)| Module {
        id: file.path.clone(),
        label: file.path.trim_start_matches("src/").trim_end_matches(".ts").into(),
        files: 1,
        lines_before: 200,
        lines_after: 200,
        added: (index as u32 * 37) % 240 + 1,
        removed: (index as u32 * 23) % 90,
        change: if index % 11 == 4 { Change3::Added } else { Change3::Changed },
    };
    let modules: Vec<_> = source.iter().enumerate().map(module).collect();
    let ids: Vec<_> = modules.iter().map(|one| one.id.clone()).collect();
    let links = large_links(&ids, 500);
    let name = |id: &str| modules.iter().find(|one| one.id == id).map(|one| one.label.clone()).unwrap_or_default();
    let point = |link: &Link| Point {
        kind: PointKind::NewLink { from: link.from.clone(), to: link.to.clone(), against: false },
        subject: format!("{} → {}", name(&link.from), name(&link.to)),
        anchor: link.line.clone(),
        risk: 35,
        message: None,
    };
    let points = links.iter().filter(|link| link.change == Change3::Added).map(point).collect();
    let file = |module: &Module| MapPart {
        id: module.id.clone(),
        name: words_of(&module.id),
        path: module.id.clone(),
        kind: PartKind::Code,
        change: module.change,
        added: module.added,
        removed: module.removed,
        files: 1,
        at: None,
        before: None,
        after: None,
        spot: None,
        about: String::new(),
    };
    let files: Vec<_> = modules.iter().take(36).map(file).collect();
    let function = |part: &MapPart| {
        let at = Anchor { path: part.path.clone(), side: DiffSide::New, line: 10, text: "read(client)".into() };
        let name = format!("read{}", part.name.trim_end_matches(".ts"));
        MapPart { id: format!("{}#{name}", part.id), name, after: Some((10, 44)), at: Some(at), ..part.clone() }
    };
    let functions: Vec<_> = files.iter().map(function).collect();
    let level = |parts: Vec<MapPart>, more| {
        let ids: Vec<_> = parts.iter().map(|part| part.id.clone()).collect();
        MapLevel { links: large_links(&ids, 110), parts, more }
    };
    let aside = |module: &Module| Aside { path: module.id.clone(), why: AsideWhy::Room };
    ArchMap {
        points,
        links,
        aside: modules.iter().skip(36).map(aside).collect(),
        files: level(files, 0),
        functions: level(functions, 144),
        modules,
        unread: vec!["Ruby".into()],
        ..Default::default()
    }
}

fn words_of(path: &str) -> String {
    crate::words::file_name(path).to_string()
}

fn large_links(ids: &[String], count: usize) -> Vec<Link> {
    let link = |index: usize| {
        let (from, to) = (&ids[(index * 7) % ids.len()], &ids[(index * 13 + index / 5 + 1) % ids.len()]);
        let change = match index % 30 {
            0 => Change3::Added,
            7 => Change3::Changed,
            13 => Change3::Removed,
            _ => Change3::Same,
        };
        let text = format!("import {{ read }} from '{to}'");
        let path = from.split('#').next().unwrap_or(from).to_string();
        let line = Anchor { path, side: DiffSide::New, line: 11, text };
        Link { from: from.clone(), to: to.clone(), change, line: Some(line) }
    };
    (0..count).map(link).filter(|link| link.from != link.to).collect()
}
