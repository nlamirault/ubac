// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The entry point of the Cloudflare Worker. The module is only compiled for WebAssembly.
use crate::cache::{cache_key, through_cache};
use crate::{Keys, routeur};

/// Point d'entrée du Worker Cloudflare : chaque requête passe par le routeur axum.
/// A GET request for a route the Worker stores goes through its cache first.
#[worker::event(fetch)]
async fn fetch(
    requete: worker::HttpRequest,
    env: worker::Env,
    ctx: worker::Context,
) -> worker::Result<axum::http::Response<axum::body::Body>> {
    use tower_service::Service;
    // An optional secret: one that is not set reads as an empty key.
    let secret = |name: &str| {
        env.secret(name)
            .map(|secret| secret.to_string())
            .unwrap_or_default()
    };
    let keys = Keys {
        carto: secret("CARTO_KEY"),
        maptiler: secret("MAPTILER_KEY"),
    };
    let key = (requete.method() == axum::http::Method::GET)
        .then(|| cache_key(requete.uri()))
        .flatten();
    match key {
        Some(key) => through_cache(key, requete, &keys, &ctx).await,
        None => Ok(routeur(&keys).call(requete).await?),
    }
}
