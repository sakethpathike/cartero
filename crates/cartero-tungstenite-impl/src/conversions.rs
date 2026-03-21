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
use crate::WsEvent;
use cartero_http::RequestError;
use tokio::sync::broadcast::error::SendError;
use tokio_tungstenite::tungstenite::Error;

pub struct WsError(pub Error);
pub struct WsSendError(pub SendError<WsEvent>);

impl From<WsError> for RequestError {
    fn from(value: WsError) -> Self {
        match value.0 {
            Error::ConnectionClosed => RequestError::NetworkError(Box::from("Connection closed")),
            Error::AlreadyClosed => {
                RequestError::NetworkError(Box::from("Connection already closed"))
            }
            Error::Io(e) => RequestError::IOError(Box::new(e)),
            Error::Tls(e) => RequestError::NetworkError(Box::new(e)),
            Error::Protocol(e) => RequestError::NetworkError(Box::from(e.to_string())),
            Error::Url(_) => RequestError::UrlBadParse,
            Error::HttpFormat(e) => RequestError::NetworkError(Box::new(e)),
            _ => RequestError::NetworkError(Box::from(value.0.to_string())),
        }
    }
}

impl From<WsSendError> for RequestError {
    fn from(_: WsSendError) -> Self {
        RequestError::NetworkError(Box::from("WebSocket channel closed"))
    }
}
