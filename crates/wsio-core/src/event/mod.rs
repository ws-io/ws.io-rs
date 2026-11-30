pub mod registry;

use crate::error::{
    WsIoError,
    WsIoResult,
};

/// # Errors
///
/// Returns [`WsIoError::EmptyEventName`] if `event` is empty.
pub fn validate_event_name(event: &str) -> WsIoResult<()> {
    if event.is_empty() {
        return Err(WsIoError::EmptyEventName);
    }

    Ok(())
}
