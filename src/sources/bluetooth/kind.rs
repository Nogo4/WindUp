//! What kind of device it is, from the numbers the Bluetooth specification defines: the class
//! of device for classic Bluetooth, the appearance for Low Energy.

use crate::model::BluetoothDeviceKind as Kind;

/// Class of device: major class in bits 8-12, minor class in bits 2-7.
pub fn from_class(class: u32) -> Kind {
    let major = (class >> 8) & 0x1f;
    let minor = (class >> 2) & 0x3f;
    match major {
        1 => Kind::Computer,
        2 => Kind::Phone,
        4 => Kind::Audio,
        // Peripheral: bits 4-5 of the minor class say keyboard or pointing device, bits 0-3
        // the rest. A keyboard with a touchpad (both bits) counts as a keyboard.
        5 => match (minor >> 4, minor & 0xf) {
            (1 | 3, _) => Kind::Keyboard,
            (2, _) => Kind::Mouse,
            (_, 1 | 2) => Kind::Gamepad,
            _ => Kind::Other,
        },
        7 => Kind::Wearable,
        _ => Kind::Other,
    }
}

/// Appearance: category in bits 6-15, subcategory in bits 0-5.
pub fn from_appearance(appearance: u16) -> Kind {
    let category = appearance >> 6;
    let subcategory = appearance & 0x3f;
    match category {
        0x01 => Kind::Phone,
        0x02 => Kind::Computer,
        0x03 | 0x05 => Kind::Wearable,
        0x0f => match subcategory {
            1 => Kind::Keyboard,
            2 => Kind::Mouse,
            3 | 4 => Kind::Gamepad,
            _ => Kind::Other,
        },
        // Audio sink (speaker, soundbar) and wearable audio (earbuds, headset).
        0x21 | 0x25 => Kind::Audio,
        _ => Kind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_class_of_device() {
        // A headset: audio/video, wearable headset.
        assert_eq!(from_class(0x240404), Kind::Audio);
        assert_eq!(from_class(0x002540), Kind::Keyboard);
        assert_eq!(from_class(0x002580), Kind::Mouse);
        assert_eq!(from_class(0x002508), Kind::Gamepad);
        assert_eq!(from_class(0x5a020c), Kind::Phone);
        assert_eq!(from_class(0x000000), Kind::Other);
    }

    #[test]
    fn reads_the_low_energy_appearance() {
        assert_eq!(from_appearance(0x03c1), Kind::Keyboard);
        assert_eq!(from_appearance(0x03c2), Kind::Mouse);
        assert_eq!(from_appearance(0x03c4), Kind::Gamepad);
        assert_eq!(from_appearance(0x00c1), Kind::Wearable);
        assert_eq!(from_appearance(0x0941), Kind::Audio);
        assert_eq!(from_appearance(0x0000), Kind::Other);
    }
}
