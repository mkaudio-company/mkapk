//! A horizontal slider.

use mkapk_core::{CommandList, PaintCommand, Pointf, Rectf, Role, Sizef};
use mkapk_host::NormalizedValue;

use crate::Theme;
use crate::control::{ControlStyle, ParameterControl};

const TRACK_HEIGHT: f32 = 8.0;
const THUMB_SIZE: f32 = 16.0;

/// A horizontal slider, with its minimum on the left.
pub type Slider = ParameterControl<SliderStyle>;

/// The [`ControlStyle`] of a [`Slider`].
pub struct SliderStyle;

impl ControlStyle for SliderStyle {
    const ROLE: Role = Role::Slider;
    const PREFERRED_SIZE: Sizef = Sizef::new(200.0, 24.0);

    fn value_at(frame: Rectf, position: Pointf) -> f32 {
        (position.x - frame.origin.x) / frame.size.width
    }

    fn paint(theme: &Theme, frame: Rectf, value: NormalizedValue, commands: &mut CommandList) {
        let track_y = frame.origin.y + (frame.size.height - TRACK_HEIGHT) / 2.0;
        let track_rect = Rectf::new(
            Pointf::new(frame.origin.x, track_y),
            Sizef::new(frame.size.width, TRACK_HEIGHT),
        );

        commands.push(PaintCommand::FillRoundedRect {
            rect: track_rect,
            radius: TRACK_HEIGHT / 2.0,
            color: theme.surface,
        });

        let value = value.get() as f32;
        let fill_width = frame.size.width * value;
        if fill_width > 0.0 {
            let fill_rect = Rectf::new(
                Pointf::new(frame.origin.x, track_y),
                Sizef::new(fill_width, TRACK_HEIGHT),
            );
            commands.push(PaintCommand::FillRoundedRect {
                rect: fill_rect,
                radius: TRACK_HEIGHT / 2.0,
                color: theme.primary,
            });
        }

        let thumb_center_x = frame.origin.x + fill_width;
        let thumb_center_y = frame.origin.y + frame.size.height / 2.0;
        let thumb_rect = Rectf::new(
            Pointf::new(
                thumb_center_x - THUMB_SIZE / 2.0,
                thumb_center_y - THUMB_SIZE / 2.0,
            ),
            Sizef::new(THUMB_SIZE, THUMB_SIZE),
        );
        commands.push(PaintCommand::FillRoundedRect {
            rect: thumb_rect,
            radius: THUMB_SIZE / 2.0,
            color: theme.text,
        });
    }

    fn describe(value: NormalizedValue) -> String {
        format!("{:.0}%", value.get() * 100.0)
    }
}
