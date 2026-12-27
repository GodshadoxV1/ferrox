//! Intégration macOS : application Cocoa exigée par CEF, barre de menus, liens ouverts par le système.

use crate::app::{Ev, emit};
use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::{NSApplication, NSApplicationDelegate, NSEvent, NSEventModifierFlags, NSMenu, NSMenuItem};
use objc2_foundation::{NSArray, NSString, NSURL};
use std::cell::Cell;

define_class!(
    #[unsafe(super(NSApplication))]
    #[ivars = Cell<bool>]
    struct FerroxApp;

    impl FerroxApp {
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            // Chromium doit savoir s'il est appelé depuis le traitement d'un évènement.
            let before = self.ivars().replace(true);
            let _: () = unsafe { msg_send![super(self), sendEvent: event] };
            self.ivars().set(before);
        }

        // L'implémentation d'origine appelle exit() sans laisser Chromium se fermer.
        #[unsafe(method(terminate:))]
        fn terminate(&self, _sender: Option<&AnyObject>) {
            emit(Ev::Act("quitter"));
        }
    }

    unsafe impl CrAppProtocol for FerroxApp {
        #[unsafe(method(isHandlingSendEvent))]
        unsafe fn _is_handling_send_event(&self) -> Bool {
            self.ivars().get().into()
        }
    }

    unsafe impl CrAppControlProtocol for FerroxApp {
        #[unsafe(method(setHandlingSendEvent:))]
        unsafe fn _set_handling_send_event(&self, on: Bool) {
            self.ivars().set(on.as_bool());
        }
    }

    unsafe impl CefAppProtocol for FerroxApp {}
);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    pub struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationSupportsSecureRestorableState:))]
        fn secure_restorable_state(&self, _app: &NSApplication) -> bool {
            true
        }

        /// Lien cliqué dans une autre application, ou fichier HTML ouvert depuis le Finder.
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _app: &NSApplication, urls: &NSArray<NSURL>) {
            let urls: Vec<String> =
                urls.to_vec().iter().filter_map(|u| u.absoluteString()).map(|s| s.to_string()).collect();
            if !urls.is_empty() {
                emit(Ev::Relaunch(urls));
            }
        }
    }
);

fn main_thread() -> MainThreadMarker {
    MainThreadMarker::new().expect("fil principal")
}

/// À appeler avant `initialize` : le premier `sharedApplication` fixe la classe de l'application.
pub fn create_app() {
    let app: Retained<NSApplication> = unsafe { msg_send![FerroxApp::class(), sharedApplication] };
    assert!(app.isKindOfClass(FerroxApp::class()), "NSApplication créée trop tôt");
}

/// À appeler après `initialize`. Cocoa ne retient pas le délégué : garder la valeur rendue.
pub fn finish_app() -> Retained<Delegate> {
    let mtm = main_thread();
    let delegate: Retained<Delegate> = unsafe { msg_send![super(Delegate::alloc(mtm).set_ivars(())), init] };
    let app = NSApplication::sharedApplication(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.setMainMenu(Some(&menu_bar(mtm)));
    delegate
}

/// Sans ces menus, ⌘C, ⌘V, ⌘A… ne parviennent pas aux champs de saisie.
fn menu_bar(mtm: MainThreadMarker) -> Retained<NSMenu> {
    let (cmd, shift, option) =
        (NSEventModifierFlags::Command, NSEventModifierFlags::Shift, NSEventModifierFlags::Option);
    type Entry<'a> = (&'a str, Sel, &'a str, NSEventModifierFlags);
    let menus: [(&str, &[Entry]); 3] = [
        (
            "Ferrox",
            &[
                ("Masquer Ferrox", sel!(hide:), "h", cmd),
                ("Masquer les autres", sel!(hideOtherApplications:), "h", cmd.union(option)),
                ("Tout afficher", sel!(unhideAllApplications:), "", cmd),
                ("Quitter Ferrox", sel!(terminate:), "q", cmd),
            ],
        ),
        (
            "Édition",
            &[
                ("Annuler", sel!(undo:), "z", cmd),
                ("Rétablir", sel!(redo:), "z", cmd.union(shift)),
                ("Couper", sel!(cut:), "x", cmd),
                ("Copier", sel!(copy:), "c", cmd),
                ("Coller", sel!(paste:), "v", cmd),
                ("Coller sans mise en forme", sel!(pasteAndMatchStyle:), "v", cmd.union(shift)),
                ("Tout sélectionner", sel!(selectAll:), "a", cmd),
            ],
        ),
        (
            "Fenêtre",
            &[
                ("Placer dans le Dock", sel!(performMiniaturize:), "m", cmd),
                ("Réduire/agrandir", sel!(performZoom:), "", cmd),
            ],
        ),
    ];
    let bar = NSMenu::new(mtm);
    for (title, entries) in menus {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(crate::langue::tr(title)));
        for &(label, action, key, modifiers) in entries {
            let item = unsafe {
                menu.addItemWithTitle_action_keyEquivalent(
                    &NSString::from_str(crate::langue::tr(label)),
                    Some(action),
                    &NSString::from_str(key),
                )
            };
            item.setKeyEquivalentModifierMask(modifiers);
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
    }
    bar
}
