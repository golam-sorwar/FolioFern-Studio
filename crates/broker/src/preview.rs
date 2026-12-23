//! Bounded, seekable media responses. The webview supplies an opaque grant, never a path.
use crate::Broker;
use std::io::{Read, Seek, SeekFrom};

const CHUNK: u64 = 2 * 1024 * 1024;

fn span(range: Option<&str>, size: u64) -> Option<(u64, u64)> {
    let last = size.checked_sub(1)?;
    let Some(header) = range else {
        return Some((0, last.min(CHUNK - 1)));
    };
    let (a, b) = header.strip_prefix("bytes=")?.split_once('-')?;
    let start = if a.is_empty() {
        size.saturating_sub(b.parse().ok()?)
    } else {
        a.parse().ok()?
    };
    let end = if b.is_empty() || a.is_empty() {
        last
    } else {
        last.min(b.parse().ok()?)
    };
    (start <= end).then(|| (start, end.min(start.saturating_add(CHUNK - 1))))
}

type Piece = (u64, Option<(u64, u64)>, Vec<u8>);

/// Reads one stretch and nothing else, however long the file is.
fn piece(path: &std::path::Path, range: Option<&str>, head: bool) -> Option<Piece> {
    let mut file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let range = span(range, size);
    let mut data = Vec::new();
    if let Some((a, b)) = range.filter(|_| !head) {
        file.seek(SeekFrom::Start(a)).ok()?;
        data.resize((b - a + 1) as usize, 0);
        file.read_exact(&mut data).ok()?;
    }
    Some((size, range, data))
}

pub struct Preview {
    pub mime: &'static str,
    pub size: u64,
    pub range: Option<(u64, u64)>,
    pub data: Vec<u8>,
}
impl Broker {
    pub fn preview(&self, handle: &str, range: Option<&str>, head: bool) -> Option<Preview> {
        let (path, name) = self.media_grant(handle)?;
        let mime = match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "m4v" | "mp4" => "video/mp4",
            "mov" => "video/quicktime",
            "webm" => "video/webm",
            "mkv" | "mka" => "video/x-matroska",
            "mp3" => "audio/mpeg",
            "flac" => "audio/flac",
            "m4a" => "audio/mp4",
            "ogg" | "opus" | "oga" => "audio/ogg",
            "wav" => "audio/wav",
            "aif" | "aiff" => "audio/aiff",
            "3gp" => "video/3gpp",
            "aac" => "audio/aac",
            "gif" => "image/gif",
            "ogv" => "video/ogg",
            "avi" => "video/x-msvideo",
            "ts" | "m2ts" | "mts" => "video/mp2t",
            "mpg" | "mpeg" => "video/mpeg",
            _ => return None,
        };
        let (size, range, data) = piece(&path, range, head)?;
        Some(Preview {
            mime,
            size,
            range,
            data,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seeking_is_bounded() {
        assert_eq!(span(Some("bytes=10-"), u64::MAX), Some((10, CHUNK + 9)));
        assert_eq!(span(Some("bytes=-2"), 100), Some((98, 99)));
        assert_eq!(span(Some("bytes=50-500"), 100), Some((50, 99)));
        for bad in ["bytes=0-5,10-12", "bytes=100-", "bytes=8-5", "bytes=-0"] {
            assert_eq!(span(Some(bad), 100), None);
        }
        assert_eq!(span(None, 0), None);
    }

    #[test]
    fn the_end_of_a_very_large_file_is_reached_at_once() {
        use std::io::Write;
        // Takes no room on the disk, because the empty stretch isn't stored.
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let size = 6u64 << 30;
        file.as_file().set_len(size).unwrap();
        file.seek(SeekFrom::Start(size - 4)).unwrap();
        file.write_all(b"last").unwrap();
        let (all, range, data) = piece(file.path(), Some("bytes=-4"), false).unwrap();
        assert_eq!(
            (all, range, data.as_slice()),
            (size, Some((size - 4, size - 1)), &b"last"[..])
        );
        let from = format!("bytes={}-", 5u64 << 30);
        let (_, range, data) = piece(file.path(), Some(&from), false).unwrap();
        assert_eq!((range.unwrap().0, data.len() as u64), (5 << 30, CHUNK));
    }
}
