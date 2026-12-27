//! Fonds d'écran : reconnaissance des formats, et conversion des vidéos H.264.
//!
//! Le Chromium de CEF ne lit pas le H.264. Une vidéo refusée est donc décodée ici image par image ;
//! la page Réglages encode chaque image en VP9 (WebCodecs) et rend les blocs, rangés ici dans un WebM.

use openh264::{
    decoder::{DecodeOptions, DecodedYUV, Decoder, Flush},
    formats::YUVSource,
};
use re_mp4::{Mp4, Sample, StsdBoxContent, TrackKind};
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};

/// Type MIME d'après les premiers octets : l'extension du fichier peut mentir.
pub fn mime(head: &[u8]) -> Option<&'static str> {
    let brand = head.get(8..12).unwrap_or_default();
    Some(match head {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', ..] if brand == b"WEBP" => "image/webp",
        [0x1A, 0x45, 0xDF, 0xA3, ..] => "video/webm",
        _ if head.get(4..8) == Some(b"ftyp") && (brand == b"avif" || brand == b"avis") => "image/avif",
        // Les vieux .mov commencent parfois sans « ftyp ».
        _ if [&b"ftyp"[..], b"moov", b"wide", b"mdat"].contains(&head.get(4..8).unwrap_or_default()) => "video/mp4",
        _ => return None,
    })
}

pub fn file_mime(path: &Path) -> Option<&'static str> {
    let mut head = Vec::new();
    File::open(path).ok()?.take(16).read_to_end(&mut head).ok()?;
    mime(&head)
}

/// Sons que Chromium lit sans codec breveté.
pub fn sound_mime(head: &[u8]) -> Option<&'static str> {
    Some(match head {
        [b'I', b'D', b'3', ..] | [0xFF, 0xE2..=0xFF, ..] => "audio/mpeg",
        [b'O', b'g', b'g', b'S', ..] => "audio/ogg",
        [b'f', b'L', b'a', b'C', ..] => "audio/flac",
        [b'R', b'I', b'F', b'F', ..] if head.get(8..12) == Some(b"WAVE") => "audio/wav",
        _ => return None,
    })
}

pub fn file_sound_mime(path: &Path) -> Option<&'static str> {
    let mut head = Vec::new();
    File::open(path).ok()?.take(16).read_to_end(&mut head).ok()?;
    sound_mime(&head)
}

// shortcut: la rotation notée dans le fichier est ignorée, à lire si des vidéos de téléphone arrivent couchées.

/// Image décodée, au format I420.
pub struct Image {
    pub width: usize,
    pub height: usize,
    /// Microsecondes.
    pub time: i64,
    pub data: Vec<u8>,
}

pub struct Film {
    file: File,
    decoder: Decoder,
    samples: VecDeque<Sample>,
    /// SPS et PPS, au format attendu par le décodeur.
    params: Vec<u8>,
    /// Taille du préfixe de longueur de chaque unité.
    prefix: usize,
    ready: VecDeque<Image>,
    /// Instants d'affichage triés : le décodeur rend les images dans cet ordre.
    times: VecDeque<i64>,
    pub total: usize,
}

const START: [u8; 4] = [0, 0, 0, 1];

