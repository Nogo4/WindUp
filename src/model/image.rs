//! Images received from Windows (album covers...), kept aside so events only carry an id.

use std::fmt;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageId(u64);

/// An encoded image, as Windows gave it: decoding is left to whoever draws it.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub bytes: Arc<[u8]>,
    /// The MIME type (`image/jpeg`, `image/png`), empty when the source did not say.
    pub format: String,
}

/// The bytes would flood the logs.
impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Image({}, {} bytes)", self.format, self.bytes.len())
    }
}

struct Entry {
    id: ImageId,
    image: Image,
    users: usize,
}

/// Each image is kept while something refers to it: every `add` must be matched by a `release`.
#[derive(Default)]
pub struct Images {
    next: u64,
    entries: Vec<Entry>,
}

impl Images {
    /// The same bytes always get the same id, so an unchanged cover does not look like a new
    /// one. Only a handful of images are alive at once: a linear search is enough.
    pub fn add(&mut self, image: Image) -> ImageId {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.image.bytes == image.bytes)
        {
            entry.users += 1;
            return entry.id;
        }
        let id = ImageId(self.next);
        self.next += 1;
        self.entries.push(Entry {
            id,
            image,
            users: 1,
        });
        id
    }

    /// `None` once every user released it: an event can outlive its image.
    pub fn get(&self, id: ImageId) -> Option<Image> {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.image.clone())
    }

    pub fn release(&mut self, id: ImageId) {
        if let Some(index) = self.entries.iter().position(|e| e.id == id) {
            self.entries[index].users -= 1;
            if self.entries[index].users == 0 {
                self.entries.swap_remove(index);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(bytes: &[u8]) -> Image {
        Image {
            bytes: bytes.into(),
            format: "image/png".into(),
        }
    }

    #[test]
    fn same_bytes_share_an_id() {
        let mut images = Images::default();
        let a = images.add(image(b"a"));
        let b = images.add(image(b"b"));
        assert_ne!(a, b);
        assert_eq!(images.add(image(b"a")), a);
        assert_eq!(images.get(b), Some(image(b"b")));
    }

    #[test]
    fn kept_until_every_user_released_it() {
        let mut images = Images::default();
        let a = images.add(image(b"a"));
        images.add(image(b"a"));
        images.release(a);
        assert!(images.get(a).is_some());
        images.release(a);
        assert_eq!(images.get(a), None);
        // Ids are never reused: an old event cannot point to another image.
        assert_ne!(images.add(image(b"a")), a);
    }
}
