use crate::{
    CONFIG, Demo, NOW, diff,
    disk::{self, Disk},
    names, scene,
};
use protocol::*;

pub(crate) const CHANGES: &str = include_str!("../assets/changes.diff");
pub(crate) const PULL: &str = include_str!("../assets/pull.diff");
/// The test that a turn of the bug committed.
pub(crate) const COMMITTED: &str = "--- a/search/db.test.ts\n+++ b/search/db.test.ts\n@@ -12,3 +12,8 @@ describe('fetchPages', () => {\n   it('reads the pages', async () => {\n     expect(await fetchPages(client, ['a'])).toHaveLength(1);\n   });\n+\n+  it('keeps the whole text of a page', async () => {\n+    const pages = await fetchPages(client, ['long']);\n+    expect(pages.get('long')).toHaveLength(4200);\n+  });\n });\n";

impl Demo {
    /// A saved proposal is a rule. A refused one is gone.
    fn folder(&self, repo: RepoId, folder: String) -> FolderContext {
        let globs = vec![format!("{folder}/**")];
        let mut context = scene::folder(repo, folder);
        context.layers.retain_mut(|layer| {
            let decision = layer.decision.as_ref().and_then(|id| self.closed.get(id));
            match decision.and_then(|decision| decision.answer.as_ref()) {
                Some(Answer::SaveRule { .. }) if layer.kind == LayerKind::Proposed => {
                    layer.kind = LayerKind::Pattern { globs: globs.clone() };
                    true
                }
                Some(_) => layer.kind != LayerKind::Proposed,
                None => true,
            }
        });
        context
    }

    /// Claude changed two files of the bug, and the user one. A commit of the thread holds its first test.
    fn thread_changes(&self, thread: &ThreadId, all: bool) -> Vec<RepoChanges> {
        let repo = self.state.threads.get(thread).and_then(|t| t.repos().next()).cloned();
        let Some(repo) = repo.filter(|_| matches!(thread.as_str(), "th_bug" | "th_work")) else { return Vec::new() };
        let mut files = diff::parse(CHANGES);
        let mut by_claude = vec!["search/db.ts".to_string(), "search/page.ts".to_string()];
        if all {
            files.extend(diff::parse(COMMITTED));
            by_claude.push("search/db.test.ts".into());
        }
        vec![RepoChanges { repo, branch: Some("feat/whole-page".into()), files, by_claude }]
    }

    /// The changes of the demo, without the blocks that the user took out. A correction has only its files.
    fn changes_since(&self, id: &CheckpointId) -> Vec<RepoChanges> {
        let Some(thread) = self.state.checkpoints.get(id).map(|checkpoint| &checkpoint.thread) else {
            return Vec::new();
        };
        let mut notes: Vec<&Turn> = self.state.turns.values().filter(|note| &note.thread == thread).collect();
        notes.sort_by_key(|note| note.index);
        let mut out = std::collections::HashMap::new();
        for note in notes {
            if let Origin::Restored { checkpoint, block: Some(block), .. } = &note.origin
                && checkpoint == id
            {
                out.insert((block.path.clone(), block.line), !block.back);
            }
        }
        let mut files = diff::parse(CHANGES);
        for file in &mut files {
            file.hunks.retain(|hunk| out.get(&(file.path.clone(), hunk.new_start)) != Some(&true));
            let lines = || file.hunks.iter().flat_map(|hunk| &hunk.lines);
            let count = |lines: usize| u32::try_from(lines).unwrap_or(u32::MAX);
            file.added = count(lines().filter(|line| line.old.is_none()).count());
            file.removed = count(lines().filter(|line| line.new.is_none()).count());
        }
        files.retain(|file| !file.hunks.is_empty());
        let turn = self.state.turns.values().find(|turn| turn.checkpoint.as_ref() == Some(id));
        if let Some(turn) = turn.filter(|turn| turn.step.is_some()) {
            files.retain(|file| turn.changed.iter().any(|changed| changed.path == file.path));
        }
        vec![RepoChanges { repo: "repo_nodes".into(), branch: None, files, by_claude: Vec::new() }]
    }

