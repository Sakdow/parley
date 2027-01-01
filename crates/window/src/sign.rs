//! What the windows show of a workspace, so the user knows where they are at a glance.

use crate::client::Ask as _;
use protocol::{Art, Command, ImageSlot, Picture, Workspace, WorkspaceId, WorkspaceLook};
use std::{path::PathBuf, rc::Rc};
use ui::prelude::*;

/// What the user chose, and the name gives the rest.
pub fn of(workspace: &Workspace) -> Sign {
    let look = &workspace.look;
    let sign = Sign::of(workspace.name.clone());
    Sign {
        hue: look.hue.map_or(sign.hue, usize::from),
        scene: match (&look.scene, look.art) {
            (Some(name), _) => Scene::named(name).or(sign.scene),
            (None, Some(Art::None)) => None,
            _ => sign.scene,
        },
        emblem: look.emblem,
        emblem_image: look.emblem_image.as_ref().map(framed),
        band_image: look.band_image.as_ref().map(framed),
        ..sign
    }
}

fn framed(picture: &Picture) -> Framed {
    Framed { file: picture.file.clone(), zoom: picture.zoom, x: picture.x, y: picture.y }
}

/// The workspace of a window and its sign. A window on no workspace has none.
pub fn here(workspace: Option<&WorkspaceId>, cx: &App) -> Option<(Workspace, Sign)> {
    let workspace = cx.replica().workspaces.get(workspace?)?.clone();
    let sign = of(&workspace);
    Some((workspace, sign))
}

/// The name of the banner inside a sentence.
pub fn banner_name(sign: &Sign) -> String {
    match sign.scene {
        _ if sign.band_image.is_some() => "your picture".into(),
        Some(scene) => scene.name().to_lowercase(),
        None => "no banner".into(),
    }
}

type Edit = Box<dyn FnOnce(&mut WorkspaceLook)>;
type Run = dyn Fn(Edit, bool, &mut App);

/// A change of the look, from the controls of [`lines`].
#[derive(Clone)]
pub struct Change(Rc<Run>);

impl Change {
    /// The second value is false while the user still drags: the look shows, and it does not go to the engine.
    pub fn new(run: impl Fn(Edit, bool, &mut App) + 'static) -> Self {
        Self(Rc::new(run))
    }

    fn set(&self, edit: impl FnOnce(&mut WorkspaceLook) + 'static, cx: &mut App) {
        (self.0)(Box::new(edit), true, cx);
    }

    fn drag(&self, done: bool, edit: impl FnOnce(&mut WorkspaceLook) + 'static, cx: &mut App) {
        (self.0)(Box::new(edit), done, cx);
    }

    fn on_click(&self, edit: fn(&mut WorkspaceLook)) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let change = self.clone();
        move |_, _, cx| change.set(edit, cx)
    }
}

/// The look that the user chose last, before the engine confirms it. A second quick click starts from it.
#[derive(Default)]
pub struct Draft {
    wanted: Option<(WorkspaceId, WorkspaceLook)>,
}

impl Draft {
    pub fn look_of(&self, workspace: &Workspace) -> WorkspaceLook {
        match &self.wanted {
            Some((id, look)) if *id == workspace.id => look.clone(),
            _ => workspace.look.clone(),
        }
    }

    /// Changes the look. With `send`, the engine gets it.
    pub fn change(
        &mut self,
        workspace: &WorkspaceId,
        change: impl FnOnce(&mut WorkspaceLook),
        send: bool,
        cx: &mut App,
    ) {
        let Some(known) = cx.replica().workspaces.get(workspace).cloned() else { return };
        let mut look = self.look_of(&known);
        change(&mut look);
        if send {
            cx.command(Command::SetWorkspaceLook { workspace: workspace.clone(), look: look.clone() });
        }
        self.wanted = Some((workspace.clone(), look));
    }

    /// The engine confirmed the look that the user wanted, or refused it. A new image from the engine wins too.
    pub fn settle(&mut self, refused: bool, cx: &App) {
        let files = |look: &WorkspaceLook| look.files().map(Into::into).collect::<Vec<PathBuf>>();
        let confirmed = |(id, look): &(WorkspaceId, WorkspaceLook)| {
            cx.replica().workspaces.get(id).is_none_or(|known| known.look == *look || files(&known.look) != files(look))
        };
        if refused || self.wanted.as_ref().is_some_and(confirmed) {
            self.wanted = None;
        }
    }
}

