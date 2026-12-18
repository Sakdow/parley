use crate::{
    Repo,
    error::{Error, Result},
    run::{check_rev, lossy},
};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    process::{Child, ChildStdin, ChildStdout},
    sync::{Mutex, PoisonError},
};

/// The files of one commit. It keeps its `git` programs open, so a reader of many files does not start one for each.
///
/// Many threads can read at the same time. Each one uses a program of its own.
pub struct Objects {
    repo: Repo,
    rev: String,
    free: Mutex<Vec<Program>>,
}

struct Program {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Drop for Program {
    fn drop(&mut self) {
        // The end of the input ends the program.
        self.input = None;
        self.child.wait().ok();
    }
}

impl Repo {
    pub fn objects(&self, rev: &str) -> Result<Objects> {
        // A name such as `HEAD` can move during the reads.
        let commit = format!("{}^{{commit}}", check_rev(rev)?);
        let rev = self.read("rev-parse").args(["--verify", "--end-of-options"]).arg(commit).text()?;
        Ok(Objects { repo: self.clone(), rev: rev.trim().to_string(), free: Mutex::default() })
    }
}

impl Objects {
    pub fn files(&self) -> Result<Vec<String>> {
        self.repo.list_files(Some(&self.rev))
    }

    /// `None` if the commit does not have the file, or if the file has more than `limit` bytes.
    pub fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>> {
        if path.contains('\n') {
            return Ok(None);
        }
        let free = || self.free.lock().unwrap_or_else(PoisonError::into_inner);
        let program = free().pop();
        let mut program = match program {
            Some(program) => program,
            None => self.start()?,
        };
        // After an error, the output is at an unknown place, so the program is not used again.
        let content = program
            .read(&format!("{}:{path}", self.rev), limit)
            .map_err(Error::io("read an object of the repository"))?;
        free().push(program);
        Ok(content)
    }

    fn start(&self) -> Result<Program> {
        let mut child = self.repo.read("cat-file").arg("--batch").open()?;
        let (input, output) = (child.stdin.take(), child.stdout.take());
        match output {
            Some(output) => Ok(Program { child, input, output: BufReader::new(output) }),
            None => Err(Error::io("read an object of the repository")(io::Error::other("no output"))),
        }
    }
}

impl Program {
    fn read(&mut self, object: &str, limit: u64) -> io::Result<Option<Vec<u8>>> {
        let input = self.input.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
        input.write_all(format!("{object}\n").as_bytes())?;
        input.flush()?;
        let mut header = Vec::new();
        if self.output.read_until(b'\n', &mut header)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let header = lossy(header.trim_ascii_end());
        // These answers have no content after them.
        let empty = [" missing", " ambiguous", " submodule"].iter().any(|end| header.ends_with(end));
        let Some(rest) = header.rsplit_once(' ').filter(|_| !empty) else { return Ok(None) };
        let size: u64 = rest.1.parse().map_err(|_| io::Error::new(io::ErrorKind::InvalidData, header.clone()))?;
        let is_file = rest.0.ends_with(" blob");
        // A line feed follows the content.
        let mut content = (&mut self.output).take(size + 1);
        if !is_file || size > limit {
            io::copy(&mut content, &mut io::sink())?;
            return Ok(None);
        }
        let mut bytes = Vec::with_capacity(size as usize + 1);
        content.read_to_end(&mut bytes)?;
        bytes.pop();
        Ok(Some(bytes))
    }
}
