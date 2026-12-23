//! Controllers connected to a native player. Each platform reports them with
//! the browser's button and axis numbering.
use rgine_runtime::Gamepad;

pub struct Gamepads {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    system: Option<gilrs::Gilrs>,
    #[cfg(target_os = "ios")]
    system: apple::Controllers,
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod desktop {
    use super::*;
    use gilrs::{Axis, Button, Filter, GilrsBuilder, MappingSource};

    const BUTTONS: [Button; 17] = [
        Button::South,
        Button::East,
        Button::West,
        Button::North,
        Button::LeftTrigger,
        Button::RightTrigger,
        Button::LeftTrigger2,
        Button::RightTrigger2,
        Button::Select,
        Button::Start,
        Button::LeftThumb,
        Button::RightThumb,
        Button::DPadUp,
        Button::DPadDown,
        Button::DPadLeft,
        Button::DPadRight,
        Button::Mode,
    ];

    impl Gamepads {
        /// A system without controller support returns its reason. Play goes
        /// on with the keyboard.
        pub fn open() -> (Self, Option<String>) {
            // The engine has its own dead zone and updates the state itself.
            let system = GilrsBuilder::new()
                .with_default_filters(false)
                .set_update_state(false)
                .build();
            match system {
                Ok(system) => (
                    Self {
                        system: Some(system),
                    },
                    None,
                ),
                Err(error) => (Self { system: None }, Some(error.to_string())),
            }
        }

        pub fn poll(&mut self) -> Vec<Gamepad> {
            let Some(system) = &mut self.system else {
                return Vec::new();
            };
            // Some drivers report the directional pad as two axes.
            while let Some(event) = system
                .next_event()
                .filter_ev(&gilrs::ev::filter::axis_dpad_to_button, system)
            {
                system.update(&event);
            }
            system
                .gamepads()
                .map(|(id, pad)| describe(usize::from(id), pad))
                .collect()
        }
    }

    /// Linux drivers follow the kernel's gamepad layout and Windows reports
    /// rumble for the controllers it maps. Other unknown devices are raw.
    fn is_standard(pad: gilrs::Gamepad) -> bool {
        if pad.mapping_source() == MappingSource::SdlMappings {
            return true;
        }
        if cfg!(target_os = "linux") {
            const BTN_SOUTH: u32 = 0x130;
            return pad
                .button_code(Button::South)
                .is_some_and(|code| code.into_u32() & 0xffff == BTN_SOUTH)
                && pad.axis_code(Axis::LeftStickX).is_some();
        }
        cfg!(target_os = "windows") && pad.is_ff_supported()
    }

    fn describe(id: usize, pad: gilrs::Gamepad) -> Gamepad {
        let standard = is_standard(pad);
        let mut state = Gamepad {
            id: id as u32,
            name: pad
                .name()
                .chars()
                .filter(|c| !c.is_control())
                .take(256)
                .collect(),
            standard,
            ..Default::default()
        };
        if standard {
            for (index, button) in (0..).zip(BUTTONS) {
                let value = pad.button_data(button).map_or(0., |data| {
                    // A trigger is an analog button. Keep the driver's own
                    // decision about when a digital one is down.
                    if data.is_pressed() {
                        data.value().max(0.5)
                    } else {
                        data.value().min(0.49)
                    }
                });
                state.buttons.insert(index, value);
            }
            let axes = [
                (Axis::LeftStickX, 1.),
                (Axis::LeftStickY, -1.),
                (Axis::RightStickX, 1.),
                (Axis::RightStickY, -1.),
            ];
            for (index, (axis, sign)) in (0..).zip(axes) {
                state.axes.insert(index, pad.value(axis) * sign);
            }
        } else {
            // The low byte of a driver's code is stable and unique per device.
            for (code, data) in pad.state().buttons() {
                let index = (code.into_u32() & 0xff) as u16;
                state.buttons.insert(index, f32::from(data.is_pressed()));
            }
            for (code, data) in pad.state().axes() {
                let index = (code.into_u32() & 0xff) as u16;
                state.axes.insert(index, data.value());
            }
        }
        state
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn every_standard_button_has_one_position() {
            assert_eq!(BUTTONS.len(), rgine_runtime::STANDARD_BUTTONS as usize);
            for (index, button) in BUTTONS.iter().enumerate() {
                assert!(!BUTTONS[..index].contains(button));
            }
            // A machine without controllers or a device service still plays.
            let (mut pads, _) = Gamepads::open();
            pads.poll();
        }
    }
}

#[cfg(target_os = "ios")]
mod apple {
    use super::*;
    use objc2::rc::Retained;
    use objc2_game_controller::{GCController, GCControllerButtonInput, GCDevice};

