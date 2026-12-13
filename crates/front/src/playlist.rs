// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Authority: Brief 029, front.playlist, The playlist; M3U playlist format;
//! WO 94/16382, Detailed Description II.F–G, printed pp.15–16 (PDF pp.17–18).

use std::io;
use std::path::{Path, PathBuf};

use crate::image::{extension, Image, DEFAULT_MEMORY_LIMIT};

/// Adapter seam for the existing XBUS media-change path, also testable alone.
pub trait MediaChange {
    fn media_available(&mut self);
}

impl MediaChange for retro3do_core::xbus::Device {
    fn media_available(&mut self) {
        //! Authority: WO 94/16382, Detailed Description II.F–G, pp.15–16.
        retro3do_core::xbus::Device::media_available(self);
    }
}

/// Ordered local discs; no disc is mounted until the first mount_next call.
/// The machine adapter calls mount_next again when the program requests a swap.
pub struct Playlist {
    discs: Vec<PathBuf>,
    mounted: Option<usize>,
    image: Option<Image>,
    memory_limit: u64,
}

impl Playlist {
    /// A lone image becomes a one-entry playlist. M3U paths resolve relative to
    /// the playlist file, never the process's current directory.
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        //! Authority: Brief 029, front.playlist, The shapes / The playlist; M3U playlist format.
        let path = path.as_ref();
        // UTF-8/BOM, blank lines, surrounding whitespace, local paths only,
        // duplicate preservation and no nested playlists are deliberate host
        // choices: the corpus supplies no M3U parsing or recovery rules.
        let discs = if extension(path) == "m3u" {
            let text = std::fs::read_to_string(path)?;
            let directory = path.parent().unwrap_or(Path::new("."));
            text.trim_start_matches('\u{feff}')
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
                .map(|line| {
                    if line.contains("://") {
                        Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "M3U URLs are unsupported",
                        ))
                    } else {
                        Ok(directory.join(line))
                    }
                })
                .collect::<io::Result<Vec<_>>>()?
        } else {
            vec![path.to_owned()]
        };
        Self::from_discs(discs)
    }

    /// Build a playlist directly from an ordered list of local disc image paths.
    pub fn from_discs(discs: Vec<PathBuf>) -> io::Result<Self> {
        if discs.is_empty()
            || discs
                .iter()
                .any(|disc| !matches!(extension(disc).as_str(), "chd" | "iso" | "bin" | "cue"))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "playlist must name local .chd, .iso, or .bin/.cue images",
            ));
        }
        Ok(Self {
            discs,
            mounted: None,
            image: None,
            memory_limit: DEFAULT_MEMORY_LIMIT,
        })
    }

    /// Applies to future mounts; does not evict or replace the mounted image.
    pub fn set_memory_limit(&mut self, bytes: u64) {
        //! Authority: Brief 029, front.image, The decision this brief makes.
        self.memory_limit = bytes;
    }

    pub fn discs(&self) -> &[PathBuf] {
        //! Authority: Brief 029, front.playlist, The playlist.
        &self.discs
    }

    /// Zero-based mounted entry. None means no successful mount yet.
    pub fn mounted(&self) -> Option<usize> {
        //! Authority: Brief 029, front.playlist, The playlist.
        self.mounted
    }

    pub fn image(&mut self) -> Option<&mut Image> {
        //! Authority: Brief 029, front.image / front.playlist, What this is.
        self.image.as_mut()
    }

    /// First call mounts entry zero; later calls advance, with no wrap at end.
    /// An open/decode failure preserves the mounted disc and sends no change.
    pub fn mount_next(&mut self, media: &mut impl MediaChange) -> io::Result<bool> {
        //! Authority: Brief 029, front.playlist, The playlist;
        //! WO 94/16382, Detailed Description II.F–G, pp.15–16.
        let next = self.mounted.map_or(0, |index| index + 1);
        let Some(path) = self.discs.get(next) else {
            return Ok(false);
        };
        // End/failure policy and swap triggering are unspecified by the corpus.
        // Open before committing; do not guess a drive command or DIPIR code.
        let image = Image::with_memory_limit(path, self.memory_limit)?;
        self.image = Some(image);
        self.mounted = Some(next);
        media.media_available();
        Ok(true)
    }

    /// Transfer the decoded image to the drive, retaining playlist order/index.
    /// image() is None after transfer; sector reads now belong to the drive.
    pub fn mount_next_on_drive(
        &mut self,
        drive: &mut retro3do_core::drive::Drive,
        media: &mut impl MediaChange,
    ) -> io::Result<bool> {
        //! Authority: Brief 031, What you must write; Brief 029, The playlist;
        //! WO 94/16382, Detailed Description II.F–G, pp.15–16.
        self.mount_next_observed(drive, media, None)
    }

    /// Mount a specific zero-based playlist entry without advancing linearly.
    /// Returns `Ok(false)` when `index` is out of bounds. An open/decode
    /// failure preserves the currently mounted disc and sends no change.
    pub fn mount_at(&mut self, index: usize, media: &mut impl MediaChange) -> io::Result<bool> {
        let Some(path) = self.discs.get(index) else {
            return Ok(false);
        };
        let image = Image::with_memory_limit(path, self.memory_limit)?;
        self.image = Some(image);
        self.mounted = Some(index);
        media.media_available();
        Ok(true)
    }

    /// Transfer a specific zero-based playlist entry to the drive, retaining
    /// playlist order and updating the mounted index.
    pub fn mount_at_on_drive(
        &mut self,
        index: usize,
        drive: &mut retro3do_core::drive::Drive,
        media: &mut impl MediaChange,
    ) -> io::Result<bool> {
        self.mount_at_observed(index, drive, media, None)
    }

    pub(crate) fn mount_at_observed(
        &mut self,
        index: usize,
        drive: &mut retro3do_core::drive::Drive,
        media: &mut impl MediaChange,
        activity: Option<&crate::console::Activity>,
    ) -> io::Result<bool> {
        let Some(path) = self.discs.get(index) else {
            return Ok(false);
        };
        let image = Image::with_memory_limit(path, self.memory_limit)?;
        if let Some(activity) = activity {
            drive
                .mount(activity.watch(image))
                .map_err(io::Error::other)?;
            activity.mounted();
        } else {
            drive.mount(image).map_err(io::Error::other)?;
        }
        self.image = None;
        self.mounted = Some(index);
        media.media_available();
        Ok(true)
    }

    pub(crate) fn mount_next_observed(
        &mut self,
        drive: &mut retro3do_core::drive::Drive,
        media: &mut impl MediaChange,
        activity: Option<&crate::console::Activity>,
    ) -> io::Result<bool> {
        //! Authority: Brief 034, What the launcher does with it; Brief 029, The playlist.
        let next = self.mounted.map_or(0, |index| index + 1);
        self.mount_at_observed(next, drive, media, activity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::{tests::Directory, Fallback, Storage, SECTOR_BYTES};

    #[derive(Default)]
    struct Media(usize);

    impl MediaChange for Media {
        fn media_available(&mut self) {
            //! Authority: WO 94/16382, Detailed Description II.F–G, pp.15–16.
            self.0 += 1;
        }
    }

    #[test]
    fn mounts_in_m3u_order_and_notifies_only_successful_changes() {
        //! Authority: Brief 029, front.playlist, The playlist; M3U playlist format;
        //! WO 94/16382, Detailed Description II.F–G, pp.15–16.
        let dir = Directory::new();
        let first = dir.0.join("disc one.iso");
        let second = dir.0.join("disc#two.iso");
        let list = dir.0.join("title.m3u");
        std::fs::write(&first, [0x11; SECTOR_BYTES]).unwrap();
        std::fs::write(
            &list,
            "\u{feff}#EXTM3U\r\n # comment\r\n\r\n disc one.iso \r\ndisc#two.iso\r\n",
        )
        .unwrap();
        let mut playlist = Playlist::open(&list).unwrap();
        assert_eq!(playlist.discs(), [first.clone(), second.clone()]);
        assert_eq!(playlist.mounted(), None);
        assert!(playlist.image().is_none());
        let mut media = Media::default();
        assert!(playlist.mount_next(&mut media).unwrap());
        assert_eq!(playlist.mounted(), Some(0));
        assert_eq!(media.0, 1);
        let mut sector = [0; SECTOR_BYTES];
        playlist
            .image()
            .unwrap()
            .read_sector(0, &mut sector)
            .unwrap();
        assert_eq!(sector, [0x11; SECTOR_BYTES]);
        assert!(playlist.mount_next(&mut media).is_err());
        assert_eq!(playlist.mounted(), Some(0));
        assert_eq!(media.0, 1);
        playlist
            .image()
            .unwrap()
            .read_sector(0, &mut sector)
            .unwrap();
        assert_eq!(sector, [0x11; SECTOR_BYTES]);
        // A corrupt next disc must preserve state just like a missing file.
        std::fs::write(&second, [0; 7]).unwrap();
        assert!(playlist.mount_next(&mut media).is_err());
        assert_eq!(playlist.mounted(), Some(0));
        assert_eq!(media.0, 1);
        std::fs::write(&second, [0x22; SECTOR_BYTES]).unwrap();
        playlist.set_memory_limit(0);
        assert!(playlist.mount_next(&mut media).unwrap());
        assert_eq!(playlist.mounted(), Some(1));
        assert_eq!(media.0, 2);
        assert_eq!(
            playlist.image().unwrap().storage(),
            Storage::File(Fallback::MemoryLimit)
        );
        playlist
            .image()
            .unwrap()
            .read_sector(0, &mut sector)
            .unwrap();
        assert_eq!(sector, [0x22; SECTOR_BYTES]);
        assert!(!playlist.mount_next(&mut media).unwrap());
        assert_eq!(playlist.mounted(), Some(1));
        assert_eq!(media.0, 2);
        // Single image and absolute entries use the same initial mount path.
        let mut single = Playlist::open(&first).unwrap();
        assert!(single.mount_next(&mut media).unwrap());
        assert!(!single.mount_next(&mut media).unwrap());
        std::fs::write(&list, format!("{}\n{}\n", first.display(), first.display())).unwrap();
        let duplicate = Playlist::open(&list).unwrap();
        assert_eq!(duplicate.discs(), [first.clone(), first]);
        for text in [
            "# empty\n\n",
            "other.m3u\n",
            "https://example.invalid/disc.iso\n",
        ] {
            std::fs::write(&list, text).unwrap();
            assert!(Playlist::open(&list).is_err());
        }
    }

    #[test]
    fn xbus_adapter_sets_the_existing_media_access_bit() {
        //! Authority: WO 94/16382, Detailed Description II.F–G, pp.15–16.
        use retro3do_core::xbus::{Device, Transaction};
        use std::num::NonZeroUsize;

        let dir = Directory::new();
        let path = dir.0.join("disc.iso");
        std::fs::write(&path, [0x11; SECTOR_BYTES]).unwrap();
        let mut playlist = Playlist::open(path).unwrap();
        let mut device = Device::new(NonZeroUsize::new(8).unwrap(), NonZeroUsize::new(1).unwrap());
        device.assignment_strobe(true).unwrap();
        device.transact(Transaction::Selection, 0);
        device.transact(Transaction::WritePoll, 0x0e);
        assert_eq!(device.poll() & 4, 0);
        assert!(playlist.mount_next(&mut device).unwrap());
        assert_eq!(device.poll() & 4, 4);
        device.transact(Transaction::WritePoll, 0x0e);
        assert!(!playlist.mount_next(&mut device).unwrap());
        assert_eq!(device.poll() & 4, 0);
    }

    #[test]
    fn mount_at_selects_arbitrary_index_and_rejects_out_of_bounds() {
        let dir = Directory::new();
        let first = dir.0.join("disc1.iso");
        let second = dir.0.join("disc2.iso");
        let list = dir.0.join("multi.m3u");
        std::fs::write(&first, [0x11; SECTOR_BYTES]).unwrap();
        std::fs::write(&second, [0x22; SECTOR_BYTES]).unwrap();
        std::fs::write(&list, "disc1.iso\ndisc2.iso\n").unwrap();

        let mut playlist = Playlist::open(&list).unwrap();
        let mut media = Media::default();
        assert!(playlist.mount_at(1, &mut media).unwrap());
        assert_eq!(playlist.mounted(), Some(1));
        assert_eq!(media.0, 1);
        let mut sector = [0; SECTOR_BYTES];
        playlist
            .image()
            .unwrap()
            .read_sector(0, &mut sector)
            .unwrap();
        assert_eq!(sector, [0x22; SECTOR_BYTES]);

        assert!(playlist.mount_at(0, &mut media).unwrap());
        assert_eq!(playlist.mounted(), Some(0));
        assert_eq!(media.0, 2);
        playlist
            .image()
            .unwrap()
            .read_sector(0, &mut sector)
            .unwrap();
        assert_eq!(sector, [0x11; SECTOR_BYTES]);

        assert!(!playlist.mount_at(2, &mut media).unwrap());
        assert_eq!(playlist.mounted(), Some(0));
        assert_eq!(media.0, 2);
    }
}
