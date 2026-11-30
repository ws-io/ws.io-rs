use crate::settings::WsIoServerSettings;

#[derive(Debug)]
pub(crate) struct WsIoServerConfig {
    pub(crate) request_path: String,
    pub(crate) settings: WsIoServerSettings,
}