    #[derive(Default)]
    pub struct Controllers {
        known: Vec<(u32, Retained<GCController>)>,
        next: u32,
    }

    impl Gamepads {
        pub fn open() -> (Self, Option<String>) {
            let system = Controllers::default();
            (Self { system }, None)
        }

        pub fn poll(&mut self) -> Vec<Gamepad> {
            self.system.poll()
        }
    }

    impl Controllers {
        fn poll(&mut self) -> Vec<Gamepad> {
            // SAFETY: UIKit runs the event loop, and so this call, on the main
            // thread. The framework updates controller values on that thread.
            let connected = unsafe { GCController::controllers() };
            self.known
                .retain(|(_, known)| connected.iter().any(|pad| std::ptr::eq(pad, &**known)));
            for pad in connected.iter() {
                if !self
                    .known
                    .iter()
                    .any(|(_, known)| std::ptr::eq(pad, &**known))
                {
                    // SAFETY: the array keeps the controller alive meanwhile.
                    let retained =
                        unsafe { Retained::retain((pad as *const GCController).cast_mut()) };
                    if let Some(retained) = retained {
                        self.known.push((self.next, retained));
                        self.next = self.next.wrapping_add(1);
                    }
                }
            }
            self.known
                .iter()
                .filter_map(|(id, pad)| describe(*id, pad))
                .collect()
        }
    }