    #[expect(clippy::too_many_lines, reason = "one arm for each query")]
    pub(crate) fn answer(&mut self, query: Query) -> Result<Reply, Refusal> {
        Ok(match query {
            Query::Snapshot => Reply::Snapshot(Box::new(self.snapshot())),
            Query::Thread { thread, before, limit } => {
                let page = self.pages.get(&thread);
                let page =
                    page.ok_or_else(|| Refusal::new(RefusalCode::NotFound, format!("thread {thread} does not exist")));
                let mut page = turns_before(page?, before, limit);
                let decisions = self.state.decisions.values().chain(self.closed.values());
                page.decisions = decisions.filter(|d| d.thread.as_ref() == Some(&thread)).cloned().collect();
                let pulls: Vec<_> = page.thread.pulls().cloned().collect();
                page.messages = self.state.messages.values().filter(|m| pulls.contains(&m.pull)).cloned().collect();
                Reply::Thread(Box::new(page))
            }
            Query::Opening { limit } => {
                let workspace = protocol::replica::last_workspace(self.state.workspaces.values());
                let thread =
                    workspace.and_then(|w| protocol::replica::latest_thread(self.state.threads.values(), &w.id));
                let thread = thread.ok_or_else(|| Refusal::new(RefusalCode::NotFound, "no thread opens first"))?;
                return self.answer(Query::Thread { thread: thread.id.clone(), before: None, limit });
            }
            Query::Changes { thread } => Reply::Changes(self.thread_changes(&thread, false)),
            Query::AllChanges { thread } => Reply::Changes(self.thread_changes(&thread, true)),
            Query::ChangesSince { checkpoint } => Reply::Changes(self.changes_since(&checkpoint)),
            Query::Copies { workspace } => Reply::Copies(self.copies_of(&workspace)),
            Query::CopyChanges { copy, all } => Reply::Changes(self.copy_changes(&copy, all)?),
            Query::CopySize { copy } => Reply::Size(self.copy_size(&copy)?),
            Query::PullDiff { .. } => match &self.twist.no_diff {
                Some(refusal) => return Err(refusal.clone()),
                None => Reply::Diff(self.twist.diff.clone().unwrap_or_else(|| diff::parse(PULL))),
            },
            Query::Ticket { ticket } => match self.state.tickets.get(&ticket) {
                Some(ticket) => Reply::Ticket(Box::new(scene::ticket_page(ticket))),
                None => return Err(Refusal::new(RefusalCode::NotFound, "no such ticket")),
            },
            Query::People { text, .. } => {
                let text = text.to_lowercase();
                let people = scene::people().into_iter();
                Reply::People(people.filter(|one| one.name.to_lowercase().contains(&text)).collect())
            }
            Query::Statuses => match &self.twist.tracker_fails {
                Some(refusal) => return Err(refusal.clone()),
                None => Reply::Statuses(scene::statuses()),
            },
            Query::Commits { pull } => match self.twist.no_commits.clone() {
                Some(refusal) => return Err(refusal),
                None => Reply::Commits(scene::commits(self.state.pulls.get(&pull), self.twist.commits)),
            },
            Query::Boards { text } => match &self.twist.tracker_fails {
                Some(refusal) => return Err(refusal.clone()),
                None => Reply::Boards(scene::boards(&text)),
            },
            Query::Talks { pull } => match self.twist.no_talks.clone() {
                Some(refusal) => return Err(refusal),
                None => Reply::Talks(self.talks.get(&pull).cloned().unwrap_or_default()),
            },
            Query::PullMap { .. } => Reply::Map(Box::new(self.twist.map.clone().unwrap_or_else(scene::map))),
            Query::Review { pull } => Reply::Review(ReviewPage {
                messages: self.state.messages.values().filter(|m| m.pull == pull).cloned().collect(),
            }),
            Query::RestorePlan { checkpoint } => {
                let thread = self.state.checkpoints.get(&checkpoint).map(|c| c.thread.clone());
                let repo = thread.and_then(|t| self.state.threads.get(&t)?.repos().next().cloned());
                let files = diff::parse(CHANGES).into_iter();
                Reply::RestorePlan(
                    repo.map(|repo| RestorePlan {
                        files: files
                            .map(|f| FileStat {
                                repo: repo.clone(),
                                path: f.path,
                                old_path: None,
                                added: f.added,
                                removed: f.removed,
                            })
                            .collect(),
                        repo,
                        skipped: Vec::new(),
                    })
                    .into_iter()
                    .collect(),
                )
            }
            Query::Trace => Reply::Text("/tmp/trace.json".into()),
            Query::Prompts => match self.twist.no_prompts.clone() {
                Some(refusal) => return Err(refusal),
                None => Reply::Prompts(self.prompts()),
            },
            Query::Tree { folder, .. } => Reply::Tree(self.disk.tree(&folder)),
            Query::File { repo, path, rev } => Reply::File(match rev.as_deref() {
                Some("HEAD") => self.disk.committed(repo, path)?,
                _ => self.disk.file(repo, path)?,
            }),
            Query::FindFile { text, .. } => Reply::Files(self.disk.find(&text)),
            Query::Grep(grep) => Reply::Places(self.grep(&grep)?),
            Query::Names { text, limit, .. } => Reply::Symbols(self.disk.names(&text, limit as usize)),
            Query::Symbols { path, text, .. } => Reply::Symbols(self.disk.symbols(&path, text.as_deref())),
            Query::SharedProfiles { workspace } => Reply::Profiles(names::shared_profiles(&workspace)),
            Query::References { at, .. } => Reply::Places(self.disk.references(&at)),
            Query::Definition { at, .. } => Reply::Places(self.disk.definition(&at)),
            Query::Hover { at, .. } => Reply::Hover(self.disk.hover(&at)),
            Query::Complete { at, text } => Reply::Completions(self.disk.completions(&at, &text)),
            Query::Fixes { problem, .. } => Reply::Fixes(self.disk.fixes(&problem)),
            Query::RenameEdits { at, name, .. } => Reply::Edits(self.disk.rename_word(&at, &name)),
            Query::Format { path, text, .. } => Reply::Edits(Disk::format(&path, &text)),
            Query::Blame { path, .. } => Reply::Blame(self.disk.blame(&path)),
            Query::Tests { path, .. } => Reply::Tests(self.disk.tests(&path)),
            Query::Equipment { thread } => {
                let muted = self.state.threads.get(&thread).map(|thread| thread.muted.clone()).unwrap_or_default();
                let charts = match self.twist.no_charts {
                    true => ServerStatus::Failed { reason: "connection refused".into() },
                    false => ServerStatus::Connected,
                };
                let mut equipment = scene::equipment(&muted, charts);
                self.start_servers(&thread, &mut equipment.servers);
                Reply::Equipment(Box::new(equipment))
            }
            Query::FolderContext { repo, folder } => Reply::FolderContext(self.folder(repo, folder)),
            Query::LimitsDetail => Reply::Limits(self.limits.clone()),
            Query::Plan { thread } => Reply::Plan(self.plan(thread)),
            Query::Search { text, .. } => Reply::Hits(self.search(&text)),
            Query::Questions { workspace, thread, text, before, limit } => {
                Reply::Questions(self.questions((&workspace, thread.as_ref()), &text, before, limit as usize))
            }
            Query::Discover { .. } => Reply::Repos(
                ["nodes", "pages", "stack", "notes"]
                    .map(|name| FoundRepo {
                        name: name.into(),
                        path: format!("/home/you/dev/{name}").into(),
                        last_commit: Some(Timestamp(NOW.0 - 3_600_000)),
                    })
                    .into(),
            ),
            Query::Sessions { .. } => Reply::Sessions(vec![PastSession {
                session: "5f0c".into(),
                title: "Hybrid search in pages".into(),
                cwd: "/home/you/dev/pages".into(),
                at: Timestamp(NOW.0 - 26 * 3_600_000),
                turns: 12,
            }]),
            Query::MovedRepo { repo } => Reply::Moved(match &self.twist.moved {
                Some((gone, found)) if *gone == repo => MovedRepo {
                    missing: true,
                    candidates: found
                        .iter()
                        .map(|path| FoundRepo { name: path_name(path), path: path.clone(), last_commit: None })
                        .collect(),
                },
                _ => MovedRepo::default(),
            }),
            Query::RepoStatus { .. } => Reply::RepoStatus(RepoStatus {
                branch: Some("feat/whole-page".into()),
                default_branch: Some("main".into()),
                ahead: 0,
                behind: 0,
                dirty: 3,
            }),
            Query::Blob { hash } => {
                Reply::Text(self.twist.blobs.get(&hash).cloned().unwrap_or_else(|| "The whole output.\n".repeat(40)))
            }
            Query::OutputImage { hash } => {
                let image = disk::output_image(&hash);
                Reply::Image(image.ok_or_else(|| Refusal::new(RefusalCode::NotFound, "this image is too old"))?)
            }
            Query::EngineStats => Reply::Stats(EngineStats {
                pid: 4_182,
                uptime_secs: 11_700,
                memory_bytes: 124 * MB,
                db_bytes: 62 * MB / 10,
                windows: 1,
                claude_processes: 2,
                blob_bytes: 31 * MB,
                journal_rows: 18_240,
                timings: [
                    ("store.commit", 1_204, 310, 2_400),
                    ("git.changes", 88, 14_000, 61_000),
                    ("forge.poll", 137, 182_000, 940_000),
                    ("search.grep", 42, 9_000, 38_000),
                    ("wire.reply", 6_310, 40, 420),
                ]
                .map(|(name, count, half, worst)| (name.to_string(), count, half, worst))
                .into(),
            }),
            Query::Memory => Reply::Memory(Box::new(memory())),
        })
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            seq: self.seq,
            workspaces: self.state.workspaces.values().cloned().collect(),
            repos: self.state.repos.values().cloned().collect(),
            threads: self.state.threads.values().cloned().collect(),
            decisions: self.state.decisions.values().cloned().collect(),
            pulls: self.state.pulls.values().cloned().collect(),
            tickets: self.state.tickets.values().cloned().collect(),
            works: self.state.works.values().cloned().collect(),
            todos: self.state.todos.values().cloned().collect(),
            faults: self.state.faults.values().cloned().collect(),
            settings: self.state.settings.clone(),
            settings_file: SettingsFile {
                path: format!("{CONFIG}/settings.json").into(),
                problem: self.twist.wrong_file.clone(),
            },
            limits: Some(self.limits.clone()),
            claude: self.claude.clone(),
        }
    }

    fn questions(
        &self,
        (workspace, thread): (&WorkspaceId, Option<&ThreadId>),
        text: &str,
        before: Option<Timestamp>,
        limit: usize,
    ) -> QuestionPage {
        let words = search_words(text);
        let title = |thread: &ThreadId| self.state.threads.get(thread).map_or("", |thread| &thread.title);
        let wanted = |decision: &&Decision| {
            decision.workspace == *workspace
                && (thread.is_none() || decision.thread.as_ref() == thread)
                && decision.answered_at.is_some_and(|at| before.is_none_or(|before| at < before))
                && decision.holds(&words, decision.thread.as_ref().map_or("", title))
        };
        let mut questions: Vec<Decision> = self.closed.values().filter(wanted).cloned().collect();
        questions.sort_by_key(|decision| std::cmp::Reverse(decision.answered_at));
        let more = questions.len() > limit;
        questions.truncate(limit);
        QuestionPage { questions, more }
    }

    fn search(&self, text: &str) -> Vec<Hit> {
        let wanted = text.to_lowercase();
        let has = |title: &str| title.to_lowercase().contains(&wanted);
        let threads = self.state.threads.values().filter(|t| t.has_own_row() && has(&t.title));
        let pulls = self.state.pulls.values().filter(|p| has(&p.title) || format!("#{}", p.number) == wanted);
        let threads =
            threads.map(|t| Hit::Thread { thread: t.id.clone(), title: t.title.clone(), excerpt: String::new() });
        let pulls = pulls.map(|p| Hit::Pull { pull: p.id.clone(), title: format!("#{} {}", p.number, p.title) });
        let works = scene::works().into_iter().filter(|work| matches!(work, Hit::Work { label, .. } if has(label)));
        threads.chain(pulls).chain(works).chain(self.disk.find(text).into_iter().map(Hit::File)).collect()
    }

    /// The demo knows no expressions. It only refuses one that does not close.
    fn grep(&self, grep: &Grep) -> Result<Vec<Place>, Refusal> {
        if grep.regex && grep.pattern.matches('(').count() != grep.pattern.matches(')').count() {
            return Err(Refusal::new(RefusalCode::Invalid, "a group has no end"));
        }
        let repo = grep.repos.first().cloned().unwrap_or_else(|| RepoId::from("repo_nodes"));
        let fold = |text: &str| if grep.case { text.to_string() } else { text.to_lowercase() };
        let wanted = fold(&grep.pattern);
        let is_word = |letter: Option<char>| letter.is_some_and(|letter| letter.is_alphanumeric() || letter == '_');
        let find = |line: &str| {
            let line = fold(line);
            line.match_indices(&wanted).map(|(at, _)| at).find(|at| {
                let after = line[at + wanted.len()..].chars().next();
                !grep.word || !(is_word(line[..*at].chars().next_back()) || is_word(after))
            })
        };
        let read = |path: &str| {
            let (without, with): (Vec<_>, Vec<_>) = grep.globs.iter().partition(|glob| glob.starts_with('!'));
            let has = |glob: &String| path.contains(glob.trim_matches(['!', '*']));
            (with.is_empty() || with.into_iter().any(has)) && !without.into_iter().any(has)
        };
        let files = ["search/db.ts", "search/operations.ts", "search/page.ts"].into_iter().filter(|path| read(path));
        let folders =
            std::iter::once(String::new()).chain((1..=self.twist.copies).map(|copy| format!("copies/{copy}/")));
        let files = files.collect::<Vec<_>>();
        let files = folders.flat_map(|folder| files.iter().map(move |path| (format!("{folder}{path}"), *path)));
        let places = files.flat_map(|(full, path)| {
            let text = self.disk.file(repo.clone(), path.into()).map(|file| file.text).unwrap_or_default();
            let lines =
                text.lines().enumerate().filter_map(|(index, line)| Some((index, find(line)?, line.to_string())));
            let place = |(index, at, text): (usize, usize, String)| Place {
                repo: repo.clone(),
                path: full.clone(),
                line: index as u32 + 1,
                column: at as u32 + 1,
                text,
            };
            lines.map(place).collect::<Vec<_>>()
        });
        Ok(places.take(grep.limit as usize).collect())
    }
}

