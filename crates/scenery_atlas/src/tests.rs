//! The atlas with made-up images: no GPU, no fonts.

use super::*;

fn small() -> Limits {
    Limits {
        initial: 64,
        max: 128,
        soft_texels: 64 * 64,
    }
}

/// A `side × side` mask of `pixels`.
fn square(pixels: &[u8], side: u16) -> Image<'_> {
    Image {
        kind: Kind::Mask,
        width: side,
        height: side,
        offset: [1, -2],
        pixels,
    }
}

fn overlap(a: Tile, b: Tile) -> bool {
    a.x < b.x + b.width
        && b.x < a.x + a.width
        && a.y < b.y + b.height
        && b.y < a.y + a.height
}

#[test]
fn images_are_found_by_key_and_never_overlap() {
    let mut atlas = Atlas::new(small());
    atlas.begin_frame();
    let pixels = [7; 100];
    let tiles: Vec<Tile> = (0..20)
        .map(|key| atlas.insert(key, square(&pixels, 10)).unwrap())
        .collect();
    for (key, tile) in tiles.iter().enumerate() {
        assert_eq!(atlas.get(&key), Some(*tile));
        assert_eq!(tile.offset, [1, -2]);
        for other in &tiles[key + 1..] {
            assert!(!overlap(*tile, *other), "{tile:?} {other:?}");
        }
    }
    assert_eq!(atlas.get(&99), None);
    assert_eq!((atlas.hits(), atlas.misses()), (20, 20));
    assert_eq!(atlas.held_texels(), 20 * 100);
}

#[test]
fn uploads_hold_each_new_image_in_order_until_cleared() {
    let mut atlas = Atlas::new(small());
    atlas.begin_frame();
    let first = atlas.insert('a', square(&[1; 4], 2)).unwrap();
    let second = atlas.insert('b', square(&[2; 9], 3)).unwrap();
    let uploads: Vec<(Tile, Vec<u8>)> = atlas
        .uploads()
        .map(|(tile, bytes)| (tile, bytes.to_vec()))
        .collect();
    assert_eq!(uploads, [(first, vec![1; 4]), (second, vec![2; 9])]);
    atlas.clear_uploads();
    assert_eq!(atlas.uploads().count(), 0);
    // Found again, nothing more to write.
    atlas.get(&'a');
    assert_eq!(atlas.uploads().count(), 0);
}

#[test]
fn empty_images_take_no_room_and_no_upload() {
    let mut atlas = Atlas::new(small());
    atlas.begin_frame();
    let space = atlas.insert(" ", square(&[], 0)).unwrap();
    assert!(space.is_empty());
    assert_eq!(atlas.get(&" "), Some(space));
    assert_eq!(atlas.uploads().count(), 0);
    assert_eq!(atlas.page_size(Kind::Mask), 0);
}

#[test]
fn a_full_page_doubles_and_keeps_what_it_holds_in_place() {
    let mut atlas = Atlas::new(small());
    atlas.begin_frame();
    let pixels = [0; 32 * 32];
    let first = atlas.insert(0, square(&pixels, 32)).unwrap();
    assert_eq!(atlas.page_size(Kind::Mask), 64);
    // Four fill the first page; the fifth needs a larger one.
    for key in 1..5 {
        atlas.insert(key, square(&pixels, 32)).unwrap();
    }
    assert_eq!(atlas.page_size(Kind::Mask), 128);
    assert_eq!(atlas.get(&0), Some(first));
    // Nothing was evicted to make room: the page could still grow.
    assert_eq!(atlas.len(), 5);
}

#[test]
fn a_page_at_its_limit_evicts_the_oldest_frame_first() {
    let mut atlas = Atlas::new(small());
    let pixels = [0; 64 * 64];
    // Four frames, each storing one image a quarter of the largest page.
    for key in 0..4 {
        atlas.begin_frame();
        atlas.insert(key, square(&pixels, 64)).unwrap();
    }
    assert_eq!(atlas.page_size(Kind::Mask), 128);
    // A fifth frame keeps using image 0, so image 1 is the oldest.
    atlas.begin_frame();
    atlas.get(&0);
    atlas.insert(4, square(&pixels, 64)).unwrap();
    assert!(atlas.contains(&0));
    assert!(!atlas.contains(&1));
    assert!(atlas.contains(&2) && atlas.contains(&3));
}

#[test]
fn nothing_the_frame_uses_is_evicted() {
    let mut atlas = Atlas::new(small());
    atlas.begin_frame();
    let pixels = [0; 64 * 64];
    for key in 0..4 {
        atlas.insert(key, square(&pixels, 64)).unwrap();
    }
    // The page is full of this frame's images and can't grow.
    assert_eq!(atlas.insert(4, square(&pixels, 64)), Err(NoRoom));
    assert_eq!(atlas.evict_oldest(), 0);
    assert_eq!(atlas.len(), 4);
    // Next frame, those not used again can go.
    atlas.begin_frame();
    atlas.get(&0);
    atlas.insert(4, square(&pixels, 64)).unwrap();
    assert!(atlas.contains(&0) && atlas.contains(&4));
    assert_eq!(atlas.len(), 2);
}

#[test]
fn an_image_larger_than_a_page_may_be_has_no_room() {
    let mut atlas = Atlas::new(small());
    atlas.begin_frame();
    let pixels = [0; 129 * 129];
    assert_eq!(atlas.insert(0, square(&pixels, 129)), Err(NoRoom));
    assert!(atlas.is_empty());
}

#[test]
fn trimming_steps_back_to_the_soft_limit_a_generation_at_a_time() {
    let mut atlas = Atlas::new(small());
    let pixels = [0; 32 * 32];
    // Six frames of one 32 × 32 image: 6,144 texels, over the 4,096 kept.
    for key in 0..6 {
        atlas.begin_frame();
        atlas.insert(key, square(&pixels, 32)).unwrap();
    }
    atlas.begin_frame();
    assert_eq!(atlas.trim(), 1);
    assert!(!atlas.contains(&0));
    assert_eq!(atlas.trim(), 1);
    // At the limit: nothing more goes.
    assert_eq!(atlas.held_texels(), 4 * 32 * 32);
    assert_eq!(atlas.trim(), 0);
    assert_eq!(atlas.len(), 4);
}

#[test]
fn replacing_an_image_gives_back_its_room() {
    let mut atlas = Atlas::new(small());
    atlas.begin_frame();
    atlas.insert(0, square(&[0; 64 * 64], 64)).unwrap();
    atlas.insert(0, square(&[0; 4], 2)).unwrap();
    assert_eq!(atlas.held_texels(), 4);
    assert_eq!(atlas.len(), 1);
}

#[test]
fn clearing_forgets_every_image_and_page() {
    let mut atlas = Atlas::new(small());
    atlas.begin_frame();
    atlas.insert(0, square(&[0; 4], 2)).unwrap();
    atlas.clear();
    assert!(atlas.is_empty());
    assert_eq!(atlas.page_size(Kind::Mask), 0);
    assert_eq!(atlas.uploads().count(), 0);
    assert_eq!(atlas.held_texels(), 0);
}

#[test]
#[should_panic(expected = "width × height")]
fn pixels_must_match_the_size() {
    let mut atlas = Atlas::new(small());
    atlas.insert(0, square(&[0; 3], 2)).ok();
}
