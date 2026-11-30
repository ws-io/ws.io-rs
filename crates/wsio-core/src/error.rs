use std::{
    error::Error,
    fmt,
    fmt::{
        Debug as FmtDebug,
        Display,
        Formatter,
    },
    time::Duration,
};

pub type WsIoBoxError = Box<dyn Error + Send + Sync + 'static>;
pub type WsIoResult<T> = anyhow::Result<T, WsIoError>;

/// [`Error::source`] exposes wrapped causes omitted from `Display`.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WsIoError {
    #[error("packet codec failed to {operation}")]
    Codec {
        operation: WsIoCodecOperation,
        #[source]
        source: WsIoBoxError,
    },

    #[error("event name cannot be empty")]
    EmptyEventName,

    #[error("{handler} handler failed")]
    Handler {
        handler: &'static str,
        #[source]
        source: WsIoBoxError,
    },

    #[error("{message}")]
    InvalidConfig {
        message: String,
        #[source]
        source: Option<WsIoBoxError>,
    },

    #[error("cannot {action} in state {state}")]
    InvalidState { action: &'static str, state: String },

    #[error("message exceeds {limit_name} ({size} > {limit} bytes)")]
    MessageTooLarge {
        limit: usize,
        limit_name: &'static str,
        size: usize,
    },

    /// The peer sent a well-formed message that violates the ws.io protocol.
    #[error("protocol error: {0}")]
    Protocol(String),

    #[error("{operation} timed out after {timeout:?}")]
    Timeout { operation: &'static str, timeout: Duration },

    /// Size-limit failures are reported as [`Self::MessageTooLarge`] instead.
    #[error("packet transformer failed to {operation}")]
    Transformer {
        operation: WsIoTransformerOperation,
        #[source]
        source: WsIoBoxError,
    },

    #[error("WebSocket transport failed")]
    WebSocket(#[from] tungstenite::Error),
}

impl WsIoError {
    #[inline]
    pub(crate) fn codec<E: Into<WsIoBoxError>>(operation: WsIoCodecOperation) -> impl FnOnce(E) -> Self {
        move |source| Self::Codec {
            operation,
            source: source.into(),
        }
    }

    #[inline]
    pub fn invalid_config(message: impl Into<String>) -> Self {
        Self::InvalidConfig {
            message: message.into(),
            source: None,
        }
    }

    #[inline]
    pub fn invalid_state(action: &'static str, state: impl FmtDebug) -> Self {
        Self::InvalidState {
            action,
            state: format!("{state:?}"),
        }
    }

    #[inline]
    pub(crate) fn transformer<E: Into<WsIoBoxError>>(operation: WsIoTransformerOperation) -> impl FnOnce(E) -> Self {
        move |source| Self::Transformer {
            operation,
            source: source.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WsIoCodecOperation {
    Decode,
    DecodeData,
    Encode,
    EncodeData,
}

impl Display for WsIoCodecOperation {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Decode => "decode packet",
            Self::DecodeData => "decode payload",
            Self::Encode => "encode packet",
            Self::EncodeData => "encode payload",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WsIoTransformerOperation {
    Decode,
    Encode,
}

impl Display for WsIoTransformerOperation {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Decode => "decode",
            Self::Encode => "encode",
        })
    }
}
