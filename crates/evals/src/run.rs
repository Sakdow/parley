//! One run of an eval: each case several times against the real `claude`, then a summary.

use crate::{
    limits,
    suite::{self, Case, Suite},
};
use anyhow::{Context as _, Result, bail};
use claude::{Launch, Unanswered};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const RESULTS: &str = "results.jsonl";
const RUN: &str = "run.json";

pub struct Options {
    pub eval: String,
    pub samples: usize,
    pub model: Option<String>,
    /// Only these cases. Empty runs all of them.
    pub cases: Vec<String>,
    pub out: Option<PathBuf>,
    /// The folder of an earlier run.
    pub baseline: Option<PathBuf>,
}

/// One line of `results.jsonl`.
#[derive(Debug, Serialize, Deserialize)]
pub struct Sample {
    pub case: String,
    pub sample: usize,
    pub passed: bool,
    pub failed: Vec<String>,
    pub answer: String,
    pub seconds: f64,
}

/// What the run used. A rate compares only with a rate of the same model.
#[derive(Serialize, Deserialize)]
struct Run {
    eval: String,
    model: Option<String>,
    claude: Option<String>,
    samples: usize,
}

/// Runs the eval and prints each sample, then the summary. The answer is `true` if each case holds.
pub async fn run(options: Options) -> Result<bool> {
    let path = suite::folder().join(format!("{}.toml", options.eval));
    if !path.is_file() {
        bail!("No eval has the name `{}`. `./dev eval` lists them.", options.eval);
    }
    let suite = Suite::read(&path)?;
    let cases = chosen(&suite, &options.cases)?;
    let baseline = options.baseline.as_deref().map(read_results).transpose()?;
    let (binary, version) = binary().await?;
    let out = options.out.unwrap_or_else(|| default_out(&options.eval));
    fs::create_dir_all(&out).with_context(|| format!("cannot make {}", out.display()))?;
    let run =
        Run { eval: options.eval.clone(), model: options.model.clone(), claude: version, samples: options.samples };
    fs::write(out.join(RUN), serde_json::to_string_pretty(&run)?)?;
    let scratch = tempfile::tempdir()?;
    let mut file = fs::File::create(out.join(RESULTS))?;
    let mut samples = Vec::new();
    for case in cases {
        let text = suite.render(case)?;
        for sample in 1..=options.samples {
            let launch =
                Launch { model: options.model.clone(), ..Launch::text_only(binary.clone(), scratch.path().to_owned()) };
            let start = Instant::now();
            let answer = claude::ask(launch, &text, limits::ANSWER_WAIT).await;
            let seconds = start.elapsed().as_secs_f64();
            let (answer, failed) = match answer {
                Ok(answer) => {
                    let failed = suite.checks(case).filter_map(|check| check.failure(&answer)).collect();
                    (answer, failed)
                }
                Err(error @ (Unanswered::Start(_) | Unanswered::Send(_))) => {
                    bail!("Claude Code did not start: {error}")
                }
                Err(error) => (String::new(), vec![format!("no answer: {error}")]),
            };
            let result = Sample { case: case.id.clone(), sample, passed: failed.is_empty(), failed, answer, seconds };
            writeln!(file, "{}", serde_json::to_string(&result)?)?;
            println!("{}", progress(&result, options.samples));
            samples.push(result);
        }
    }
    println!("\n{}", summary(&samples, baseline.as_deref()));
    if let Some(note) = options.baseline.as_deref().and_then(|folder| other_model(folder, &run)) {
        println!("{note}");
    }
    println!("{}", out.display());
    Ok(tally(&samples).iter().all(|row| holds(row.passed, row.samples)))
}

fn chosen<'a>(suite: &'a Suite, ids: &[String]) -> Result<Vec<&'a Case>> {
    if let Some(unknown) = ids.iter().find(|id| !suite.cases.iter().any(|case| case.id == **id)) {
        let known: Vec<&str> = suite.cases.iter().map(|case| case.id.as_str()).collect();
        bail!("No case has the id `{unknown}`. The cases: {}", known.join(", "));
    }
    Ok(suite.cases.iter().filter(|case| ids.is_empty() || ids.contains(&case.id)).collect())
}

async fn binary() -> Result<(PathBuf, Option<String>)> {
    let health = claude::find_binary(None).await;
    match health.path {
        Some(path) if health.ok => Ok((path, health.version)),
        Some(_) => {
            let version = health.version.unwrap_or_default();
            bail!("Claude Code {version} is too old. Install {} or later.", health.wanted)
        }
        None => bail!("Claude Code is not installed."),
    }
}

fn default_out(eval: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap_or(Path::new("."));
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    root.join("target").join("evals").join(format!("{eval}-{now}"))
}

