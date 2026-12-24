//! Screen pictures and recordings that the window made itself. They arrive in pieces, wait in the working
//! folder of this run and are saved like every other result. The window never says where they are kept.
use crate::{store::missing, Broker, Visit};
use ff_core::{recipe::Conflict, FfError, Result};
use ff_export::{publish, Outcome};
use serde::Deserialize;
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

/// Largest piece taken at once, so that neither side holds much of a recording.
const PIECE: usize = 8 << 20;
const PICTURE: u64 = 256 << 20;
const RECORDING: u64 = 4 << 30;
/// Disk space that a recording never uses up.
const SPARE: u64 = 200 << 20;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Made {
    Png,
    Webm,
    Mp4,
}
impl Made {
    const ALL: [Self; 3] = [Self::Png, Self::Webm, Self::Mp4];
    fn name(self) -> &'static str {
        match self {
            Self::Png => "Screen picture.png",
            Self::Webm => "Screen recording.webm",
            Self::Mp4 => "Screen recording.mp4",
        }
    }
    fn most(self) -> u64 {
        match self {
            Self::Png => PICTURE,
            Self::Webm | Self::Mp4 => RECORDING,
        }
    }
    /// Whether these are the first bytes of such a file.
    fn begins(self, b: &[u8]) -> bool {
        match self {
            Self::Png => b.starts_with(b"\x89PNG\r\n\x1a\n"),
            Self::Webm => b.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]),
            Self::Mp4 => b.get(4..8) == Some(b"ftyp"),
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "step", rename_all = "lowercase", deny_unknown_fields)]
enum Step {
    Start {
        made: Made,
    },
    /// The bytes come beside the request. `at` is how much arrived before them.
    Piece {
        take: String,
        at: u64,
    },
    Keep {
        take: String,
    },
    Save {
        take: String,
    },
    Drop {
        take: String,
    },
}

impl Broker {
    fn take_folder(&self, take: &str) -> Result<PathBuf> {
        if take.len() != 32 || !take.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(missing("recording"));
        }
        Ok(self.scratch.join(format!("take-{take}")))
    }
    fn taken_file(&self, take: &str) -> Result<(PathBuf, Made)> {
        let folder = self.take_folder(take)?;
        Made::ALL
            .into_iter()
            .map(|m| (folder.join(m.name()), m))
            .find(|(p, _)| p.is_file())
            .ok_or_else(|| missing("recording"))
    }
    /// Only a whole file of the kind that was announced is opened or saved.
    fn whole(path: &Path, made: Made) -> Result<()> {
        let mut head = [0; 8];
        fs::File::open(path)?
            .read_exact(&mut head)
            .map_err(|_| FfError::damaged("nothing usable was recorded"))?;
        if !made.begins(&head) {
            return Err(FfError::damaged("nothing usable was recorded"));
        }
        Ok(())
    }

    /// One step of receiving something the window made. `ask` is JSON; `bytes` belong to a piece.
    pub fn take(&self, ask: &str, bytes: &[u8]) -> Result<serde_json::Value> {
        let step: Step = serde_json::from_str(ask).map_err(|_| FfError::invalid("request"))?;
        match step {
            Step::Start { made } => {
                let take = ff_jobs::id();
                let folder = self.take_folder(&take)?;
                fs::create_dir(&folder)?;
                fs::File::create_new(folder.join(made.name()))?;
                Ok(serde_json::json!({ "take": take, "most": made.most() }))
            }
            Step::Piece { take, at } => {
                let (path, made) = self.taken_file(&take)?;
                let mut file = OpenOptions::new().append(true).open(&path)?;
                let have = file.metadata()?.len();
                if at != have {
                    return Err(FfError::invalid("a piece arrived out of order"));
                }
                let all = have + bytes.len() as u64;
                if bytes.len() > PIECE || all > made.most() {
                    return Err(FfError::invalid("the size limit was reached"));
                }
                if ff_export::disk::free(&self.scratch).is_some_and(|free| free < bytes.len() as u64 + SPARE) {
                    return Err(FfError::DiskFull);
                }
                if let Err(e) = file.write_all(bytes) {
                    // What was complete before stays usable.
                    let _ = file.set_len(have);
                    return Err(e.into());
                }
                Ok(all.into())
            }
            Step::Keep { take } => {
                let (path, made) = self.taken_file(&take)?;
                Self::whole(&path, made)?;
                serde_json::to_value(self.add(vec![path]).pop()).map_err(|_| FfError::invalid("reply"))
            }
            Step::Save { take } => {
                let (path, made) = self.taken_file(&take)?;
                Self::whole(&path, made)?;
                let Some(to) = self.shell.pick_save(made.name()) else {
                    return Ok(serde_json::Value::Null);
                };
                let folder = to.parent().ok_or_else(|| missing("destination"))?;
                let name = to.file_name().ok_or_else(|| missing("destination"))?.to_string_lossy();
                // The dialog has asked before anything is replaced.
                let Outcome::Saved(saved) = publish(&path, folder, &name, Conflict::Replace, &[])? else {
                    return Err(FfError::DestinationExists);
                };
                self.history.add(std::slice::from_ref(&saved), Visit::Saved);
                serde_json::to_value(self.add(vec![saved]).pop()).map_err(|_| FfError::invalid("reply"))
            }
            Step::Drop { take } => {
                let folder = self.take_folder(&take)?;
                if folder.exists() {
                    fs::remove_dir_all(folder)?;
                }
                Ok(serde_json::Value::Null)
            }
        }
    }
}
