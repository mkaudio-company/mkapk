//! A rotary knob.

use core::f32::consts::PI;

use mkapk_core::{CommandList, PaintCommand, Pointf, Rectf, Role, Sizef};
use mkapk_host::NormalizedValue;

use crate::Theme;
use crate::control::{ControlStyle, ParameterControl};

const INDICATOR_RADIUS: f32 = 5.0;

/// A rotary knob, turned by dragging vertically.
pub type Knob = ParameterControl<KnobStyle>;

/// The [`ControlStyle`] of a [`Knob`].
pub struct KnobStyle;

impl ControlStyle for KnobStyle {
    const ROLE: Role = Role::Knob;
    const PREFERRED_SIZE: Sizef = Sizef::new(60.0, 60.0);

    fn value_at(frame: Rectf, position: Pointf) -> f32 {
        1.0 - (position.y - frame.origin.y) / frame.size.height
    }

    fn paint(theme: &Theme, frame: Rectf, value: NormalizedValue, commands: &mut CommandList) {
        let radius = (frame.size.width / 2.0).min(frame.size.height / 2.0);
        let center_x = frame.origin.x + frame.size.width / 2.0;
        let center_y = frame.origin.y + frame.size.height / 2.0;

        commands.push(PaintCommand::FillRoundedRect {
            rect: frame,
            radius,
            color: theme.surface,
        });

        commands.push(PaintCommand::StrokeRoundedRect {
            rect: frame,
            radius,
            color: theme.border,
            width: theme.border_width,
        });

        let value = value.get() as f32;
        // Rotated 90 degrees left (counterclockwise) from the naive
        // -135 degree start: without this, the indicator sweeps from
        // ~10:30 to ~7:30 the long way around through the right side,
        // leaving the gap at 9 o'clock instead of at the bottom. With the
        // extra -PI/2, the indicator instead runs from ~7:30 (min) through
        // 12 o'clock (mid) to ~4:30 (max), the conventional hardware-knob
        // layout with the gap centered at the bottom.
        let start_angle = -3.0 * PI / 4.0 - PI / 2.0;
        let sweep = 3.0 * PI / 2.0;
        let angle = start_angle + value * sweep;
        let indicator_distance = radius - INDICATOR_RADIUS - theme.border_width;
        let indicator_x = center_x + indicator_distance * angle.cos();
        let indicator_y = center_y + indicator_distance * angle.sin();

        let indicator_rect = Rectf::new(
            Pointf::new(
                indicator_x - INDICATOR_RADIUS,
                indicator_y - INDICATOR_RADIUS,
            ),
            Sizef::new(INDICATOR_RADIUS * 2.0, INDICATOR_RADIUS * 2.0),
        );
        commands.push(PaintCommand::FillRoundedRect {
            rect: indicator_rect,
            radius: INDICATOR_RADIUS,
            color: theme.primary,
        });
    }

    fn describe(value: NormalizedValue) -> String {
        format!("{:.2}", value.get())
    }
}
