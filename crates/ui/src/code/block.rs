//! The colors of the code in a message. The toolkit asks for them while it draws, so a grammar that is not ready gives
//! no color, and the window draws again when it is.

use super::grammar::Grammar;
use gpui_kit::{
    App, Global, HighlightStyle, Task,
    base::{TextViewDefaults, text::CodeBlock},
    component::{highlighter::HighlightTheme, input::Rope},
};
use std::{ops::Range, sync::Arc};

struct Blocks {
    _task: Task<()>,
}

impl Global for Blocks {}

/// Takes the place of the colors that the toolkit gives. Call it after each change of the theme.
pub fn install(theme: Arc<HighlightTheme>, cx: &mut App) {
    let (ask, asked) = async_channel::unbounded::<String>();
    let task = cx.spawn({
        let theme = theme.clone();
        async move |cx| {
            let Ok(first) = asked.recv().await else { return };
            let mut names = vec![first];
            // A long conversation has many blocks, and they ask in the same frame.
            while let Ok(name) = asked.try_recv() {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            let ready = cx.background_executor().spawn(async move {
                for name in names {
                    Grammar::take(&name).give_back();
                }
            });
            ready.await;
            cx.update(|cx| {
                install(theme, cx);
                cx.refresh_windows();
            });
        }
    });
    let colors = move |block: &CodeBlock| colors(block, &theme, &ask);
    // The toolkit keeps the colors of a block for as long as this function is the same one.
    TextViewDefaults::global(cx).with_code_block_highlighter(colors).install(cx);
    cx.set_global(Blocks { _task: task });
}

fn colors(
    block: &CodeBlock,
    theme: &HighlightTheme,
    ask: &async_channel::Sender<String>,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let Some(name) = block.lang().and_then(|language| Grammar::name(&language)) else { return Vec::new() };
    let Some(mut grammar) = Grammar::take_ready(&name) else {
        let _ = ask.try_send(name.to_string());
        return Vec::new();
    };
    let code = block.code();
    grammar.read(&Rope::from(code.as_ref()));
    let colors = grammar.styles(&(0..code.len()), theme);
    grammar.give_back();
    colors
}
