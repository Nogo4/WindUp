//! Turns low-level mouse messages into events. Pure: the hook only feeds it numbers.

use windows::Win32::UI::WindowsAndMessaging::{
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_XBUTTONDOWN, WM_XBUTTONUP, XBUTTON1,
};

use crate::model::{Event, MouseButton, Point};

/// `data` is the hook's `mouseData`: wheel delta or X button in its high word.
pub fn translate(message: u32, data: u32, at: Point) -> Option<Event> {
    let high = (data >> 16) as u16;
    let button = |button, pressed| {
        Some(Event::MouseButton {
            button,
            pressed,
            at,
        })
    };
    let x_button = if high == XBUTTON1 {
        MouseButton::X1
    } else {
        MouseButton::X2
    };
    match message {
        WM_MOUSEMOVE => Some(Event::MouseMoved(at)),
        WM_LBUTTONDOWN => button(MouseButton::Left, true),
        WM_LBUTTONUP => button(MouseButton::Left, false),
        WM_RBUTTONDOWN => button(MouseButton::Right, true),
        WM_RBUTTONUP => button(MouseButton::Right, false),
        WM_MBUTTONDOWN => button(MouseButton::Middle, true),
        WM_MBUTTONUP => button(MouseButton::Middle, false),
        WM_XBUTTONDOWN => button(x_button, true),
        WM_XBUTTONUP => button(x_button, false),
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => Some(Event::MouseWheel {
            delta: high as i16,
            horizontal: message == WM_MOUSEHWHEEL,
            at,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Point = Point { x: 3, y: 4 };

    #[test]
    fn decodes_wheel_delta_from_the_high_word() {
        let down = (-120i16 as u16 as u32) << 16;
        assert_eq!(
            translate(WM_MOUSEWHEEL, down, AT),
            Some(Event::MouseWheel {
                delta: -120,
                horizontal: false,
                at: AT
            })
        );
    }

    #[test]
    fn tells_side_buttons_apart() {
        let pressed = |data| match translate(WM_XBUTTONDOWN, data, AT) {
            Some(Event::MouseButton { button, .. }) => button,
            other => panic!("{other:?}"),
        };
        assert_eq!(pressed(1 << 16), MouseButton::X1);
        assert_eq!(pressed(2 << 16), MouseButton::X2);
    }
}
