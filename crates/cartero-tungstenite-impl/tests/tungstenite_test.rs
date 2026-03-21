// Copyright 2024-2026 the Cartero authors
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.
//
// SPDX-License-Identifier: GPL-3.0-or-later
use cartero_tungstenite_client::{WsCommand, WsEvent, start_ws_streaming};
use rustls::{ClientConfig, RootCertStore};
use std::sync::Arc;
use tokio::spawn;
use tokio::sync::broadcast::channel;
use tokio_tungstenite::Connector;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

#[tokio::test]
async fn tungstenite_test() {
    let ws_url = "wss://echo.websocket.org";
    let (event_sender, mut event_receiver) = channel(10);
    let (command_sender, command_receiver) = channel(10);

    spawn(async move {
        let mut root_store = RootCertStore::empty();
        let certs = rustls_native_certs::load_native_certs().expect("Failed to load native certs");
        root_store.add_parsable_certificates(certs);

        let tls_config = ClientConfig::builder()
            .with_root_certificates(root_store)
            // we need a custom cert if the server requires,
            // which should be provided via `with_client_auth_cert`
            .with_no_client_auth();

        start_ws_streaming(
            ws_url,
            Some(WebSocketConfig::default()), // we might need to add a new component on UI for custom configuration stuff
            Some(Connector::Rustls(Arc::new(tls_config))),
            event_sender,
            command_receiver,
        )
        .await
        .unwrap()
    });

    let expected_messages = vec![
        "knock knock",
        "Smash and explosion",
        "Hurry in, homie in the lobby",
        "Honey studying the ladi-dadi",
        "life of a double O",
        "This that alcohol at the back of your neck",
    ];
    let expected_messages_clone = expected_messages.clone();

    spawn(async move {
        for &msg in expected_messages.iter() {
            command_sender
                .send(WsCommand::SendMessage(msg.to_string()))
                .unwrap();

            // manual delay since tests execute so fast that receivers
            // won't even have time to print output and perform respective testing
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }

        println!("Sending close command...");

        command_sender.send(WsCommand::CloseConnection).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    });

    let mut msg_index = 0;

    loop {
        match event_receiver.recv().await {
            Ok(ws_event) => match ws_event {
                WsEvent::Connected => {
                    println!("Socket connected");
                }
                WsEvent::MessageReceived(msg) => {
                    println!("Message from echo.websocket.org: {}", msg);

                    // echo.websocket.org sends it
                    if msg.starts_with("Request served by") {
                        continue;
                    }

                    assert_eq!(msg, expected_messages_clone[msg_index]);
                    msg_index += 1;
                }
                WsEvent::Info(info) => {
                    println!("Info: {}", info);
                }
                WsEvent::Error(err) => {
                    println!("Test failed with error: {}", err);
                    panic!("Error received: {}", err);
                }
                WsEvent::Disconnected => {
                    assert_eq!(msg_index, expected_messages_clone.len());
                    println!("Socket disconnected cleanly");
                    break;
                }
            },
            Err(error) => {
                assert_eq!(msg_index, expected_messages_clone.len());
                println!(
                    "echo.websocket.org possibly disconnected abruptly. {}",
                    error.to_string()
                );
                break;
            }
        }
    }
}
