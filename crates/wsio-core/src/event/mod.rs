pub mod registry;

use crate::error::{
    WsIoError,
    WsIoResult,
};

pub fn validate_event_name(event: &str) -> WsIoResult<()> {
    if event.is_empty() {
        return Err(WsIoError::EmptyEventName);
    }

    Ok(())
}
