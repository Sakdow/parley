use std::{path::PathBuf, process::ExitCode};

/// `rules [file...]`: checks the repository, or only some files of it.
fn main() -> anyhow::Result<ExitCode> {
    let root = std::env::current_dir()?;
    let only: Vec<PathBuf> = std::env::args().skip(1).map(|arg| root.join(arg)).collect();
    let findings = rules::run(&root, &only)?;
    for finding in &findings {
        #[expect(clippy::print_stdout, reason = "the findings are the result of this program")]
        {
            println!("{finding}");
        }
    }
    Ok(if findings.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}
