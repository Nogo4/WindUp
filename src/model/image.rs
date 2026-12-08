//! Images received from Windows (album covers...), kept aside so events only carry an id.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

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
    image: Image,
    users: usize,
}

/// Each image is kept while something refers to it: every `add` must be matched by a `release`.
#[derive(Default)]
pub struct Images {
    next: u64,
    entries: HashMap<ImageId, Entry>,
    /// Hundreds of images can be alive at once (an icon per installed application).
    by_bytes: HashMap<Arc<[u8]>, ImageId>,
}

impl Images {
    /// The same bytes always get the same id, so an unchanged cover does not look like a new
    /// one.
    pub fn add(&mut self, image: Image) -> ImageId {
        if let Some(id) = self.by_bytes.get(&image.bytes) {
            if let Some(entry) = self.entries.get_mut(id) {
                entry.users += 1;
            }
            return *id;
        }
        let id = ImageId(self.next);
        self.next += 1;
        self.by_bytes.insert(image.bytes.clone(), id);
        self.entries.insert(id, Entry { image, users: 1 });
        id
    }

    /// `None` once every user released it: an event can outlive its image.
    pub fn get(&self, id: ImageId) -> Option<Image> {
        self.entries.get(&id).map(|e| e.image.clone())
    }

    pub fn release(&mut self, id: ImageId) {
        if let Some(entry) = self.entries.get_mut(&id) {
            entry.users -= 1;
            if entry.users == 0 {
                self.by_bytes.remove(&entry.image.bytes);
                self.entries.remove(&id);
            }
        }
    }
}

/// The images shared between the source threads and the loop.
#[derive(Clone, Default)]
pub struct ImageStore(Arc<Mutex<Images>>);

impl fmt::Debug for ImageStore {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("ImageStore")
    }
}

impl ImageStore {
    pub fn add(&self, image: Image) -> ImageId {
        self.lock().add(image)
    }

    pub fn get(&self, id: ImageId) -> Option<Image> {
        self.lock().get(id)
    }

    pub fn release(&self, id: ImageId) {
        self.lock().release(id)
    }

    /// A panic while holding the lock leaves the store usable: it only holds whole images.
    fn lock(&self) -> MutexGuard<'_, Images> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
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