    fn describe(id: u32, controller: &GCController) -> Option<Gamepad> {
        // SAFETY: these read properties of a live controller on its thread.
        unsafe {
            let pad = controller.extendedGamepad()?;
            let value = |button: Option<Retained<GCControllerButtonInput>>| {
                button.map_or(0., |button| {
                    if button.isPressed() {
                        button.value().max(0.5)
                    } else {
                        button.value().min(0.49)
                    }
                })
            };
            let cross = pad.dpad();
            let buttons = [
                Some(pad.buttonA()),
                Some(pad.buttonB()),
                Some(pad.buttonX()),
                Some(pad.buttonY()),
                Some(pad.leftShoulder()),
                Some(pad.rightShoulder()),
                Some(pad.leftTrigger()),
                Some(pad.rightTrigger()),
                pad.buttonOptions(),
                Some(pad.buttonMenu()),
                pad.leftThumbstickButton(),
                pad.rightThumbstickButton(),
                Some(cross.up()),
                Some(cross.down()),
                Some(cross.left()),
                Some(cross.right()),
                pad.buttonHome(),
            ];
            let (left, right) = (pad.leftThumbstick(), pad.rightThumbstick());
            let axes = [
                left.xAxis().value(),
                -left.yAxis().value(),
                right.xAxis().value(),
                -right.yAxis().value(),
            ];
            let name = controller
                .vendorName()
                .map_or_else(|| "Controller".to_owned(), |name| name.to_string());
            Some(Gamepad {
                id,
                name,
                standard: true,
                buttons: (0..).zip(buttons.map(value)).collect(),
                axes: (0..).zip(axes).collect(),
            })
        }
    }
}

/// Android delivers controller changes as key and motion events.
#[cfg(any(target_os = "android", test))]
pub(crate) mod android {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Default)]
    pub struct Controllers {
        pads: BTreeMap<i32, Gamepad>,
        motions: BTreeMap<i32, Motion>,
    }

    /// Axes of one joystick event. The system standardizes these names.
    #[derive(Clone, Copy, Default)]
    pub struct Motion {
        pub left: [f32; 2],
        pub right: [f32; 2],
        pub hat: [f32; 2],
        pub triggers: [f32; 2],
    }

    /// Whether an input source includes a controller. Its bits also carry the
    /// other roles of the same device, such as a keyboard.
    pub fn is_controller(source: u32) -> bool {
        const GAMEPAD: u32 = 0x400;
        const JOYSTICK: u32 = 0x0100_0000;
        source & (GAMEPAD | JOYSTICK) != 0
    }

    fn button(key: u32) -> Option<u16> {
        Some(match key {
            96 => 0,                      // A
            97 => 1,                      // B
            99 => 2,                      // X
            100 => 3,                     // Y
            102..=105 => key as u16 - 98, // L1, R1, L2, R2
            109 => 8,                     // Select
            108 => 9,                     // Start
            106 | 107 => key as u16 - 96, // Thumb buttons
            19 | 20 => key as u16 - 7,    // Up, down
            21 | 22 => key as u16 - 7,    // Left, right
            110 => 16,                    // Mode
            _ => return None,
        })
    }

    impl Controllers {
        fn pad(&mut self, device: i32, name: impl FnOnce() -> String) -> &mut Gamepad {
            self.pads.entry(device).or_insert_with(|| Gamepad {
                id: device as u32,
                name: name(),
                standard: true,
                ..Default::default()
            })
        }

        pub fn key(&mut self, device: i32, name: impl FnOnce() -> String, key: u32, down: bool) {
            let pad = self.pad(device, name);
            if let Some(button) = button(key) {
                pad.buttons.insert(button, f32::from(down));
            }
        }

        pub fn motion(&mut self, device: i32, name: impl FnOnce() -> String, motion: Motion) {
            // Some devices send these buttons as keys, and their axes stay at
            // zero. Only a change on the axis may release one.
            let before = self.motions.insert(device, motion).unwrap_or_default();
            let pad = self.pad(device, name);
            let sticks = motion.left.into_iter().chain(motion.right);
            pad.axes = (0..).zip(sticks).collect();
            let buttons = |motion: Motion| {
                let ([x, y], [left, right]) = (motion.hat, motion.triggers);
                [(6, left), (7, right), (12, -y), (13, y), (14, -x), (15, x)]
            };
            for ((button, value), (_, before)) in buttons(motion).into_iter().zip(buttons(before)) {
                if value != before {
                    pad.buttons.insert(button, value.max(0.));
                }
            }
        }

        /// Forget the devices that the system no longer lists.
        pub fn retain(&mut self, mut connected: impl FnMut(i32) -> bool) {
            self.pads.retain(|device, _| connected(*device));
            self.motions
                .retain(|device, _| self.pads.contains_key(device));
        }

        pub fn poll(&self) -> Vec<Gamepad> {
            self.pads.values().cloned().collect()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn android_events_become_a_standard_controller() {
            assert!(is_controller(0x501) && is_controller(0x0100_0010));
            assert!(!is_controller(0x1002) && !is_controller(0x101));
            let mut pads = Controllers::default();
            let name = || "Pad".to_owned();
            for (key, index) in [(96, 0), (100, 3), (102, 4), (105, 7), (106, 10), (107, 11)] {
                pads.key(5, name, key, true);
                assert_eq!(pads.poll()[0].down().collect::<Vec<_>>(), [index]);
                pads.key(5, name, key, false);
            }
            for (key, index) in [(19, 12), (20, 13), (21, 14), (22, 15), (108, 9), (109, 8)] {
                pads.key(5, name, key, true);
                assert_eq!(pads.poll()[0].down().collect::<Vec<_>>(), [index]);
                pads.key(5, name, key, false);
            }
            pads.motion(
                5,
                name,
                Motion {
                    left: [0.25, -1.],
                    hat: [-1., 0.],
                    triggers: [0., 0.75],
                    ..Default::default()
                },
            );
            let pad = pads.poll().remove(0);
            assert_eq!(pad.down().collect::<Vec<_>>(), [7, 14]);
            assert_eq!((pad.axes[&0], pad.axes[&1]), (0.25, -1.));
            pads.motion(5, name, Motion::default());
            pads.key(5, name, 104, true);
            let left = [-1., 0.];
            let motion = Motion {
                left,
                ..Default::default()
            };
            pads.motion(5, name, motion);
            assert_eq!(pads.poll()[0].down().collect::<Vec<_>>(), [6]);
            pads.key(9, name, 96, true);
            assert_eq!(pads.poll().len(), 2);
            pads.retain(|device| device == 9);
            assert_eq!(pads.poll()[0].id, 9);
        }
    }
}
