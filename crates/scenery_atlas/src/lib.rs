//! Packs small images, such as glyphs, into texture atlases, and evicts
//! what frames stop using.
//!
//! An [`Atlas`] keeps images by keys it never looks inside, one page per
//! texture [`Kind`]. It knows no GPU: it says where each image goes, keeps
//! the texels to write until a renderer takes them ([`Atlas::uploads`]),
//! and reports each page's size, which the renderer's texture follows. A
//! page starts at [`Limits::initial`] texels a side and doubles up to
//! [`Limits::max`], keeping what it holds where it is, so the renderer
//! copies its old texture into the corner of the new one. Past that, it
//! evicts.
//!
//! Eviction is least recently used, by generations: each frame is one
//! ([`Atlas::begin_frame`]), an image used in a frame moves to it, and one
//! step evicts every image of the oldest generation. Nothing the current
//! frame has used is ever evicted.
//!
//! The [`glyph`] module stores glyphs in it.
//!
//! # Examples
//!
//! ```
//! use scenery_atlas::{Atlas, Image, Kind, Limits};
//!
//! let mut atlas = Atlas::new(Limits::default());
//! atlas.begin_frame();
//! let dot = Image {
//!     kind: Kind::Mask,
//!     width: 2,
//!     height: 2,
//!     offset: [0, -2],
//!     pixels: &[255; 4],
//! };
//! let tile = atlas.insert("dot", dot).expect("a fresh atlas has room");
//! assert_eq!(atlas.get(&"dot"), Some(tile));
//!
//! // The renderer writes what was stored into its texture, then forgets it.
//! assert_eq!(atlas.page_size(Kind::Mask), 1024);
//! assert_eq!(atlas.uploads().count(), 1);
//! atlas.clear_uploads();
//! ```
#![warn(missing_docs)]

pub mod glyph;

use std::error::Error;
use std::fmt;
use std::hash::Hash;

use etagere::{AllocId, BucketedAtlasAllocator, size2};
use rustc_hash::FxHashMap;

/// What a page holds, and so its texture's format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Kind {
    /// One byte of coverage per texel, tinted when drawn: greyscale
    /// glyphs, and later single-colour icons.
    Mask,
}

impl Kind {
    /// Every kind, in [`index`](Self::index) order.
    pub const ALL: [Self; 1] = [Self::Mask];

    /// Where this kind is in [`ALL`](Self::ALL).
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Mask => 0,
        }
    }

    /// The bytes one texel takes.
    #[must_use]
    pub const fn bytes_per_texel(self) -> usize {
        match self {
            Self::Mask => 1,
        }
    }
}

/// How large an atlas's pages may be, and how much it keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// A page's side when it is made, in texels.
    pub initial: u32,
    /// The largest side a page grows to: the device's texture limit.
    pub max: u32,
    /// How many texels of images the atlas keeps once frames stop using
    /// them: above it, [`Atlas::trim`] evicts.
    pub soft_texels: u64,
}

impl Default for Limits {
    /// Pages of 1024 texels a side, growing to 4096 (which every device
    /// allows), keeping up to a million texels.
    fn default() -> Self {
        Self {
            initial: 1024,
            max: 4096,
            soft_texels: 1 << 20,
        }
    }
}

/// An image to store: `width × height` texels of its kind's format, top
/// row first, with no padding between rows.
#[derive(Debug, Clone, Copy)]
pub struct Image<'a> {
    /// The page it goes in.
    pub kind: Kind,
    /// Its width in texels.
    pub width: u16,
    /// Its height in texels.
    pub height: u16,
    /// Where its top-left corner is from the point it's drawn at, in
    /// texels: a glyph's from its origin on the baseline.
    pub offset: [i16; 2],
    /// Its texels.
    pub pixels: &'a [u8],
}

/// Where a stored image is in its page. An empty one (zero wide or
/// tall) stands for an image with nothing to draw, such as a space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tile {
    /// The page it's in.
    pub kind: Kind,
    /// Its left column.
    pub x: u16,
    /// Its top row.
    pub y: u16,
    /// Its width in texels.
    pub width: u16,
    /// Its height in texels.
    pub height: u16,
    /// Where its top-left corner is from the point it's drawn at, as the
    /// [`Image`] gave it.
    pub offset: [i16; 2],
}

