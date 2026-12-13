// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Authority: Brief 029, front.image, The shapes / The decision this brief makes.
//! Host containers supply cooked data sectors; drive commands/timing stay in core.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use chd::metadata::{KnownMetadata, Metadata};
use opticaldiscs::bincue::{parse_cue_tracks, TrackType};
use opticaldiscs::sector_reader::{BinCueSectorReader, IsoSectorReader, SectorReader};

pub const SECTOR_BYTES: usize = 2048;
/// Host policy, not a hardware limit. A caller may choose another cache budget.
pub const DEFAULT_MEMORY_LIMIT: u64 = 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Storage {
    Memory,
    File(Fallback),
}

/// Observable record of why the image remains backed by a read-only file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fallback {
    MemoryLimit,
    AddressSpace,
    Allocation,
}

enum Backing {
    Memory(Vec<u8>),
    // Authority: Brief 035, host.thread: move file-backed media with the worker.
    File(Box<dyn SectorReader + Send>),
}

/// A bounded stream of 2048-byte sectors, also usable by core::disc::Disc::load.
/// LBAs are relative to the first data track; audio is not converted to data.
pub struct Image {
    backing: Backing,
    storage: Storage,
    sectors: u64,
    position: u64,
}

impl Image {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        //! Authority: Brief 029, front.image, The decision this brief makes.
        Self::with_memory_limit(path, DEFAULT_MEMORY_LIMIT)
    }

    pub fn with_memory_limit(path: impl AsRef<Path>, memory_limit: u64) -> io::Result<Self> {
        //! Authority: Brief 029, front.image, The shapes / The decision this brief makes.
        let (reader, sectors) = open_reader(path.as_ref())?;
        let bytes = sectors
            .checked_mul(SECTOR_BYTES as u64)
            .ok_or_else(|| invalid("image byte length overflows"))?;
        if sectors == 0 {
            return Err(invalid("empty data track"));
        }
        // Corpus gives no host allocation policy. Bound resident data to the
        // caller's budget and reserve fallibly before touching the whole image.
        let mut data = Vec::new();
        let fallback = if bytes > memory_limit {
            Some(Fallback::MemoryLimit)
        } else if let Ok(size) = usize::try_from(bytes) {
            if data.try_reserve_exact(size).is_err() {
                Some(Fallback::Allocation)
            } else {
                None
            }
        } else {
            Some(Fallback::AddressSpace)
        };
        let (backing, storage) = if let Some(reason) = fallback {
            (Backing::File(reader), Storage::File(reason))
        } else {
            // Host policy, not corpus: the decode is split across cores, each
            // worker with its own reader over its own run of sectors, so a
            // compressed disc is resident in seconds rather than a minute.
            data.resize(bytes as usize, 0);
            let workers = std::thread::available_parallelism()
                .map_or(1, |count| count.get())
                .min(8) as u64;
            let run = sectors.div_ceil(workers);
            let path = path.as_ref();
            let mut first = Some(reader);
            std::thread::scope(|scope| {
                let handles: Vec<_> = data
                    .chunks_mut(run as usize * SECTOR_BYTES)
                    .enumerate()
                    .map(|(index, chunk)| {
                        let own = first.take();
                        scope.spawn(move || -> io::Result<()> {
                            let mut reader = match own {
                                Some(reader) => reader,
                                None => open_reader(path)?.0,
                            };
                            let base = index as u64 * run;
                            for (offset, output) in chunk
                                .as_chunks_mut::<SECTOR_BYTES>()
                                .0
                                .iter_mut()
                                .enumerate()
                            {
                                let sector = reader
                                    .read_sector(base + offset as u64)
                                    .map_err(decode_error)?;
                                if sector.len() != SECTOR_BYTES {
                                    return Err(invalid("decoder returned a non-2048-byte sector"));
                                }
                                output.copy_from_slice(&sector);
                            }
                            Ok(())
                        })
                    })
                    .collect();
                handles.into_iter().try_for_each(|handle| {
                    handle
                        .join()
                        .map_err(|_| invalid("disc decode worker failed"))?
                })
            })?;
            (Backing::Memory(data), Storage::Memory)
        };
        Ok(Self {
            backing,
            storage,
            sectors,
            position: 0,
        })
    }

    pub fn storage(&self) -> Storage {
        //! Authority: Brief 029, front.image, The decision this brief makes.
        self.storage
    }

    pub fn sector_count(&self) -> u64 {
        //! Authority: Brief 029, front.image, The shapes.
        self.sectors
    }

    /// Does not move the byte-stream cursor. Invalid LBAs leave output untouched.
    pub fn read_sector(&mut self, lba: u64, output: &mut [u8; SECTOR_BYTES]) -> io::Result<()> {
        //! Authority: Brief 029, front.image, What this is / The shapes.
        if lba >= self.sectors {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "LBA outside data track",
            ));
        }
        match &mut self.backing {
            Backing::Memory(data) => {
                let offset = lba as usize * SECTOR_BYTES;
                output.copy_from_slice(&data[offset..offset + SECTOR_BYTES]);
            }
            Backing::File(reader) => {
                let data = reader.read_sector(lba).map_err(decode_error)?;
                if data.len() != SECTOR_BYTES {
                    return Err(invalid("decoder returned a non-2048-byte sector"));
                }
                output.copy_from_slice(&data);
            }
        }
        Ok(())
    }
}

