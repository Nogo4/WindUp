//! The images sources received, shared between their threads and the loop.

use std::sync::{Arc, Mutex, MutexGuard};

use crate::model::{Image, ImageId, Images};

#[derive(Clone, Default)]
pub struct ImageStore(Arc<Mutex<Images>>);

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
