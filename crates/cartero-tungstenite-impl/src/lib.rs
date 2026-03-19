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

use futures_util::{SinkExt, StreamExt};
use tokio::sync::broadcast::{Receiver, Sender};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Message, Utf8Bytes};
use tokio_tungstenite::{Connector, connect_async_tls_with_config};

#[derive(Debug, Clone)]
pub enum WsEvent {
    Connected,
    MessageReceived(String),
    Info(String),
    Error(String),
    Disconnected,
}

#[derive(Debug, Clone)]
pub enum WsCommand {
    SendMessage(String),
    CloseConnection,
}

pub async fn start_ws_streaming(
    url: &str,
    config: Option<WebSocketConfig>,
    connector: Option<Connector>,
    event_sender: Sender<WsEvent>,
    mut command_receiver: Receiver<WsCommand>,
) {
    let ws_request = url.into_client_request().unwrap();
    let (ws_stream, _) =
        match connect_async_tls_with_config(ws_request, config, false, connector).await {
            Ok(stream) => stream,
            Err(error) => {
                event_sender
                    .send(WsEvent::Error(error.to_string()))
                    .expect("Couldn't send the WsError Event");
                return;
            }
        };

    event_sender
        .send(WsEvent::Connected)
        .expect("Couldn't send the WsConnectedEvent");

    let (mut write_to_ws, mut read_from_ws) = ws_stream.split();

    let mut receive_task = tokio::spawn(async move {
        loop {
            match read_from_ws.next().await {
                None => {
                    if event_sender.send(WsEvent::Disconnected).is_err() {
                        break;
                    };
                    break;
                }

                Some(Ok(text)) => {
                    if event_sender
                        .send(WsEvent::MessageReceived(text.to_string()))
                        .is_err()
                    {
                        break;
                    }
                }

                Some(Err(error)) => {
                    if event_sender
                        .send(WsEvent::Error(error.to_string()))
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
    });

    let mut send_task = tokio::spawn(async move {
        loop {
            match command_receiver.recv().await {
                Ok(ws_command) => match ws_command {
                    WsCommand::SendMessage(msg) => {
                        if write_to_ws
                            .send(Message::Text(Utf8Bytes::from(msg)))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    WsCommand::CloseConnection => {
                        let _ = write_to_ws.send(Message::Close(None)).await;
                        break;
                    }
                },
                Err(_) => {
                    break;
                }
            }
        }
    });

    // we have to cancel/abort the tasks even if only one finishes, since zombie tasks might spawn, hence the vice versa aborting
    tokio::select! {
        _ = &mut receive_task => {
            send_task.abort();
        }
        _ = &mut send_task => {
            receive_task.abort();
        }
    }
}
