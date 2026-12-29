use crate::menu::{Input, Menu};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::ProtocolObject, sel,
};
use objc2_app_kit::*;
use objc2_foundation::{
    NSBundle, NSNotification, NSObject, NSObjectProtocol, NSRunLoop, NSRunLoopCommonModes,
    NSString, NSTimer, ns_string,
};
use sonoxide_core::{
    BluetoothAccessRequest, Issue, Snapshot, Subscription, bluetooth_access, subscribe_snapshots,
};
use std::{
    cell::{Cell, RefCell},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

struct State {
    item: Retained<NSStatusItem>,
    subscription: RefCell<Option<Subscription<Snapshot>>>,
    displayed: RefCell<Option<Menu>>,
    observed: Cell<u64>,
    stop: Arc<AtomicBool>,
    bluetooth_request: RefCell<Option<BluetoothAccessRequest>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    struct Controller;

    unsafe impl NSObjectProtocol for Controller {}

    unsafe impl NSApplicationDelegate for Controller {
        #[unsafe(method(applicationWillTerminate:))]
        fn application_will_terminate(&self, _: &NSNotification) {
            self.ivars().subscription.take();
        }
    }

    impl Controller {
        #[unsafe(method(refresh:))]
        fn refresh(&self, _: &NSTimer) {
            if self.ivars().stop.load(Ordering::Relaxed) {
                NSApplication::sharedApplication(self.mtm()).terminate(None);
                return;
            }
            self.finish_bluetooth_request();
            self.update();
        }

        #[unsafe(method(requestBluetooth:))]
        fn request_bluetooth(&self, _: &NSMenuItem) {
            let request = BluetoothAccessRequest::new(self.mtm());
            self.ivars().bluetooth_request.replace(Some(request));
        }
    }
);

// Requesting access without a usage description terminates the process.
fn can_request_bluetooth() -> bool {
    NSBundle::mainBundle()
        .objectForInfoDictionaryKey(ns_string!("NSBluetoothAlwaysUsageDescription"))
        .is_some()
}

fn app_name(pid: i32) -> Option<String> {
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?
        .localizedName()
        .map(|s| s.to_string())
}

impl Controller {
    fn finish_bluetooth_request(&self) {
        let state = self.ivars();
        if state.bluetooth_request.borrow().is_none()
            || bluetooth_access() == Err(Issue::PermissionUndetermined)
        {
            return;
        }
        state.bluetooth_request.take();
        if let Some(subscription) = state.subscription.borrow().as_ref() {
            subscription.refresh();
        }
    }

    fn update(&self) {
        let state = self.ivars();
        let since_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let now = u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX);
        let Some(record) = state
            .subscription
            .borrow()
            .as_ref()
            .map(|s| s.recv_timeout(Duration::ZERO))
        else {
            return;
        };
        let view = match record {
            Ok(snapshot) => {
                state.observed.set(snapshot.observed_at_unix_ms);
                Menu::from_snapshot(&snapshot, now, app_name)
            }
            Err(e) if e.is_timeout() => {
                if !Menu::stale(state.observed.get(), now) {
                    return;
                }
                Menu::unavailable("Observations are stale")
            }
            Err(_) => {
                state.subscription.take();
                Menu::unavailable("Observer stopped")
            }
        };
        if state.displayed.borrow().as_ref() != Some(&view) {
            render(self, &state.item, &view);
            state.displayed.replace(Some(view));
        }
    }
}

fn render(controller: &Controller, item: &NSStatusItem, view: &Menu) {
    let mtm = controller.mtm();
    let (symbol, title, tooltip) = match view.input {
        Input::Active => ("mic.fill", "", "Sonoxide · Audio input active"),
        Input::Idle => ("mic", "", "Sonoxide · Audio input idle"),
        Input::Unknown => ("mic", "?", "Sonoxide · Audio input unknown"),
    };
    if let Some(button) = item.button(mtm) {
        let tooltip = NSString::from_str(tooltip);
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(symbol),
            Some(&tooltip),
        );
        button.setImage(image.as_deref());
        button.setImagePosition(NSCellImagePosition::ImageLeading);
        button.setTitle(&NSString::from_str(title));
        button.setToolTip(Some(&tooltip));
    }
    let menu = item.menu(mtm).unwrap_or_else(|| NSMenu::new(mtm));
    menu.removeAllItems();
    menu.setAutoenablesItems(false);
    for (heading, rows) in &view.sections {
        menu.addItem(&NSMenuItem::sectionHeaderWithTitle(
            &NSString::from_str(heading),
            mtm,
        ));
        for row in rows {
            let entry = NSMenuItem::new(mtm);
            entry.setTitle(&NSString::from_str(row));
            // Rows have no action. They stay enabled because AppKit dims disabled items.
            entry.setEnabled(true);
            menu.addItem(&entry);
        }
        menu.addItem(&NSMenuItem::separatorItem(mtm));
    }
    if view.bluetooth_undetermined && can_request_bluetooth() {
        let entry = NSMenuItem::new(mtm);
        entry.setTitle(ns_string!("Allow Bluetooth Access…"));
        // SAFETY: Controller implements the action, and run keeps it alive past the run loop.
        unsafe { entry.setTarget(Some(controller)) };
        // SAFETY: requestBluetooth: takes the sending NSMenuItem as its only argument.
        unsafe { entry.setAction(Some(sel!(requestBluetooth:))) };
        menu.addItem(&entry);
    }
    // SAFETY: The responder chain routes terminate: to NSApplication with the menu item as sender.
    unsafe {
        menu.addItemWithTitle_action_keyEquivalent(
            ns_string!("Quit Sonoxide"),
            Some(sel!(terminate:)),
            ns_string!("q"),
        );
    }
    if item.menu(mtm).is_none() {
        item.setMenu(Some(&menu));
    }
}

pub(crate) fn run() -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("AppKit requires the main thread")?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let subscription = subscribe_snapshots().map_err(|e| format!("Cannot observe audio: {e:?}"))?;
    let bar = NSStatusBar::systemStatusBar();
    let item = bar.statusItemWithLength(NSVariableStatusItemLength);
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
        signal_hook::flag::register(signal, stop.clone()).map_err(|e| e.to_string())?;
    }
    let controller = Controller::alloc(mtm).set_ivars(State {
        item,
        subscription: RefCell::new(Some(subscription)),
        displayed: RefCell::new(None),
        observed: 0.into(),
        stop,
        bluetooth_request: RefCell::new(None),
    });
    // SAFETY: NSObject's init takes no arguments, and the ivars are already set.
    let controller: Retained<Controller> = unsafe { msg_send![super(controller), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*controller)));
    controller.update();
    // SAFETY: The timer retains the controller, whose refresh: takes the timer as its argument.
    let timer = unsafe {
        NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
            0.25,
            &controller,
            sel!(refresh:),
            None,
            true,
        )
    };
    // The common modes keep refresh: firing during menu tracking.
    // SAFETY: AppKit initializes this constant before main.
    let modes = unsafe { NSRunLoopCommonModes };
    // SAFETY: The timer is added on the main thread to the main run loop, which retains it.
    unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, modes) };
    app.run();
    timer.invalidate();
    bar.removeStatusItem(&controller.ivars().item);
    Ok(())
}
