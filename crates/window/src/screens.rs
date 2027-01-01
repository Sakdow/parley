//! The screens with a name. `./dev shot`, `./dev images` and the benches open the same ones.

use crate::{
    client::Client,
    go::{Go, Open, Overlay, PaletteMode, Section, Target, ToggleThread},
    link,
    shell::Page,
};
use demo::{Demo, NOW, ZONE};
use jiff::tz::TimeZone;
use ui::prelude::*;

#[cfg(feature = "stage")]
mod broken;
#[cfg(feature = "stage")]
mod chat;
#[cfg(feature = "stage")]
mod code;
#[cfg(feature = "stage")]
pub use code::write_elsewhere;
#[cfg(feature = "stage")]
mod crew;
#[cfg(feature = "stage")]
mod faults;
#[cfg(feature = "stage")]
mod files;
#[cfg(feature = "stage")]
mod launch;
#[cfg(feature = "stage")]
mod limits;
#[cfg(feature = "stage")]
mod map;
#[cfg(feature = "stage")]
mod overlays;
#[cfg(feature = "stage")]
pub use overlays::merge;
#[cfg(feature = "stage")]
mod reviews;
#[cfg(feature = "stage")]
pub use reviews::bring;
#[cfg(feature = "stage")]
mod settings;
#[cfg(feature = "stage")]
pub use settings::{installed, restarting};
#[cfg(feature = "stage")]
mod setup;
#[cfg(feature = "stage")]
mod texts;
#[cfg(feature = "stage")]
mod tickets;
#[cfg(feature = "stage")]
mod todo;
#[cfg(feature = "stage")]
mod window;
#[cfg(feature = "stage")]
mod works;

pub struct Screen {
    pub name: &'static str,
    #[cfg_attr(not(feature = "stage"), expect(dead_code, reason = "only the stage opens a screen"))]
    page: fn() -> Page,
    #[cfg_attr(not(feature = "stage"), expect(dead_code, reason = "only the stage opens a screen"))]
    then: Vec<Box<dyn Action>>,
    #[cfg(feature = "stage")]
    scene: fn() -> Demo,
    /// What the user does before the image.
    #[cfg(feature = "stage")]
    steps: fn(&mut stage::Stage),
}

impl Screen {
    fn new(name: &'static str, page: fn() -> Page, then: Vec<Box<dyn Action>>) -> Self {
        Self {
            name,
            page,
            then,
            #[cfg(feature = "stage")]
            scene: Demo::new,
            #[cfg(feature = "stage")]
            steps: |_| {},
        }
    }
}

pub fn all() -> Vec<Screen> {
    let screen = |name, page: fn() -> Page| Screen::new(name, page, Vec::new());
    let with = |name, page: fn() -> Page, action: Box<dyn Action>| Screen::new(name, page, vec![action]);
    let open = |overlay| Box::new(Open(overlay)) as Box<dyn Action>;
    let go = |target| Box::new(Go(target)) as Box<dyn Action>;
    let file = |path: &str| Target::File { repo: "repo_nodes".into(), path: path.into(), line: Some(133) };
    let screens = vec![
        screen("thread", || Page::Thread("th_bug".into())),
        screen("working", || Page::Thread("th_readme".into())),
        with("thread-folded", || Page::Thread("th_readme".into()), Box::new(ToggleThread)),
        screen("work", || Page::Work),
        screen("reviews", || Page::Reviews),
        screen("review", || Page::Review("pr_7".into())),
        with("ask", || Page::Work, open(Overlay::Ask)),
        screen("settings", || Page::Settings(Section::Notifications)),
        screen("faults", || Page::Faults),
        with("limits", || Page::Thread("th_bug".into()), open(Overlay::Limits)),
        with("palette", || Page::Thread("th_bug".into()), open(Overlay::Palette(PaletteMode::All))),
        with("tray", || Page::Thread("th_bug".into()), open(Overlay::Tray)),
        with("deliver", || Page::Thread("th_bug".into()), open(Overlay::Deliver)),
        with("rule", || Page::Thread("th_bug".into()), open(Overlay::Rule("dec_rule".into()))),
        with("file", || Page::Thread("th_bug".into()), go(file("search/db.ts"))),
        with(
            "folder",
            || Page::Thread("th_bug".into()),
            go(Target::Folder { repo: "repo_nodes".into(), folder: "search".into() }),
        ),
    ];
    #[cfg(feature = "stage")]
    let groups = [
        reviews::all(),
        map::all(),
        launch::all(),
        limits::all(),
        code::all(),
        files::all(),
        broken::all(),
        overlays::all(),
        settings::all(),
        setup::all(),
        texts::all(),
        faults::all(),
        chat::all(),
        crew::all(),
        tickets::all(),
        works::all(),
        todo::all(),
        window::all(),
    ];
    #[cfg(feature = "stage")]
    let screens = screens.into_iter().chain(groups.into_iter().flatten()).collect();
    screens
}

/// The state of a demo, so a scene can start from what it has.
#[cfg(feature = "stage")]
fn snapshot(demo: &mut Demo) -> protocol::Snapshot {
    use protocol::{Query, Reply, RequestId, wire::FromEngine, wire::ToEngine};
    match demo.handle(ToEngine::Query { id: RequestId::new(), query: Query::Snapshot }).pop() {
        Some(FromEngine::Reply { result: Ok(Reply::Snapshot(snapshot)), .. }) => *snapshot,
        _ => Default::default(),
    }
}

#[cfg(feature = "stage")]
fn settings_of(demo: &mut Demo) -> protocol::Settings {
    snapshot(demo).settings
}

/// The demo behind the windows of this process, with a fixed clock.
pub fn install_demo(cx: &mut App) {
    install(Demo::new(), cx);
}

pub fn install(demo: Demo, cx: &mut App) {
    let zone = TimeZone::get(ZONE).unwrap_or(TimeZone::UTC);
    let demo = link::demo(demo, cx);
    Client::install(demo, Some(NOW), zone, cx);
    cx.set_global(crate::Pastes(std::env::temp_dir().join(format!("{}-demo-pastes", ::link::FOLDER))));
    crate::bind_keys(cx);
}

/// The time for the first answers of the demo, on the clock of the stage.
#[cfg(feature = "stage")]
const LOAD: std::time::Duration = std::time::Duration::from_millis(40);

#[cfg(feature = "stage")]
impl Screen {
    /// Opens the screen on a stage and waits for its content.
    pub fn open(&self, look: Look) -> anyhow::Result<stage::Stage> {
        self.open_at(look, stage::SIZE)
    }

    /// Opens the screen in a window of this size, in points.
    pub fn open_at(&self, look: Look, size: (f32, f32)) -> anyhow::Result<stage::Stage> {
        use crate::client::Ask as _;
        use protocol::{Command, Settings, ThemeChoice};

        let mut stage = stage::Stage::new(look)?;
        let scene = (self.scene)();
        stage.update(|cx| install(scene, cx));
        let page = (self.page)();
        stage.open(size, |window, cx| crate::shell::Shell::new(None, Some(page), window, cx))?;
        stage.wait(LOAD);
        stage.update(|cx| {
            let theme = if look.dark { ThemeChoice::Dark } else { ThemeChoice::Light };
            let settings = Settings { theme, contrast: look.contrast, ..cx.replica().settings.clone() };
            cx.command(Command::UpdateSettings(settings.into()));
        });
        stage.wait(LOAD);
        for action in &self.then {
            stage.in_window(|window, cx| window.dispatch_action(action.boxed_clone(), cx));
            stage.wait(LOAD);
        }
        (self.steps)(&mut stage);
        Ok(stage)
    }
}
