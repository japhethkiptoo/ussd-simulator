use crate::log::{jsonl, transcript};
use crate::session::Session;
use anyhow::Result;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::PathBuf;

/// Owns all logging for one session.
/// Creates the log directory and delegates to the two renderers.
pub struct LogStore {
    /// Base directory e.g. "logs"
    dir: PathBuf,
}

impl LogStore {
    pub fn new(dir: &str) -> Result<Self> {
        let path = PathBuf::from(dir);
        fs::create_dir_all(&path)?;
        Ok(Self { dir: path })
    }

    /// Write both log files for a completed session.
    ///
    /// Produces:
    ///   logs/{session_key}.jsonl   — one JSON line per turn
    ///   logs/{session_key}.txt     — human-readable transcript
    pub fn write(&self, session: &Session) -> Result<LogPaths> {
        let jsonl_path = self.dir.join(format!("{}.jsonl", session.key));
        let txt_path = self.dir.join(format!("{}.txt", session.key));

        jsonl::render_into(&mut BufWriter::new(File::create(&jsonl_path)?), session)?;
        transcript::render_into(&mut BufWriter::new(File::create(&txt_path)?), session)?;

        Ok(LogPaths {
            jsonl: jsonl_path.to_string_lossy().to_string(),
            txt: txt_path.to_string_lossy().to_string(),
        })
    }
}

/// Paths of the files that were written.
#[derive(Debug)]
pub struct LogPaths {
    pub jsonl: String,
    pub txt: String,
}
