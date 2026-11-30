use super::*;

#[test]
fn request_path_is_resolved_before_building() {
    let builder = WsIoServer::builder().request_path("custom//ws/").unwrap();
    assert_eq!(builder.config.request_path, "/custom/ws");
    assert!(WsIoServer::builder().request_path("/a/../b").is_err());
}