const MB: u64 = 1 << 20;

/// Two hours of a day of work: a thread starts at the middle, and its tests take the memory for some minutes.
fn memory() -> MemoryReport {
    let process = |kinds: [u64; 4], peak: u64| ProcessMemory {
        kinds: MemoryKind::ALL.into_iter().zip(kinds.map(|mb| mb * MB)).collect(),
        peak_bytes: peak * MB,
    };
    let program = |program, mb: u64, peak: u64, limit: Option<u64>| ProgramMemory {
        program,
        bytes: mb * MB,
        peak_bytes: peak * MB,
        limit_bytes: limit.map(|mb| mb * MB),
    };
    let history = (0..120u64).map(|minute| MemoryPoint {
        minute: NOW.0 / 60_000 - 119 + minute as i64,
        window: (380 + minute / 3) * MB,
        engine: (104 + minute / 12) * MB,
        programs: match minute {
            0..60 => 640 + minute * 4,
            60..72 => 2_100 - (minute - 60) * 20,
            _ => 1_400 + (minute - 72) * 9,
        } * MB,
    });
    MemoryReport {
        computer_bytes: 32_768 * MB,
        window: Some(process([312, 110, 71, 6], 560)),
        engine: process([82, 0, 38, 4], 140),
        programs: vec![
            program(Heavy::Thread { thread: "th_bug".into() }, 1_180, 1_420, Some(16_384)),
            program(Heavy::Language { repo: "repo_nodes".into(), language: "rust".into() }, 640, 700, Some(9_830)),
            program(Heavy::Thread { thread: "th_readme".into() }, 410, 610, Some(16_384)),
            program(Heavy::Test { repo: "repo_nodes".into() }, 12, 30, Some(16_384)),
        ],
        history: history.collect(),
    }
}

