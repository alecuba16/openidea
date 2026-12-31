//! Device logcat: the device list and a stream of a device's log.
//!
//! Both mirror `src-tauri/src/commands/android.rs`, which needed a Tauri window for
//! cancellation. `adb` runs where the server does, so a client on another machine
//! reads the server's devices, not its own.
use crate::Host;
use ide_command::command;

use super::{Channel, blocking};
use ide_core::{IdeError, IdeResult, RequestId};

/// Devices `adb` sees, as the device picker lists them.
#[command(trust = trusted)]
pub async fn android_devices(host: &Host, window: &str) -> IdeResult<Vec<ide_android::AndroidDevice>> {
    host.require_trust(window)?;
    blocking(ide_android::devices).await
}

/// Follows `serial`'s log until the request is cancelled, in batches of lines.
/// `clear` empties the device's buffers first.
#[command(trust = trusted)]
pub async fn android_logcat(
    host: &Host,
    window: &str,
    request: RequestId,
    serial: String,
    clear: bool,
    on_lines: Channel<Vec<ide_android::LogcatLine>>,
) -> IdeResult<()> {
    host.require_trust(window)?;
    if serial.trim().is_empty() {
        return Err(IdeError::invalid("a device serial is required"));
    }
    let cancel = host.begin_request(request);
    let result = blocking(move || {
        ide_android::logcat(&serial, clear, &cancel, &mut |batch| {
            let _ = on_lines.send(batch);
        })
    })
    .await;
    host.end_request(request);
    result
}

ide_command::domain!(android: android_devices, android_logcat);
