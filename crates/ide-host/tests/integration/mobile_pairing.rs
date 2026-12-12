//! The `mobile_*` commands (TS src-tauri/src/mobile.rs): the pairing code
//! the Pair dialog shows, the paired devices, and removing one. The
//! listener binds loopback (`OPENIDEA_PAIR_LOOPBACK`, the TS LOOPBACK_ENV)
//! so the whole flow runs on one machine without relays.

use crate::common;

use ide_host::Host;
use std::sync::Arc;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pairs_lists_and_removes_a_device() {
    unsafe { std::env::remove_var("OPENIDEA_PAIR_LOOPBACK") };
    unsafe { std::env::set_var("OPENIDEA_PAIR_LOOPBACK", "1") };
    let tmp = tempfile::tempdir().unwrap();
    let host = Arc::new(Host::new(common::host_config(tmp.path())));

    // A device stored by hand, as a paired phone's store entry: the first pair starts the
    // listener, which adopts the store, so it must be there beforehand (TS mobile.rs).
    let devices_file = tmp.path().join("config").join("mobile-devices.json");
    let device = ide_pair::Device { id: "phone1".into(), name: "Pixel".into(), paired_at: 1_700_000_000 };
    ide_pair::DeviceStore::load(&devices_file).add(device.clone()).unwrap();

    let first = ide_host::ops::mobile::mobile_pair(&host).await.unwrap();
    assert!(first.ticket.starts_with("openidea-pair:"));
    assert!(first.qr_svg.contains("<svg"));
    assert!(first.expires_in_secs <= 300);
    assert!(!first.desktop.is_empty());
    // Asking again while the code still works gives the same code (TS mobile_pair).
    let again = ide_host::ops::mobile::mobile_pair(&host).await.unwrap();
    assert_eq!(again.ticket, first.ticket);

    assert!(ide_host::ops::mobile::mobile_devices(&host).await.unwrap().len() == 1);
    let listed = ide_host::ops::mobile::mobile_devices(&host).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].id.as_str(), listed[0].name.as_str()), (device.id.as_str(), device.name.as_str()));
    assert_eq!(listed[0].paired_at_ms, 1_700_000_000_000.0);
    assert!(!listed[0].online);

    ide_host::ops::mobile::mobile_device_remove(&host, "phone1".into()).await.unwrap();
    assert!(ide_host::ops::mobile::mobile_devices(&host).await.unwrap().is_empty());

    // Stopping the current code does not fail, and a fresh one differs.
    ide_host::ops::mobile::mobile_cancel_pairing(&host).await.unwrap();
    let fresh = ide_host::ops::mobile::mobile_pair(&host).await.unwrap();
    assert_ne!(fresh.ticket, first.ticket);
    unsafe { std::env::remove_var("OPENIDEA_PAIR_LOOPBACK") };
}
