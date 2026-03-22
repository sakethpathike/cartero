`cartero-tungstenite-impl` implements the websocket connection via `tokio-tungstenite`.

as of now, `lib.rs` expects a processed url (variables and params resolved) and headers as
key-value pairs. once i have a complete picture of how everything works
(unlike a simple caller → function, there are a lot of helper abstractions that keep the
http path _clean_), i'll align this with that approach.

caller → (resolved url, headers, event_sender, command_receiver) → awaits until close or error