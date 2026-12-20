//! The shortcuts. This list is the only one: the window binds it, and the settings, the sidebar and the palette show it.

mod choice;

use crate::{
    client::{Ask as _, News},
    go::*,
    panel::{
        code::keys::{self as code, files},
        terminal::input as terminal,
    },
    thread::{composer, find, rewind as message},
};
pub use choice::{Problem, Shortcuts};
use gpui_kit::{Action, App, KeyBinding, NoAction, SharedString};
use protocol::replica::Touch;
use std::{any::TypeId, collections::BTreeMap};

/// The keys that work in one place.
pub struct Group {
    /// The name that the view gives to `key_context`. `None` is the whole window.
    pub context: Option<&'static str>,
    pub title: &'static str,
    pub keys: &'static [Key],
}

pub struct Key {
    /// The name of the action in `Settings.shortcuts`. A new name drops the choice of the user.
    pub id: &'static str,
    /// The word `secondary` is Ctrl on Linux and Cmd on macOS.
    default: &'static str,
    /// The default keys on macOS, if they are not the same.
    mac: Option<&'static str>,
    pub label: &'static str,
    kind: TypeId,
    action: fn() -> Box<dyn Action>,
}

macro_rules! keys {
    ($($id:literal $default:literal $(/ $mac:literal)? $action:path, $label:literal;)*) => {
        &[$(Key {
            id: $id,
            default: $default,
            mac: [$($mac,)?].first().copied(),
            label: $label,
            kind: TypeId::of::<$action>(),
            action: || Box::new($action),
        }),*]
    };
}

/// In the order of the settings page. At the same place, the keys of a group win over the keys of the groups before it.
pub const ALL: &[Group] = &[
    Group {
        context: None,
        title: "Partout",
        keys: keys![
            "search.all" "secondary-k" FindAll, "Chercher partout";
            "search.file" "secondary-p" FindFile, "Aller à un fichier";
            "search.text" "secondary-shift-f" FindText, "Chercher dans les fichiers";
            "thread.new" "secondary-n" NewThread, "Nouveau fil";
            "window.new" "secondary-shift-n" NewWindow, "Nouvelle fenêtre";
            "window.close" "secondary-w" CloseWindow, "Fermer la fenêtre";
            "message.write" "secondary-i" FocusMessage, "Écrire un message";
            "message.attach" "secondary-l" AddSelection, "Joindre la sélection";
            "context.show" "secondary-j" ToggleTray, "Voir ce que Claude sait";
            "question.next" "secondary-." NextDecision, "Aller à la question suivante";
            "detail.next" "secondary-o" NextDetail, "Changer le niveau de détail";
            "review.open" "secondary-shift-r" OpenReviews, "Ouvrir les reviews";
            "code.open" "secondary-e" OpenCode, "Ouvrir le code du workspace";
            "review.launch" "secondary-r" LaunchReview, "Lancer une review";
            "sidebar.toggle" "secondary-b" ToggleSidebar, "Masquer ou montrer les fils";
            "panel.toggle" "secondary-shift-b" TogglePanel, "Masquer ou montrer le panneau";
            "thread.fold" "secondary-shift-m" ToggleThread, "Replier ou montrer le fil";
            "settings.open" "secondary-," OpenSettings, "Ouvrir les réglages";
            "page.back" "alt-left" Back, "Revenir en arrière";
            "overlay.close" "escape" Close, "Fermer ce qui est ouvert";
            "frames.toggle" "secondary-shift-p" ToggleFrames, "Mesurer la vitesse du dessin";
            "app.quit" "secondary-q" Quit, "Quitter";
        ],
    },
    Group {
        context: Some(code::CONTEXT),
        title: "Dans le code",
        keys: keys![
            "file.save" "secondary-s" code::Save, "Enregistrer";
            "code.definition" "f12" code::Definition, "Aller à la définition";
            "code.references" "shift-f12" code::References, "Trouver les références";
            "code.about" "alt-f12" code::About, "Voir la documentation";
            "code.rename" "f2" code::Rename, "Renommer";
            "code.fixes" "alt-enter" code::Fixes, "Voir les corrections";
            "file.line" "secondary-g" code::GoLine, "Aller à une ligne";
            "problem.next" "f8" code::NextProblem, "Problème suivant";
            "problem.previous" "shift-f8" code::PreviousProblem, "Problème précédent";
            "test.run" "secondary-shift-t" code::RunTest, "Lancer le test";
            "debug.breakpoint" "f9" code::Breakpoint, "Poser un point d’arrêt";
            "debug.start" "f5" code::DebugGo, "Déboguer ou continuer";
            "debug.pause" "f6" code::DebugPause, "Mettre en pause";
            "debug.over" "f10" code::DebugOver, "Avancer d’une ligne";
            "debug.into" "f11" code::DebugIn, "Entrer dans la fonction";
            "debug.out" "shift-f11" code::DebugOut, "Sortir de la fonction";
            "debug.stop" "shift-f5" code::DebugStop, "Arrêter le débogage";
            "code.forward" "alt-right" code::Forward, "Revenir en avant";
            "terminal.toggle" "ctrl-`" code::ToggleTerminal, "Montrer le terminal";
        ],
    },
    Group {
        context: Some(files::CONTEXT),
        title: "Dans les fichiers",
        keys: keys![
            "entry.file" "alt-n" files::NewFile, "Nouveau fichier";
            "entry.folder" "alt-shift-n" files::NewFolder, "Nouveau dossier";
            "entry.rename" "f2" files::Rename, "Renommer un fichier ou un dossier";
            "entry.remove" "delete" / "cmd-backspace" files::Remove, "Mettre à la corbeille";
            "entry.menu" "shift-f10" files::OpenMenu, "Ouvrir le menu";
        ],
    },
    Group {
        context: Some(find::CONTEXT),
        title: "Dans un fil",
        keys: keys![
            "thread.find" "secondary-f" find::FindInThread, "Chercher dans le fil";
        ],
    },
    Group {
        context: Some(composer::TEXT),
        title: "Dans la zone de message",
        keys: keys![
            "message.recall" "up" composer::RecallMessage, "Reprendre le dernier message";
        ],
    },
    Group {
        context: Some(message::CONTEXT),
        title: "Dans le menu d’un message",
        keys: keys![
            "message.edit" "e" message::EditMessage, "Modifier et relancer";
            "message.resume" "r" message::ResumeHere, "Reprendre d’ici";
            "message.branch" "n" message::BranchHere, "Nouveau fil d’ici";
        ],
    },
    Group {
        context: Some(terminal::CONTEXT),
        title: "Dans le terminal",
        keys: keys![
            "terminal.copy" "ctrl-shift-c" / "cmd-c" terminal::Copy, "Copier";
            "terminal.paste" "ctrl-shift-v" / "cmd-v" terminal::Paste, "Coller";
            "terminal.older" "shift-pageup" terminal::PageOlder, "Page précédente";
            "terminal.newer" "shift-pagedown" terminal::PageNewer, "Page suivante";
            "terminal.oldest" "shift-home" terminal::Oldest, "Aller au début";
            "terminal.newest" "shift-end" terminal::Newest, "Aller à la fin";
        ],
    },
];