fn read_results(folder: &Path) -> Result<Vec<Sample>> {
    let path = folder.join(RESULTS);
    let text = fs::read_to_string(&path).with_context(|| format!("cannot read the baseline {}", path.display()))?;
    let lines = text.lines().filter(|line| !line.trim().is_empty());
    lines
        .map(|line| serde_json::from_str(line).with_context(|| format!("{} is not a result", path.display())))
        .collect()
}

fn other_model(folder: &Path, run: &Run) -> Option<String> {
    let earlier: Run = serde_json::from_str(&fs::read_to_string(folder.join(RUN)).ok()?).ok()?;
    let name = |model: &Option<String>| model.clone().unwrap_or_else(|| "the default".into());
    (earlier.model != run.model).then(|| {
        format!(
            "The baseline ran on {} and this run on {}. The rates do not compare.",
            name(&earlier.model),
            name(&run.model)
        )
    })
}

/// A case fails when half of its samples or more fail.
fn holds(passed: usize, samples: usize) -> bool {
    2 * passed > samples
}

struct Row {
    case: String,
    passed: usize,
    samples: usize,
}

/// One row for each case, in the order of the run.
fn tally(samples: &[Sample]) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for sample in samples {
        if !rows.iter().any(|row| row.case == sample.case) {
            rows.push(Row { case: sample.case.clone(), passed: 0, samples: 0 });
        }
        if let Some(row) = rows.iter_mut().find(|row| row.case == sample.case) {
            row.samples += 1;
            row.passed += usize::from(sample.passed);
        }
    }
    rows
}

fn progress(sample: &Sample, samples: usize) -> String {
    let verdict = if sample.passed { "pass" } else { "FAIL" };
    let failed = if sample.failed.is_empty() { String::new() } else { format!("  {}", sample.failed.join(", ")) };
    format!("{} {}/{samples}  {verdict}  {:.1} s{failed}", sample.case, sample.sample, sample.seconds)
}

fn summary(samples: &[Sample], baseline: Option<&[Sample]>) -> String {
    let rows = tally(samples);
    let earlier = baseline.map(tally).unwrap_or_default();
    let width = rows.iter().map(|row| row.case.len()).chain([4]).max().unwrap_or(4);
    let mut lines = vec![format!("{:width$}  passed  verdict  baseline", "case")];
    for row in &rows {
        let verdict = if holds(row.passed, row.samples) { "pass" } else { "FAIL" };
        let before = earlier.iter().find(|old| old.case == row.case);
        let before = before.map_or_else(|| "-".to_owned(), |old| format!("{}/{}", old.passed, old.samples));
        let rate = format!("{}/{}", row.passed, row.samples);
        lines.push(format!("{:width$}  {rate:6}  {verdict:7}  {before}", row.case));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(case: &str, passed: bool) -> Sample {
        let failed = if passed { vec![] } else { vec!["max_words: 9 > 5".into()] };
        Sample { case: case.into(), sample: 1, passed, failed, answer: "a".into(), seconds: 2.04 }
    }

    #[test]
    fn a_case_holds_when_more_than_half_of_its_samples_pass() {
        assert!(holds(2, 3) && holds(1, 1) && holds(2, 2));
        assert!(!holds(1, 2), "half fails");
        assert!(!holds(1, 3) && !holds(0, 1));
    }

    #[test]
    fn the_summary_has_one_row_for_each_case_and_the_rate_of_the_baseline() {
        let now = [sample("long", true), sample("long", false), sample("long", true), sample("short", false)];
        let before = [sample("long", false), sample("gone", true)];
        let text = summary(&now, Some(&before));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines,
            ["case   passed  verdict  baseline", "long   2/3     pass     0/1", "short  0/1     FAIL     -"]
        );
    }

    #[test]
    fn a_progress_line_names_the_failed_checks() {
        assert_eq!(progress(&sample("long", true), 3), "long 1/3  pass  2.0 s");
        assert_eq!(progress(&sample("long", false), 3), "long 1/3  FAIL  2.0 s  max_words: 9 > 5");
    }

    #[test]
    fn a_baseline_is_the_results_of_an_earlier_run() {
        let folder = tempfile::tempdir().unwrap();
        let lines = [sample("long", true), sample("long", false)].map(|s| serde_json::to_string(&s).unwrap());
        fs::write(folder.path().join(RESULTS), lines.join("\n") + "\n").unwrap();
        let read = read_results(folder.path()).unwrap();
        assert_eq!(read.len(), 2);
        assert!(read[0].passed && !read[1].passed);
        let run =
            |model: Option<&str>| Run { eval: "e".into(), model: model.map(str::to_owned), claude: None, samples: 1 };
        fs::write(folder.path().join(RUN), serde_json::to_string(&run(Some("opus"))).unwrap()).unwrap();
        assert!(other_model(folder.path(), &run(Some("opus"))).is_none());
        assert!(other_model(folder.path(), &run(None)).unwrap().contains("opus and this run on the default"));
    }
}
