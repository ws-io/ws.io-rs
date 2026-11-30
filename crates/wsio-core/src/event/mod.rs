pub mod registry;

use crate::error::{
    WsIoError,
    WsIoResult,
};

/// Checks that a name can be used for a ws.io event.
///
/// # Errors
///
/// Returns [`WsIoError::EmptyEventName`] if `event` is empty.
pub fn validate_event_name(event: &str) -> WsIoResult<()> {
    if event.is_empty() {
        return Err(WsIoError::EmptyEventName);
    }

    Ok(())
}