/// One row for each part of the look: the color, the banner, the picture of the user, the emblem and the line along
/// the top. `now` is the sign that the look gives.
pub fn lines(workspace: &WorkspaceId, look: &WorkspaceLook, now: &Sign, change: &Change, cx: &App) -> Vec<SettingRow> {
    let hue = HuePicker::new("look-hue", look.hue.map(usize::from)).sign(now).on_pick({
        let change = change.clone();
        move |hue, _, cx| {
            let hue = hue.and_then(|hue| u8::try_from(hue).ok());
            change.set(move |look| look.hue = hue, cx);
        }
    });
    let is_plain = now.scene.is_none() && now.band_image.is_none();
    let plain = Button::new("look-plain", "No banner").light().selected(is_plain).on_click(change.on_click(|look| {
        look.keep_image();
        (look.scene, look.art) = (None, Some(Art::None));
    }));
    let banner = SettingRow::new("Banner", "It moves while Claude works. Each one has a day and a night.")
        .control(plain)
        .child(banner_cards(cards(workspace, look, now, change, cx)));
    let mut rows = vec![SettingRow::new("Color", "The emblem and the line along the top").control(hue), banner];
    rows.extend(look.own().map(|picture| own_line(workspace, picture, change)));
    rows.push(emblem_line(workspace, look, change, cx));
    let set = change.clone();
    let top_line = Switch::new("look-top-line", "Top line", look.top_line)
        .on_toggle(move |on, _, cx| set.set(move |look| look.top_line = on, cx));
    rows.push(SettingRow::new("Top line", "In the color, along the top of the window").control(top_line));
    rows
}

/// The scenes, then the picture of the user. A picture that a scene hides keeps its card.
fn cards(workspace: &WorkspaceId, look: &WorkspaceLook, now: &Sign, change: &Change, cx: &App) -> Vec<AnyElement> {
    let scenes = Scene::ALL.into_iter().map(|scene| {
        let change = change.clone();
        let shown = Sign { scene: Some(scene), band_image: None, ..now.clone() };
        let pick = move |look: &mut WorkspaceLook| {
            look.keep_image();
            look.scene = Some(scene.key().into());
        };
        BannerCard::new(("look-scene", scene as usize), scene.name(), shown)
            .picked(now.band_image.is_none() && now.scene == Some(scene))
            .on_click(move |_, _, cx| change.set(pick, cx))
            .into_any_element()
    });
    let own = match look.own() {
        Some(picture) => {
            let shown = Sign { band_image: Some(framed(picture)), ..now.clone() };
            let card = BannerCard::new("look-own", "Your picture", shown);
            if now.band_image.is_some() {
                card.picked(true).on_move(moves(change)).into_any_element()
            } else {
                card.on_click(change.on_click(WorkspaceLook::show_image)).into_any_element()
            }
        }
        None => banner_add("look-band-image", ask_image(workspace, ImageSlot::Band), cx),
    };
    scenes.chain([own]).collect()
}

/// A picture can leave its frame by the width of the frame at most: past that, the frame is empty.
fn within(place: i32, reach: f32) -> i16 {
    i16::try_from(place.clamp(-(reach as i32), reach as i32)).unwrap_or_default()
}

fn moves(change: &Change) -> impl Fn(Moved, &mut Window, &mut App) + 'static {
    let change = change.clone();
    move |Moved { x, y, done }, _, cx| {
        let place = move |look: &mut WorkspaceLook| {
            if let Some(picture) = look.own_mut() {
                (picture.x, picture.y) = (within(x.into(), size::SIDEBAR), within(y.into(), size::BAND));
            }
        };
        change.drag(done, place, cx);
    }
}

