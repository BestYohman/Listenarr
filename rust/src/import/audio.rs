//! What is in a sound file: how long it is, how good it is, and what its tags say.

use std::path::Path;

use lofty::{
    config::{ParseOptions, ParsingMode},
    file::{AudioFile, FileType, TaggedFile, TaggedFileExt},
    probe::Probe,
    tag::{ItemKey, Tag},
};

use crate::{files::Sound, paths::extension};

const AUDIO: [&str; 14] = [
    "m4b", "mp3", "flac", "ogg", "opus", "m4a", "aac", "wav", "wv", "wma", "ape", "alac", "aif",
    "aiff",
];

pub fn is_audio(path: &Path) -> bool {
    AUDIO.contains(&extension(path).as_str())
}

#[derive(Clone, Debug, Default)]
pub struct Media {
    pub size: u64,
    pub sound: Sound,
    pub title: Option<String>,
    pub album: Option<String>,
    pub author: Option<String>,
    pub narrator: Option<String>,
    pub asin: Option<String>,
    pub track: Option<u32>,
    pub tracks: Option<u32>,
    pub disc: Option<u32>,
}

impl Media {
    pub fn seconds(&self) -> Option<f64> {
        self.sound.seconds.filter(|seconds| *seconds > 0.0)
    }

    pub fn audio(&self) -> crate::quality::Audio {
        crate::quality::Audio {
            codec: self.sound.codec.clone(),
            container: self.sound.container.clone(),
            format: self.sound.format.clone(),
            bitrate: self.sound.bitrate,
            path: None,
        }
    }
}

fn codec(file: &TaggedFile, path: &Path) -> Option<String> {
    Some(
        match file.file_type() {
            FileType::Aac => "aac",
            FileType::Aiff | FileType::Wav => "pcm_s16le",
            FileType::Ape => "ape",
            FileType::Flac => "flac",
            FileType::Mpeg => "mp3",
            FileType::Opus => "opus",
            FileType::Vorbis => "vorbis",
            FileType::WavPack => "wavpack",
            FileType::Mp4 => return mp4_codec(path),
            _ => return None,
        }
        .to_owned(),
    )
}

fn mp4_codec(path: &Path) -> Option<String> {
    use lofty::mp4::{Mp4Codec, Mp4File};
    let mut file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let options = ParseOptions::new()
        .read_tags(false)
        .parsing_mode(ParsingMode::Relaxed);
    let known = Mp4File::read_from(&mut file, options).ok()?;
    Some(
        match known.properties().codec() {
            Mp4Codec::AAC => "aac",
            Mp4Codec::ALAC => "alac",
            Mp4Codec::MP3 => "mp3",
            Mp4Codec::FLAC => "flac",
            _ => return None,
        }
        .to_owned(),
    )
}

fn words(tag: &Tag, keys: &[ItemKey]) -> Option<String> {
    keys.iter()
        .filter_map(|key| tag.get_string(*key))
        .map(str::trim)
        .find(|text| !text.is_empty())
        .map(str::to_owned)
}

/// Reads a file, or nothing when it is no sound that can be read. It is not sent through any other program.
pub fn read(path: &Path) -> Option<Media> {
    let size = std::fs::metadata(path).ok()?.len();
    let options = ParseOptions::new()
        .read_cover_art(false)
        .parsing_mode(ParsingMode::Relaxed);
    let file = Probe::open(path)
        .ok()?
        .options(options)
        .guess_file_type()
        .ok()?
        .read()
        .ok()?;
    let properties = file.properties();
    let name = extension(path).to_uppercase();
    let seconds = properties.duration().as_secs_f64();
    let bitrate = properties
        .audio_bitrate()
        .or_else(|| properties.overall_bitrate())
        .map(i64::from)
        .filter(|kbps| *kbps > 0);
    let mut media = Media {
        size,
        sound: Sound {
            seconds: Some(seconds).filter(|seconds| *seconds > 0.0),
            format: Some(name.clone()),
            container: Some(name),
            codec: codec(&file, path),
            bitrate: bitrate
                .map(|kbps| kbps * 1000)
                .or_else(|| measure(size, seconds)),
            sample_rate: properties.sample_rate().map(i64::from),
            channels: properties.channels().map(i64::from),
        },
        ..Media::default()
    };
    if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
        let number =
            |key| words(tag, &[key]).and_then(|text| text.split('/').next()?.trim().parse().ok());
        media.title = words(tag, &[ItemKey::TrackTitle]);
        media.album = words(tag, &[ItemKey::AlbumTitle]);
        media.author = words(tag, &[ItemKey::AlbumArtist, ItemKey::TrackArtist]);
        // Audiobooks have the reader where songs have the composer.
        media.narrator = words(tag, &[ItemKey::Composer]);
        media.track = number(ItemKey::TrackNumber);
        media.tracks = number(ItemKey::TrackTotal);
        media.disc = number(ItemKey::DiscNumber);
    }
    Some(media)
}

#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn measure(size: u64, seconds: f64) -> Option<i64> {
    (seconds > 1.0).then_some((size as f64 * 8.0 / seconds) as i64)
}

/// The same off the threads that answer requests, as a large file takes a moment.
pub async fn read_all(paths: &[std::path::PathBuf]) -> Vec<Option<Media>> {
    let paths = paths.to_vec();
    tokio::task::spawn_blocking(move || paths.iter().map(|path| read(path)).collect())
        .await
        .unwrap_or_default()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A WAV file with nothing to hear in it: 16 bits, one channel.
    pub fn wav(seconds: u32, rate: u32) -> Vec<u8> {
        let data = seconds * rate * 2;
        let mut file = Vec::new();
        file.extend(b"RIFF");
        file.extend((36 + data).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16u32.to_le_bytes());
        file.extend([1, 0, 1, 0]);
        file.extend(rate.to_le_bytes());
        file.extend((rate * 2).to_le_bytes());
        file.extend([2, 0, 16, 0]);
        file.extend(b"data");
        file.extend(data.to_le_bytes());
        file.resize(file.len() + data as usize, 0);
        file
    }

    /// An MP3 file made of silent frames: 128 kbps at 44100, so 26 ms and 417 bytes for each.
    pub fn mp3(seconds: u32) -> Vec<u8> {
        let mut frame = vec![0xFF, 0xFB, 0x90, 0xC4];
        frame.resize(417, 0);
        frame.repeat((f64::from(seconds) / 0.026_122).ceil() as usize)
    }

    #[test]
    fn reads_sound() {
        let folder = std::env::temp_dir().join(format!("sound-{}", crate::settings::new_id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.wav"), wav(3, 8000)).unwrap();
        std::fs::write(folder.join("b.mp3"), mp3(10)).unwrap();
        std::fs::write(folder.join("c.mp3"), b"no sound at all").unwrap();
        let wav = read(&folder.join("a.wav")).unwrap();
        assert!((wav.seconds().unwrap() - 3.0).abs() < 0.1, "{wav:?}");
        let mp3 = read(&folder.join("b.mp3")).unwrap();
        assert_eq!(
            (mp3.sound.codec.as_deref(), mp3.sound.bitrate),
            (Some("mp3"), Some(128_000))
        );
        assert!((mp3.seconds().unwrap() - 10.0).abs() < 0.2);
        assert!(read(&folder.join("c.mp3")).is_none_or(|media| media.seconds().is_none()));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
