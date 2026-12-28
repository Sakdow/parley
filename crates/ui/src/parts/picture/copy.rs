//! An image that the user copies goes to the clipboard of the system.
//!
//! On Wayland the toolkit offers only text to the other apps. This clipboard goes through X11, and the desktop passes it
//! on to the Wayland apps.

use anyhow::{Context as _, Result, anyhow};
use gpui_kit::{App, AsyncApp, ClipboardItem, Global, Image, ImageFormat, Task, prelude::*};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

/// The clipboard of the system. Only the app sets it, so a test never writes to the clipboard of the user. It lives as
/// long as the app, because an X11 clipboard gives its image only while its owner lives.
#[derive(Clone, Default)]
pub struct SystemClipboard(Arc<Mutex<Option<arboard::Clipboard>>>);

impl Global for SystemClipboard {}

/// Copies the image of a file. Without the clipboard of the system, the clipboard of the toolkit takes it.
pub fn copy_image(file: PathBuf, cx: &mut App) -> Task<Result<()>> {
    let Some(system) = cx.try_global::<SystemClipboard>().cloned() else {
        // rules: allow(frame) a task of the background pool reads the file.
        let bytes = cx.background_spawn(async move { std::fs::read(&file) });
        return cx.spawn(async move |cx: &mut AsyncApp| {
            let bytes = bytes.await?;
            let format =
                image::guess_format(&bytes).ok().and_then(|format| ImageFormat::from_mime_type(format.to_mime_type()));
            let format = format.context("this file is not an image")?;
            cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(format, bytes))));
            Ok(())
        });
    };
    cx.background_spawn(async move {
        let pixels = image::open(&file)?.into_rgba8();
        let (width, height) = pixels.dimensions();
        let image =
            arboard::ImageData { width: width as usize, height: height as usize, bytes: pixels.into_raw().into() };
        let mut held = system.0.lock().map_err(|_| anyhow!("the clipboard stopped"))?;
        let clipboard = match held.take() {
            Some(clipboard) => clipboard,
            None => arboard::Clipboard::new()?,
        };
        held.insert(clipboard).set_image(image)?;
        Ok(())
    })
}
