//! The texts that the app writes, with a change of the user, without a folder on the disk.

use crate::{CONFIG, Demo};
use prompts::template;
use protocol::{wire::FromEngine, *};
use std::collections::BTreeMap;

/// The text of each key, for all the repositories or for one.
pub type Texts = BTreeMap<(String, Option<String>), String>;

/// The user changed one text for all the repositories and one for a repository.
pub fn changed() -> Texts {
    let shorten = "Écris ce message en une phrase, sans perdre le nom des fonctions.\n\n{{message}}\n";
    let review = "{{general}}\n\nDans ce repo, une migration sans retour en arrière est toujours un `blocking`.\n";
    [(("shorten".into(), None), shorten.into()), (("review".into(), Some("atelier/nodes".into())), review.into())]
        .into()
}

impl Demo {
    pub(crate) fn prompts(&self) -> Vec<PromptInfo> {
        let own = |key: &str, repo: &Option<String>| self.texts.get(&(key.to_string(), repo.clone())).cloned();
        let info = |original: &&prompts::Original| PromptInfo {
            key: original.key.into(),
            group: original.group,
            title: original.title.into(),
            about: original.about.into(),
            values: original
                .values
                .iter()
                .map(|value| PromptValue { name: value.name.into(), about: value.about.into(), needed: value.needed })
                .collect(),
            original: original.text.into(),
            general: own(original.key, &None),
            repos: self
                .texts
                .iter()
                .filter_map(|((key, repo), text)| Some((repo.clone().filter(|_| key == original.key)?, text.clone())))
                .collect(),
            file: format!("{CONFIG}/prompts/{}.md", original.key).into(),
        };
        let tools = core_logic::tools::descriptions().into_iter().map(|(name, description)| PromptInfo {
            key: format!("tool.{name}"),
            group: PromptGroup::Tools,
            about: "Ce que Claude lit pour savoir quand appeler cet outil.".into(),
            values: Vec::new(),
            original: description,
            general: own(&format!("tool.{name}"), &None),
            repos: BTreeMap::new(),
            file: format!("{CONFIG}/prompts/tool.{name}.md").into(),
            title: name,
        });
        prompts::ALL.iter().map(info).chain(tools).collect()
    }

    /// `None` removes the text. The real engine refuses a text with an error too, and does not keep the original one.
    pub(crate) fn set_prompt(
        &mut self,
        key: &str,
        repo: Option<&String>,
        text: Option<&String>,
    ) -> (Vec<FromEngine>, Result<(), Refusal>) {
        let Some(known) = self.prompts().into_iter().find(|prompt| prompt.key == key) else {
            return (Vec::new(), Err(Refusal::new(RefusalCode::NotFound, "the app has no text with this name")));
        };
        let names = known.values.iter().map(|value| value.name.as_str()).chain(repo.map(|_| "general"));
        if let Some(Err(problem)) = text.map(|text| template::check(text, &names.collect::<Vec<_>>())) {
            let detail = format!("The text `{key}` has an error at {problem}");
            return (Vec::new(), Err(Refusal::new(RefusalCode::Invalid, detail)));
        }
        let place = (key.to_string(), repo.cloned());
        match text.filter(|text| repo.is_some() || text.trim() != known.original.trim()) {
            Some(text) => drop(self.texts.insert(place, text.clone())),
            None => drop(self.texts.remove(&place)),
        }
        (vec![FromEngine::Live(Live::PromptsChanged)], Ok(()))
    }

    /// What Claude receives for this review.
    pub(crate) fn review_prompt(&self, launch: &ReviewLaunch) -> Result<String, Refusal> {
        let missing = || Refusal::new(RefusalCode::NotFound, "this pull request does not exist");
        let pull = self.state.pulls.get(&launch.pull).ok_or_else(missing)?;
        let settings = &self.state.settings.review;
        let objectives = launch.objectives.iter().enumerate();
        let objectives: Vec<String> = objectives
            .map(|(index, draft)| format!("- `ob_{}`: {}\n  {}", index + 1, draft.title, draft.detail))
            .collect();
        let repos = launch.repos.iter().filter_map(|id| self.state.repos.get(id));
        let repos: Vec<String> = repos.map(|repo| format!("  - {} in `{}`", repo.name, repo.path.display())).collect();
        let body = if pull.body.trim().is_empty() { "(no description)" } else { pull.body.trim() };
        let (head, base) = (&pull.head, &pull.base);
        let about = format!(
            "<pull_request>\nTitle: {}\nAuthor: {}\nBranches: {} into {}\nSize: +{} -{} in {} files\n\n{body}\n\
             </pull_request>",
            pull.title, pull.author, head.branch, base.branch, pull.added, pull.removed, pull.files
        );
        let values = template::Values::default()
            .with("pull", format!("{}#{}", pull.slug, pull.number))
            .with("pull_request", about)
            .with("base", &base.sha)
            .with("head", &head.sha)
            .with("repos", repos.join("\n"))
            .with("objectives", objectives.join("\n"))
            .with("language", if settings.language == "fr" { "French" } else { "English" })
            .flag("short", settings.short);
        if let Some(text) = &launch.prompt {
            return render(text, &values);
        }
        let own = |repo: Option<String>| self.texts.get(&("review".to_string(), repo)).map(String::as_str);
        let general = render(own(None).unwrap_or(prompts::REVIEW.text), &values)?;
        match own(Some(pull.slug.clone())) {
            Some(text) => render(text, &values.with("general", general)),
            None => Ok(general),
        }
    }

    /// The message that asks Claude to correct the checks of a pull request that failed.
    pub(crate) fn checks_text(&self, pull: &PullId) -> Result<String, Refusal> {
        let missing = || Refusal::new(RefusalCode::NotFound, "this pull request does not exist");
        let pull = self.state.pulls.get(pull).ok_or_else(missing)?;
        let all = pull.checks.iter().flat_map(|checks| &checks.all);
        let failed: Vec<String> = all
            .filter(|check| check.state == CheckState::Failure)
            .map(|check| format!("- `{}`: {}\n  Log: {}", check.name, check.detail, check.url))
            .collect();
        if failed.is_empty() {
            return Err(Refusal::new(RefusalCode::Invalid, "no check of this pull request failed"));
        }
        let values = template::Values::default()
            .with("pull", format!("{}#{}", pull.slug, pull.number))
            .with("branch", &pull.head.branch)
            .with("failed", failed.join("\n"));
        let own = self.texts.get(&("checks".to_string(), None)).map(String::as_str);
        render(own.unwrap_or(prompts::CHECKS.text), &values)
    }
}

fn render(text: &str, values: &template::Values) -> Result<String, Refusal> {
    template::render(text, values)
        .map_err(|problem| Refusal::new(RefusalCode::Invalid, format!("The text has an error at {problem}")))
}