impl Read for Image {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        //! Authority: Brief 029, front.image, What this is; core/disc.rs, input contract.
        let available = (self.sectors * SECTOR_BYTES as u64).saturating_sub(self.position);
        let count = available.min(output.len() as u64) as usize;
        if let Backing::Memory(data) = &self.backing {
            if count != 0 {
                output[..count].copy_from_slice(&data[self.position as usize..][..count]);
                self.position += count as u64;
            }
            return Ok(count);
        }
        let mut copied = 0;
        while copied < count {
            let mut sector = [0; SECTOR_BYTES];
            if let Err(error) = self.read_sector(self.position / SECTOR_BYTES as u64, &mut sector) {
                return if copied == 0 { Err(error) } else { Ok(copied) };
            }
            let offset = (self.position % SECTOR_BYTES as u64) as usize;
            let bytes = (count - copied).min(SECTOR_BYTES - offset);
            output[copied..copied + bytes].copy_from_slice(&sector[offset..offset + bytes]);
            copied += bytes;
            self.position += bytes as u64;
        }
        Ok(copied)
    }
}

impl Seek for Image {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        //! Authority: Brief 029, front.image, What this is; core/disc.rs, input contract.
        let position = match from {
            SeekFrom::Start(position) => i128::from(position),
            SeekFrom::Current(delta) => i128::from(self.position) + i128::from(delta),
            SeekFrom::End(delta) => {
                i128::from(self.sectors * SECTOR_BYTES as u64) + i128::from(delta)
            }
        };
        self.position = u64::try_from(position)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid seek"))?;
        Ok(self.position)
    }
}

