//! macOS menu bar status item for `openidea-server --web`.
//!
//! While the web server serves, a template-icon `NSStatusItem` sits near the clock showing
//! the bound address, an "Open web UI" item for the default browser, and a "Stop server"
//! item that fires the same graceful shutdown as Ctrl-C. AppKit owns the main thread: the
//! server runs on a helper thread and, once it returns, exits the process, which also ends
//! the event loop held here.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSStatusBar,
    NSStatusBarButton, NSStatusItem, NSVariableStatusItemLength, NSWorkspace,
};
use objc2_foundation::{NSBundle, NSData, NSString, NSURL};
use std::path::PathBuf;

use super::{MenubarHandle, WebServerConfig};

/// Runs the web server with the menu bar status item when the process can own one.
///
/// Two macOS realities decide the path:
/// - `-[NSApplication init]` reads the process bundle; without one (a bare CLI binary) SkyLight
///   dereferences NULL and segfaults.
/// - SystemUIServer gives status items only to processes with an app context, so a background-only
///   CLI cannot host one even when AppKit calls succeed.
/// A bundled server (an `.app` wrapper, `LSUIElement` so no Dock icon) takes the full menu bar;
/// a bare binary falls back to running the server inline, with one stderr line saying why.
pub fn run(config: WebServerConfig, base: PathBuf) -> i32 {
    let Some(mtm) = MainThreadMarker::new() else {
        return run_inline(config, base, None);
    };
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        eprintln!("menu bar item unavailable: run openidea-server from an app bundle to get one; serving without it");
        return run_inline(config, base, None);
    }
    let handle = MenubarHandle::new();
    let server_handle = handle.clone();
    std::thread::spawn(move || {
        let code = run_inline(config, base, Some(server_handle));
        // The main thread is parked in the AppKit event loop; this is what ends it.
        std::process::exit(code);
    });
    let app = NSApplication::sharedApplication(mtm);
    // Menu bar item only: no Dock icon, no focus stealing.
    app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    install_status_item(mtm, &handle);
    app.run();
    0
}

/// Builds the runtime and runs `web_server::run` on the calling thread.
fn run_inline(config: WebServerConfig, base: PathBuf, menubar: Option<MenubarHandle>) -> i32 {
    let worker_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(2, 8);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(worker_threads)
        .max_blocking_threads(32)
        .enable_all()
        .build()
        .expect("tokio runtime");
    runtime.block_on(super::run(config, base, menubar))
}

/// What the menu actions need: the server's reported address/URL and its shutdown switch.
struct MenuIvars {
    handle: MenubarHandle,
    status_row: Retained<NSMenuItem>,
}

define_class!(
    // SAFETY:
    // - The superclass NSObject has no subclassing requirements.
    // - The ivars are thread-safe.
    // - The class does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = objc2::MainThreadOnly]
    #[ivars = MenuIvars]
    struct MenuTarget;

    unsafe impl NSObjectProtocol for MenuTarget {}

    // Registered as the menu's delegate: AppKit calls `menuNeedsUpdate:` on every open, which
    // refreshes the address row. Implemented inside `define_class!` (not as a bare trait impl)
    // so the selector gets a real method IMP.
    unsafe impl NSMenuDelegate for MenuTarget {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, _menu: &NSMenu) {
            let title = match self.ivars().handle.info() {
                Some(info) => format!("OpenIDEA server running on {}", info.address),
                None => "OpenIDEA server starting...".to_owned(),
            };
            self.ivars().status_row.setTitle(&NSString::from_str(&title));
        }
    }

    impl MenuTarget {
        #[unsafe(method(openWebUI:))]
        fn open_web_ui(&self, _sender: Option<&AnyObject>) {
            let _ = _sender;
            if let Some(info) = self.ivars().handle.info() {
                let url = NSString::from_str(&info.url);
                if let Some(url) = NSURL::URLWithString(&url) {
                    NSWorkspace::sharedWorkspace().openURL(&url);
                }
            }
        }

        #[unsafe(method(stopServer:))]
        fn stop_server(&self, _sender: Option<&AnyObject>) {
            let _ = _sender;
            self.ivars().handle.trigger_shutdown();
        }
    }
);

impl MenuTarget {
    fn new(mtm: MainThreadMarker, handle: MenubarHandle, status_row: Retained<NSMenuItem>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(MenuIvars { handle, status_row });
        // SAFETY: calling `init` on a freshly allocated object is the designated initializer
        // pattern NSObject supports; the ivars were set before this call.
        unsafe { msg_send![super(this), init] }
    }
}

fn install_status_item(mtm: MainThreadMarker, handle: &MenubarHandle) {
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);

    let status_row = NSMenuItem::new(mtm);
    status_row.setEnabled(false);
    menu.addItem(&status_row);

    let target = MenuTarget::new(mtm, handle.clone(), status_row.clone());
    let target_object: Retained<AnyObject> = target.clone().into();

    let open_item = unsafe {
        // SAFETY: designated initializer on a freshly allocated NSMenuItem.
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str("Open web UI"),
            Some(sel!(openWebUI:)),
            &NSString::from_str(""),
        )
    };
    // SAFETY: `target_object` is a valid NSObject living as long as this function's leaks below.
    unsafe { open_item.setTarget(Some(&target_object)) };
    menu.addItem(&open_item);

    menu.addItem(&NSMenuItem::separatorItem(mtm));

    let stop_item = unsafe {
        // SAFETY: as above.
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str("Stop server"),
            Some(sel!(stopServer:)),
            &NSString::from_str(""),
        )
    };
    unsafe { stop_item.setTarget(Some(&target_object)) };
    menu.addItem(&stop_item);

    // The delegate property is weak: `target` is kept alive by the leaks at the end.
    menu.setDelegate(Some(ProtocolObject::from_ref(&*target)));

    let item: Retained<NSStatusItem> = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    item.setMenu(Some(&menu));

    let button: Option<Retained<NSStatusBarButton>> = item.button(mtm);
    if let Some(button) = button.as_ref() {
        let data = NSData::with_bytes(include_bytes!("../../resources/openidea-menubar.png"));
        let image = NSImage::initWithData(NSImage::alloc(), &data);
        // Template: black artwork with alpha, tinted to match the menu bar in light and dark mode.
        if let Some(image) = image.as_ref() {
            image.setTemplate(true);
            button.setImage(Some(image));
        }
    }

    // The status bar does not retain the item: keep it (and with it the menu, its target
    // and the button image) for the process lifetime.
    std::mem::forget((item, menu, target, target_object, status_row));
}
