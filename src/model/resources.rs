//! Values that Windows does not announce and that are polled, as carried by events.

/// Physical memory, in MiB: a byte count would change on every poll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    pub used_mib: u64,
    pub total_mib: u64,
}

/// A local drive (fixed or removable), in MiB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Disk {
    pub letter: char,
    /// Free for the current user, which quotas can make lower than the free space on the disk.
    pub free_mib: u64,
    pub total_mib: u64,
}

/// Bytes per second over the physical network interfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Throughput {
    pub received: u64,
    pub sent: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyboardLayout {
    /// The input language, such as `fr-FR`.
    pub language: String,
    /// The layout handle: two layouts of the same language (AZERTY, BÉPO) differ here.
    pub id: u32,
}