impl Tile {
    /// Whether there is nothing to draw.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    fn texels(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

/// An image didn't fit: larger than a page may be, or more than the
/// page holds once it can't grow and everything evictable is evicted.
/// Draw it another way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoRoom;

impl fmt::Display for NoRoom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("no room in the atlas")
    }
}

impl Error for NoRoom {}

#[derive(Debug, Clone, Copy)]
struct Entry {
    tile: Tile,
    /// `None` for an empty image, which takes no room.
    allocation: Option<AllocId>,
    /// The last frame that used it.
    generation: u64,
}

/// Images kept by key, packed into one page per [`Kind`].
///
/// See the [crate documentation](crate) for how pages grow and what is
/// evicted.
pub struct Atlas<K> {
    limits: Limits,
    /// Each kind's packer, made with its first image.
    pages: [Option<BucketedAtlasAllocator>; Kind::ALL.len()],
    entries: FxHashMap<K, Entry>,
    generation: u64,
    /// Texels of every stored image.
    held: u64,
    /// Tiles waiting to be written, and where their texels start in
    /// `bytes`.
    pending: Vec<(Tile, usize)>,
    bytes: Vec<u8>,
    hits: u32,
    misses: u32,
}

impl<K> fmt::Debug for Atlas<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Atlas")
            .field("limits", &self.limits)
            .field("entries", &self.entries.len())
            .field("generation", &self.generation)
            .field("held", &self.held)
            .field("pending", &self.pending.len())
            .finish_non_exhaustive()
    }
}

impl<K: Hash + Eq> Atlas<K> {
    /// An empty atlas. Its pages are made with their first images.
    #[must_use]
    pub fn new(limits: Limits) -> Self {
        Self {
            limits: Limits {
                // etagere's packer takes sides under 65,535.
                max: limits.max.min(1 << 15),
                ..limits
            },
            pages: Default::default(),
            entries: FxHashMap::default(),
            generation: 0,
            held: 0,
            pending: Vec::new(),
            bytes: Vec::new(),
            hits: 0,
            misses: 0,
        }
    }

    /// Its limits.
    #[must_use]
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Starts a frame: what it uses from now on is kept from eviction
    /// until the next, and the hit and miss counts start again.
    pub fn begin_frame(&mut self) {
        self.generation += 1;
        self.hits = 0;
        self.misses = 0;
    }

    /// Where `key`'s image is, if it's stored, keeping it for this frame.
    pub fn get(&mut self, key: &K) -> Option<Tile> {
        let entry = self.entries.get_mut(key)?;
        entry.generation = self.generation;
        self.hits += 1;
        Some(entry.tile)
    }

    /// Whether `key`'s image is stored, without keeping it for this frame.
    #[must_use]
    pub fn contains(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }

    /// Stores `image` under `key`, replacing what it held, and keeps it for
    /// this frame. When its page is full it grows, and once it can't, the
    /// oldest images are evicted, a generation at a time, until it fits.
    ///
    /// # Errors
    ///
    /// [`NoRoom`] if it's larger than a page may be, or doesn't fit even
    /// with nothing left to evict.
    ///
    /// # Panics
    ///
    /// If `image.pixels` isn't `width × height` texels of its kind.
    pub fn insert(
        &mut self,
        key: K,
        image: Image<'_>,
    ) -> Result<Tile, NoRoom> {
        let Image {
            kind,
            width,
            height,
            offset,
            pixels,
        } = image;
        assert_eq!(
            pixels.len(),
            usize::from(width)
                * usize::from(height)
                * kind.bytes_per_texel(),
            "an image's pixels are width × height texels"
        );
        self.misses += 1;
        if let Some(old) = self.entries.remove(&key) {
            self.free(old);
        }
        let mut tile = Tile {
            kind,
            x: 0,
            y: 0,
            width,
            height,
            offset,
        };
        let allocation = if tile.is_empty() {
            None
        } else {
            let allocation = self.allocate(kind, width, height)?;
            let corner = allocation.rectangle.min;
            // Inside a page, whose sides are under 2^15.
            tile.x = corner.x as u16;
            tile.y = corner.y as u16;
            self.held += tile.texels();
            self.pending.push((tile, self.bytes.len()));
            self.bytes.extend_from_slice(pixels);
            Some(allocation.id)
        };
        self.entries.insert(
            key,
            Entry {
                tile,
                allocation,
                generation: self.generation,
            },
        );
        Ok(tile)
    }

