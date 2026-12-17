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
    // The domain files of the whole catalogue, when `make domains-catalogue` wrote them: the
    // local server reads them where the Worker reads its R2 bucket.
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache/domains");
    let domains = if directory.is_dir() {
        ubac_web::DomainFiles::Directory(directory)
    } else {
        ubac_web::DomainFiles::Embedded
    };
    axum::serve(ecoute, ubac_web::router_with_domains(&keys, domains)).await?;
    Ok(())
}