/// The picture of the user: its zoom, another one, or none.
fn own_line(workspace: &WorkspaceId, picture: &Picture, change: &Change) -> SettingRow {
    let zoom = Slider::new("look-band-zoom", "Zoom", picture.zoom, Picture::ZOOM).step(5).unit(" %").on_slide({
        let change = change.clone();
        move |Slid { value, done }, _, cx| {
            let zoom = move |look: &mut WorkspaceLook| look.own_mut().into_iter().for_each(|own| own.zoom = value);
            change.drag(done, zoom, cx);
        }
    });
    let other = Button::new("look-band-image", "Change").on_click(ask_image(workspace, ImageSlot::Band));
    let remove = Button::new("look-band-remove", "Remove")
        .quiet()
        .on_click(change.on_click(|look| (look.band_image, look.kept_image) = (None, None)));
    SettingRow::new("Your picture", "Drag it in its card to move it, or use the arrow keys").control(setting_buttons([
        zoom.into_any_element(),
        other.into_any_element(),
        remove.into_any_element(),
    ]))
}

fn emblem_line(workspace: &WorkspaceId, look: &WorkspaceLook, change: &Change, cx: &App) -> SettingRow {
    let image = Button::new("look-emblem-image", "Image…").on_click(ask_image(workspace, ImageSlot::Emblem));
    if let Some(picture) = &look.emblem_image {
        let remove = Button::new("look-emblem-remove", "Remove")
            .quiet()
            .on_click(change.on_click(|look| look.emblem_image = None));
        return SettingRow::new("Emblem", "Your image, in place of the squares")
            .control(setting_buttons([remove, image]))
            .children(emblem_frame(picture, change, cx));
    }
    let shuffle = Button::new("look-shuffle", "Shuffle")
        .before(Icon::Shuffle)
        .on_click(change.on_click(|look| look.emblem = look.emblem.wrapping_add(1)));
    let reset = Button::new("look-reset", "Reset")
        .quiet()
        .disabled(look.emblem == 0)
        .on_click(change.on_click(|look| look.emblem = 0));
    SettingRow::new("Emblem", "It comes from the name").control(setting_buttons([reset, shuffle, image]))
}

/// The zoom and the move of the image, a step at a time. A step of the zoom is 5 %, a step of a move is a point.
fn emblem_frame(picture: &Picture, change: &Change, cx: &App) -> [Div; 2] {
    let step = |apply: fn(&mut Picture, i32)| {
        let change = change.clone();
        move |step: i32, _: &mut Window, cx: &mut App| {
            change.set(move |look| look.emblem_image.iter_mut().for_each(|picture| apply(picture, step)), cx);
        }
    };
    let zoom =
        Stepper::new("look-emblem-zoom", "Zoom", format!("{} %", picture.zoom)).on_step(step(|picture, step| {
            let zoom = (i32::from(picture.zoom) + 5 * step)
                .clamp(i32::from(*Picture::ZOOM.start()), i32::from(*Picture::ZOOM.end()));
            picture.zoom = u16::try_from(zoom).unwrap_or(picture.zoom);
        }));
    let x = Stepper::new("look-emblem-x", "X", format!("X {} px", signed(picture.x)))
        .on_step(step(|picture, step| picture.x = within(i32::from(picture.x) + step, size::EMBLEM)));
    let y = Stepper::new("look-emblem-y", "Y", format!("Y {} px", signed(picture.y)))
        .on_step(step(|picture, step| picture.y = within(i32::from(picture.y) + step, size::EMBLEM)));
    [sub_line("Zoom", [zoom], cx), sub_line("Move", [x, y], cx)]
}

/// Asks the system for an image. The engine keeps a copy, then the look shows it.
fn ask_image(workspace: &WorkspaceId, slot: ImageSlot) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let workspace = workspace.clone();
    move |_, _, cx| {
        let paths =
            cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        let workspace = workspace.clone();
        cx.spawn(async move |cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(source) = paths.into_iter().next() else { return };
            cx.update(|cx| cx.command(Command::SetWorkspaceImage { workspace, slot, source }));
        })
        .detach();
    }
}

/// A number with a true minus sign, which has the width of a plus.
fn signed(value: i16) -> String {
    value.to_string().replace('-', "\u{2212}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_stays_near_its_frame() {
        assert_eq!([-900, -20, 900].map(|place| within(place, size::BAND)), [-84, -20, 84]);
        assert_eq!(signed(-3), "\u{2212}3");
    }
}