    /// Room for an image in `kind`'s page: growing it, then evicting.
    fn allocate(
        &mut self,
        kind: Kind,
        width: u16,
        height: u16,
    ) -> Result<etagere::Allocation, NoRoom> {
        let max = self.limits.max;
        if u32::from(width) > max || u32::from(height) > max {
            return Err(NoRoom);
        }
        let size = size2(i32::from(width), i32::from(height));
        loop {
            let initial = self.limits.initial.clamp(1, max) as i32;
            let page =
                self.pages[kind.index()].get_or_insert_with(|| {
                    BucketedAtlasAllocator::new(size2(
                        initial, initial,
                    ))
                });
            if let Some(allocation) = page.allocate(size) {
                return Ok(allocation);
            }
            let side = page.size().width as u32;
            if side < max {
                let next = (side * 2).min(max) as i32;
                page.grow(size2(next, next));
            } else if self.evict_oldest() == 0 {
                return Err(NoRoom);
            }
        }
    }

    /// Gives an entry's room back.
    fn free(&mut self, entry: Entry) {
        if let Some(id) = entry.allocation {
            if let Some(page) =
                &mut self.pages[entry.tile.kind.index()]
            {
                page.deallocate(id);
            }
            self.held -= entry.tile.texels();
        }
    }

    /// Evicts every image of the oldest generation the current frame
    /// hasn't used, and returns how many went: none when everything
    /// stored has been used this frame.
    pub fn evict_oldest(&mut self) -> usize {
        let current = self.generation;
        let Some(oldest) = self
            .entries
            .values()
            .map(|entry| entry.generation)
            .filter(|&generation| generation < current)
            .min()
        else {
            return 0;
        };
        let before = self.entries.len();
        let Self {
            entries,
            pages,
            held,
            ..
        } = self;
        entries.retain(|_, entry| {
            if entry.generation != oldest {
                return true;
            }
            if let Some(id) = entry.allocation {
                if let Some(page) =
                    &mut pages[entry.tile.kind.index()]
                {
                    page.deallocate(id);
                }
                *held -= entry.tile.texels();
            }
            false
        });
        before - self.entries.len()
    }

    /// Takes one step back towards [`Limits::soft_texels`]: if more is
    /// held, evicts the oldest generation the current frame hasn't used.
    /// One step a call, so a frame's share of the work stays small; call
    /// it once a frame. Returns how many images went.
    pub fn trim(&mut self) -> usize {
        if self.held > self.limits.soft_texels {
            self.evict_oldest()
        } else {
            0
        }
    }

    /// Forgets every image and page, as when the device holding the
    /// textures is lost: the next frames store again what they draw.
    pub fn clear(&mut self) {
        self.pages = Default::default();
        self.entries.clear();
        self.held = 0;
        self.clear_uploads();
    }

    /// The side of `kind`'s page in texels, which its texture must
    /// match; zero before its first image.
    #[must_use]
    pub fn page_size(&self, kind: Kind) -> u32 {
        self.pages[kind.index()]
            .as_ref()
            .map_or(0, |page| page.size().width as u32)
    }

    /// The tiles stored since uploads were last cleared, in order, with
    /// their texels: write each into its page's texture, then call
    /// [`clear_uploads`](Self::clear_uploads).
    pub fn uploads(&self) -> impl Iterator<Item = (Tile, &[u8])> {
        self.pending.iter().map(|&(tile, start)| {
            let len = usize::try_from(tile.texels())
                .expect("a tile's texels fit in memory")
                * tile.kind.bytes_per_texel();
            (tile, &self.bytes[start..start + len])
        })
    }

    /// Forgets the uploads, once written.
    pub fn clear_uploads(&mut self) {
        self.pending.clear();
        self.bytes.clear();
    }

    /// How many images are stored, empty ones included.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether nothing is stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// How many texels the stored images take.
    #[must_use]
    pub fn held_texels(&self) -> u64 {
        self.held
    }

    /// How many lookups this frame found their image.
    #[must_use]
    pub fn hits(&self) -> u32 {
        self.hits
    }

    /// How many images this frame stored.
    #[must_use]
    pub fn misses(&self) -> u32 {
        self.misses
    }
}

#[cfg(test)]
mod tests;