impl Film {
    pub fn open(path: &Path) -> Result<Self, String> {
        let unreadable = |_| "Vidéo illisible : fichier abîmé ou format inconnu.".to_string();
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        let mp4 = Mp4::read(&mut file, size).map_err(|e| unreadable(e.to_string()))?;
        let track = mp4.tracks().values().find(|t| t.kind == Some(TrackKind::Video)).ok_or("Aucune vidéo dedans.")?;
        let config = match &track.trak(&mp4).mdia.minf.stbl.stsd.contents {
            StsdBoxContent::Avc1(avc) => avc.avcc.clone(),
            StsdBoxContent::Hev1(_) | StsdBoxContent::Hvc1(_) => {
                return Err("Vidéo HEVC (H.265), non prise en charge. Convertissez-la en MP4 H.264 ou en WebM.".into());
            }
            _ => return Err("Codec vidéo non pris en charge. Utilisez MP4 H.264 ou WebM.".into()),
        };
        let mut params = Vec::new();
        for unit in config.sequence_parameter_sets.iter().chain(&config.picture_parameter_sets) {
            params.extend(START);
            params.extend(&unit.bytes);
        }
        let scale = track.timescale.max(1) as i64;
        let mut times: Vec<i64> = track.samples.iter().map(|s| s.composition_timestamp * 1_000_000 / scale).collect();
        times.sort_unstable();
        let first = times.first().copied().ok_or("Vidéo vide.")?;
        Ok(Self {
            file,
            decoder: Decoder::new().map_err(|e| e.to_string())?,
            total: times.len(),
            times: times.into_iter().map(|t| t - first).collect(),
            samples: track.samples.iter().cloned().collect(),
            params,
            prefix: usize::from(config.length_size_minus_one & 3) + 1,
            ready: VecDeque::new(),
        })
    }

    /// Durée totale, en millisecondes : la dernière image dure autant que les autres en moyenne.
    pub fn duration(&self) -> f64 {
        let last = self.times.back().copied().unwrap_or(0) as f64 / 1000.0;
        last + last / (self.total.max(2) - 1) as f64
    }

    pub fn next(&mut self) -> Result<Option<Image>, String> {
        let broken =
            |_| "Décodage impossible : vidéo abîmée, ou variante H.264 rare (10 bits, 4:2:2, 4:4:4).".to_string();
        while self.ready.is_empty() {
            let Some(sample) = self.samples.pop_front() else {
                let rest: Vec<_> = self.decoder.flush_remaining().map_err(broken)?.iter().map(copy).collect();
                self.ready.extend(rest);
                break;
            };
            let mut raw = Vec::new();
            self.file.seek(SeekFrom::Start(sample.offset)).map_err(|e| e.to_string())?;
            (&mut self.file).take(sample.size).read_to_end(&mut raw).map_err(|e| e.to_string())?;
            let mut packet = if sample.is_sync { self.params.clone() } else { Vec::new() };
            let mut rest = &raw[..];
            while rest.len() > self.prefix {
                let (size, tail) = rest.split_at(self.prefix);
                let size = size.iter().fold(0usize, |n, b| n << 8 | usize::from(*b));
                let unit = tail.get(..size).ok_or("Vidéo tronquée.")?;
                packet.extend(START);
                packet.extend(unit);
                rest = &tail[size..];
            }
            let options = DecodeOptions::new().flush_after_decode(Flush::NoFlush);
            if let Some(image) = self.decoder.decode_with_options(&packet, options).map_err(broken)? {
                self.ready.push_back(copy(&image));
            }
        }
        Ok(self.ready.pop_front().map(|mut image| {
            image.time = self.times.pop_front().unwrap_or_default();
            image
        }))
    }
}

/// Retire la marge de fin de ligne : la page attend des plans jointifs.
fn copy(image: &DecodedYUV) -> Image {
    let (width, height) = image.dimensions();
    let (sy, su, sv) = image.strides();
    let mut data = Vec::with_capacity(width * height * 3 / 2);
    for (plane, stride, w, h) in
        [(image.y(), sy, width, height), (image.u(), su, width / 2, height / 2), (image.v(), sv, width / 2, height / 2)]
    {
        plane.chunks(stride).take(h).for_each(|line| data.extend(&line[..w]));
    }
    Image { width, height, time: 0, data }
}

/// WebM minimal : une piste VP9, un groupe par image clé.
pub struct Webm {
    file: File,
    group: Vec<u8>,
    start: i64,
}

fn element(id: &[u8], body: &[u8]) -> Vec<u8> {
    let size = (body.len() as u64 | 1 << 56).to_be_bytes();
    [id, &size, body].concat()
}

fn number(id: &[u8], value: u64) -> Vec<u8> {
    element(id, &value.to_be_bytes())
}

