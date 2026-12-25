//! The parameter control behind [`Slider`](crate::Slider) and
//! [`Knob`](crate::Knob), which only differ in their [`ControlStyle`].

use core::cell::Cell;
use core::marker::PhantomData;

use mkapk_core::{
    AccessibilityNode, CommandList, EventResponse, LayoutConstraints, MouseButton, MouseEvent,
    PointerEvent, Pointf, Rectf, Role, Sizef, Widget, WidgetId,
};
use mkapk_host::{NormalizedValue, ParameterId};

use crate::Theme;

/// How a [`ParameterControl`] looks and reacts to the mouse.
pub trait ControlStyle: 'static {
    const ROLE: Role;
    const PREFERRED_SIZE: Sizef;

    /// The value for a mouse position, as a fraction of `frame`, which is
    /// never empty.
    fn value_at(frame: Rectf, position: Pointf) -> f32;

    fn paint(theme: &Theme, frame: Rectf, value: NormalizedValue, commands: &mut CommandList);

    /// The value as read out by assistive technologies.
    fn describe(value: NormalizedValue) -> String;
}

type ParameterCallback = Box<dyn FnMut(ParameterId, NormalizedValue)>;

/// A widget that edits one parameter by dragging.
pub struct ParameterControl<S> {
    id: WidgetId,
    parameter_id: ParameterId,
    value: Cell<NormalizedValue>,
    label: Option<String>,
    theme: Theme,
    frame: Cell<Rectf>,
    on_change: Cell<Option<ParameterCallback>>,
    style: PhantomData<S>,
}

impl<S: ControlStyle> ParameterControl<S> {
    pub fn new(parameter_id: ParameterId, value: NormalizedValue, theme: Theme) -> Self {
        Self {
            id: WidgetId::new(),
            parameter_id,
            value: Cell::new(value),
            label: None,
            theme,
            frame: Cell::new(Rectf::default()),
            on_change: Cell::new(None),
            style: PhantomData,
        }
    }

    pub fn set_frame(&self, frame: Rectf) {
        self.frame.set(frame);
    }

    pub fn value(&self) -> NormalizedValue {
        self.value.get()
    }

    /// Shows `value`, without calling the `on_changed` callback.
    pub fn set_value(&self, value: NormalizedValue) {
        self.value.set(value);
    }

    pub fn set_label(&mut self, label: impl Into<String>) {
        self.label = Some(label.into());
    }

    /// Sets the callback for changes made by the user, replacing any earlier
    /// one.
    pub fn on_changed<F>(&self, callback: F)
    where
        F: FnMut(ParameterId, NormalizedValue) + 'static,
    {
        self.on_change.set(Some(Box::new(callback)));
    }

    fn update_from(&self, position: Pointf) {
        let frame = self.frame.get();
        if is_empty(frame) {
            return;
        }
        let value = NormalizedValue::new(f64::from(S::value_at(frame, position)));
        self.value.set(value);
        call(&self.on_change, |callback| {
            callback(self.parameter_id, value)
        });
    }
}

impl<S: ControlStyle> Widget for ParameterControl<S> {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn layout(&self, _constraints: LayoutConstraints) -> Sizef {
        S::PREFERRED_SIZE
    }

    fn paint(&self, commands: &mut CommandList) {
        let frame = self.frame.get();
        if !is_empty(frame) {
            S::paint(&self.theme, frame, self.value.get(), commands);
        }
    }

    fn on_mouse_down(&mut self, event: &MouseEvent) -> EventResponse {
        if event.button != MouseButton::Left {
            return EventResponse::Bubble;
        }
        self.update_from(event.position);
        EventResponse::Handled
    }

    fn on_mouse_move(&mut self, event: &PointerEvent) -> EventResponse {
        self.update_from(event.position);
        EventResponse::Handled
    }

    fn accessibility(&self) -> AccessibilityNode {
        let mut node = AccessibilityNode::new(self.id)
            .with_role(S::ROLE)
            .with_value(S::describe(self.value.get()));
        node.label = self.label.clone();
        node
    }
}

pub(crate) fn is_empty(frame: Rectf) -> bool {
    frame.size.width <= 0.0 || frame.size.height <= 0.0
}

/// Runs the callback in `slot`, if any. The callback may replace itself.
pub(crate) fn call<F: ?Sized>(slot: &Cell<Option<Box<F>>>, run: impl FnOnce(&mut F)) {
    if let Some(mut callback) = slot.take() {
        run(&mut callback);
        slot.set(slot.take().or(Some(callback)));
    }
}