pub(crate) fn extension(path: &Path) -> String {
    //! Authority: Brief 029, front.image / front.playlist, The shapes.
    // Case-insensitive extensions are a host choice, not a hardware rule.
    path.extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn invalid(message: impl Into<String>) -> io::Error {
    //! Authority: Brief 029, front.image, Constraints (unspecified host errors).
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// A container that will not open is nearly always damaged media rather than
/// an unsupported shape, and "invalid data" does not tell an operator which.
/// The magic separates "this is not a disc image at all" from "this is a disc
/// image the reader could not finish", and the size makes a truncated
/// download self-evident.
fn media_error(path: &Path, error: impl std::fmt::Display) -> io::Error {
    const MAGIC: &[u8; 8] = b"MComprHD";
    let size = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    let mut head = [0u8; 8];
    let magic_ok = File::open(path)
        .and_then(|mut file| file.read_exact(&mut head))
        .is_ok()
        && &head == MAGIC;
    if magic_ok {
        invalid(format!(
            "{error}: the CHD header is intact but the body could not be read \u{2014} \
             the file is damaged or truncated ({size} bytes on disc)"
        ))
    } else {
        invalid(format!(
            "{error}: this file is not a CHD container \u{2014} it has no MComprHD \
             header, so it is corrupt or is not a disc image at all ({size} bytes on disc)"
        ))
    }
}

fn decode_error(error: impl std::fmt::Display) -> io::Error {
    //! Authority: Brief 029, front.image, The shapes.
    invalid(error.to_string())
}

fn open_reader(path: &Path) -> io::Result<(Box<dyn SectorReader + Send>, u64)> {
    //! Authority: Brief 029, front.image, The shapes.
    match extension(path).as_str() {
        "iso" => {
            let size = std::fs::metadata(path)?.len();
            let mut head = [0; 16];
            File::open(path)?.read_exact(&mut head)?;
            // Brief specifies plain ISO. Refuse raw .iso rather than silently
            // computing its bounds with a cooked-sector stride.
            if head[..12] == [0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0]
                || size % SECTOR_BYTES as u64 != 0
            {
                return Err(invalid("ISO must contain complete plain 2048-byte sectors"));
            }
            Ok((
                Box::new(IsoSectorReader::new(path).map_err(decode_error)?),
                size / SECTOR_BYTES as u64,
            ))
        }
        "cue" | "bin" => {
            // No corpus rule for choosing a CUE from a BIN: use its same-stem
            // .cue companion, and require the selected BIN to be referenced.
            let cue = if extension(path) == "bin" {
                path.with_extension("cue")
            } else {
                path.to_owned()
            };
            let tracks = parse_cue_tracks(&cue).map_err(decode_error)?;
            if extension(path) == "bin" {
                let selected = path.canonicalize()?;
                if !tracks
                    .iter()
                    .any(|t| t.bin_path.canonicalize().is_ok_and(|p| p == selected))
                {
                    return Err(invalid("CUE does not reference selected BIN"));
                }
            }
            let track = tracks
                .iter()
                .find(|t| t.is_data())
                .ok_or_else(|| invalid("CUE has no data track"))?;
            // Cooked output cannot faithfully represent Form 2 or audio. Do not
            // quietly truncate them to a 2048-byte sector.
            if track.track_type == TrackType::Mode2Form2 {
                return Err(invalid("Form 2 data is not a 2048-byte sector"));
            }
            let remaining = std::fs::metadata(&track.bin_path)?
                .len()
                .checked_sub(track.file_byte_offset)
                .ok_or_else(|| invalid("CUE track starts beyond BIN"))?;
            let sectors = if track.frame_count == 0 {
                if remaining % track.sector_size() != 0 {
                    return Err(invalid("partial BIN sector"));
                }
                remaining / track.sector_size()
            } else {
                if track.frame_count > remaining / track.sector_size() {
                    return Err(invalid("CUE track extends beyond BIN"));
                }
                track.frame_count
            };
            Ok((
                Box::new(BinCueSectorReader::open(track).map_err(decode_error)?),
                sectors,
            ))
        }
        "chd" => {
            let (reader, sectors) = ChdReader::open(path)?;
            Ok((Box::new(reader), sectors))
        }
        _ => Err(invalid("expected .chd, .iso, or .bin/.cue")),
    }
}

struct ChdReader {
    chd: chd::Chd<BufReader<File>>,
    start: u64,
    offset: usize,
    hunk: Vec<u8>,
    compressed: Vec<u8>,
    loaded: Option<u32>,
}

impl ChdReader {
    fn open(path: &Path) -> io::Result<(Self, u64)> {
        //! Authority: Brief 029, front.image, The shapes; chd 0.4.0, metadata and hunk APIs.
        let mut chd = chd::Chd::open(BufReader::new(File::open(path)?), None)
            .map_err(|error| media_error(path, error))?;
        // Only CD frames with subcode are mapped here, not hard-disk/DVD CHDs.
        if chd.header().unit_bytes() != 2448 || chd.header().hunk_size() == 0 {
            return Err(invalid("CHD must contain 2448-byte CD frames"));
        }
        let metadata: Vec<Metadata> = chd.metadata_refs().try_into().map_err(decode_error)?;
        let mut start = 0u64;
        let mut selected = None;
        let mut number = 0;
        for entry in metadata {
            if entry.metatag != KnownMetadata::CdRomTrack as u32
                && entry.metatag != KnownMetadata::CdRomTrack2 as u32
            {
                continue;
            }
            let text = std::str::from_utf8(&entry.value)
                .map_err(decode_error)?
                .trim_end_matches('\0');
            let field = |key: &str| text.split_whitespace().find_map(|s| s.strip_prefix(key));
            let integer = |key| {
                field(key)
                    .ok_or_else(|| invalid("incomplete CHD track metadata"))?
                    .parse::<u64>()
                    .map_err(decode_error)
            };
            number += 1;
            if integer("TRACK:")? != number {
                return Err(invalid("unordered CHD tracks"));
            }
            let frames = integer("FRAMES:")?;
            // Corpus does not define container gap mapping. Refuse nonzero
            // gaps until a container mapping requirement settles index policy.
            if field("PREGAP:").is_some() && integer("PREGAP:")? != 0
                || field("POSTGAP:").is_some() && integer("POSTGAP:")? != 0
                || frames == 0
            {
                return Err(invalid("empty CHD track or unsupported nonzero gap"));
            }
            let kind = field("TYPE:").ok_or_else(|| invalid("CHD track has no type"))?;
            if kind != "AUDIO" && selected.is_none() {
                let offset = match kind {
                    "MODE1" | "MODE2_FORM1" => 0,
                    "MODE1_RAW" => 16,
                    "MODE2_RAW" => 24,
                    _ => return Err(invalid("unsupported CHD data-track type")),
                };
                selected = Some((start, frames, offset));
            }
            // CHD CD tracks occupy multiples of four frames in the container;
            // padding is not part of the exposed data track.
            start = start
                .checked_add(
                    frames
                        .checked_add(3)
                        .ok_or_else(|| invalid("CHD frame overflow"))?
                        / 4
                        * 4,
                )
                .ok_or_else(|| invalid("CHD frame overflow"))?;
        }
        let (start, sectors, offset) =
            selected.ok_or_else(|| invalid("CHD has no supported CD track metadata"))?;
        if start
            .checked_add(sectors)
            .and_then(|n| n.checked_mul(2448))
            .is_none_or(|end| end > chd.header().logical_bytes())
        {
            return Err(invalid("CHD data track extends beyond logical data"));
        }
        let mut hunk = Vec::new();
        hunk.try_reserve_exact(chd.header().hunk_size() as usize)
            .map_err(decode_error)?;
        hunk.resize(chd.header().hunk_size() as usize, 0);
        Ok((
            Self {
                chd,
                start,
                offset,
                hunk,
                compressed: Vec::new(),
                loaded: None,
            },
            sectors,
        ))
    }
}

impl SectorReader for ChdReader {
    fn read_sector(&mut self, lba: u64) -> opticaldiscs::error::Result<Vec<u8>> {
        //! Authority: Brief 029, front.image, The shapes; chd 0.4.0, Chd::hunk / Hunk::read_hunk_in.
        let mut position = (self.start + lba) * 2448 + self.offset as u64;
        let mut data = vec![0; SECTOR_BYTES];
        let mut copied = 0;
        while copied < data.len() {
            let index = (position / self.hunk.len() as u64) as u32;
            if self.loaded != Some(index) {
                self.loaded = None;
                self.chd
                    .hunk(index)
                    .and_then(|mut h| h.read_hunk_in(&mut self.compressed, &mut self.hunk))
                    .map_err(|e| opticaldiscs::error::OpticaldiscsError::Io(decode_error(e)))?;
                self.loaded = Some(index);
            }
            let offset = (position % self.hunk.len() as u64) as usize;
            let count = (data.len() - copied).min(self.hunk.len() - offset);
            data[copied..copied + count].copy_from_slice(&self.hunk[offset..offset + count]);
            copied += count;
            position += count as u64;
        }
        Ok(data)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    //! Authority: Brief 029, front.image, The shapes / The decision this brief makes.
    //! Synthetic host containers only; no CPU, drive or filesystem implementation.

    use super::*;
    use chd::header::CodecType;
    use chd::write::{ChdWriteOptions, ChdWriter};
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    pub(crate) struct Directory(pub PathBuf);

    impl Directory {
        pub(crate) fn new() -> Self {
            //! Authority: Brief 029, front.image / front.playlist, unit-test requirement.
            static SERIAL: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "retro3do-images-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            //! Authority: Brief 029, front.image / front.playlist, unit-test requirement.
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn damaged_media_says_which_kind_of_damage_it_is() {
        //! An operator cannot act on "invalid data". The two real failures in
        //! the held library are a file that is not a container at all and a
        //! container truncated by a bad download; they must read differently.
        let dir = Directory::new();

        let not_a_container = dir.0.join("not-a-chd.chd");
        std::fs::write(
            &not_a_container,
            [0x85, 0x88, 0xbc, 0x19, 0x17, 0x80, 0x63, 0xa7],
        )
        .unwrap();
        let message = match Image::open(&not_a_container) {
            Err(error) => error.to_string(),
            Ok(_) => panic!("a headerless file must not open as a disc image"),
        };
        assert!(
            message.contains("not a CHD container") && message.contains("MComprHD"),
            "a headerless file must be named as such: {message}"
        );
        assert!(
            message.contains('8'),
            "the size on disc is reported: {message}"
        );

        // A real header followed by nothing: the body cannot be read.
        let truncated = dir.0.join("truncated.chd");
        let good = dir.0.join("good.chd");
        compressed_cd(&good, &[0u8; SECTOR_BYTES], "MODE1", 16);
        let whole = std::fs::read(&good).unwrap();
        std::fs::write(&truncated, &whole[..whole.len() / 8]).unwrap();
        let message = match Image::open(&truncated) {
            Err(error) => error.to_string(),
            Ok(_) => panic!("a truncated container must not open as a disc image"),
        };
        assert!(
            message.contains("damaged or truncated") && message.contains("header is intact"),
            "a truncated container must be named as such: {message}"
        );
    }

    fn compressed_cd(path: &Path, data: &[u8], kind: &str, offset: usize) {
        //! Authority: Brief 029, front.image, The shapes; chd 0.4.0, writer API.
        let options = ChdWriteOptions::new(2 * 2448, 2448).compression(&[CodecType::HuffV5]);
        let mut writer = ChdWriter::new(File::create(path).unwrap(), options).unwrap();
        writer.add_metadata(KnownMetadata::CdRomTrack2, b"TRACK:1 TYPE:AUDIO SUBTYPE:NONE FRAMES:1 PREGAP:0 PGTYPE:AUDIO PGSUB:NONE POSTGAP:0\0".as_slice(), false).unwrap();
        writer.add_metadata(KnownMetadata::CdRomTrack2, format!("TRACK:2 TYPE:{kind} SUBTYPE:NONE FRAMES:3 PREGAP:0 PGTYPE:{kind} PGSUB:NONE POSTGAP:0\0").as_bytes(), false).unwrap();
        // First track occupies four frames; final frame is container padding.
        // Nonzero header/subcode/padding bytes catch an incorrect data window.
        let mut frames = vec![0xee; 8 * 2448];
        for (index, sector) in data.as_chunks::<SECTOR_BYTES>().0.iter().enumerate() {
            frames[(index + 4) * 2448 + offset..][..SECTOR_BYTES].copy_from_slice(sector);
        }
        writer.write_all(&frames).unwrap();
        writer.finish().unwrap();
    }

    #[test]
    fn opens_shapes_as_sectors_and_records_file_fallback() {
        //! Authority: Brief 029, front.image, The shapes / The decision this brief makes.
        let dir = Directory::new();
        let data: Vec<u8> = (0..3)
            .flat_map(|sector| (0..SECTOR_BYTES).map(move |byte| (sector * 71 + byte % 31) as u8))
            .collect();
        let iso = dir.0.join("plain.ISO");
        std::fs::write(&iso, &data).unwrap();
        let bin = dir.0.join("tracks.bin");
        let cue = dir.0.join("tracks.cue");
        let mut raw = vec![0xee; 5 * 2352];
        for (index, sector) in data.as_chunks::<SECTOR_BYTES>().0.iter().enumerate() {
            raw[(index + 1) * 2352 + 16..][..SECTOR_BYTES].copy_from_slice(sector);
        }
        std::fs::write(&bin, raw).unwrap();
        std::fs::write(&cue, "FILE \"tracks.bin\" BINARY\n TRACK 01 AUDIO\n INDEX 01 00:00:00\n TRACK 02 MODE1/2352\n INDEX 01 00:00:01\n TRACK 03 AUDIO\n INDEX 01 00:00:04\n").unwrap();
        let mut paths = vec![iso, bin, cue];
        for (kind, offset) in [
            ("MODE1", 0),
            ("MODE1_RAW", 16),
            ("MODE2_FORM1", 0),
            ("MODE2_RAW", 24),
        ] {
            let path = dir.0.join(format!("{kind}.chd"));
            compressed_cd(&path, &data, kind, offset);
            paths.push(path);
        }
        for path in paths {
            for limit in [DEFAULT_MEMORY_LIMIT, 0] {
                let mut image = Image::with_memory_limit(&path, limit).unwrap();
                assert_eq!(image.sector_count(), 3, "{}", path.display());
                assert_eq!(
                    image.storage(),
                    if limit == 0 {
                        Storage::File(Fallback::MemoryLimit)
                    } else {
                        Storage::Memory
                    }
                );
                let mut sector = [0; SECTOR_BYTES];
                for lba in [2, 0, 1, 2] {
                    image.read_sector(lba, &mut sector).unwrap();
                    assert_eq!(sector, data[lba as usize * SECTOR_BYTES..][..SECTOR_BYTES]);
                }
                sector.fill(0xab);
                assert_eq!(
                    image.read_sector(u64::MAX, &mut sector).unwrap_err().kind(),
                    io::ErrorKind::UnexpectedEof
                );
                assert_eq!(sector, [0xab; SECTOR_BYTES]);
                assert_eq!(image.stream_position().unwrap(), 0);
                image.seek(SeekFrom::Start(2040)).unwrap();
                let mut crossing = [0; 32];
                image.read_exact(&mut crossing).unwrap();
                assert_eq!(crossing, data[2040..2072]);
                image.seek(SeekFrom::End(-8)).unwrap();
                assert_eq!(image.read(&mut crossing).unwrap(), 8);
                assert_eq!(&crossing[..8], &data[data.len() - 8..]);
                assert_eq!(image.read(&mut crossing).unwrap(), 0);
                let position = image.stream_position().unwrap();
                assert!(image.seek(SeekFrom::Start(u64::MAX)).is_ok());
                assert_eq!(image.read(&mut crossing).unwrap(), 0);
                assert!(image.seek(SeekFrom::Current(1)).is_err());
                assert_eq!(image.stream_position().unwrap(), u64::MAX);
                image.seek(SeekFrom::Start(position)).unwrap();
            }
        }
        // Cached data survives loss of its source; the file path is truly read
        // on demand and reports truncation, rather than returning fabricated data.
        let path = dir.0.join("replace.iso");
        std::fs::write(&path, &data).unwrap();
        let mut cached = Image::open(&path).unwrap();
        let mut file = Image::with_memory_limit(&path, 0).unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(0)
            .unwrap();
        let mut sector = [0xab; SECTOR_BYTES];
        cached.read_sector(2, &mut sector).unwrap();
        assert_eq!(sector, data[2 * SECTOR_BYTES..]);
        sector.fill(0xab);
        assert!(file.read_sector(2, &mut sector).is_err());
        assert_eq!(sector, [0xab; SECTOR_BYTES]);
    }

    #[test]
    fn a_disc_over_the_budget_stays_file_backed() {
        //! Authority: Brief 029, front.image, The decision this brief makes.
        let dir = Directory::new();
        let data = vec![0x5a; SECTOR_BYTES];
        let path = dir.0.join("over-budget.iso");
        std::fs::write(&path, &data).unwrap();
        // A budget the disc does not fit keeps the image file-backed: its
        // sectors decode on demand instead of being expanded when it opens.
        let mut image = Image::with_memory_limit(&path, 1).unwrap();
        assert_eq!(image.storage(), Storage::File(Fallback::MemoryLimit));
        let mut sector = [0; SECTOR_BYTES];
        image.read_sector(0, &mut sector).unwrap();
        assert_eq!(sector[..], data[..]);
    }

    #[test]
    fn refuses_incomplete_and_unsupported_containers() {
        //! Authority: Brief 029, front.image, Constraints (explicit host choices).
        let dir = Directory::new();
        for (name, bytes) in [
            ("partial.iso", vec![0; 2049]),
            ("empty.iso", vec![]),
            ("broken.chd", vec![0; 128]),
            ("orphan.bin", vec![0; 2352]),
        ] {
            let path = dir.0.join(name);
            std::fs::write(&path, bytes).unwrap();
            assert!(Image::open(path).is_err(), "{name}");
        }
        let cue = dir.0.join("audio.cue");
        std::fs::write(
            &cue,
            "FILE \"orphan.bin\" BINARY\n TRACK 01 AUDIO\n INDEX 01 00:00:00\n",
        )
        .unwrap();
        assert!(Image::open(&cue).is_err());
        std::fs::write(
            &cue,
            "FILE \"orphan.bin\" BINARY\n TRACK 01 MODE1/2352\n INDEX 01 00:00:02\n",
        )
        .unwrap();
        assert!(Image::open(&cue).is_err());
    }
}
