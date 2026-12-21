//! What the windows show of a workspace, so the user knows where they are at a glance.

use crate::{client::Ask as _, settings::choice};
use protocol::{Art, Command, ImageSlot, Picture, Workspace, WorkspaceId, WorkspaceLook};
use std::rc::Rc;
use ui::prelude::*;

/// What the user chose, and the name gives the rest.
pub fn of(workspace: &Workspace) -> Sign {
    let look = &workspace.look;
    let sign = Sign::of(workspace.name.clone());
    Sign {
        hue: look.hue.map_or(sign.hue, usize::from),
        drawing: look.art.map_or(sign.drawing, drawing),
        emblem: look.emblem,
        emblem_image: look.emblem_image.as_ref().map(framed),
        band_image: look.band_image.as_ref().map(framed),
        ..sign
    }
}

fn framed(picture: &Picture) -> Framed {
    Framed { file: picture.file.clone(), zoom: picture.zoom, x: picture.x, y: picture.y }
}

pub fn drawing(art: Art) -> Drawing {
    match art {
        Art::None => Drawing::None,
        Art::Waves => Drawing::Waves,
        Art::Contours => Drawing::Contours,
        Art::Dots => Drawing::Dots,
    }
}

/// The workspace of a window and its sign. A window on no workspace has none.
pub fn here(workspace: Option<&WorkspaceId>, cx: &App) -> Option<(Workspace, Sign)> {
    let workspace = cx.replica().workspaces.get(workspace?)?.clone();
    let sign = of(&workspace);
    Some((workspace, sign))
}

/// A change of the look, from the controls of [`controls`].
pub type Change = Rc<dyn Fn(Box<dyn FnOnce(&mut WorkspaceLook)>, &mut App)>;

const ARTS: [(Art, &str); 4] =
    [(Art::None, "None"), (Art::Waves, "Waves"), (Art::Contours, "Contours"), (Art::Dots, "Dots")];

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

    /// Sends the changed look to the engine.
    pub fn change(&mut self, workspace: &WorkspaceId, change: impl FnOnce(&mut WorkspaceLook), cx: &mut App) {
        let Some(known) = cx.replica().workspaces.get(workspace).cloned() else { return };
        let mut look = self.look_of(&known);
        change(&mut look);
        cx.command(Command::SetWorkspaceLook { workspace: workspace.clone(), look: look.clone() });
        self.wanted = Some((workspace.clone(), look));
    }

    /// The engine confirmed the look that the user wanted, or refused it. A new image from the engine wins too.
    pub fn settle(&mut self, refused: bool, cx: &App) {
        let files =
            |look: &WorkspaceLook| [&look.emblem_image, &look.band_image].map(|image| image.clone().map(|p| p.file));
        let confirmed = |(id, look): &(WorkspaceId, WorkspaceLook)| {
            cx.replica().workspaces.get(id).is_none_or(|known| known.look == *look || files(&known.look) != files(look))
        };
        if refused || self.wanted.as_ref().is_some_and(confirmed) {
            self.wanted = None;
        }
    }
}

/// One line for each part of the look: the hue, the drawing or an image, the emblem or an image, and the line along
/// the top. An image adds its zoom and its move.
pub fn controls(workspace: &WorkspaceId, look: &WorkspaceLook, now: &Sign, change: &Change, cx: &App) -> Vec<Div> {
    let click = |action: fn(&mut WorkspaceLook)| {
        let change = change.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| change(Box::new(action), cx)
    };
    let hue = HuePicker::new("look-hue", look.hue.map(usize::from)).on_pick({
        let change = change.clone();
        move |hue, _, cx| {
            let hue = hue.and_then(|hue| u8::try_from(hue).ok());
            change(Box::new(move |look| look.hue = hue), cx);
        }
    });
    let arts = ARTS.map(|(art, label)| (Some(art), label));
    let shown = ARTS.iter().map(|(art, _)| *art).find(|art| drawing(*art) == now.drawing);
    let shown = shown.filter(|_| look.band_image.is_none());
    let art = choice("look-art", &arts, shown, {
        let change = change.clone();
        move |art: Option<Art>, _, cx| {
            change(
                Box::new(move |look| {
                    look.art = art;
                    look.band_image = None;
                }),
                cx,
            );
        }
    });
    let mut rows = vec![label_line("Color", [hue], cx), label_line("Band", [art], cx)];
    rows.push(label_line("", image_buttons(workspace, ImageSlot::Band, look, change), cx));
    rows.extend(
        look.band_image.as_ref().map(|picture| frame(ImageSlot::Band, picture, change, cx)).into_iter().flatten(),
    );
    let emblem = if look.emblem_image.is_some() {
        image_buttons(workspace, ImageSlot::Emblem, look, change)
    } else {
        let shuffle = Button::new("look-shuffle", "Shuffle")
            .small()
            .before(Icon::Shuffle)
            .on_click(click(|look| look.emblem = look.emblem.wrapping_add(1)));
        let reset = Button::new("look-reset", "Reset")
            .small()
            .quiet()
            .disabled(look.emblem == 0)
            .on_click(click(|look| look.emblem = 0));
        let mut buttons = vec![shuffle, reset];
        buttons.extend(image_buttons(workspace, ImageSlot::Emblem, look, change));
        buttons
    };
    rows.push(label_line("Emblem", emblem, cx));
    rows.extend(
        look.emblem_image.as_ref().map(|picture| frame(ImageSlot::Emblem, picture, change, cx)).into_iter().flatten(),
    );
    let top_line = Switch::new("look-top-line", "Top line", look.top_line).on_toggle({
        let change = change.clone();
        move |on, _, cx| change(Box::new(move |look| look.top_line = on), cx)
    });
    rows.push(label_line("Top line", [top_line], cx));
    rows
}

