//! Tests of the client router (#797). `support` holds the fakes: a peer
//! connection that records the calls it is sent, and a local client.

mod ask;
mod capture;
mod peers;
mod routing;

pub(crate) mod support {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use parking_lot::Mutex;
    use skein_proto::request::Response;
    use skein_proto::wire::{Capability, ClientCall, ClientKind};

    use crate::agent_api::client::{ClientRequests, Rect, Shot, WebviewCapture};
    use crate::agent_api::state::AgentRequest;
    use crate::client_router::{ClientRouter, PeerHandle, PeerSender};

    /// A connection that records every call and can be told to refuse them.
    #[derive(Default)]
    pub struct FakePeer {
        pub sent: Mutex<Vec<(u32, ClientCall)>>,
        pub refuse: AtomicBool,
    }

    impl PeerSender for FakePeer {
        fn send_call(&self, channel: u32, call: &ClientCall) -> Result<(), String> {
            if self.refuse.load(Ordering::SeqCst) {
                return Err("connection closing".to_owned());
            }
            self.sent.lock().push((channel, call.clone()));
            Ok(())
        }
    }

    impl FakePeer {
        pub fn calls(&self) -> usize {
            self.sent.lock().len()
        }

        /// Wait for the `n`th call (0-based) and answer it.
        pub async fn answer(&self, handle: &PeerHandle, n: usize, response: Response) {
            let channel = loop {
                if let Some((channel, _)) = self.sent.lock().get(n) {
                    break *channel;
                }
                tokio::task::yield_now().await;
            };
            handle.complete(channel, response);
        }
    }

    /// The in-process client: attached or not, records the requests, never
    /// answers them, and captures a canned result.
    pub struct FakeLocal {
        pub attached: AtomicBool,
        pub requests: Mutex<Vec<AgentRequest>>,
        pub capture_result: Mutex<Option<Result<Shot, String>>>,
        pub captures: Mutex<usize>,
    }

    impl FakeLocal {
        pub fn new(attached: bool) -> Arc<Self> {
            Arc::new(Self {
                attached: AtomicBool::new(attached),
                requests: Mutex::new(Vec::new()),
                capture_result: Mutex::new(None),
                captures: Mutex::new(0),
            })
        }
    }

    impl ClientRequests for FakeLocal {
        fn is_attached(&self) -> bool {
            self.attached.load(Ordering::SeqCst)
        }

        fn send(&self, request: &AgentRequest) -> Result<(), String> {
            self.requests.lock().push(request.clone());
            Ok(())
        }
    }

    impl WebviewCapture for FakeLocal {
        fn capture(
            &self,
            _rect: Rect,
            _scale: f64,
            done: Box<dyn FnOnce(Result<Shot, String>) + Send>,
        ) -> Result<(), String> {
            *self.captures.lock() += 1;
            match self.capture_result.lock().take() {
                Some(result) => {
                    done(result);
                    Ok(())
                }
                None => Err("local cannot capture".to_owned()),
            }
        }
    }

    pub fn router(local: &Arc<FakeLocal>) -> Arc<ClientRouter> {
        Arc::new(ClientRouter::new(local.clone(), local.clone()))
    }

    pub fn peer(
        router: &ClientRouter,
        kind: ClientKind,
        capabilities: &[Capability],
    ) -> (Arc<FakePeer>, PeerHandle) {
        let sender = Arc::new(FakePeer::default());
        let handle = router.add_peer(kind, true, capabilities.to_vec(), sender.clone());
        (sender, handle)
    }

    /// A PNG header of `width` x `height`, enough for `png_size`.
    pub fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
        out.extend_from_slice(b"IHDR");
        out.extend_from_slice(&width.to_be_bytes());
        out.extend_from_slice(&height.to_be_bytes());
        out
    }
}
