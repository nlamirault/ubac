// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Serveur local d'Ubac. En production, le même routeur tourne dans un Worker Cloudflare.
use anyhow::Result;

#[tokio::main]
async fn main() -> Result<()> {
    let keys = ubac_web::Keys {
        carto: std::env::var("CARTO_KEY").unwrap_or_default(),
        maptiler: std::env::var("MAPTILER_KEY").unwrap_or_default(),
    };
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
    println!("Ouvrez http://127.0.0.1:3000");
    axum::serve(ecoute, ubac_web::routeur(&keys)).await?;
    Ok(())
}
