//! Accessibility backend trait and platform-specific stubs for exposing the
//! accessibility tree to assistive technologies.
#![no_std]
#![deny(unsafe_code)]

extern crate alloc;

#[cfg(feature = "backend")]
extern crate std;

use alloc::boxed::Box;

use mkapk_core::AccessibilityTree;

pub trait AccessibilityBackend {
    fn update_tree(&mut self, tree: &AccessibilityTree);
    fn post_notification(&mut self, notification: &str);
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NoopBackend;

impl AccessibilityBackend for NoopBackend {
    fn update_tree(&mut self, _tree: &AccessibilityTree) {}

    fn post_notification(&mut self, _notification: &str) {}
}

/// Prints updates to standard output, for debugging. The real macOS bridge is
/// `mkapk_mac::accessibility`.
#[cfg(feature = "backend")]
#[derive(Debug, Clone, Copy, Default)]
pub struct LogBackend;

#[cfg(feature = "backend")]
impl AccessibilityBackend for LogBackend {
    fn update_tree(&mut self, tree: &AccessibilityTree) {
        std::println!("{}", tree.root());
    }

    fn post_notification(&mut self, notification: &str) {
        std::println!("{notification}");
    }
}

#[cfg(all(feature = "backend", target_os = "macos"))]
pub type MacBackend = LogBackend;

#[cfg(all(feature = "backend", target_os = "windows"))]
pub type WinBackend = LogBackend;

/// The logging backend with the `backend` feature, otherwise one that does
/// nothing.
pub fn default_backend() -> Box<dyn AccessibilityBackend> {
    #[cfg(feature = "backend")]
    {
        Box::new(LogBackend)
    }

    #[cfg(not(feature = "backend"))]
    {
        Box::new(NoopBackend)
    }
}

#[cfg(test)]
mod tests {
    use alloc::boxed::Box;

    use mkapk_core::{AccessibilityNode, AccessibilityTree, Role, WidgetId};

    use super::{AccessibilityBackend, NoopBackend};

    #[test]
    fn noop_backend_accepts_tree() {
        let tree = AccessibilityTree::new(
            AccessibilityNode::new(WidgetId::new())
                .with_role(Role::Panel)
                .with_child(AccessibilityNode::new(WidgetId::new()).with_role(Role::Slider)),
        );

        let mut backend: Box<dyn AccessibilityBackend> = Box::new(NoopBackend);
        backend.update_tree(&tree);
    }
}
