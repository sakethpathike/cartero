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
use cartero_http::RequestError;

// this needs to be in `utils` of `cartero-objects`
pub fn request_error_message(e: RequestError) -> (String, String) {
    match e {
        RequestError::EmptyUrl => ("Empty URL".into(), "No WebSocket URL was provided.".into()),
        RequestError::UrlBadParse => (
            "Invalid URL".into(),
            "The URL could not be parsed. Make sure it is a valid ws:// or wss:// address.".into(),
        ),
        RequestError::MissingProtocol => (
            "Missing Protocol".into(),
            "The URL must start with ws:// or wss://.".into(),
        ),
        RequestError::UnsupportedProtocol(protocol) => (
            "Unsupported Protocol".into(),
            format!(
                "The protocol '{}' is not supported. Use ws:// or wss://.",
                protocol
            ),
        ),
        RequestError::VariableNotFound(variable) => (
            "Variable Not Found".into(),
            format!(
                "The variable '{}' is referenced in the URL but was not defined.",
                variable
            ),
        ),
        RequestError::BadInterpolation => (
            "Bad Interpolation".into(),
            "A variable placeholder in the URL is malformed.".into(),
        ),
        RequestError::InvalidHeaderName(header_name) => (
            "Invalid Header Name".into(),
            format!("'{}' is not a valid header name.", header_name),
        ),
        RequestError::InvalidHeaderValue(header_value) => (
            "Invalid Header Value".into(),
            format!("'{}' is not a valid header value.", header_value),
        ),
        RequestError::ProxyConfigError(e) => ("Proxy Configuration Error".into(), e.to_string()),
        RequestError::NetworkError(e) => ("Network Error".into(), e.to_string()),
        RequestError::IOError(e) => ("IO Error".into(), e.to_string()),
        _ => (
            "Unexpected Error".into(),
            "An error occurred that should not happen in a WebSocket connection.".into(),
        ),
    }
}
