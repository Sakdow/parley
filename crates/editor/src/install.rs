use crate::{Toolbox, limits, process};
use anyhow::{Context, Result, bail};
use std::fs;

/// How to get a program that is missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Install {
    pub tool: String,
    /// The program and its arguments, to show before the user agrees.
    pub command: Vec<String>,
    /// The approximate size on the disk.
    pub megabytes: u32,
    /// `true` if the command writes only in the private folder. If not, the user runs the command.
    pub private: bool,
}

impl Install {
    pub(crate) fn new(tool: &str, megabytes: u32, private: bool, command: &[&str]) -> Self {
        Self { tool: tool.into(), command: command.iter().map(|part| part.to_string()).collect(), megabytes, private }
    }

    pub(crate) fn npm(tools: &Toolbox, tool: &str, megabytes: u32, packages: &[&str]) -> Self {
        let folder = tools.private().to_string_lossy();
        let mut command = vec!["npm", "install", "--prefix", &folder, "--no-audit", "--no-fund", "--ignore-scripts"];
        command.extend(packages);
        Self::new(tool, megabytes, true, &command)
    }

    /// Runs the command. Call it only after the user agreed.
    #[tracing::instrument(skip_all, fields(tool = %self.tool))]
    pub async fn run(&self, tools: &Toolbox) -> Result<()> {
        let line = self.command.join(" ");
        if !self.private {
            bail!("The app does not install {} by itself. Run `{line}` in a terminal.", self.tool);
        }
        fs::create_dir_all(tools.private()).context("The private folder of the tools is not writable.")?;
        let Some((program, arguments)) = self.command.split_first() else { bail!("The install command is empty.") };
        let Some(program) = tools.on_path(program) else {
            bail!("`{program}` is not installed, so {} cannot be installed. Install `{program}` first.", self.tool);
        };
        let mut command = tools.command(program, tools.private());
        command.args(arguments);
        let output = process::run(command, None, limits::INSTALL).await?;
        if !output.ok() {
            bail!("`{line}` failed. {}", output.complaint());
        }
        Ok(())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::toolbox::write_program;

    #[tokio::test]
    async fn runs_only_a_private_install() {
        let folder = tempfile::tempdir().unwrap();
        let private = folder.path().join("private");
        write_program(&folder.path().join("bin/npm"), "echo \"$@\" > done");
        let tools = Toolbox::with_path(&private, folder.path().join("bin"));
        Install::npm(&tools, "server", 1, &["a@1"]).run(&tools).await.unwrap();
        let arguments = fs::read_to_string(private.join("done")).unwrap();
        assert!(
            arguments.starts_with(&format!("install --prefix {}", private.display())) && arguments.ends_with("a@1\n")
        );

        let error = Install::new("gadget", 1, false, &["npm", "x"]).run(&tools).await.unwrap_err();
        assert!(error.to_string().contains("Run `npm x` in a terminal"));
    }

    #[tokio::test]
    async fn says_why_an_install_failed() {
        let folder = tempfile::tempdir().unwrap();
        write_program(&folder.path().join("bin/npm"), "echo no network >&2; exit 1");
        let tools = Toolbox::with_path(folder.path().join("private"), folder.path().join("bin"));
        let error = Install::npm(&tools, "server", 1, &["a"]).run(&tools).await.unwrap_err();
        assert!(error.to_string().contains("no network"));
        let error = Install::new("x", 1, true, &["pip"]).run(&tools).await.unwrap_err();
        assert!(error.to_string().contains("Install `pip` first"));
    }
}
