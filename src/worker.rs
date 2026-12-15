// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The entry point of the Cloudflare Worker. The module is only compiled for WebAssembly.
use crate::cache::{cache_key, through_cache};
use crate::routeur;

/// Point d'entrée du Worker Cloudflare : chaque requête passe par le routeur axum.
/// A GET request for a route the Worker stores goes through its cache first.
#[worker::event(fetch)]
async fn fetch(
    requete: worker::HttpRequest,
    env: worker::Env,
    ctx: worker::Context,
) -> worker::Result<axum::http::Response<axum::body::Body>> {
    use tower_service::Service;
    let cle = env
        .secret("CARTO_KEY")
        .map(|secret| secret.to_string())
        .unwrap_or_default();
    let key = (requete.method() == axum::http::Method::GET)
        .then(|| cache_key(requete.uri()))
        .flatten();
    match key {
        Some(key) => through_cache(key, requete, &cle, &ctx).await,
        None => Ok(routeur(&cle).call(requete).await?),
    }
}
