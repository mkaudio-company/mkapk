//! Built-in widget library: Slider, Knob, Button, Label, and default theme.
#![deny(unsafe_code)]

pub mod button;
pub mod control;
pub mod knob;
pub mod label;
pub mod slider;
pub mod theme;

pub use button::Button;
pub use control::{ControlStyle, ParameterControl};
pub use knob::Knob;
pub use label::Label;
pub use slider::Slider;
pub use theme::Theme;

#[cfg(test)]
mod tests {
    use mkapk_core::{AccessibilityNode, Role, Widget};
    use mkapk_host::{NormalizedValue, ParameterId};

    use super::*;

    fn assert_widget<T: Widget>(_: &T) {}

    #[test]
    fn slider_can_be_constructed_and_implements_widget() {
        let slider = Slider::new(ParameterId(1), NormalizedValue::new(0.5), Theme::default());
        assert_widget(&slider);
        assert_ne!(slider.id(), mkapk_core::WidgetId::default());
    }

    #[test]
    fn knob_can_be_constructed_and_implements_widget() {
        let knob = Knob::new(ParameterId(2), NormalizedValue::new(0.25), Theme::default());
        assert_widget(&knob);
        assert_ne!(knob.id(), mkapk_core::WidgetId::default());
    }

    #[test]
    fn button_can_be_constructed_and_implements_widget() {
        let button = Button::new("Click", Theme::default());
        assert_widget(&button);
        assert_ne!(button.id(), mkapk_core::WidgetId::default());
    }

    #[test]
    fn label_can_be_constructed_and_implements_widget() {
        let label = Label::new("Gain", Theme::default());
        assert_widget(&label);
        assert_ne!(label.id(), mkapk_core::WidgetId::default());
    }

    #[test]
    fn callback_can_replace_itself() {
        use std::cell::RefCell;
        use std::rc::Rc;

        let log = Rc::new(RefCell::new(Vec::new()));
        type Slot = core::cell::Cell<Option<Box<dyn FnMut()>>>;
        let slot: Rc<Slot> = Rc::default();
        let (inner_slot, first_log, second_log) = (slot.clone(), log.clone(), log.clone());
        slot.set(Some(Box::new(move || {
            first_log.borrow_mut().push(1);
            let second_log = second_log.clone();
            inner_slot.set(Some(Box::new(move || second_log.borrow_mut().push(2))));
        })));
        control::call(&slot, |callback| callback());
        control::call(&slot, |callback| callback());
        control::call(&slot, |callback| callback());
        assert_eq!(*log.borrow(), [1, 2, 2]);
    }

    #[test]
    fn dragging_a_slider_reports_the_new_value() {
        use mkapk_core::{Modifiers, MouseButton, MouseEvent, Pointf, Rectf, Sizef};
        use std::cell::RefCell;
        use std::rc::Rc;

        let mut slider = Slider::new(ParameterId(1), NormalizedValue::new(0.0), Theme::default());
        slider.set_frame(Rectf::new(Pointf::new(10.0, 0.0), Sizef::new(100.0, 20.0)));
        let changes = Rc::new(RefCell::new(Vec::new()));
        let changes_in_callback = changes.clone();
        slider.on_changed(move |id, value| changes_in_callback.borrow_mut().push((id, value)));
        slider.on_mouse_down(&MouseEvent {
            button: MouseButton::Left,
            position: Pointf::new(35.0, 5.0),
            modifiers: Modifiers::default(),
            click_count: 1,
        });
        assert_eq!(
            *changes.borrow(),
            [(ParameterId(1), NormalizedValue::new(0.25))]
        );
    }

    #[test]
    fn labels_draw_their_own_text_layout() {
        use mkapk_core::{CommandList, LayoutConstraints, PaintCommand, TextLayoutId};

        let mut label = Label::new("\u{d55c}\u{ae00}", Theme::default());
        label.set_text_layout(TextLayoutId(7));
        let mut commands = CommandList::new();
        label.paint(&mut commands);
        assert!(commands.iter().any(|command| matches!(
            command,
            PaintCommand::DrawText { text, .. } if *text == TextLayoutId(7)
        )));
        // Sized by characters, not by UTF-8 bytes.
        let two_letters = Label::new("ab", Theme::default());
        let constraints = LayoutConstraints::default();
        assert_eq!(label.layout(constraints), two_letters.layout(constraints));
    }

    #[test]
    fn slider_accessibility_uses_role_label_and_percentage_value() {
        let mut slider = Slider::new(ParameterId(1), NormalizedValue::new(0.75), Theme::default());
        slider.set_label("Gain");
        let node = slider.accessibility();
        assert_eq!(node.role, Role::Slider);
        assert_eq!(node.label.as_deref(), Some("Gain"));
        assert_eq!(node.value.as_deref(), Some("75%"));
    }

    #[test]
    fn knob_accessibility_uses_role_label_and_value() {
        let mut knob = Knob::new(ParameterId(2), NormalizedValue::new(0.25), Theme::default());
        knob.set_label("Tone");
        let node = knob.accessibility();
        assert_eq!(node.role, Role::Knob);
        assert_eq!(node.label.as_deref(), Some("Tone"));
        assert_eq!(node.value.as_deref(), Some("0.25"));
    }

    #[test]
    fn button_accessibility_uses_role_and_label() {
        let button = Button::new("Click Me", Theme::default());
        let node = button.accessibility();
        assert_eq!(node.role, Role::Button);
        assert_eq!(node.label.as_deref(), Some("Click Me"));
    }

    #[test]
    fn label_accessibility_uses_role_and_text() {
        let label = Label::new("Master", Theme::default());
        let node = label.accessibility();
        assert_eq!(node.role, Role::Label);
        assert_eq!(node.label.as_deref(), Some("Master"));
    }

    #[test]
    fn widget_trait_accessibility_can_be_called_explicitly() {
        let button = Button::new("Click", Theme::default());
        let node: AccessibilityNode = mkapk_core::Widget::accessibility(&button);
        assert_eq!(node.role, Role::Button);
    }
}
