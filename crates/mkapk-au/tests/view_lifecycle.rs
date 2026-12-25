//! The Audio Unit view calls `PluginEditor::idle` until it is released.
//!
//! This has its own `main` because AppKit only deallocates views on the main
//! thread, which the default test harness doesn't run tests on.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
#[allow(unexpected_cfgs)]
fn main() {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;

    use core_foundation::runloop::{CFRunLoop, kCFRunLoopDefaultMode};
    use mkapk_au::editor::create_au_view;
    use mkapk_core::Sizef;
    use mkapk_host::{
        EditorHost, NormalizedValue, ParameterId, ParentWindowHandle, PluginEditor, SizeConstraints,
    };
    use objc::rc::autoreleasepool;
    use objc::runtime::Object;
    use objc::{msg_send, sel, sel_impl};

    #[derive(Default)]
    struct Counts {
        idle: Cell<u32>,
        closed: Cell<u32>,
    }

    struct CountingEditor(Rc<Counts>);

    impl PluginEditor for CountingEditor {
        fn open(&mut self, _parent: ParentWindowHandle, _host: &dyn EditorHost) {}
        fn close(&mut self) {
            self.0.closed.set(self.0.closed.get() + 1);
        }
        fn resize(&mut self, _size: Sizef) {}
        fn idle(&mut self) {
            self.0.idle.set(self.0.idle.get() + 1);
        }
        fn on_parameter_changed(&mut self, _id: ParameterId, _value: NormalizedValue) {}
        fn size_constraints(&self) -> SizeConstraints {
            SizeConstraints::default()
        }
    }

    let run_loop = || {
        autoreleasepool(|| unsafe {
            CFRunLoop::run_in_mode(kCFRunLoopDefaultMode, Duration::from_millis(200), false)
        })
    };

    let counts = Rc::new(Counts::default());
    let view = autoreleasepool(|| {
        create_au_view(Box::new(CountingEditor(counts.clone())), 10.0, 10.0) as *mut Object
    });
    assert!(!view.is_null());
    run_loop();
    assert!(counts.idle.get() >= 2, "idle runs while the view exists");

    autoreleasepool(|| {
        let _: () = unsafe { msg_send![view, release] };
    });
    let idle_at_close = counts.idle.get();
    run_loop();
    assert_eq!(
        counts.closed.get(),
        1,
        "releasing the view closes the editor"
    );
    assert_eq!(counts.idle.get(), idle_at_close, "the timer stopped");
    assert_eq!(Rc::strong_count(&counts), 1, "the editor was dropped");
    println!("view lifecycle ok");
}