/// Binds the default keys, then follows the choices of the user.
pub fn bind(cx: &mut App) {
    apply(&BTreeMap::new(), cx);
    let client = cx.client();
    let mut last = BTreeMap::new();
    cx.subscribe(&client, move |client, news, cx| {
        if matches!(news, News::Loaded | News::Touch(Touch::Shell)) {
            let chosen = client.read(cx).replica.settings.shortcuts.clone();
            if chosen != last {
                apply(&chosen, cx);
                last = chosen;
            }
        }
    })
    .detach();
}

/// Binds the keys with the choices of the user, in place of the keys of the last call.
pub fn apply(chosen: &BTreeMap<String, String>, cx: &mut App) {
    let next = Shortcuts::new(ALL, chosen, cx.platform_info().os);
    for problem in &next.problems {
        tracing::warn!(code = "keys.choice", ?problem, "A shortcut of the settings does not apply");
    }
    let mut bindings = cx.try_global::<Shortcuts>().map(|last| last.removed(cx)).unwrap_or_default();
    bindings.extend(next.bindings(cx));
    // The shell needs these two, and the toolkit uses them to change the focus.
    bindings.extend(["tab", "shift-tab"].map(|key| KeyBinding::new(key, NoAction {}, Some(terminal::CONTEXT))));
    cx.bind_keys(bindings);
    cx.set_global(next);
}

/// The keys of an action, for the hint next to its button. It is empty if the action has no keys.
pub fn of<A: Action>(cx: &App) -> SharedString {
    cx.try_global::<Shortcuts>().and_then(|keys| keys.name(|key| key.kind == TypeId::of::<A>())).unwrap_or_default()
}

/// The name of keys that the user cannot change, for example `secondary-enter` in a dialog.
pub fn fixed(keys: &str, cx: &App) -> String {
    choice::name_of(keys, cx.platform_info().os)
}
