// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Serveur local d'Ubac. En production, le même routeur tourne dans un Worker Cloudflare.
use anyhow::Result;
use ubac_web::{DomainFiles, ForecastFiles};

#[tokio::main]
async fn main() -> Result<()> {
    let keys = ubac_web::Keys {
        carto: std::env::var("CARTO_KEY").unwrap_or_default(),
        maptiler: std::env::var("MAPTILER_KEY").unwrap_or_default(),
    };
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
    println!("Ouvrez http://127.0.0.1:3000");
    let cache = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache");
    // The domain files of the whole catalogue, when `make domains-catalogue` wrote them: the
    // local server reads them where the Worker reads its R2 bucket.
    let directory = cache.join("domains");
    let domains = if directory.is_dir() {
        DomainFiles::Directory(directory)
    } else {
        DomainFiles::Embedded
    };
    // The forecasts, when `make forecasts` fetched them: the local server never asks Open-Meteo,
    // as the Worker reads what its Cron Triggers stored in R2.
    let directory = cache.join("forecasts");
    let forecasts = if directory.is_dir() {
        ForecastFiles::Directory(directory)
    } else {
        println!("No forecast: run `make forecasts` to fetch them into .cache/forecasts");
        ForecastFiles::Nowhere
    };
    axum::serve(
        ecoute,
        ubac_web::router_with_files(&keys, domains, forecasts),
    )
    .await?;
    Ok(())
}
