//! Notices of the system, and what happens when somebody presses one.

use nbk_desktop::Show;
use tauri::AppHandle;

/// Gets ready to hear about notices that somebody presses, also those from before the app started.
pub(super) fn begin(app: &AppHandle) {
    // The system would ask whoever is there whether it may.
    if super::driven::is() {
        return;
    }
    #[cfg(target_os = "macos")]
    mac::begin(app);
    let _ = app;
}

/// Shows one.
pub(super) fn show(app: &AppHandle, one: Show) {
    if super::driven::is() {
        return super::driven::notice(&one);
    }
    #[cfg(target_os = "macos")]
    mac::show(&one);
    #[cfg(windows)]
    windows::show(app, &one);
    #[cfg(target_os = "linux")]
    linux::show(app, one);
    let _ = app;
}

#[cfg(target_os = "macos")]
mod mac {
    use block2::{DynBlock, RcBlock};
    use nbk_desktop::{Opens, Show};
    use objc2::{
        AnyThread, DefinedClass, define_class, msg_send,
        rc::Retained,
        runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject},
    };
    use objc2_foundation::{NSBundle, NSDictionary, NSError, NSString, ns_string};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
        UNNotificationInterruptionLevel, UNNotificationPresentationOptions, UNNotificationRequest,
        UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter,
        UNUserNotificationCenterDelegate,
    };
    use tauri::AppHandle;

    /// Where a pressed notice leads, in what the system keeps for us.
    const OPENS: &str = "opens";
    const TRAY: &str = "tray";

    define_class!(
        // SAFETY: NSObject asks nothing of what is made from it, and this does not implement Drop.
        #[unsafe(super(NSObject))]
        #[name = "NodeBlackNotices"]
        #[ivars = AppHandle]
        struct Listener;

        unsafe impl NSObjectProtocol for Listener {}

        unsafe impl UNUserNotificationCenterDelegate for Listener {
            /// Without this, nothing is shown while a window of the app is in front.
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn in_front(
                &self,
                _center: &UNUserNotificationCenter,
                _notice: &UNNotification,
                done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
            ) {
                done.call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List
                    | UNNotificationPresentationOptions::Sound,));
            }

            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn pressed(
                &self,
                _center: &UNUserNotificationCenter,
                response: &UNNotificationResponse,
                done: &DynBlock<dyn Fn()>,
            ) {
                let info = response.notification().request().content().userInfo();
                let to = info.objectForKey(ns_string!(OPENS));
                let to = to
                    .and_then(|to| to.downcast::<NSString>().ok())
                    .map(|to| to.to_string());
                if let Some(to) = to {
                    let opens = if to == TRAY {
                        Opens::Tray
                    } else {
                        Opens::Page(to)
                    };
                    super::super::pressed(self.ivars(), &opens);
                }
                done.call(());
            }
        }
    );

    /// The system's own list. It ends a program that is no app and asks for it, such as one that
    /// was started from the build folder.
    fn center() -> Option<Retained<UNUserNotificationCenter>> {
        NSBundle::mainBundle().bundleIdentifier()?;
        Some(UNUserNotificationCenter::currentNotificationCenter())
    }

    pub(super) fn begin(app: &AppHandle) {
        let Some(center) = center() else { return };
        let listener = Listener::alloc().set_ivars(app.clone());
        // SAFETY: this is how every NSObject is made.
        let listener: Retained<Listener> = unsafe { msg_send![super(listener), init] };
        center.setDelegate(Some(ProtocolObject::from_ref(&*listener)));
        // The system does not hold on to it.
        std::mem::forget(listener);
    }

    fn wrong(error: *mut NSError) {
        // SAFETY: the system hands over an error or nothing, and it is there for this call.
        if let Some(error) = unsafe { error.as_ref() } {
            eprintln!("could not show a notice: {}", error.localizedDescription());
        }
    }

    pub(super) fn show(one: &Show) {
        let Some(center) = center() else {
            println!("notice: {} / {}", one.title, one.body);
            return;
        };
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&one.title));
        content.setBody(&NSString::from_str(&one.body));
        if one.quiet {
            content.setInterruptionLevel(UNNotificationInterruptionLevel::Passive);
        } else {
            content.setSound(Some(&UNNotificationSound::defaultSound()));
        }
        let to = match &one.opens {
            Opens::Page(to) => NSString::from_str(to),
            Opens::Tray => NSString::from_str(TRAY),
        };
        let info = NSDictionary::from_slices(&[ns_string!(OPENS)], &[&*to]);
        // SAFETY: it holds texts only, which can be stored.
        unsafe { content.setUserInfo(info.cast_unchecked::<AnyObject, AnyObject>()) };
        let id = NSString::from_str(&one.id);
        let request =
            UNNotificationRequest::requestWithIdentifier_content_trigger(&id, &content, None);

        // Asks the first time there is something to say, and answers at once after that.
        let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound;
        let add = RcBlock::new(move |yes: Bool, error: *mut NSError| {
            wrong(error);
            if yes.as_bool() {
                let done = RcBlock::new(|error: *mut NSError| wrong(error));
                UNUserNotificationCenter::currentNotificationCenter()
                    .addNotificationRequest_withCompletionHandler(&request, Some(&done));
            }
        });
        center.requestAuthorizationWithOptions_completionHandler(options, &add);
    }
}

#[cfg(windows)]
mod windows {
    use nbk_desktop::Show;
    use tauri::AppHandle;
    use tauri_winrt_notification::Toast;

    pub(super) fn show(app: &AppHandle, one: &Show) {
        let (of, opens) = (app.clone(), one.opens.clone());
        // The installer gives the app this name, and Windows shows nothing for one it does not know.
        let toast = Toast::new(&app.config().identifier)
            .title(&one.title)
            .text1(&one.body)
            .sound(if one.quiet {
                None
            } else {
                Some(tauri_winrt_notification::Sound::Default)
            })
            .on_activated(move |_| {
                super::super::pressed(&of, &opens);
                Ok(())
            });
        if let Err(error) = toast.show() {
            eprintln!("could not show a notice: {error}");
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use nbk_desktop::Show;
    use notify_rust::{Hint, Notification, Urgency};
    use tauri::AppHandle;

    pub(super) fn show(app: &AppHandle, one: Show) {
        let app = app.clone();
        // It waits until somebody presses the notice or takes it away.
        std::thread::spawn(move || {
            let mut notice = Notification::new();
            notice
                .summary(&one.title)
                .body(&one.body)
                .appname(&super::super::name(&app));
            notice.action("default", "Open");
            if one.quiet {
                notice.hint(Hint::SuppressSound(true)).urgency(Urgency::Low);
            }
            match notice.show() {
                Ok(shown) => shown.wait_for_action(|action| {
                    if action == "default" {
                        super::super::pressed(&app, &one.opens);
                    }
                }),
                Err(error) => eprintln!("could not show a notice: {error}"),
            }
        });
    }
}