fn slot_name(slot: ImageSlot) -> &'static str {
    match slot {
        ImageSlot::Emblem => "emblem",
        ImageSlot::Band => "band",
    }
}

/// "Image…" opens the dialog of the system. With an image, "Remove" brings back what the name gives.
fn image_buttons(workspace: &WorkspaceId, slot: ImageSlot, look: &WorkspaceLook, change: &Change) -> Vec<Button> {
    let name = slot_name(slot);
    let workspace = workspace.clone();
    let pick = Button::new(SharedString::from(format!("look-{name}-image")), "Image…")
        .small()
        .quiet()
        .on_click(move |_, _, cx| pick_image(workspace.clone(), slot, cx));
    let mut buttons = vec![pick];
    if look.image(slot).is_some() {
        let change = change.clone();
        buttons.push(
            Button::new(SharedString::from(format!("look-{name}-remove")), "Remove")
                .small()
                .quiet()
                .on_click(move |_, _, cx| change(Box::new(move |look| *look.image_mut(slot) = None), cx)),
        );
    }
    buttons
}

/// Asks the system for an image. The engine keeps a copy, then the look shows it.
fn pick_image(workspace: WorkspaceId, slot: ImageSlot, cx: &mut App) {
    let paths =
        cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = paths.await else { return };
        let Some(source) = paths.into_iter().next() else { return };
        cx.update(|cx| cx.command(Command::SetWorkspaceImage { workspace, slot, source }));
    })
    .detach();
}

/// The zoom and the move of an image, a step at a time. A step of the zoom is 5 %, a step of a move is a point.
fn frame(slot: ImageSlot, picture: &Picture, change: &Change, cx: &App) -> [Div; 2] {
    let name = slot_name(slot);
    // The image can leave its frame by its width at most: past that, the frame is empty.
    let reach = match slot {
        ImageSlot::Emblem => size::EMBLEM,
        ImageSlot::Band => size::SIDEBAR,
    } as i32;
    let step = |apply: fn(&mut Picture, i32, i32)| {
        let change = change.clone();
        move |step: i32, _: &mut Window, cx: &mut App| {
            change(
                Box::new(move |look| look.image_mut(slot).iter_mut().for_each(|picture| apply(picture, step, reach))),
                cx,
            );
        }
    };
    let id = |what: &str| SharedString::from(format!("look-{name}-{what}"));
    let zoom = Stepper::new(id("zoom"), "Zoom", format!("{} %", picture.zoom)).on_step(step(|picture, step, _| {
        let zoom = (i32::from(picture.zoom) + 5 * step)
            .clamp(i32::from(*Picture::ZOOM.start()), i32::from(*Picture::ZOOM.end()));
        picture.zoom = u16::try_from(zoom).unwrap_or(picture.zoom);
    }));
    let x = Stepper::new(id("x"), "X", format!("X {} px", signed(picture.x))).on_step(step(|picture, step, reach| {
        picture.x = i16::try_from((i32::from(picture.x) + step).clamp(-reach, reach)).unwrap_or(picture.x);
    }));
    let y = Stepper::new(id("y"), "Y", format!("Y {} px", signed(picture.y))).on_step(step(|picture, step, reach| {
        picture.y = i16::try_from((i32::from(picture.y) + step).clamp(-reach, reach)).unwrap_or(picture.y);
    }));
    [sub_line("Zoom", [zoom], cx), sub_line("Move", [x, y], cx)]
}

/// A number with a true minus sign, which has the width of a plus.
fn signed(value: i16) -> String {
    value.to_string().replace('-', "\u{2212}")
}
