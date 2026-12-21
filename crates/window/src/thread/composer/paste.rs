//! An image of the clipboard goes with the message as a file: Claude reads an image from a file.

use super::Composer;
use gpui_kit::component::input::Paste;
use protocol::Attachment;
use std::path::PathBuf;
use ui::prelude::*;

/// The folder where a pasted image goes.
pub struct Pastes(pub PathBuf);

impl Global for Pastes {}

impl Composer {
    /// A text stays for the input to paste.
    pub(super) fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if self.paste_image(cx) {
            cx.stop_propagation();
        }
    }

    fn paste_image(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(item) = cx.read_from_clipboard().filter(|item| item.text().is_none()) else { return false };
        let image = item.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::Image(image) => image_extension(image.format).map(|extension| (image.clone(), extension)),
            _ => None,
        });
        let (Some((image, extension)), Some(Pastes(folder))) = (image, cx.try_global::<Pastes>()) else { return false };
        let folder = folder.clone();
        let path = folder.join(format!("{:016x}.{extension}", image.id));
        let write = cx.background_spawn(async move {
            // rules: allow(frame) a background task writes the file, outside the frames
            std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, &image.bytes)).map(|()| path)
        });
        cx.spawn(async move |this, cx| match write.await {
            Ok(path) => drop(this.update(cx, |this, cx| this.attach(Attachment::Image { path }, cx))),
            Err(error) => tracing::warn!(code = "window.paste", %error, "The pasted image was not saved"),
        })
        .detach();
        true
    }
}

/// The extension of an image that Claude reads.
fn image_extension(format: ImageFormat) -> Option<&'static str> {
    match format {
        ImageFormat::Png => Some("png"),
        ImageFormat::Jpeg => Some("jpg"),
        ImageFormat::Gif => Some("gif"),
        ImageFormat::Webp => Some("webp"),
        _ => None,
    }
}
