//! "Sync with node.black" in the menu of a folder in Finder.
//!
//! This is a service, which every Mac app may offer. It is in the `Info.plist` of the app, so it
//! comes and goes with the app, and needs no signature and no extension that somebody has to allow.

use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, define_class, msg_send, rc::Retained,
    runtime::NSObject,
};
use objc2_app_kit::{NSApplication, NSPasteboard};
use objc2_foundation::{NSString, ns_string};
use std::path::PathBuf;
use tauri::{AppHandle, Url};

define_class!(
    // SAFETY: NSObject asks nothing of what is made from it, and this does not implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "NodeBlackFinder"]
    #[ivars = AppHandle]
    struct Finder;

    impl Finder {
        /// Called by the system with what is chosen in Finder. The name is in `mac.plist`.
        #[unsafe(method(syncFolder:userData:error:))]
        fn sync_folder(&self, board: &NSPasteboard, _data: Option<&NSString>, _error: *mut *mut NSString) {
            let folders = chosen(board);
            let app = self.ivars().clone();
            // Finder waits for this to return.
            std::thread::spawn(move || {
                for folder in folders {
                    if let Err(error) = super::bring(&app, &folder, None) {
                        eprintln!("could not sync {}: {error}", folder.display());
                    }
                }
            });
        }
    }
);

fn chosen(board: &NSPasteboard) -> Vec<PathBuf> {
    let items = board.pasteboardItems();
    let items = items.iter().flat_map(|items| items.to_vec());
    items
        .filter_map(|item| item.stringForType(ns_string!("public.file-url")))
        .filter_map(|text| Url::parse(&text.to_string()).ok()?.to_file_path().ok())
        .collect()
}

/// Tells the system who answers. It has to be on the main thread, where the app starts.
pub(super) fn begin(app: &AppHandle) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let finder = Finder::alloc().set_ivars(app.clone());
    // SAFETY: this is how every NSObject is made.
    let finder: Retained<Finder> = unsafe { msg_send![super(finder), init] };
    // SAFETY: it has the method that `mac.plist` names, and it is never freed, because the system
    // does not hold on to it.
    unsafe { NSApplication::sharedApplication(main).setServicesProvider(Some(&finder)) };
    std::mem::forget(finder);
}
