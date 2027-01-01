//! The network listener (#978). `support` is the reusable client side: a
//! running listener over a temp db, a TLS client that pins the daemon's
//! certificate, and a WebSocket-as-bytes adapter for the frame helpers of
//! `transport/tests/support.rs`; `support_http` has hand-written HTTP and
//! WebSocket bytes, `support_ws` a frame-speaking WebSocket client and
//! `support_log` an in-memory tracing capture.

mod auth;
mod chunking;
mod client;
mod client_design;
mod client_fs;
mod client_pair;
mod keepalive;
mod limits;
mod logs;
mod origin;
mod pair;
mod peer_accept;
mod peer_connect;
mod peer_dial;
mod peer_dial_calls;
mod peer_dial_refusals;
mod peer_dial_support;
mod peer_hello;
mod peer_lifecycle;
mod peer_list_rooms;
mod peer_list_rooms_status;
mod peer_listing_verbs;
mod peer_mail;
mod peer_mail_ending;
mod peer_mail_outbox;
mod peer_mail_routing;
mod peer_mail_send;
mod peer_mail_support;
mod peer_rooms;
mod peer_scope;
mod peer_support;
mod protocol;
mod rate_limit;
mod revocation;
mod shutdown;
mod slots;
mod smoke;
mod stalled;
mod support;
mod support_http;
mod support_log;
mod support_ws;
