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
use url::form_urlencoded;

pub(crate) fn extract_queryparams(url: &str) -> Vec<(String, String)> {
    let parts = url.split('?').collect::<Vec<&str>>();
    if parts.len() < 2 {
        vec![]
    } else {
        let combined = parts[1..].join("?");
        form_urlencoded::parse(combined.as_bytes())
            .into_iter()
            .map(|(k, v)| (String::from(k), String::from(v)))
            .collect()
    }
}

pub fn update_queryparams(url: &str, params: &[(impl AsRef<str>, impl AsRef<str>)]) -> String {
    let url_without_qs = if url.contains('?') {
        url.split('?').next().unwrap_or(url)
    } else {
        url
    };

    if params.is_empty() {
        return url_without_qs.to_string();
    }

    let mut output = String::new();
    for (key, value) in params {
        if !output.is_empty() {
            output.push('&');
        }
        output.push_str(key.as_ref());
        output.push('=');
        output.push_str(value.as_ref());
    }
    [url_without_qs, &output].join("?")
}