fn path_name(path: &std::path::Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The last `limit` turns before the turn `before`, with their steps, as the store of the engine gives them.
fn turns_before(page: &ThreadPage, before: Option<u32>, limit: u32) -> ThreadPage {
    let mut turns: Vec<&Turn> =
        page.turns.iter().filter(|turn| before.is_none_or(|before| turn.index < before)).collect();
    turns.sort_by_key(|turn| turn.index);
    let more = turns.len() > limit as usize;
    let turns: Vec<Turn> = turns.split_off(turns.len().saturating_sub(limit as usize)).into_iter().cloned().collect();
    let kept: std::collections::BTreeSet<&TurnId> = turns.iter().map(|turn| &turn.id).collect();
    let steps = page.steps.iter().filter(|step| kept.contains(&step.turn)).cloned().collect();
    ThreadPage {
        thread: page.thread.clone(),
        turns,
        steps,
        decisions: page.decisions.clone(),
        checkpoints: page.checkpoints.clone(),
        deliveries: page.deliveries.clone(),
        posts: page.posts.clone(),
        messages: page.messages.clone(),
        live: page.live.clone(),
        more,
    }
}

/// The message of the app when the user changes an answer, with its original text.
pub(crate) fn answer_changed(decision: &Decision) -> String {
    let said = |answer: Option<&Answer>| answer.map(|answer| decision.words(answer)).unwrap_or_default();
    let values = prompts::Values::default()
        .with("question", decision.question().map_or("", |(text, _, _)| text))
        .with("before", said(decision.answer.as_ref()))
        .with("after", said(decision.next.as_ref().map(|next| &next.answer)));
    prompts::template::render(prompts::ANSWER_CHANGED.text, &values).unwrap_or_default()
}

pub(crate) fn empty_page(thread: Thread) -> ThreadPage {
    ThreadPage {
        thread,
        turns: Vec::new(),
        steps: Vec::new(),
        decisions: Vec::new(),
        checkpoints: Vec::new(),
        deliveries: Vec::new(),
        posts: Vec::new(),
        messages: Vec::new(),
        live: String::new(),
        more: false,
    }
}
