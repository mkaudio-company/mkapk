//! A push button.

use core::cell::Cell;

use mkapk_core::{
    AccessibilityNode, CommandList, EventResponse, LayoutConstraints, MouseButton, MouseEvent,
    PaintCommand, Pointf, Rectf, Role, Sizef, TextLayoutId, Widget, WidgetId,
};

use crate::Theme;
use crate::control::{call, is_empty};

const MIN_BUTTON_WIDTH: f32 = 80.0;
const BUTTON_HEIGHT: f32 = 36.0;

pub struct Button {
    id: WidgetId,
    label: String,
    text_layout: TextLayoutId,
    theme: Theme,
    frame: Cell<Rectf>,
    on_click: Cell<Option<Box<dyn FnMut()>>>,
}

impl Button {
    pub fn new(label: impl Into<String>, theme: Theme) -> Self {
        Self {
            id: WidgetId::new(),
            label: label.into(),
            text_layout: TextLayoutId(0),
            theme,
            frame: Cell::new(Rectf::default()),
            on_click: Cell::new(None),
        }
    }

    pub fn set_frame(&self, frame: Rectf) {
        self.frame.set(frame);
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn set_label(&mut self, label: impl Into<String>) {
        self.label = label.into();
    }

    /// Selects the registered text layout to draw, id 0 by default. Widgets
    /// with different texts need different ids.
    pub fn set_text_layout(&mut self, text_layout: TextLayoutId) {
        self.text_layout = text_layout;
    }

    pub fn on_click<F>(&self, callback: F)
    where
        F: FnMut() + 'static,
    {
        self.on_click.set(Some(Box::new(callback)));
    }
}

impl Widget for Button {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn layout(&self, _constraints: LayoutConstraints) -> Sizef {
        let text_width = self.theme.estimate_text_width(&self.label);
        let width = (text_width + self.theme.padding.horizontal()).max(MIN_BUTTON_WIDTH);
        Sizef::new(width, BUTTON_HEIGHT)
    }

    fn paint(&self, commands: &mut CommandList) {
        let frame = self.frame.get();
        if is_empty(frame) {
            return;
        }

        commands.push(PaintCommand::FillRoundedRect {
            rect: frame,
            radius: self.theme.corner_radius,
            color: self.theme.surface,
        });

        commands.push(PaintCommand::StrokeRoundedRect {
            rect: frame,
            radius: self.theme.corner_radius,
            color: self.theme.border,
            width: self.theme.border_width,
        });

        commands.push(PaintCommand::DrawText {
            position: Pointf::new(
                frame.origin.x + self.theme.padding.left,
                frame.origin.y + self.theme.padding.top,
            ),
            text: self.text_layout,
        });
    }

    fn on_mouse_down(&mut self, event: &MouseEvent) -> EventResponse {
        if event.button != MouseButton::Left {
            return EventResponse::Bubble;
        }
        let frame = self.frame.get();
        if !frame.contains(event.position) {
            return EventResponse::Bubble;
        }
        call(&self.on_click, |callback| callback());
        EventResponse::Handled
    }

    fn accessibility(&self) -> AccessibilityNode {
        AccessibilityNode::new(self.id)
            .with_role(Role::Button)
            .with_label(self.label.clone())
    }
}
