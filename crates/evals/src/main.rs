//! Sends the original texts of `prompts` to the real `claude` and scores the answers. The answer of a model changes
//! from run to run, so each case runs several times and a run compares with an earlier one. Each call costs, so the CI
//! runs only the tests of this crate.

mod check;
mod limits;
mod run;
mod suite;

use anyhow::{Context as _, Result, bail};
use std::{path::PathBuf, process::ExitCode};

const USAGE: &str = "./dev eval                   lists the evals
./dev eval <eval> [options]  runs one eval against the real Claude Code. Each call costs.

  --samples N      runs of each case, 3 by default. A case fails when half of its runs or more fail
  --model M        the model, the one of Claude Code by default
  --case a,b       only these cases
  --out DIR        the folder of the results, target/evals/<eval>-<time> by default
  --baseline DIR   the folder of an earlier run, to compare the rates";

enum Command {
    List,
    Help,
    Run(run::Options),
}

#[tokio::main]
async fn main() -> Result<ExitCode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse(&args)? {
        Command::List => list()?,
        Command::Help => println!("{USAGE}"),
        Command::Run(options) => {
            return Ok(if run::run(options).await? { ExitCode::SUCCESS } else { ExitCode::FAILURE });
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn parse(args: &[String]) -> Result<Command> {
    let mut args = args.iter();
    let Some(eval) = args.next() else { return Ok(Command::List) };
    if matches!(eval.as_str(), "-h" | "--help" | "help") {
        return Ok(Command::Help);
    }
    if eval.starts_with('-') {
        bail!("Give the name of an eval before `{eval}`.\n\n{USAGE}");
    }
    let mut options = run::Options {
        eval: eval.clone(),
        samples: limits::SAMPLES,
        model: None,
        cases: Vec::new(),
        out: None,
        baseline: None,
    };
    while let Some(flag) = args.next() {
        let value = args.next().with_context(|| format!("`{flag}` needs a value"));
        match flag.as_str() {
            "--samples" => {
                let value = value?;
                let samples = value.parse().ok().filter(|samples| *samples > 0);
                options.samples =
                    samples.with_context(|| format!("`--samples` takes a number above 0, not `{value}`"))?;
            }
            "--model" => options.model = Some(value?.clone()),
            "--case" => {
                let ids = value?.split(',').map(str::trim).filter(|id| !id.is_empty());
                options.cases = ids.map(str::to_owned).collect();
            }
            "--out" => options.out = Some(PathBuf::from(value?)),
            "--baseline" => options.baseline = Some(PathBuf::from(value?)),
            _ => bail!("`{flag}` is not an option.\n\n{USAGE}"),
        }
    }
    Ok(Command::Run(options))
}

fn list() -> Result<()> {
    let evals = suite::all()?;
    let width = evals.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
    for (name, path) in &evals {
        match suite::Suite::read(path) {
            Ok(suite) => {
                let count = suite.cases.len();
                println!("{name:width$}  {} ({count} cases of the text `{}`)", suite.measures.trim(), suite.prompt);
            }
            Err(error) => println!("{name:width$}  {error:#}"),
        }
    }
    println!("\n{USAGE}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<Command> {
        parse(&line.split_whitespace().map(str::to_owned).collect::<Vec<_>>())
    }

    fn options(line: &str) -> run::Options {
        match parsed(line).unwrap() {
            Command::Run(options) => options,
            Command::List | Command::Help => panic!("{line} runs no eval"),
        }
    }

    #[test]
    fn no_argument_lists_the_evals() {
        assert!(matches!(parsed("").unwrap(), Command::List));
        assert!(matches!(parsed("--help").unwrap(), Command::Help));
    }

    #[test]
    fn an_eval_takes_its_options_in_any_order() {
        let plain = options("shorten");
        assert_eq!(
            (plain.eval.as_str(), plain.samples, plain.out, plain.baseline),
            ("shorten", limits::SAMPLES, None, None)
        );
        assert!(plain.model.is_none() && plain.cases.is_empty());

        let all = options("shorten --case a,,b --model haiku --samples 5 --out o --baseline b");
        assert_eq!((all.samples, all.model.as_deref(), all.cases), (5, Some("haiku"), vec!["a".into(), "b".into()]));
        assert_eq!((all.out, all.baseline), (Some("o".into()), Some("b".into())));
    }

    #[test]
    fn a_wrong_option_is_an_error() {
        let fault = |line: &str| format!("{:#}", parsed(line).err().unwrap());
        assert!(fault("shorten --samples 0").contains("above 0"));
        assert!(fault("shorten --samples x").contains("not `x`"));
        assert!(fault("shorten --model").contains("`--model` needs a value"));
        assert!(fault("shorten --fast").contains("`--fast` is not an option"));
        assert!(fault("--samples 2").contains("name of an eval"));
    }
}