impl Webm {
    pub fn create(path: &Path, width: u64, height: u64, duration: f64) -> io::Result<Self> {
        let header = [
            number(&[0x42, 0x86], 1),
            number(&[0x42, 0xF7], 1),
            number(&[0x42, 0xF2], 4),
            number(&[0x42, 0xF3], 8),
            element(&[0x42, 0x82], b"webm"),
            number(&[0x42, 0x87], 2),
            number(&[0x42, 0x85], 2),
        ];
        let info = [
            number(&[0x2A, 0xD7, 0xB1], 1_000_000), // une unité = 1 ms
            element(&[0x44, 0x89], &duration.to_be_bytes()),
            element(&[0x4D, 0x80], b"Ferrox"),
            element(&[0x57, 0x41], b"Ferrox"),
        ];
        let video = [number(&[0xB0], width), number(&[0xBA], height)].concat();
        let track = [
            number(&[0xD7], 1),
            number(&[0x73, 0xC5], 1),
            number(&[0x83], 1),
            element(&[0x86], b"V_VP9"),
            element(&[0xE0], &video),
        ];
        let mut file = File::create(path)?;
        file.write_all(&element(&[0x1A, 0x45, 0xDF, 0xA3], &header.concat()))?;
        // Taille du segment laissée inconnue : l'écriture se fait d'une traite.
        file.write_all(&[0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF])?;
        file.write_all(&element(&[0x15, 0x49, 0xA9, 0x66], &info.concat()))?;
        file.write_all(&element(&[0x16, 0x54, 0xAE, 0x6B], &element(&[0xAE], &track.concat())))?;
        Ok(Self { file, group: Vec::new(), start: 0 })
    }

    pub fn block(&mut self, time: i64, key: bool, data: &[u8]) -> io::Result<()> {
        let time = time / 1000;
        // L'instant d'un bloc est relatif à son groupe, sur 16 bits signés.
        if key || time - self.start > 30_000 {
            self.finish()?;
            self.start = time;
            self.group = number(&[0xE7], time as u64);
        }
        let [a, b] = ((time - self.start) as i16).to_be_bytes();
        self.group.extend(element(&[0xA3], &[&[0x81, a, b, if key { 0x80 } else { 0 }], data].concat()));
        Ok(())
    }

    pub fn finish(&mut self) -> io::Result<()> {
        if self.group.is_empty() {
            return Ok(());
        }
        self.file.write_all(&element(&[0x1F, 0x43, 0xB6, 0x75], &std::mem::take(&mut self.group)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_are_recognised_by_content() {
        assert_eq!(mime(b"GIF89a"), Some("image/gif"));
        assert_eq!(mime(b"RIFF\0\0\0\0WEBPVP8X"), Some("image/webp"));
        assert_eq!(mime(b"\0\0\0\x20ftypisom"), Some("video/mp4"));
        assert_eq!(mime(b"\0\0\0\x20ftypavis"), Some("image/avif"));
        assert_eq!(mime(b"\x1A\x45\xDF\xA3"), Some("video/webm"));
        assert!(
            [&b""[..], b"GIF", b"<html><script>", b"RIFF\0\0\0\0WAVE", b"\0\0\0\x20f"]
                .iter()
                .all(|h| mime(h).is_none())
        );
    }

    /// tests/film.mp4 : H.264 High avec images B, 64×48, 20 images ; la luminosité croît d'une image à l'autre.
    #[test]
    fn h264_frames_come_out_in_display_order() {
        let mut film = Film::open(Path::new("tests/film.mp4")).unwrap();
        let (mut count, mut light, mut time) = (0, 0, -1);
        while let Some(image) = film.next().unwrap() {
            assert_eq!((image.width, image.height, image.data.len()), (64, 48, 64 * 48 * 3 / 2));
            let sum: u64 = image.data[..64 * 48].iter().map(|b| u64::from(*b)).sum();
            assert!(sum > light && image.time > time, "image {count}");
            (count, light, time) = (count + 1, sum, image.time);
        }
        assert_eq!((count, film.total), (20, 20));
        assert!(Film::open(Path::new("Cargo.toml")).is_err());
    }
}
