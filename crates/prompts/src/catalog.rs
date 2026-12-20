//! The original texts. The titles are in French, because the user reads them in the settings.

use protocol::PromptGroup;

pub struct Original {
    pub key: &'static str,
    pub group: PromptGroup,
    pub title: &'static str,
    pub about: &'static str,
    pub values: &'static [Value],
    pub text: &'static str,
}

pub struct Value {
    pub name: &'static str,
    pub about: &'static str,
    /// Without it, the text asks for something and does not say what.
    pub needed: bool,
}

const fn value(name: &'static str, about: &'static str) -> Value {
    Value { name, about, needed: false }
}

const fn needed(name: &'static str, about: &'static str) -> Value {
    Value { name, about, needed: true }
}

macro_rules! originals {
    ($($name:ident $key:literal $group:ident $title:literal $about:literal [$($value:expr),* $(,)?])*) => {
        $(pub static $name: Original = Original {
            key: $key,
            group: PromptGroup::$group,
            title: $title,
            about: $about,
            values: &[$($value),*],
            text: include_str!(concat!("../texts/", $key, ".md")),
        };)*

        /// In the order of the settings page.
        pub static ALL: &[&Original] = &[$(&$name),*];
    };
}

originals! {
    SYSTEM "system" Threads
    "Consignes de chaque fil"
    "Ajouté au prompt système de Claude Code au démarrage d’un fil."
    [value("config", "Le dossier des réglages et des prompts")]

    MESSAGE "message" Threads
    "Ton message et ses pièces jointes"
    "La forme de ce que Claude reçoit quand tu envoies un message."
    [
        needed("text", "Ton message"),
        value("skills", "Les skills que tu as choisis"),
        value("attached", "Les fichiers et les lignes joints"),
    ]

    NOTE "note" Threads
    "Ce qui a changé entre deux messages"
    "Placé avant ton message quand une review rejoint le fil, le quitte, ou quand tu restaures des fichiers ou des blocs."
    [
        value("joined", "La PR qui rejoint le fil"),
        value("detached", "La PR qui quitte le fil"),
        value("restored", "Le nombre de fichiers restaurés"),
        value("blocks", "Les blocs de changements que tu as annulés, avec leur fichier et leur ligne"),
    ]

    RECAP "recap" Threads
    "Reprendre un fil sans sa conversation"
    "Placé avant ton message quand Claude Code n’a plus la conversation du fil, par exemple après le déplacement de son dépôt."
    [needed("turns", "Les derniers échanges du fil")]

    SUMMARIZE "summarize" Threads
    "Résumer un fil trop long"
    "Envoyé quand tu choisis de repartir à neuf."
    []

    FRESH "fresh" Threads
    "Reprendre à partir d’un résumé"
    "Premier message du nouveau fil."
    [needed("summary", "Le résumé de l’ancien fil")]

    REVIEW "review" Review
    "Lancer une review"
    "Envoyé pour chaque objectif d’une review."
    [
        needed("objectives", "Les objectifs, avec leur identifiant"),
        needed("pull_request", "Le titre, l’auteur, les branches et la description"),
        value("pull", "Le repo et le numéro"),
        value("base", "Le commit de départ"),
        value("head", "Le commit de la PR"),
        value("repos", "Les autres repos à lire"),
        value("short", "Présent si le réglage « messages courts » est actif"),
        value("language", "La langue des messages"),
    ]

    FIX "fix" Review
    "Corriger un message de review"
    "Envoyé par le bouton « Corriger »."
    [
        needed("message", "Le message de review"),
        value("pull", "Le repo et le numéro"),
        value("branch", "La branche de la PR"),
        value("place", "Le fichier et la ligne"),
        value("line", "Le texte de la ligne"),
        value("proof", "La ligne qui prouve le message"),
        value("kind", "Le type du message"),
        value("question", "Présent si le message est une question"),
    ]

    SHORTEN "shorten" Review
    "Raccourcir un message de review"
    "Envoyé par le bouton « Raccourcir »."
    [needed("message", "Le message de review")]

    TREAT "treat" Review
    "Finir une de mes PR"
    "Premier message du fil ouvert depuis une PR dont tu es l’auteur."
    [
        needed("pull_request", "Le titre, l’auteur, les branches et la description"),
        value("remarks", "Les remarques qui attendent une réponse"),
        value("pull", "Le repo et le numéro"),
        value("branch", "La branche de la PR"),
        value("base", "La branche de destination"),
        value("conflict", "Présent si la PR a un conflit"),
    ]

    BRANCH "branch" Delivery
    "Nom d’une branche"
    "Utilisé pour un worktree et pour une livraison depuis la branche principale."
    [
        needed("slug", "Le titre du fil en minuscules, avec un identifiant"),
        value("repo", "Le nom du repo"),
    ]

    COMMIT "commit" Delivery
    "Message de commit"
    "Proposé dans « Livrer ». Tu peux le changer avant l’envoi."
    [
        value("title", "Le titre du fil"),
        value("done", "Ce que Claude dit avoir fait"),
        value("repo", "Le nom du repo"),
        value("branch", "La branche"),
    ]

    PULL_TITLE "pull_request_title" Delivery
    "Titre de la PR"
    "Proposé dans « Livrer »."
    [
        value("title", "Le titre du fil"),
        value("repo", "Le nom du repo"),
        value("branch", "La branche"),
    ]

    PULL_BODY "pull_request_body" Delivery
    "Description de la PR"
    "Proposée dans « Livrer »."
    [
        value("done", "Ce que Claude dit avoir fait"),
        value("not_done", "Ce qui reste à faire"),
        value("title", "Le titre du fil"),
        value("repo", "Le nom du repo"),
        value("branch", "La branche"),
    ]

    SUBMODULE_COMMIT "submodule_commit" Delivery
    "Commit du repo parent"
    "Utilisé quand une livraison avance un submodule."
    [
        value("name", "Le nom du submodule"),
        value("commit", "Le début du commit"),
    ]

    CHECKS "checks" Delivery
    "Corriger la CI"
    "Envoyé par le bouton « Corriger avec Claude » d’une PR dont la CI échoue."
    [
        needed("failed", "Les checks en échec, ce qu’en dit la forge et l’adresse de leur log"),
        value("pull", "Le repo et le numéro"),
        value("branch", "La branche de la PR"),
    ]

    STUDY "study" Maintainer
    "Étudier une erreur de l’app"
    "Envoyé à la session qui surveille les erreurs."
    [
        needed("report", "Le rapport de l’erreur"),
        value("crash", "Présent si l’app s’est arrêtée"),
        value("memory", "Présent si la mémoire de l’app n’est pas normale"),
        value("slow", "Présent si l’app a fait attendre l’utilisateur"),
    ]

    CURE "cure" Maintainer
    "Appliquer une correction de l’app"
    "Premier message du fil qui corrige une erreur."
    [
        needed("change", "La correction acceptée"),
        value("code", "Le code de l’erreur"),
        value("cause", "La cause"),
        value("test", "Le test qui montre l’erreur"),
        value("diff", "Le diff proposé"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template;

    #[test]
    fn each_original_uses_only_the_values_that_it_declares() {
        for original in ALL {
            let known: Vec<&str> = original.values.iter().map(|value| value.name).collect();
            let used =
                template::check(original.text, &known).unwrap_or_else(|problem| panic!("{}: {problem}", original.key));
            for value in original.values.iter().filter(|value| value.needed) {
                assert!(used.contains(&value.name), "{} does not use {}", original.key, value.name);
            }
            assert!(!original.text.contains(['—', ';']), "{}", original.key);
        }
    }

    #[test]
    fn each_key_is_the_name_of_one_file() {
        let mut keys: Vec<&str> = ALL.iter().map(|original| original.key).collect();
        keys.sort_unstable();
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/texts");
        let mut files: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|file| file.unwrap().path().file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        files.sort_unstable();
        assert_eq!(keys, files);
    }
}
