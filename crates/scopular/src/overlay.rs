//! The crosshair overlay. Real engine on Windows; a stand-in elsewhere so the
//! window can be developed and previewed on Linux.

#[cfg(windows)]
pub use crate::overlay_win::Overlay;

#[cfg(not(windows))]
pub use stub::Overlay;

#[cfg(not(windows))]
mod stub {
    use crate::shared::{Sink, Status, Store, UiEvent};
    use std::sync::Arc;

    pub struct Overlay {
        store: Arc<Store>,
        sink: Sink,
    }

    impl Overlay {
        pub fn start(store: Arc<Store>, sink: Sink) -> Overlay {
            let o = Overlay { store, sink };
            o.refresh();
            o
        }

        /// Reports a plausible status so the status bar can be previewed.
        pub fn refresh(&self) {
            let exe = "EscapeFromTarkov.exe";
            let status = {
                let c = self.store.lock();
                let r = c.resolve(Some(exe), false);
                Status {
                    focused_exe: exe.into(),
                    crosshair: c.crosshair(&r.crosshair_id).map(|x| x.name.clone()).unwrap_or_default(),
                    profile: r.profile,
                    visible: r.visible,
                    fullscreen_warning: None,
                    hotkey_errors: Default::default(),
                }
            };
            (self.sink)(UiEvent::Status(status));
        }

        pub fn notify(&self, title: &str, text: &str) {
            eprintln!("[notification] {title}: {text}");
        }

        pub fn quit(self) {}
    }
}
